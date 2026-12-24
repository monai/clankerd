//! NetworkAttachmentManager lifecycle through typed daemon requests; guestd runs locally.
mod common;
#[path = "common/network.rs"]
mod network;
use common::*;
use libclankerd::network::NetworkAttachmentManager;
use libclankerd::vmm::{BootHandle, BootSpec, LocalProcessVmm};
use libclankerd::{Engine, ErrorKind, HostConfig, MachineStatus, Vmm};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Recording {
    inner: LocalProcessVmm,
    specs: Mutex<Vec<BootSpec>>,
    probe_endpoints: Option<serde_json::Value>,
    service: Arc<network::Service>,
}
impl Vmm for Recording {
    fn boot(
        &self,
        spec: &BootSpec,
        locks: &libclankerd::vmm::VolumeLocks,
    ) -> libclankerd::Result<BootHandle> {
        let mut spec = spec.clone();
        if let Some(endpoints) = &self.probe_endpoints {
            let mut config = serde_json::to_value(spec.workload.network.as_ref().unwrap()).unwrap();
            config["probe_endpoints"] = endpoints.clone();
            spec.workload.network = Some(serde_json::from_value(config).unwrap());
        }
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
        self.inner.boot(&spec, locks)
    }
}
struct Rig {
    _env: Env,
    engine: Engine,
    vmm: Arc<Recording>,
    service: Arc<network::Service>,
}
fn rig() -> Rig {
    rig_with_probes(None)
}
fn rig_with_probes(probe_endpoints: Option<serde_json::Value>) -> Rig {
    rig_with_service(Arc::default(), probe_endpoints)
}
fn rig_with_service(
    service: Arc<network::Service>,
    probe_endpoints: Option<serde_json::Value>,
) -> Rig {
    let env = Env::new();
    let vmm = Arc::new(Recording {
        inner: LocalProcessVmm::new(guestd_path()),
        specs: Mutex::default(),
        probe_endpoints,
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
    assert!(!info.network_status.unwrap().ready);
    assert_eq!(rig.service.history.lock().unwrap().len(), 1);
    m.stop(Duration::from_secs(10)).unwrap();
    m.start().unwrap();
    assert_eq!(rig.service.history.lock().unwrap().len(), 2);
    assert_eq!(rig.service.count(), 1);
    m.remove(true).unwrap();
}
#[test]
fn typed_settings_preserve_network_modes_addresses_and_prefixes() {
    use libclankerd::NetworkAttachmentMode;

    for (name, mode) in [
        ("shared", NetworkAttachmentMode::Shared),
        ("host-only", NetworkAttachmentMode::HostOnly),
        ("bridged", NetworkAttachmentMode::Bridged),
    ] {
        let rig = rig();
        let host = HostConfig {
            network_attachment_mode: mode,
            bridge_interface: (mode == NetworkAttachmentMode::Bridged).then(|| "en0".into()),
            ..Default::default()
        };
        let m = rig.engine.create(Some(name), sh("sleep 60"), host).unwrap();
        m.start().unwrap();
        let initial = rig.service.last();
        assert_eq!(initial.network_attachment_mode, mode);
        if mode == NetworkAttachmentMode::Bridged {
            assert_eq!(initial.bridge_interface.as_deref(), Some("en0"));
            assert!(initial.start_address.is_none());
        } else {
            assert!(initial.start_address.is_some());
        }
        assert_eq!(
            initial.ipv6_prefix.is_some(),
            mode == NetworkAttachmentMode::Shared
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
    let rig = rig_with_service(
        Arc::new(network::Service {
            wrong_prefix: true,
            ..Default::default()
        }),
        None,
    );
    let m = long_running(&rig.engine, "prefix");
    assert!(m.start().is_err());
    assert_eq!(rig.service.count(), 0);
    assert!(rig.vmm.specs.lock().unwrap().is_empty());
}
#[test]
fn missing_prefix_starts_successfully() {
    let rig = rig_with_service(
        Arc::new(network::Service {
            missing_prefix: true,
            ..Default::default()
        }),
        None,
    );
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
        .create_virtual_network("first", libclankerd::VirtualNetworkMode::HostOnly, None)
        .unwrap();
    let b = rig
        .engine
        .create_virtual_network("second", libclankerd::VirtualNetworkMode::HostOnly, None)
        .unwrap();
    let m = rig
        .engine
        .create(
            Some("member"),
            sh("sleep 60"),
            HostConfig {
                virtual_network: Some(a.name),
                ..Default::default()
            },
        )
        .unwrap();
    m.start().unwrap();
    assert_eq!(
        rig.service.last().subnet,
        format!("{}/{}", a.subnet.address, a.subnet.prefix_len)
    );
    let info = m.inspect().unwrap();
    let next = HostConfig {
        virtual_network: Some(b.name),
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
        format!("{}/{}", b.subnet.address, b.subnet.prefix_len)
    );
    m.remove(true).unwrap();
}
#[test]
fn without_networking_machines_boot_without_a_nic() {
    let env = Env::new();
    let vmm = Arc::new(Recording {
        inner: LocalProcessVmm::new(guestd_path()),
        specs: Mutex::default(),
        probe_endpoints: None,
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
fn network_identity_is_unique_and_survives_restart() {
    let rig = rig();
    let first = long_running(&rig.engine, "identity-one");
    let second = long_running(&rig.engine, "identity-two");
    first.start().unwrap();
    let initial = rig.last_spec().network_device.unwrap().mac;
    let persisted = serde_json::to_value(first.inspect().unwrap()).unwrap();
    assert_eq!(
        persisted["host_config"]["network_attachment_mode"],
        "shared"
    );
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
    assert_eq!(info["network_status"]["ipv4"]["external"], "unavailable");
    assert_eq!(info["network_status"]["ipv6"]["external"], "unavailable");
    assert_eq!(info["network_status"]["ready"], false);
    machine.stop(Duration::from_secs(10)).unwrap();
}

#[test]
fn external_observations_report_actual_family_specific_endpoint_success_and_failure() {
    for ipv4_connected in [true, false] {
        let ipv4 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let ipv6 = std::net::TcpListener::bind("[::1]:0").unwrap();
        let destination4 = ipv4.local_addr().unwrap();
        let destination6 = ipv6.local_addr().unwrap();
        let _listener = if ipv4_connected {
            drop(ipv6);
            ipv4
        } else {
            drop(ipv4);
            ipv6
        };
        let rig = rig_with_probes(Some(serde_json::json!({
            "ipv4":destination4.to_string(), "ipv6":destination6.to_string()
        })));
        let machine = long_running(&rig.engine, "observed-endpoints");
        machine.start().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let info = serde_json::to_value(machine.inspect().unwrap()).unwrap();
            if !info["network_status"]["ipv4"]["probe"].is_null()
                && !info["network_status"]["ipv6"]["probe"].is_null()
            {
                for (family, destination, connected) in [
                    ("ipv4", destination4, ipv4_connected),
                    ("ipv6", destination6, !ipv4_connected),
                ] {
                    assert_eq!(
                        info["network_status"][family]["external"],
                        if connected {
                            "available"
                        } else {
                            "unavailable"
                        }
                    );
                    assert_eq!(
                        info["network_status"][family]["probe"]["connected"],
                        connected
                    );
                    assert_eq!(
                        info["network_status"][family]["probe"]["destination"],
                        destination.to_string()
                    );
                    let diagnostic = info["network_status"][family]["probe"]["diagnostic"]
                        .as_str()
                        .unwrap();
                    assert!(diagnostic.contains(&destination.to_string()));
                    assert!(diagnostic.contains("other destinations are unverified"));
                    assert!(
                        info["network_status"][family]["probe"]["checked_at_unix_seconds"]
                            .as_u64()
                            .unwrap()
                            > 0
                    );
                }
                break;
            }
            assert!(
                Instant::now() < deadline,
                "no observed probe result: {info}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        machine.stop(Duration::from_secs(10)).unwrap();
    }
}

#[test]
fn bridged_network_requires_an_explicit_physical_interface() {
    let rig = rig();
    for config in [
        serde_json::json!({"network_attachment_mode":"bridged"}),
        serde_json::json!({"network_attachment_mode":"bridged","bridge_interface":""}),
        serde_json::json!({"network_attachment_mode":"bridged","bridge_interface":"../en0"}),
        serde_json::json!({"network_attachment_mode":"shared","bridge_interface":"en0"}),
        serde_json::json!({"network_attachment_mode":"bridged","bridge_interface":"en0","subnet":{"address":"192.168.109.0","prefix_len":24}}),
    ] {
        let host: HostConfig = serde_json::from_value(config).unwrap();
        let error = rig
            .engine
            .create(Some("bridge-invalid"), sh("exit 0"), host)
            .err()
            .expect("invalid interface must fail");
        assert_eq!(error.kind(), ErrorKind::InvalidParameter);
        assert!(error.message().contains("interface"), "{error}");
        assert!(rig.vmm.specs.lock().unwrap().is_empty());
    }
}

#[test]
fn an_unsupported_physical_interface_fails_before_the_workload_is_launched() {
    let rig = rig();
    let host: HostConfig = serde_json::from_value(serde_json::json!({
        "network_attachment_mode":"bridged", "bridge_interface":"en9"
    }))
    .unwrap();
    let machine = rig
        .engine
        .create(Some("bridge-unavailable"), sh("exit 0"), host)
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
fn invalid_subnet_selection_fails_before_creating_or_attaching_a_machine() {
    let rig = rig();
    for (address, prefix_len) in [
        ("192.168.109.3", 24),
        ("203.0.113.0", 24),
        ("10.0.0.0", 7),
        ("192.168.105.0", 31),
    ] {
        let host = serde_json::from_value(
            serde_json::json!({"subnet":{"address":address,"prefix_len":prefix_len}}),
        )
        .unwrap();
        let error = rig
            .engine
            .create(Some("invalid-selection"), sh("exit 0"), host)
            .err()
            .expect("invalid network was accepted");
        assert_eq!(error.kind(), ErrorKind::InvalidParameter);
        assert_eq!(
            rig.engine.get("invalid-selection").err().unwrap().kind(),
            ErrorKind::NotFound
        );
        assert!(rig.vmm.specs.lock().unwrap().is_empty());
    }
}

#[test]
fn host_only_members_share_the_same_virtual_network() {
    let rig = rig();
    let host = HostConfig {
        network_attachment_mode: libclankerd::NetworkAttachmentMode::HostOnly,
        ..Default::default()
    };
    let a = rig
        .engine
        .create(Some("host-a"), sh("true"), host.clone())
        .unwrap();
    let b = rig.engine.create(Some("host-b"), sh("true"), host).unwrap();
    let a = a.inspect().unwrap().host_config;
    let b = b.inspect().unwrap().host_config;
    assert_eq!(a.virtual_network, b.virtual_network);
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
