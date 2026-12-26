mod common;
use common::{guestd, text, vmctl};

fn network_id(dir: &std::path::Path, guestd: &std::path::Path, name: &str) -> String {
    let output = vmctl(dir, guestd, &["network", "inspect", name]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn network_cli_creates_assigns_inspects_and_removes_resources() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let created = v(&[
        "network",
        "create",
        "--mode",
        "host-only",
        "--subnet",
        "192.168.123.0/24",
        "team",
    ]);
    assert!(created.status.success(), "{}", text(&created.stderr));
    let network = v(&["network", "inspect", "team"]);
    let network: serde_json::Value = serde_json::from_slice(&network.stdout).unwrap();
    assert_eq!(
        network[0]["ipv4"],
        serde_json::json!({"subnets": [{"address": "192.168.123.0", "prefix_len": 24}]})
    );
    assert_eq!(network[0]["ipv6"], serde_json::json!({"subnets": []}));
    let id = network[0]["id"].as_str().unwrap();
    let short = &id[..12];
    let list = v(&["network", "ls"]);
    let table = text(&list.stdout);
    assert_eq!(
        table.lines().nth(1).unwrap().split_whitespace().next(),
        Some(short)
    );
    assert_eq!(
        v(&["network", "inspect", short]).stdout,
        v(&["network", "inspect", id]).stdout
    );
    let created = v(&[
        "create",
        "--name",
        "member",
        "--network",
        short,
        "img",
        "true",
    ]);
    assert!(created.status.success(), "{}", text(&created.stderr));
    let output = v(&["inspect", "member"]);
    let info: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    // Inspection holds the network's ID, not its name, and no copy of
    // the network's mode or addresses.
    assert_eq!(info[0]["host_config"]["virtual_network"], id);
    assert!(
        info[0]["host_config"]
            .get("network_attachment_mode")
            .is_none()
    );
    assert!(info[0]["host_config"].get("bridge_interface").is_none());
    assert!(!v(&["network", "rm", short]).status.success());
    assert!(v(&["network", "inspect", "team"]).status.success());
    assert!(v(&["network", "ls", "--output", "json"]).status.success());
    assert!(
        !v(&[
            "create",
            "--network",
            "team",
            "--isolate-peers",
            "img",
            "true"
        ])
        .status
        .success()
    );
    assert!(v(&["rm", "member"]).status.success());
    assert!(v(&["network", "rm", id]).status.success());
}

#[test]
fn independent_cli_processes_create_automatic_networks_without_subnets() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let mut children = Vec::new();
    for i in 0..8 {
        children.push(
            common::command(
                dir.path(),
                &guestd,
                &["network", "create", &format!("team-{i}")],
            )
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap(),
        );
    }
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    let output = vmctl(dir.path(), &guestd, &["network", "ls", "--output", "json"]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let networks: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    // Automatic subnets are unknown until first start, so every
    // concurrent creator records empty families.
    assert_eq!(networks.as_array().unwrap().len(), 8);
    for network in networks.as_array().unwrap() {
        assert_eq!(network["ipv4"]["subnets"], serde_json::json!([]));
        assert_eq!(network["ipv6"]["subnets"], serde_json::json!([]));
    }
}

fn inspect(dir: &std::path::Path, guestd: &std::path::Path, name: &str) -> serde_json::Value {
    let output = vmctl(dir, guestd, &["inspect", name]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()[0].clone()
}

#[test]
fn update_network_preserves_workload_resources_and_created_state() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    for (name, mode) in [("first", "shared"), ("second", "host-only")] {
        assert!(
            v(&["network", "create", "--mode", mode, name])
                .status
                .success()
        );
    }
    let created = v(&[
        "create",
        "--name",
        "member",
        "--network",
        "first",
        "--cpus",
        "2",
        "--memory",
        "256M",
        "-e",
        "EXAMPLE=foo",
        "-v",
        "data:/storage",
        "img",
        "sh",
        "-c",
        "sleep 60",
    ]);
    assert!(created.status.success(), "{}", text(&created.stderr));
    let before = inspect(dir.path(), &guestd, "member");
    let updated = v(&["update", "--network", "second", "member"]);
    assert!(updated.status.success(), "{}", text(&updated.stderr));
    assert_eq!(text(&updated.stdout), text(&created.stdout));
    let mut after = inspect(dir.path(), &guestd, "member");
    assert_eq!(after["config"], before["config"]);
    assert_eq!(after["state"], before["state"]);
    assert_eq!(
        after["host_config"]["virtual_network"],
        network_id(dir.path(), &guestd, "second")
    );
    assert!(after["host_config"].get("subnet").is_none());
    assert!(after["host_config"].get("ipv6_prefix").is_none());
    after["host_config"]["virtual_network"] = before["host_config"]["virtual_network"].clone();
    assert_eq!(after["host_config"], before["host_config"]);
    assert!(v(&["network", "rm", "first"]).status.success());
    assert!(!v(&["network", "rm", "second"]).status.success());
}

#[test]
fn update_network_requires_stopped_membership_and_persists_across_starts() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    for (name, mode) in [("first", "shared"), ("second", "host-only")] {
        assert!(
            v(&["network", "create", "--mode", mode, name])
                .status
                .success()
        );
    }
    assert!(
        v(&[
            "run",
            "-d",
            "--name",
            "member",
            "--network",
            "first",
            "img",
            "sleep",
            "60"
        ])
        .status
        .success()
    );
    let before = inspect(dir.path(), &guestd, "member");
    let rejected = v(&["update", "--network", "second", "member"]);
    assert!(!rejected.status.success());
    assert!(text(&rejected.stderr).contains("stop it first"));
    assert_eq!(
        inspect(dir.path(), &guestd, "member")["host_config"],
        before["host_config"]
    );
    for name in ["second", "first"] {
        assert!(v(&["stop", "member"]).status.success());
        let changed = v(&["update", "--network", name, "member"]);
        assert!(changed.status.success(), "{}", text(&changed.stderr));
        let assigned = inspect(dir.path(), &guestd, "member")["host_config"].clone();
        assert_eq!(
            assigned["virtual_network"],
            network_id(dir.path(), &guestd, name)
        );
        for _ in 0..2 {
            let started = v(&["start", "member"]);
            assert!(started.status.success(), "{}", text(&started.stderr));
            assert_eq!(
                inspect(dir.path(), &guestd, "member")["host_config"],
                assigned
            );
            assert!(v(&["stop", "member"]).status.success());
        }
        assert!(v(&["start", "member"]).status.success());
    }
    assert!(v(&["rm", "-f", "member"]).status.success());
}

