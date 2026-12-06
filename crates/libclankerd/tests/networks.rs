mod common;
use common::*;
use libclankerd::{Engine, ErrorKind, VirtualNetworkMode};

#[test]
fn virtual_network_lifecycle_rejects_overlapping_subnets_and_persists() {
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    let network = engine
        .create_virtual_network(
            "team",
            VirtualNetworkMode::Shared,
            Some("192.168.120.0/24".parse().unwrap()),
        )
        .unwrap();
    assert_eq!(engine.inspect_virtual_network("team").unwrap(), network);
    assert_eq!(engine.virtual_networks().unwrap(), vec![network]);
    assert_eq!(
        engine
            .create_virtual_network(
                "overlap",
                VirtualNetworkMode::HostOnly,
                Some("192.168.120.0/25".parse().unwrap())
            )
            .unwrap_err()
            .kind(),
        ErrorKind::Conflict
    );
    engine.remove_virtual_network("team").unwrap();
    assert_eq!(
        engine.inspect_virtual_network("team").unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn membership_prevents_removal_and_can_change_only_while_stopped() {
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    let network = engine
        .create_virtual_network("team", VirtualNetworkMode::HostOnly, None)
        .unwrap();
    let host = libclankerd::HostConfig {
        virtual_network: Some("team".into()),
        ..Default::default()
    };
    let machine = engine
        .create(Some("member"), sh("while true; do sleep 0.05; done"), host)
        .unwrap();
    let before = machine.inspect().unwrap();
    assert_eq!(
        before.host_config.network_attachment_mode,
        libclankerd::NetworkAttachmentMode::HostOnly
    );
    assert_eq!(before.host_config.subnet, network.subnet);
    assert_eq!(
        engine.remove_virtual_network("team").unwrap_err().kind(),
        ErrorKind::Conflict
    );
    let next = engine
        .create_virtual_network("next", VirtualNetworkMode::Shared, None)
        .unwrap();
    let host = libclankerd::HostConfig {
        virtual_network: Some("next".into()),
        ..Default::default()
    };
    machine.start().unwrap();
    assert_eq!(
        machine
            .update(&before.config, host.clone())
            .unwrap_err()
            .kind(),
        ErrorKind::Conflict
    );
    machine.stop(std::time::Duration::from_secs(10)).unwrap();
    machine.update(&before.config, host).unwrap();
    assert_eq!(machine.inspect().unwrap().host_config.subnet, next.subnet);
    engine.remove_virtual_network("team").unwrap();
    machine.remove(false).unwrap();
    engine.remove_virtual_network("next").unwrap();
}

#[test]
fn concurrent_engines_allocate_distinct_subnets_and_duplicate_names_conflict() {
    let env = Env::new();
    let state = env.root().join("state");
    let runtime = env.root().join("runtime");
    let mut workers = Vec::new();
    for i in 0..8 {
        let state = state.clone();
        let runtime = runtime.clone();
        workers.push(std::thread::spawn(move || {
            let engine = Engine::new(libclankerd::EngineConfig::new(state, runtime)).unwrap();
            engine
                .create_virtual_network(&format!("network-{i}"), VirtualNetworkMode::Shared, None)
                .unwrap()
        }));
    }
    let allocated: Vec<_> = workers
        .into_iter()
        .map(|worker| worker.join().unwrap().subnet.address)
        .collect();
    assert_eq!(
        allocated
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        8
    );
    let engine = Engine::new(libclankerd::EngineConfig::new(state, runtime)).unwrap();
    assert_eq!(engine.virtual_networks().unwrap().len(), 8);
    assert_eq!(
        engine
            .create_virtual_network("network-0", VirtualNetworkMode::HostOnly, None)
            .unwrap_err()
            .kind(),
        ErrorKind::Conflict
    );
}

#[test]
fn implicit_network_names_cannot_change_requested_mode_or_subnet() {
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    engine
        .create_virtual_network(
            "shared-192.168.105.0-24",
            VirtualNetworkMode::HostOnly,
            Some("192.168.120.0/24".parse().unwrap()),
        )
        .unwrap();
    assert_eq!(
        engine
            .create(Some("plain"), sh("true"), Default::default())
            .err()
            .unwrap()
            .kind(),
        ErrorKind::Conflict
    );
}

#[test]
fn missing_network_update_does_not_create_a_volume() {
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    let machine = engine
        .create(Some("member"), sh("true"), Default::default())
        .unwrap();
    let config = machine.inspect().unwrap().config;
    let host = libclankerd::HostConfig {
        virtual_network: Some("missing".into()),
        mounts: vec![libclankerd::Mount::volume("must-not-exist", "/storage")],
        ..Default::default()
    };
    assert_eq!(
        machine.update(&config, host).unwrap_err().kind(),
        ErrorKind::NotFound
    );
    assert_eq!(
        engine.volume("must-not-exist").unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn shared_prefixes_persist_follow_membership_and_are_distinct() {
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    let one = engine
        .create_virtual_network("one", VirtualNetworkMode::Shared, None)
        .unwrap();
    let two = engine
        .create_virtual_network("two", VirtualNetworkMode::Shared, None)
        .unwrap();
    assert!(one.ipv6_prefix.is_some());
    assert_ne!(one.ipv6_prefix, two.ipv6_prefix);
    for prefix in [one.ipv6_prefix.unwrap(), two.ipv6_prefix.unwrap()] {
        assert_eq!(prefix.octets()[0], 0xfd);
        assert_eq!(u128::from(prefix) & u128::from(u64::MAX), 0);
    }
    let machine = engine
        .create(
            Some("member"),
            sh("true"),
            libclankerd::HostConfig {
                virtual_network: Some("one".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        machine.inspect().unwrap().host_config.ipv6_prefix,
        one.ipv6_prefix
    );
    machine
        .update(
            &machine.inspect().unwrap().config,
            libclankerd::HostConfig {
                virtual_network: Some("two".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        machine.inspect().unwrap().host_config.ipv6_prefix,
        two.ipv6_prefix
    );
    assert_eq!(
        engine.inspect_virtual_network("one").unwrap().ipv6_prefix,
        one.ipv6_prefix
    );
    assert!(
        engine
            .create_virtual_network("host", VirtualNetworkMode::HostOnly, None)
            .unwrap()
            .ipv6_prefix
            .is_none()
    );
}

#[test]
fn shared_resources_always_own_a_stable_prefix_and_host_only_resources_do_not() {
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    for (name, mode) in [
        ("example-shared", VirtualNetworkMode::Shared),
        ("example-host", VirtualNetworkMode::HostOnly),
    ] {
        let network = engine.create_virtual_network(name, mode, None).unwrap();
        match mode {
            VirtualNetworkMode::Shared => {
                let prefix = network.ipv6_prefix.unwrap();
                assert_eq!(prefix.octets()[0], 0xfd);
                assert_eq!(u128::from(prefix) & u128::from(u64::MAX), 0);
            }
            VirtualNetworkMode::HostOnly => assert_eq!(network.ipv6_prefix, None),
        }
        assert_eq!(engine.inspect_virtual_network(name).unwrap(), network);
    }
    let machine = engine
        .create(Some("example-default"), sh("true"), Default::default())
        .unwrap();
    assert!(machine.inspect().unwrap().host_config.ipv6_prefix.is_some());
}

#[test]
fn persisted_networks_reject_prefixes_inconsistent_with_their_mode() {
    for (mode, prefix) in [
        (VirtualNetworkMode::Shared, serde_json::Value::Null),
        (VirtualNetworkMode::Shared, serde_json::json!("2001:db8::")),
        (VirtualNetworkMode::Shared, serde_json::json!("fd00::1")),
        (VirtualNetworkMode::HostOnly, serde_json::json!("fd00::")),
    ] {
        let env = Env::new();
        let engine = Engine::new(env.config(std::sync::Arc::new(
            libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
        )))
        .unwrap();
        engine
            .create_virtual_network("example", mode, None)
            .unwrap();
        let path = env.root().join("state/networks/example.json");
        let mut record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        record["ipv6_prefix"] = prefix;
        std::fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        assert!(engine.inspect_virtual_network("example").is_err());
        assert!(engine.virtual_networks().is_err());
    }
}
