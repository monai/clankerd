mod common;
use common::*;
use libclankerd::{Engine, ErrorKind, NetworkSelection, VirtualNetworkMode};

fn on_network(reference: &str) -> libclankerd::HostConfig {
    libclankerd::HostConfig {
        network: NetworkSelection::Reference(reference.into()),
        ..Default::default()
    }
}

fn network_id(host: &libclankerd::HostConfig) -> &str {
    match &host.network {
        NetworkSelection::Reference(id) => id,
        other => panic!("expected a resolved network id, got {other:?}"),
    }
}

#[test]
fn virtual_network_lifecycle_allows_overlapping_chosen_subnets_and_persists() {
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    let network = engine
        .create_virtual_network(
            "team",
            VirtualNetworkMode::Shared,
            false,
            false,
            vec!["192.168.120.0/24".parse().unwrap()],
            None,
        )
        .unwrap();
    assert!(network.ipv4.as_ref().unwrap().chosen);
    assert_eq!(network.ipv6, None); // an IPv4 subnet alone selects IPv4 only
    assert_eq!(engine.inspect_virtual_network("team").unwrap(), network);
    assert_eq!(
        engine.inspect_virtual_network(&network.id).unwrap(),
        network
    );
    assert_eq!(engine.virtual_networks().unwrap(), vec![network.clone()]);
    // Stored by ID, not by name.
    assert!(
        env.root()
            .join(format!("state/networks/{}.json", network.id))
            .is_file()
    );
    assert!(!env.root().join("state/networks/team.json").exists());
    // Creation no longer checks overlap: a second network may hold
    // an overlapping chosen subnet, and only the helper, at start,
    // fails when both run at once.
    let overlapping = engine
        .create_virtual_network(
            "overlap",
            VirtualNetworkMode::HostOnly,
            false,
            false,
            vec!["192.168.120.0/25".parse().unwrap()],
            None,
        )
        .unwrap();
    assert_eq!(
        overlapping.ipv4.unwrap().subnets,
        vec!["192.168.120.0/25".parse().unwrap()]
    );
    engine.remove_virtual_network("overlap").unwrap();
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
        .create_virtual_network(
            "team",
            VirtualNetworkMode::HostOnly,
            false,
            false,
            Vec::new(),
            None,
        )
        .unwrap();
    let machine = engine
        .create(
            Some("member"),
            sh("while true; do sleep 0.05; done"),
            on_network("team"),
        )
        .unwrap();
    let before = machine.inspect().unwrap();
    assert_eq!(network.mode, VirtualNetworkMode::HostOnly);
    assert_eq!(network_id(&before.host_config), network.id);
    // The machine record holds only the ID: no subnet or IPv6 copy.
    let saved = std::fs::read_to_string(
        env.root()
            .join("state/machines")
            .join(machine.id())
            .join("config.json"),
    )
    .unwrap();
    assert!(!saved.contains("192.168"), "{saved}");
    assert!(!saved.contains("ipv6"), "{saved}");
    assert_eq!(
        engine.remove_virtual_network("team").unwrap_err().kind(),
        ErrorKind::Conflict
    );
    let next = engine
        .create_virtual_network(
            "next",
            VirtualNetworkMode::Shared,
            false,
            false,
            Vec::new(),
            None,
        )
        .unwrap();
    machine.start().unwrap();
    assert_eq!(
        machine
            .update(&before.config, on_network("next"))
            .unwrap_err()
            .kind(),
        ErrorKind::Conflict
    );
    machine.stop(std::time::Duration::from_secs(10)).unwrap();
    machine.update(&before.config, on_network("next")).unwrap();
    assert_eq!(network_id(&machine.inspect().unwrap().host_config), next.id);
    engine.remove_virtual_network("team").unwrap();
    machine.remove(false).unwrap();
    engine.remove_virtual_network("next").unwrap();
}