#[test]
fn update_network_rejects_invalid_requests_without_changing_saved_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    assert!(
        v(&["create", "--name", "member", "img", "true"])
            .status
            .success()
    );
    let before = inspect(dir.path(), &guestd, "member");
    for args in [
        vec!["update", "--network", "missing", "member"],
        vec!["update", "member"],
        vec!["update", "--network", "missing"],
    ] {
        let rejected = v(&args);
        let expected = if args == ["update", "--network", "missing", "member"] {
            1
        } else {
            2
        };
        assert_eq!(
            rejected.status.code(),
            Some(expected),
            "{args:?}: {}",
            text(&rejected.stderr)
        );
        assert_eq!(
            inspect(dir.path(), &guestd, "member")["host_config"],
            before["host_config"]
        );
    }
    assert!(v(&["network", "create", "target"]).status.success());
    let missing = v(&["update", "--network", "target", "missing"]);
    assert!(!missing.status.success());
    assert!(text(&missing.stderr).contains("no such machine"));
}

#[test]
fn update_network_replaces_bridged_membership() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    assert!(
        v(&["network", "create", "--mode", "host-only", "target"])
            .status
            .success()
    );
    assert!(
        v(&[
            "network",
            "create",
            "--mode",
            "bridged",
            "--bridge-interface",
            "en0",
            "lan"
        ])
        .status
        .success()
    );
    assert!(
        v(&[
            "create",
            "--name",
            "member",
            "--network",
            "lan",
            "img",
            "true"
        ])
        .status
        .success()
    );
    let updated = v(&["update", "--network", "target", "member"]);
    assert!(updated.status.success(), "{}", text(&updated.stderr));
    let after = inspect(dir.path(), &guestd, "member");
    assert_eq!(
        after["host_config"]["virtual_network"],
        network_id(dir.path(), &guestd, "target")
    );
    assert!(after["host_config"].get("bridge_interface").is_none());
    assert!(v(&["network", "rm", "lan"]).status.success());
}

