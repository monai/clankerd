//! NetworkAttachmentManager lifecycle through typed daemon requests; guestd runs locally.
mod common;
#[path = "common/network.rs"]
mod network;
use common::*;
use libclankerd::network::NetworkAttachmentManager;
use libclankerd::vmm::{BootHandle, BootSpec, VmspawnVmm};
use libclankerd::{Engine, ErrorKind, HostConfig, MachineStatus, Vmm};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Recording {
    inner: Arc<VmspawnVmm>,
    specs: Mutex<Vec<BootSpec>>,
    service: Arc<network::Service>,
}
impl Vmm for Recording {
    fn owns_forwarding(&self) -> bool {
        self.inner.owns_forwarding()
    }
    fn boot(
        &self,
        spec: &BootSpec,
        locks: &libclankerd::vmm::VolumeLocks,
    ) -> libclankerd::Result<BootHandle> {
        if let Some(device) = &spec.network_device {
            use libclankerd::network::NetworkHelperTransport;
            let response = self
                .service
                .request(&clankerd_network_ipc::Request::Attach {
                    network_id: device.network_id.clone(),
                    mode: device.mode,
                    bridge_interface: device.bridge_interface.clone(),
                    machine_id: device.machine_id.clone(),
                    ipv4: device.ipv4,
                    ipv6: device.ipv6,
                })
                .map_err(|e| libclankerd::Error::unavailable(e.to_string()))?;
            if !response.connected {
                return Err(libclankerd::Error::unavailable(
                    "helper did not acknowledge the attachment",
                ));
            }
            let state_dir = spec
                .machine_dir
                .parent()
                .and_then(|p| p.parent())
                .unwrap()
                .to_path_buf();
            libclankerd::network::save_reported_subnets(&state_dir, &device.network_id, &response)
                .map_err(|e| libclankerd::Error::unavailable(e.to_string()))?;
        }
        self.specs.lock().unwrap().push(spec.clone());
        self.inner.boot(spec, locks)
    }
}
struct Rig {
    _env: Env,
    engine: Engine,
    vmm: Arc<Recording>,
    service: Arc<network::Service>,
}
fn rig() -> Rig {
    rig_with_service(Arc::default())
}
fn rig_with_service(service: Arc<network::Service>) -> Rig {
    let env = Env::new();
    let vmm = Arc::new(Recording {
        inner: internal_guestd_vmm(),
        specs: Mutex::default(),
        service: service.clone(),
    });
    let mut cfg = env.config(vmm.clone());
    cfg.network_attachment_manager = Some(Arc::new(NetworkAttachmentManager::with_transport(
        service.clone(),
    )));
    let engine = Engine::new(cfg).unwrap();
    Rig {
        _env: env,
        engine,
        vmm,
        service,
    }
}
impl Rig {
    fn last_spec(&self) -> BootSpec {
        self.vmm.specs.lock().unwrap().last().unwrap().clone()
    }
}
fn long_running(engine: &Engine, name: &str) -> libclankerd::MachineHandle {
    create(engine, name, "while true; do sleep 0.05; done")
}
#[test]
fn attach_requests_carry_mode_bridge_and_subnets_per_mode() {
    use libclankerd::{NetworkAttachmentMode, VirtualNetworkMode};

    for (name, network_mode, bridge) in [
        ("shared", VirtualNetworkMode::Shared, None),
        ("host-only", VirtualNetworkMode::HostOnly, None),
        ("bridged", VirtualNetworkMode::Bridged, Some("en0")),
    ] {
        let rig = rig();
        let network_name = format!("{name}-net");
        let network = rig
            .engine
            .create_virtual_network(
                &network_name,
                network_mode,
                Vec::new(),
                bridge.map(str::to_owned),
            )
            .unwrap();
        let host = HostConfig {
            network: libclankerd::NetworkSelection::Reference(network_name),
            ..Default::default()
        };
        let m = rig.engine.create(Some(name), sh("sleep 60"), host).unwrap();
        m.start().unwrap();
        let initial = rig.service.last();
        assert_eq!(initial.network_id, network.id);
        assert_eq!(
            initial.mode,
            match network_mode {
                VirtualNetworkMode::Shared => NetworkAttachmentMode::Shared,
                VirtualNetworkMode::HostOnly => NetworkAttachmentMode::HostOnly,
                VirtualNetworkMode::Bridged => NetworkAttachmentMode::Bridged,
            }
        );
        assert_eq!(initial.bridge_interface.as_deref(), bridge);
        assert_eq!(initial.ipv4, None);
        assert_eq!(initial.ipv6, None);
        m.stop(Duration::from_secs(10)).unwrap();
        m.start().unwrap();
        assert_eq!(rig.service.last(), initial);
        m.remove(true).unwrap();
    }
}