#[test]
fn concurrent_engines_create_automatic_networks_and_duplicate_names_conflict() {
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
                .create_virtual_network(
                    &format!("network-{i}"),
                    VirtualNetworkMode::Shared,
                    false,
                    false,
                    Vec::new(),
                    None,
                )
                .unwrap()
        }));
    }
    // Automatic subnets are unknown until first start, so concurrent
    // creators all record empty families; only the names must differ.
    for worker in workers {
        let network = worker.join().unwrap();
        assert!(network.ipv4.unwrap().subnets.is_empty());
        assert!(network.ipv6.unwrap().subnets.is_empty());
    }
    let engine = Engine::new(libclankerd::EngineConfig::new(state, runtime)).unwrap();
    assert_eq!(engine.virtual_networks().unwrap().len(), 8);
    assert_eq!(
        engine
            .create_virtual_network(
                "network-0",
                VirtualNetworkMode::HostOnly,
                false,
                false,
                Vec::new(),
                None
            )
            .unwrap_err()
            .kind(),
        ErrorKind::Conflict
    );
}

#[test]
fn concurrent_creates_share_one_default_network() {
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
                .create(
                    Some(&format!("member-{i}")),
                    libclankerd::MachineConfig {
                        image: "example".into(),
                        cmd: vec!["true".into()],
                        ..Default::default()
                    },
                    Default::default(),
                )
                .unwrap()
                .inspect()
                .unwrap()
                .host_config
        }));
    }
    let hosts: Vec<_> = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .collect();
    let ids: std::collections::HashSet<_> = hosts.iter().map(network_id).collect();
    assert_eq!(ids.len(), 1);
    let engine = Engine::new(libclankerd::EngineConfig::new(state, runtime)).unwrap();
    let networks = engine.virtual_networks().unwrap();
    assert_eq!(networks.len(), 1);
    assert_eq!(networks[0].name, "default");
    assert_eq!(networks[0].mode, VirtualNetworkMode::Shared);
    assert!(networks[0].ipv6.as_ref().unwrap().subnets.is_empty());
}