#[test]
fn update_network_reports_each_machine_and_continues_after_a_missing_member() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    assert!(v(&["network", "create", "target"]).status.success());
    for name in ["first", "second"] {
        assert!(
            v(&["create", "--name", name, "img", "true"])
                .status
                .success()
        );
    }
    let result = v(&[
        "update",
        "--network",
        "target",
        "first",
        "missing",
        "second",
    ]);
    assert_eq!(result.status.code(), Some(1));
    let ids = ["first", "second"].map(|reference| {
        inspect(dir.path(), &guestd, reference)["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    assert_eq!(text(&result.stdout), format!("{}\n{}\n", ids[0], ids[1]));
    assert!(text(&result.stderr).contains("no such machine"));
    for name in ["first", "second"] {
        assert_eq!(
            inspect(dir.path(), &guestd, name)["host_config"]["virtual_network"],
            network_id(dir.path(), &guestd, "target")
        );
    }
}

#[test]
fn unnamed_machines_create_and_share_one_default_network() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    for name in ["one", "two"] {
        assert!(
            v(&["create", "--name", name, "img", "true"])
                .status
                .success()
        );
    }
    let one = inspect(dir.path(), &guestd, "one");
    let two = inspect(dir.path(), &guestd, "two");
    assert_eq!(
        one["host_config"]["virtual_network"],
        two["host_config"]["virtual_network"]
    );
    let id = one["host_config"]["virtual_network"].as_str().unwrap();
    assert!(!id.is_empty());
    assert!(one["host_config"].get("subnet").is_none());
    assert!(one["host_config"].get("ipv6").is_none());
    let networks: serde_json::Value =
        serde_json::from_slice(&v(&["network", "ls", "--output", "json"]).stdout).unwrap();
    assert_eq!(networks.as_array().unwrap().len(), 1);
    assert_eq!(networks[0]["name"], "default");
    assert_eq!(networks[0]["id"], id);
    assert_eq!(networks[0]["mode"], "shared");
    // Automatic subnets are unknown until the default first starts.
    assert_eq!(networks[0]["ipv4"]["subnets"], serde_json::json!([]));
    assert_eq!(networks[0]["ipv6"]["subnets"], serde_json::json!([]));
    // Naming default explicitly also creates it; other missing names fail.
    assert!(
        v(&[
            "create",
            "--name",
            "three",
            "--network",
            "default",
            "img",
            "true"
        ])
        .status
        .success()
    );
    assert!(
        !v(&[
            "create",
            "--name",
            "four",
            "--network",
            "nope",
            "img",
            "true"
        ])
        .status
        .success()
    );
}

#[test]
fn machines_without_a_network_run_and_switch_networks() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let host_socket = dir.path().join("host.sock");
    let created = v(&[
        "create",
        "--name",
        "offline",
        "--network",
        "none",
        "-v",
        "data:/storage",
        "--socket",
        &format!("host={},guest=/tmp/host.sock", host_socket.display()),
        "img",
        "sleep",
        "60",
    ]);
    assert!(created.status.success(), "{}", text(&created.stderr));
    let info = inspect(dir.path(), &guestd, "offline");
    assert!(info["host_config"]["virtual_network"].is_null());
    assert!(info["network_status"].is_null());
    assert_eq!(
        info["host_config"]["mounts"],
        serde_json::json!([{"type": "volume", "name": "data", "target": "/storage"}])
    );
    assert_eq!(
        info["host_config"]["socket_bindings"],
        serde_json::json!([{"host_path": host_socket.display().to_string(), "guest_path": "/tmp/host.sock"}])
    );
    // A `none` machine creates no network, not even `default`.
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(
            &v(&["network", "ls", "--output", "json"]).stdout
        )
        .unwrap(),
        serde_json::json!([])
    );

    assert!(v(&["start", "offline"]).status.success());
    assert!(v(&["exec", "offline", "true"]).status.success());
    assert!(v(&["logs", "offline"]).status.success());
    let running = inspect(dir.path(), &guestd, "offline");
    assert!(running["host_config"]["virtual_network"].is_null());
    assert!(running["network_status"].is_null());
    assert!(v(&["stop", "offline"]).status.success());

    // Updating to a network and back to `none` keeps the rest of the
    // record; an update that omits the network leaves `none` alone.
    assert!(v(&["network", "create", "team"]).status.success());
    let before = inspect(dir.path(), &guestd, "offline");
    assert!(
        v(&["update", "--network", "team", "offline"])
            .status
            .success()
    );
    let on_team = inspect(dir.path(), &guestd, "offline");
    assert_eq!(
        on_team["host_config"]["virtual_network"],
        network_id(dir.path(), &guestd, "team")
    );
    assert_eq!(
        on_team["host_config"]["mounts"],
        before["host_config"]["mounts"]
    );
    assert_eq!(
        on_team["host_config"]["socket_bindings"],
        before["host_config"]["socket_bindings"]
    );
    assert!(
        v(&["update", "--network", "none", "offline"])
            .status
            .success()
    );
    let disconnected = inspect(dir.path(), &guestd, "offline");
    assert!(disconnected["host_config"]["virtual_network"].is_null());
    assert!(v(&["update", "--cpus", "2", "offline"]).status.success());
    assert!(inspect(dir.path(), &guestd, "offline")["host_config"]["virtual_network"].is_null());
    assert!(v(&["start", "offline"]).status.success());
    assert!(v(&["exec", "offline", "true"]).status.success());
    assert!(v(&["stop", "offline"]).status.success());
    assert!(v(&["rm", "offline"]).status.success());
    assert!(v(&["network", "rm", "team"]).status.success());
}

