//! Stopped configuration patches through the public CLI.
use super::common;
use common::{guestd, text, vmctl};
use serde_json::{Value, json};

fn inspect(dir: &std::path::Path, guestd: &std::path::Path, name: &str) -> Value {
    let out = vmctl(dir, guestd, &["inspect", name]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    serde_json::from_slice::<Value>(&out.stdout).unwrap()[0].clone()
}

#[test]
fn scalar_updates_replace_only_explicitly_selected_values() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let out = v(&[
        "create",
        "--name",
        "saved",
        "--cpus",
        "2",
        "--memory",
        "128M",
        "--pull",
        "missing",
        "--socket",
        "host=/tmp/example.sock,guest=/run/example.sock",
        "-v",
        "data:/storage",
        "img",
        "true",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    for (flag, value, field, expected) in [
        ("--cpus", "3", "cpus", json!(3)),
        ("--memory", "256MiB", "memory", json!(268435456)),
        ("--pull", "never", "pull_policy", json!("never")),
        ("--pull", "always", "pull_policy", json!("always")),
    ] {
        let before = inspect(dir.path(), &guestd, "saved");
        let out = v(&["update", flag, value, "saved"]);
        assert!(out.status.success(), "{flag}: {}", text(&out.stderr));
        let after = inspect(dir.path(), &guestd, "saved");
        let mut expected_record = before;
        expected_record["host_config"][field] = expected;
        assert_eq!(after, expected_record, "{flag}");
    }
}

#[test]
fn collection_updates_remove_then_add_without_replacing_other_entries() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    assert!(
        v(&[
            "create",
            "--name",
            "saved",
            "-v",
            "/tmp:/keep:ro",
            "-v",
            "retained:/retain",
            "-v",
            "data:/old",
            "--socket",
            "host=/tmp/keep.sock,guest=/run/keep.sock",
            "--socket",
            "host=/tmp/old.sock,guest=/run/old.sock",
            "img",
            "true"
        ])
        .status
        .success()
    );
    let out = v(&[
        "update",
        "--mount-remove",
        "/old",
        "--mount-add",
        "type=volume,source=new,target=/new",
        "--socket-remove",
        "/run/old.sock",
        "--socket-add",
        "host=/tmp/new.sock,guest=/run/new.sock",
        "saved",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let info = inspect(dir.path(), &guestd, "saved");
    assert_eq!(
        info["host_config"]["mounts"],
        json!([
            {"type":"bind","source":std::fs::canonicalize("/tmp").unwrap().display().to_string(),"target":"/keep","read_only":true,"semantics":"simplified"},
            {"type":"volume","name":"retained","target":"/retain"},
            {"type":"volume","name":"new","target":"/new"}
        ])
    );
    assert_eq!(
        info["host_config"]["socket_bindings"],
        json!([
            {"host_path":"/tmp/keep.sock","guest_path":"/run/keep.sock"},
            {"host_path":"/tmp/new.sock","guest_path":"/run/new.sock"}
        ])
    );
}

#[test]
fn collection_removal_is_idempotent_and_preserves_unrelated_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    assert!(
        v(&[
            "create",
            "--name",
            "saved",
            "-v",
            "/tmp:/keep",
            "--socket",
            "host=/tmp/keep.sock,guest=/run/keep.sock",
            "img",
            "true"
        ])
        .status
        .success()
    );
    let before = inspect(dir.path(), &guestd, "saved");
    for _ in 0..2 {
        let out = v(&[
            "update",
            "--mount-remove",
            "/absent",
            "--mount-remove",
            "/absent",
            "--socket-remove",
            "/run/absent.sock",
            "saved",
        ]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(inspect(dir.path(), &guestd, "saved"), before);
    }
}