#[test]
fn explicit_default_creates_when_missing_and_keeps_a_precreated_default() {
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    let machine = engine
        .create(Some("member"), sh("true"), on_network("default"))
        .unwrap();
    let default = engine.inspect_virtual_network("default").unwrap();
    assert_eq!(
        network_id(&machine.inspect().unwrap().host_config),
        default.id
    );
    assert_eq!(default.mode, VirtualNetworkMode::Shared);
    assert!(default.ipv6.as_ref().unwrap().subnets.is_empty());
    // A second machine joins the same one, and the ID resolves directly.
    let second = engine
        .create(Some("second"), sh("true"), Default::default())
        .unwrap();
    assert_eq!(
        network_id(&second.inspect().unwrap().host_config),
        default.id
    );
    assert_eq!(engine.virtual_networks().unwrap().len(), 1);

    // A default created by hand first keeps its settings.
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    let precreated = engine
        .create_virtual_network(
            "default",
            VirtualNetworkMode::HostOnly,
            false,
            false,
            vec!["192.168.200.0/24".parse().unwrap()],
            None,
        )
        .unwrap();
    let machine = engine
        .create(Some("member"), sh("true"), Default::default())
        .unwrap();
    assert_eq!(
        network_id(&machine.inspect().unwrap().host_config),
        precreated.id
    );
    assert_eq!(precreated.mode, VirtualNetworkMode::HostOnly);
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
        network: NetworkSelection::Reference("missing".into()),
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
fn automatic_networks_have_no_subnets_until_start_but_follow_membership() {
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    let one = engine
        .create_virtual_network(
            "one",
            VirtualNetworkMode::Shared,
            false,
            false,
            Vec::new(),
            None,
        )
        .unwrap();
    let two = engine
        .create_virtual_network(
            "two",
            VirtualNetworkMode::Shared,
            false,
            false,
            Vec::new(),
            None,
        )
        .unwrap();
    // Neither network has a subnet yet: the helper picks them on
    // first start, so creation records no prefix for either.
    for network in [&one, &two] {
        assert!(network.ipv4.as_ref().unwrap().subnets.is_empty());
        assert!(network.ipv6.as_ref().unwrap().subnets.is_empty());
    }
    let machine = engine
        .create(Some("member"), sh("true"), on_network("one"))
        .unwrap();
    assert_eq!(network_id(&machine.inspect().unwrap().host_config), one.id);
    machine
        .update(&machine.inspect().unwrap().config, on_network("two"))
        .unwrap();
    assert_eq!(network_id(&machine.inspect().unwrap().host_config), two.id);
    assert_eq!(
        engine.inspect_virtual_network("one").unwrap().ipv6,
        one.ipv6
    );
    // Host-only IPv6 is present but link-local only: no routable subnet.
    let host = engine
        .create_virtual_network(
            "host",
            VirtualNetworkMode::HostOnly,
            false,
            false,
            Vec::new(),
            None,
        )
        .unwrap();
    assert!(host.ipv6.unwrap().subnets.is_empty());
}

#[test]
fn networks_own_family_parts_matching_their_mode() {
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    for (name, mode, bridge) in [
        ("example-shared", VirtualNetworkMode::Shared, None),
        ("example-host", VirtualNetworkMode::HostOnly, None),
        ("example-bridged", VirtualNetworkMode::Bridged, Some("en0")),
    ] {
        let network = engine
            .create_virtual_network(
                name,
                mode,
                false,
                false,
                Vec::new(),
                bridge.map(str::to_owned),
            )
            .unwrap();
        match mode {
            VirtualNetworkMode::Shared => {
                assert!(network.ipv4.as_ref().unwrap().subnets.is_empty());
                assert!(network.ipv6.as_ref().unwrap().subnets.is_empty());
            }
            VirtualNetworkMode::HostOnly => {
                assert!(network.ipv4.as_ref().unwrap().subnets.is_empty());
                assert!(network.ipv6.as_ref().unwrap().subnets.is_empty());
            }
            VirtualNetworkMode::Bridged => {
                assert!(network.ipv4.as_ref().unwrap().subnets.is_empty());
                assert!(network.ipv6.as_ref().unwrap().subnets.is_empty());
                assert_eq!(network.bridge_interface.as_deref(), Some("en0"));
            }
        }
        assert_eq!(network.bridge_interface.as_deref(), bridge);
        assert_eq!(engine.inspect_virtual_network(name).unwrap(), network);
    }
    let machine = engine
        .create(Some("example-default"), sh("true"), Default::default())
        .unwrap();
    let default = engine.inspect_virtual_network("default").unwrap();
    assert_eq!(
        network_id(&machine.inspect().unwrap().host_config),
        default.id
    );
    assert!(default.ipv6.is_some());
}

#[test]
fn persisted_networks_reject_invalid_family_subnets() {
    // A global IPv6 address and an unaligned fd00::/8 /64 are not
    // valid subnets for a persisted record.
    for address in ["2001:db8::", "fd00::1"] {
        let env = Env::new();
        let engine = Engine::new(env.config(std::sync::Arc::new(
            libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
        )))
        .unwrap();
        let network = engine
            .create_virtual_network(
                "example",
                VirtualNetworkMode::Shared,
                false,
                true,
                Vec::new(),
                None,
            )
            .unwrap();
        let path = env
            .root()
            .join(format!("state/networks/{}.json", network.id));
        let mut record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        record["ipv6"] = serde_json::json!({
            "subnets": [{"address": address, "prefix_len": 64}],
            "chosen": false,
        });
        std::fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        assert!(engine.inspect_virtual_network("example").is_err());
        assert!(engine.virtual_networks().is_err());
    }
    // A record with no family at all is rejected.
    let env = Env::new();
    let engine = Engine::new(env.config(std::sync::Arc::new(
        libclankerd::vmm::LocalProcessVmm::new(guestd_path()),
    )))
    .unwrap();
    let network = engine
        .create_virtual_network(
            "example",
            VirtualNetworkMode::Shared,
            true,
            false,
            Vec::new(),
            None,
        )
        .unwrap();
    let path = env
        .root()
        .join(format!("state/networks/{}.json", network.id));
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    record["ipv4"] = serde_json::Value::Null;
    std::fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
    assert!(engine.inspect_virtual_network("example").is_err());
}