#[test]
fn a_network_named_none_is_reserved() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let rejected = vmctl(dir.path(), &guestd, &["network", "create", "none"]);
    assert!(!rejected.status.success());
    let output = format!("{}{}", text(&rejected.stdout), text(&rejected.stderr));
    assert!(output.contains("none"), "{output}");
    assert!(output.contains("reserved"), "{output}");
    assert!(
        vmctl(dir.path(), &guestd, &["network", "ls", "--output", "json"])
            .status
            .success()
    );
}

#[test]
fn selecting_a_network_by_id_keeps_its_canonical_name_on_update() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let network_id = |name: &str| {
        let output = v(&["network", "inspect", name]);
        let records: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        records[0]["id"].as_str().unwrap().to_owned()
    };

    assert!(v(&["network", "create", "first"]).status.success());
    let first_id = network_id("first");
    assert!(v(&["network", "create", &first_id]).status.success());
    let output = v(&["network", "ls", "--output", "json"]);
    let networks: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let second = networks.iter().find(|n| n["name"] == first_id).unwrap();
    let second_id = second["id"].as_str().unwrap();

    let created = v(&[
        "create",
        "--name",
        "member",
        "--network",
        second_id,
        "img",
        "true",
    ]);
    assert!(created.status.success(), "{}", text(&created.stderr));
    // Stored by ID: selecting by ID keeps that ID, and an update that does
    // not mention the network leaves it alone.
    assert_eq!(
        inspect(dir.path(), &guestd, "member")["host_config"]["virtual_network"],
        second_id
    );
    assert!(v(&["update", "--cpus", "2", "member"]).status.success());
    assert_eq!(
        inspect(dir.path(), &guestd, "member")["host_config"]["virtual_network"],
        second_id
    );
    assert_eq!(network_id(&first_id), first_id);
}

#[test]
fn bridged_network_cli_validates_interface_and_joins_several_machines() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    // A bridged network needs an explicit interface, and no subnet: the
    // LAN supplies the addresses. Other modes take no bridge interface.
    for args in [
        vec!["network", "create", "--mode", "bridged", "lan"],
        vec![
            "network",
            "create",
            "--mode",
            "bridged",
            "--bridge-interface",
            "en0",
            "--subnet",
            "192.168.109.0/24",
            "lan",
        ],
        vec![
            "network",
            "create",
            "--mode",
            "shared",
            "--bridge-interface",
            "en0",
            "lan",
        ],
    ] {
        let rejected = v(&args);
        assert!(!rejected.status.success(), "{args:?}");
        let output = format!("{}{}", text(&rejected.stdout), text(&rejected.stderr));
        assert!(
            output.contains("interface") || output.contains("LAN"),
            "{args:?}: {output}"
        );
    }
    let created = v(&[
        "network",
        "create",
        "--mode",
        "bridged",
        "--bridge-interface",
        "en0",
        "lan",
    ]);
    assert!(created.status.success(), "{}", text(&created.stderr));
    let network: serde_json::Value =
        serde_json::from_slice(&v(&["network", "inspect", "lan"]).stdout).unwrap();
    assert_eq!(network[0]["mode"], "bridged");
    assert_eq!(network[0]["ipv4"], serde_json::json!({"subnets": []}));
    assert_eq!(network[0]["ipv6"], serde_json::json!({"subnets": []}));
    assert_eq!(network[0]["bridge_interface"], "en0");
    let lan_id = network[0]["id"].as_str().unwrap().to_owned();
    // Machines join by network only; there is no machine-level bridge flag.
    assert!(
        !v(&[
            "create",
            "--name",
            "bad",
            "--bridge-interface",
            "en0",
            "img",
            "true"
        ])
        .status
        .success()
    );
    for name in ["one", "two", "three"] {
        assert!(
            v(&["create", "--name", name, "--network", "lan", "img", "true"])
                .status
                .success()
        );
        let info = inspect(dir.path(), &guestd, name);
        assert_eq!(info["host_config"]["virtual_network"], lan_id);
        assert!(info["host_config"].get("network_attachment_mode").is_none());
        assert!(info["host_config"].get("bridge_interface").is_none());
    }
    assert!(!v(&["network", "rm", "lan"]).status.success());
    for name in ["one", "two", "three"] {
        assert!(v(&["rm", name]).status.success());
    }
    assert!(v(&["network", "rm", "lan"]).status.success());
}

