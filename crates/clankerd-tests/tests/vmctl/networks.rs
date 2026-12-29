use super::common;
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