#[test]
fn reported_subnets_are_saved_and_sent_again() {
    let rig = rig_with_service(Arc::new(network::Service {
        reported_ipv4: Some(clankerd_network_ipc::Subnet {
            address: "192.168.200.0".parse().unwrap(),
            prefix_len: 24,
        }),
        ..Default::default()
    }));
    let m = long_running(&rig.engine, "reported");
    m.start().unwrap();
    assert_eq!(rig.service.last().ipv4, None);
    assert_eq!(rig.service.last().ipv6, None);
    let saved = rig.engine.virtual_networks().unwrap();
    assert_eq!(saved.len(), 1);
    let ipv4 = &saved[0].ipv4;
    assert_eq!(ipv4.subnets.len(), 1);
    assert_eq!(ipv4.subnets[0].address.to_string(), "192.168.200.0");
    assert!(!ipv4.chosen);
    assert_eq!(
        saved[0].ipv6.subnets,
        vec![libclankerd::Subnet {
            address: "fe80::".parse().unwrap(),
            prefix_len: 64,
        }]
    );
    m.stop(Duration::from_secs(10)).unwrap();
    m.start().unwrap();
    let again = rig.service.last();
    assert_eq!(
        again.ipv4.unwrap().subnet.address.to_string(),
        "192.168.200.0"
    );
    assert!(!again.ipv4.unwrap().chosen);
    assert_eq!(again.ipv6, None);
    m.remove(true).unwrap();
}