#[test]
fn network_cli_chooses_subnets_and_always_has_both_families() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let inspect_network = |name: &str| {
        let output = v(&["network", "inspect", name]);
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()[0].clone()
    };
    // A subnet for one family leaves the other automatic; two in
    // one family fail.
    assert!(
        v(&["network", "create", "--subnet", "fd42:1::/64", "v6subnet"])
            .status
            .success()
    );
    let v6subnet = inspect_network("v6subnet");
    assert_eq!(v6subnet["ipv4"], serde_json::json!({"subnets": []}));
    assert_eq!(
        v6subnet["ipv6"],
        serde_json::json!({"subnets": [{"address": "fd42:1::", "prefix_len": 64}]})
    );
    assert!(
        !v(&[
            "network",
            "create",
            "--subnet",
            "192.168.130.0/24",
            "--subnet",
            "192.168.131.0/24",
            "dup"
        ])
        .status
        .success()
    );
    // Two IPv6 subnets fail too; one of each family keeps both chosen.
    assert!(
        !v(&[
            "network",
            "create",
            "--subnet",
            "fd42:1::/64",
            "--subnet",
            "fd42:2::/64",
            "dup6"
        ])
        .status
        .success()
    );
    assert!(
        v(&[
            "network",
            "create",
            "--subnet",
            "192.168.132.0/24",
            "--subnet",
            "fd42:3::/64",
            "mixed"
        ])
        .status
        .success()
    );
    let mixed = inspect_network("mixed");
    assert_eq!(
        mixed["ipv4"],
        serde_json::json!({"subnets": [{"address": "192.168.132.0", "prefix_len": 24}]})
    );
    assert_eq!(
        mixed["ipv6"],
        serde_json::json!({"subnets": [{"address": "fd42:3::", "prefix_len": 64}]})
    );
    // An IPv6 subnet must be an aligned /64 from fd00::/8.
    for bad in ["2001:db8::/64", "fd00::1/64", "fd42:1::/63"] {
        assert!(
            !v(&["network", "create", "--subnet", bad, "bad6"])
                .status
                .success(),
            "{bad} should fail"
        );
    }
    // No subnet gives both families automatic, and the table shows
    // one column per family.
    assert!(v(&["network", "create", "dual"]).status.success());
    let dual = inspect_network("dual");
    assert_eq!(dual["ipv4"], serde_json::json!({"subnets": []}));
    assert_eq!(dual["ipv6"], serde_json::json!({"subnets": []}));
    let table = text(&v(&["network", "ls"]).stdout);
    let header = table.lines().next().unwrap();
    assert!(
        header.contains("IPV4") && header.contains("IPV6"),
        "{header}"
    );
    let dual_row = table.lines().find(|line| line.contains("dual")).unwrap();
    assert_eq!(dual_row.matches("automatic").count(), 2, "{dual_row}");
}

#[test]
fn broken_network_record_fails_listing_and_inspect_and_names_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let created = v(&["network", "create", "broken"]);
    assert!(created.status.success(), "{}", text(&created.stderr));
    let id = network_id(dir.path(), &guestd, "broken");
    let file = dir.path().join("state/networks").join(format!("{id}.json"));
    assert!(file.exists(), "{}", file.display());
    std::fs::write(&file, "{").unwrap();
    for args in [
        &["network", "ls"][..],
        &["network", "inspect", id.as_str()][..],
    ] {
        let out = v(args);
        assert!(!out.status.success(), "{args:?} unexpectedly succeeded");
        let output = format!("{}{}", text(&out.stdout), text(&out.stderr));
        assert!(
            output.contains(&file.display().to_string()),
            "{args:?}: {output}"
        );
    }
}
