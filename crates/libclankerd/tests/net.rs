//! NetworkAttachmentManager lifecycle through typed daemon requests; guestd runs locally.
mod common;
#[path = "common/network.rs"]
mod network;
use common::*;
use libclankerd::network::NetworkAttachmentManager;
use libclankerd::vmm::{BootHandle, BootSpec, LocalProcessVmm};
use libclankerd::{Engine, ErrorKind, HostConfig, MachineStatus, Vmm};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Recording {
    inner: LocalProcessVmm,
    specs: Mutex<Vec<BootSpec>>,
    service: Arc<network::Service>,
}
impl Vmm for Recording {
    fn boot(
        &self,
        spec: &BootSpec,
        locks: &libclankerd::vmm::VolumeLocks,
    ) -> libclankerd::Result<BootHandle> {
        if let Some(device) = &spec.network_device {
            assert!(
                !self
                    .service
                    .entries
                    .lock()
                    .unwrap()
                    .contains_key(&device.key)
            );
            use libclankerd::network::NetworkHelperTransport;
            let response = self
                .service
                .request(&clankerd_network_ipc::Request::Create {
                    key: device.key.clone(),
                    settings: device.settings.clone(),
                })
                .map_err(|e| libclankerd::Error::unavailable(e.to_string()))?;
            if response.ipv6_prefix.is_some() && response.ipv6_prefix != device.settings.ipv6_prefix
            {
                self.service
                    .request(&clankerd_network_ipc::Request::Stop {
                        key: device.key.clone(),
                        generation: response.generation.unwrap(),
                    })
                    .unwrap();
                return Err(libclankerd::Error::unavailable("wrong prefix"));
            }
            std::fs::write(
                spec.machine_dir.join("network-attachment-lease.json"),
                serde_json::to_vec(&serde_json::json!({
                    "machine_dir": device.key, "generation": response.generation.unwrap()
                }))
                .unwrap(),
            )
            .unwrap();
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
        inner: LocalProcessVmm::new(guestd_path()),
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
fn interfaces_follow_machine_lifetime_and_not_workload_lifetime() {
    let rig = rig();
    let a = create(&rig.engine, "a", "sleep 0.2");
    let b = long_running(&rig.engine, "b");
    a.start().unwrap();
    let first = rig.last_spec().network_device.unwrap();

    b.start().unwrap();
    let second = rig.last_spec().network_device.unwrap();

    assert_ne!(first.key, second.key);
    assert_eq!(rig.service.count(), 2);
    a.wait_workload().unwrap();
    assert_eq!(a.inspect().unwrap().state.status, MachineStatus::Running);
    assert_eq!(rig.service.count(), 2);
    a.stop(Duration::from_secs(10)).unwrap();
    assert_eq!(rig.service.count(), 1);
    b.kill(libc::SIGKILL).unwrap();
    assert_eq!(rig.service.count(), 0);
    b.start().unwrap();
    let restarted = rig.last_spec().network_device.unwrap();
    assert_eq!(restarted.key, second.key);
    assert_eq!(restarted.mac, second.mac);

    assert_eq!(rig.service.count(), 1);
    b.remove(true).unwrap();
    assert_eq!(rig.service.count(), 0);
}
#[test]
fn daemon_failure_prevents_vm_boot_and_reports_its_error() {
    let rig = rig();
    *rig.service.failure.lock().unwrap() = Some("daemon unavailable".into());
    let m = long_running(&rig.engine, "fail");
    let error = m.start().unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Unavailable);
    assert!(error.message().contains("daemon unavailable"));
    assert!(rig.vmm.specs.lock().unwrap().is_empty());
    assert_eq!(m.inspect().unwrap().state.status, MachineStatus::Created);
}
#[test]
fn daemon_loss_does_not_recreate_interfaces_until_explicit_restart() {
    let rig = rig();
    let m = long_running(&rig.engine, "lost");
    m.start().unwrap();
    rig.service.entries.lock().unwrap().clear();
    let info = m.inspect().unwrap();
    assert_eq!(info.state.status, MachineStatus::Running);
    let status = info.network_status.unwrap();
    assert!(!status.ipv4.local_available && !status.ipv4.default_route);
    assert!(!status.ipv6.local_available && !status.ipv6.default_route);
    assert_eq!(rig.service.history.lock().unwrap().len(), 1);
    m.stop(Duration::from_secs(10)).unwrap();
    m.start().unwrap();
    assert_eq!(rig.service.history.lock().unwrap().len(), 2);
    assert_eq!(rig.service.count(), 1);
    m.remove(true).unwrap();
}
#[test]
fn typed_settings_preserve_network_modes_addresses_and_prefixes() {
    use libclankerd::{NetworkAttachmentMode, VirtualNetworkMode};

    // All three modes come from named virtual networks; the machine only
    // names the network. The simulated helper lists en0 and en1.
    for (name, network_mode, bridge) in [
        ("shared", VirtualNetworkMode::Shared, None),
        ("host-only", VirtualNetworkMode::HostOnly, None),
        ("bridged", VirtualNetworkMode::Bridged, Some("en0")),
    ] {
        let rig = rig();
        let network_name = format!("{name}-net");
        rig.engine
            .create_virtual_network(&network_name, network_mode, None, bridge.map(str::to_owned))
            .unwrap();
        let host = HostConfig {
            network: libclankerd::NetworkSelection::Reference(network_name),
            ..Default::default()
        };
        let m = rig.engine.create(Some(name), sh("sleep 60"), host).unwrap();
        m.start().unwrap();
        let initial = rig.service.last();
        assert_eq!(
            initial.network_attachment_mode,
            match network_mode {
                VirtualNetworkMode::Shared => NetworkAttachmentMode::Shared,
                VirtualNetworkMode::HostOnly => NetworkAttachmentMode::HostOnly,
                VirtualNetworkMode::Bridged => NetworkAttachmentMode::Bridged,
            }
        );
        if network_mode == VirtualNetworkMode::Bridged {
            assert_eq!(initial.bridge_interface.as_deref(), Some("en0"));
            assert!(initial.start_address.is_none());
        } else {
            assert!(initial.start_address.is_some());
        }
        assert_eq!(
            initial.ipv6_prefix.is_some(),
            network_mode == VirtualNetworkMode::Shared
        );
        m.stop(Duration::from_secs(10)).unwrap();
        m.start().unwrap();
        let again = rig.service.last();
        assert_eq!(initial.interface_id, again.interface_id);
        assert_eq!(initial.subnet, again.subnet);
        assert_eq!(initial.ipv6_prefix, again.ipv6_prefix);
        m.remove(true).unwrap();
    }
}
#[test]
fn wrong_prefix_rolls_back_interface_before_vm_boot() {
    let rig = rig_with_service(Arc::new(network::Service {
        wrong_prefix: true,
        ..Default::default()
    }));
    let m = long_running(&rig.engine, "prefix");
    assert!(m.start().is_err());
    assert_eq!(rig.service.count(), 0);
    assert!(rig.vmm.specs.lock().unwrap().is_empty());
}
#[test]
fn missing_prefix_starts_successfully() {
    let rig = rig_with_service(Arc::new(network::Service {
        missing_prefix: true,
        ..Default::default()
    }));
    let m = long_running(&rig.engine, "missing-prefix");
    m.start().unwrap();
    assert_eq!(rig.service.count(), 1);
    assert!(!rig.vmm.specs.lock().unwrap().is_empty());
    assert!(
        rig.last_spec()
            .network_device
            .unwrap()
            .settings
            .ipv6_prefix
            .is_some()
    );
    m.stop(Duration::from_secs(10)).unwrap();
    m.remove(true).unwrap();
    assert_eq!(rig.service.count(), 0);
}
#[test]
fn membership_changes_are_sent_to_daemon_only_after_stopping() {
    let rig = rig();
    let a = rig
        .engine
        .create_virtual_network(
            "first",
            libclankerd::VirtualNetworkMode::HostOnly,
            None,
            None,
        )
        .unwrap();
    let b = rig
        .engine
        .create_virtual_network(
            "second",
            libclankerd::VirtualNetworkMode::HostOnly,
            None,
            None,
        )
        .unwrap();
    let m = rig
        .engine
        .create(
            Some("member"),
            sh("sleep 60"),
            HostConfig {
                network: libclankerd::NetworkSelection::Reference(a.name),
                ..Default::default()
            },
        )
        .unwrap();
    m.start().unwrap();
    assert_eq!(
        rig.service.last().subnet,
        format!(
            "{}/{}",
            a.subnet.as_ref().unwrap().address,
            a.subnet.as_ref().unwrap().prefix_len
        )
    );
    let info = m.inspect().unwrap();
    let next = HostConfig {
        network: libclankerd::NetworkSelection::Reference(b.name),
        ..Default::default()
    };
    assert_eq!(
        m.update(&info.config, next.clone()).unwrap_err().kind(),
        ErrorKind::Conflict
    );
    m.stop(Duration::from_secs(10)).unwrap();
    m.update(&info.config, next).unwrap();
    m.start().unwrap();
    assert_eq!(
        rig.service.last().subnet,
        format!(
            "{}/{}",
            b.subnet.as_ref().unwrap().address,
            b.subnet.as_ref().unwrap().prefix_len
        )
    );
    m.remove(true).unwrap();
}
#[test]
fn without_networking_machines_boot_without_a_nic() {
    let env = Env::new();
    let vmm = Arc::new(Recording {
        inner: LocalProcessVmm::new(guestd_path()),
        specs: Mutex::default(),
        service: Arc::default(),
    });
    let engine = Engine::new(env.config(vmm.clone())).unwrap();
    let m = engine
        .create(Some("plain"), sh("sleep 0.1"), HostConfig::default())
        .unwrap();
    m.start().unwrap();
    common::finish_workload_and_stop(&m).unwrap();
    let spec = vmm.specs.lock().unwrap()[0].clone();
    assert!(spec.network_device.is_none());
    assert!(spec.workload.network.is_none());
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
    // No network is created for a `none` machine, not even `default`.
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

    // Connecting the stopped machine to a network attaches it at the
    // next start; disconnecting returns to no helper call at all.
    let team = rig
        .engine
        .create_virtual_network("team", libclankerd::VirtualNetworkMode::Shared, None, None)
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

    // An update that does not mention the network leaves `none` alone.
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
    assert!(info["network_status"].get("ready").is_none(), "{info}");
    for family in ["ipv4", "ipv6"] {
        assert!(
            info["network_status"][family].get("external").is_none(),
            "{info}"
        );
        assert!(
            info["network_status"][family].get("probe").is_none(),
            "{info}"
        );
    }
    machine.stop(Duration::from_secs(10)).unwrap();
}

#[test]
fn bridged_network_requires_an_explicit_physical_interface() {
    let rig = rig();
    for (mode, subnet, bridge) in [
        (libclankerd::VirtualNetworkMode::Bridged, None, None),
        (
            libclankerd::VirtualNetworkMode::Bridged,
            None,
            Some("".to_owned()),
        ),
        (
            libclankerd::VirtualNetworkMode::Bridged,
            None,
            Some("../en0".to_owned()),
        ),
        (
            libclankerd::VirtualNetworkMode::Shared,
            None,
            Some("en0".to_owned()),
        ),
    ] {
        let error = rig
            .engine
            .create_virtual_network("lan", mode, subnet, bridge)
            .expect_err("invalid interface must fail");
        assert_eq!(error.kind(), ErrorKind::InvalidParameter);
        assert!(error.message().contains("interface"), "{error}");
        assert!(rig.engine.inspect_virtual_network("lan").is_err());
    }
    let error = rig
        .engine
        .create_virtual_network(
            "lan",
            libclankerd::VirtualNetworkMode::Bridged,
            Some(libclankerd::Ipv4Subnet {
                address: "192.168.109.0".parse().unwrap(),
                prefix_len: 24,
            }),
            Some("en0".to_owned()),
        )
        .unwrap_err();
    assert!(
        error.message().contains("LAN supplies the addresses"),
        "{error}"
    );
    let network = rig
        .engine
        .create_virtual_network(
            "lan",
            libclankerd::VirtualNetworkMode::Bridged,
            None,
            Some("en0".to_owned()),
        )
        .unwrap();
    assert_eq!(network.subnet, None);
    assert_eq!(network.ipv6_prefix, None);
    assert_eq!(network.bridge_interface.as_deref(), Some("en0"));
}

#[test]
fn an_unsupported_physical_interface_fails_before_the_workload_is_launched() {
    let rig = rig();
    // The simulated helper lists en0 and en1, so en9 is unsupported.
    rig.engine
        .create_virtual_network(
            "lan",
            libclankerd::VirtualNetworkMode::Bridged,
            None,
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
    // Subnets are chosen on the network, not on the machine.
    let rig = rig();
    for (address, prefix_len) in [
        ("192.168.109.3", 24),
        ("203.0.113.0", 24),
        ("10.0.0.0", 7),
        ("192.168.105.0", 31),
    ] {
        let error = rig
            .engine
            .create_virtual_network(
                "invalid",
                libclankerd::VirtualNetworkMode::Shared,
                Some(libclankerd::Ipv4Subnet {
                    address: address.parse().unwrap(),
                    prefix_len,
                }),
                None,
            )
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidParameter);
        assert!(rig.engine.inspect_virtual_network("invalid").is_err());
    }
}

#[test]
fn unnamed_members_share_the_default_network() {
    let rig = rig();
    let a = rig
        .engine
        .create(Some("host-a"), sh("true"), HostConfig::default())
        .unwrap();
    let b = rig
        .engine
        .create(Some("host-b"), sh("true"), HostConfig::default())
        .unwrap();
    let a = a.inspect().unwrap().host_config;
    let b = b.inspect().unwrap().host_config;
    assert_eq!(a.network, b.network);
    assert!(matches!(
        a.network,
        libclankerd::NetworkSelection::Reference(_)
    ));
}

#[test]
fn failed_cleanup_is_reported_and_retains_identity_until_successful_stop() {
    let rig = rig();
    let m = long_running(&rig.engine, "cleanup-failure");
    m.start().unwrap();
    let key = rig.last_spec().network_device.unwrap().key;
    let lease = std::path::Path::new(&key).join("network-attachment-lease.json");
    let saved = std::fs::read(&lease).unwrap();
    *rig.service.failure.lock().unwrap() =
        Some("required cleanup failed; restart machines manually".into());
    let error = m.stop(Duration::from_secs(10)).unwrap_err();
    assert!(error.message().contains("cleanup failed"));
    assert_eq!(std::fs::read(&lease).unwrap(), saved);
    assert!(m.stop(Duration::from_secs(10)).is_err());
    *rig.service.failure.lock().unwrap() = None;
    m.stop(Duration::from_secs(10)).unwrap();
    assert!(!lease.exists());
    assert_eq!(rig.service.count(), 0);
}

#[test]
fn a_crashed_machine_stays_dead_when_the_helper_entry_is_lost() {
    let rig = rig();
    let machine = rig
        .engine
        .create(Some("crashed"), sh("sleep 60"), HostConfig::default())
        .unwrap();
    machine.start().unwrap();
    rig.service.entries.lock().unwrap().clear();
    let pid = machine.inspect().unwrap().state.pid.unwrap();
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
    assert_eq!(machine.wait().unwrap().exit_code, -1);
    assert_eq!(machine.inspect().unwrap().state.status, MachineStatus::Dead);
    assert_eq!(rig.service.history.lock().unwrap().len(), 1);
    machine.remove(true).unwrap();
}