#[test]
fn chosen_subnets_are_sent_as_chosen_and_saved_chosen_stays_chosen() {
    let rig = rig();
    rig.engine
        .create_virtual_network(
            "chosen-net",
            libclankerd::VirtualNetworkMode::Shared,
            vec![
                "192.168.140.0/24".parse().unwrap(),
                "fd42:9::/64".parse().unwrap(),
            ],
            None,
        )
        .unwrap();
    let m = rig
        .engine
        .create(
            Some("chosen"),
            sh("sleep 60"),
            HostConfig {
                network: libclankerd::NetworkSelection::Reference("chosen-net".into()),
                ..Default::default()
            },
        )
        .unwrap();
    m.start().unwrap();
    let first = rig.service.last();
    assert_eq!(
        first.ipv4.unwrap().subnet.address.to_string(),
        "192.168.140.0"
    );
    assert!(first.ipv4.unwrap().chosen);
    assert_eq!(first.ipv6.unwrap().subnet.address.to_string(), "fd42:9::");
    assert!(first.ipv6.unwrap().chosen);
    let saved = rig.engine.inspect_virtual_network("chosen-net").unwrap();
    assert!(saved.ipv4.chosen);
    assert!(saved.ipv6.chosen);
    m.stop(Duration::from_secs(10)).unwrap();
    m.start().unwrap();
    let again = rig.service.last();
    assert!(again.ipv4.unwrap().chosen);
    assert!(again.ipv6.unwrap().chosen);
    m.remove(true).unwrap();
}
#[test]
fn machines_without_a_network_boot_without_touching_the_helper() {
    let rig = rig();
    let m = rig
        .engine
        .create(
            Some("offline"),
            sh("sleep 60"),
            HostConfig {
                network: libclankerd::NetworkSelection::None,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(rig.engine.virtual_networks().unwrap().is_empty());
    assert_eq!(
        m.inspect().unwrap().host_config.network,
        libclankerd::NetworkSelection::None
    );

    m.start().unwrap();
    let spec = rig.last_spec();
    assert!(spec.network_device.is_none());
    assert!(spec.workload.network.is_none());
    assert!(!spec.workload.hostname.is_empty());
    assert!(rig.service.history.lock().unwrap().is_empty());
    assert_eq!(rig.service.count(), 0);
    let info = m.inspect().unwrap();
    assert!(info.network_status.is_none());
    assert!(rig.service.history.lock().unwrap().is_empty());
    m.stop(Duration::from_secs(10)).unwrap();
    assert!(rig.service.history.lock().unwrap().is_empty());

    let team = rig
        .engine
        .create_virtual_network(
            "team",
            libclankerd::VirtualNetworkMode::Shared,
            Vec::new(),
            None,
        )
        .unwrap();
    let info = m.inspect().unwrap();
    m.update(
        &info.config,
        HostConfig {
            network: libclankerd::NetworkSelection::Reference(team.id.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    m.start().unwrap();
    assert!(rig.last_spec().network_device.is_some());
    assert_eq!(rig.service.history.lock().unwrap().len(), 1);
    m.stop(Duration::from_secs(10)).unwrap();
    let info = m.inspect().unwrap();
    m.update(
        &info.config,
        HostConfig {
            network: libclankerd::NetworkSelection::None,
            ..Default::default()
        },
    )
    .unwrap();
    m.start().unwrap();
    assert!(rig.last_spec().network_device.is_none());
    assert_eq!(rig.service.history.lock().unwrap().len(), 1);
    assert!(m.inspect().unwrap().network_status.is_none());
    m.stop(Duration::from_secs(10)).unwrap();

    let info = m.inspect().unwrap();
    let mut host = info.host_config;
    host.cpus = Some(3);
    m.update(&info.config, host).unwrap();
    assert_eq!(
        m.inspect().unwrap().host_config.network,
        libclankerd::NetworkSelection::None
    );
    m.remove(true).unwrap();
}

#[test]
fn network_identity_is_unique_and_survives_restart() {
    let rig = rig();
    let first = long_running(&rig.engine, "identity-one");
    let second = long_running(&rig.engine, "identity-two");
    first.start().unwrap();
    let initial = rig.last_spec().network_device.unwrap().mac;
    first.stop(Duration::from_secs(10)).unwrap();
    first.start().unwrap();
    assert_eq!(rig.last_spec().network_device.unwrap().mac, initial);
    first.stop(Duration::from_secs(10)).unwrap();
    second.start().unwrap();
    assert_ne!(rig.last_spec().network_device.unwrap().mac, initial);
    second.stop(Duration::from_secs(10)).unwrap();
}

#[test]
fn inspection_reports_both_families_without_claiming_an_unconfigured_network_is_usable() {
    let rig = rig();
    let machine = long_running(&rig.engine, "family-status");
    machine.start().unwrap();
    let info = serde_json::to_value(machine.inspect().unwrap()).unwrap();
    assert_eq!(info["network_status"]["ipv4"]["local_available"], false);
    assert_eq!(info["network_status"]["ipv6"]["local_available"], false);
    machine.stop(Duration::from_secs(10)).unwrap();
}

#[test]
fn an_unsupported_physical_interface_fails_before_the_workload_is_launched() {
    let rig = rig();
    rig.engine
        .create_virtual_network(
            "lan",
            libclankerd::VirtualNetworkMode::Bridged,
            Vec::new(),
            Some("en9".to_owned()),
        )
        .unwrap();
    let machine = rig
        .engine
        .create(
            Some("bridge-unavailable"),
            sh("exit 0"),
            HostConfig {
                network: libclankerd::NetworkSelection::Reference("lan".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let error = machine.start().unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Unavailable);
    assert!(error.message().contains("en9"));
    assert!(error.message().contains("unsupported"));
    assert!(rig.vmm.specs.lock().unwrap().is_empty());
    assert_eq!(
        machine.inspect().unwrap().state.status,
        MachineStatus::Created
    );
    assert_eq!(rig.service.count(), 0);
}

#[test]
fn invalid_network_subnet_fails_before_the_network_is_stored() {
    let rig = rig();
    let error = rig
        .engine
        .create_virtual_network(
            "invalid",
            libclankerd::VirtualNetworkMode::Shared,
            vec![libclankerd::Subnet {
                address: "203.0.113.0".parse().unwrap(),
                prefix_len: 24,
            }],
            None,
        )
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidParameter);
    assert!(rig.engine.inspect_virtual_network("invalid").is_err());
}
