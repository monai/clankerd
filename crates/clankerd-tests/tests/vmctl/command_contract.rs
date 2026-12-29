use super::common;
use common::{guestd, text, vmctl};

#[test]
fn partial_inspection_emits_successes_in_input_order_and_reports_each_failed_target() {
    for resource in ["machine", "network", "volume"] {
        let dir = tempfile::tempdir().unwrap();
        let guestd = guestd();
        let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
        for name in ["first", "last"] {
            let mut args = vec![resource, "create"];
            if resource == "machine" {
                args.extend(["--name", name, "img", "true"]);
            } else {
                args.push(name);
            }
            let out = v(&args);
            assert!(out.status.success(), "{}", text(&out.stderr));
        }
        let out = v(&[
            resource,
            "inspect",
            "--output",
            "json",
            "missing",
            "last",
            "first",
            "other-missing",
        ]);
        assert_eq!(out.status.code(), Some(1));
        let records: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(records.as_array().unwrap().len(), 2);
        assert_eq!(records[0]["name"], "last");
        assert_eq!(records[1]["name"], "first");
        let errors: Vec<serde_json::Value> = text(&out.stderr)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(errors.len(), 2);
        for (error, target) in errors.iter().zip(["missing", "other-missing"]) {
            assert_eq!(error["target"], target);
            assert_eq!(error["origin"], "operation");
            assert_eq!(error["kind"], "NotFound");
        }
    }
}

#[test]
fn guest_tails_and_end_of_options_preserve_literal_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let guest = [
        "--memory",
        "2G",
        "--help",
        "--output=json",
        "",
        "--",
        "tail",
    ];
    let mut args = vec!["create", "--name", "literal", "img"];
    args.extend(guest);
    let out = v(&args);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let info: serde_json::Value =
        serde_json::from_slice(&v(&["inspect", "literal"]).stdout).unwrap();
    assert_eq!(info[0]["config"]["cmd"], serde_json::json!(guest));
    assert!(info[0]["host_config"]["memory"].is_null());
    let out = v(&[
        "create",
        "--name",
        "dash-image",
        "--",
        "-image",
        "echo",
        "--",
        "tail",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let info: serde_json::Value =
        serde_json::from_slice(&v(&["inspect", "dash-image"]).stdout).unwrap();
    assert_eq!(info[0]["config"]["image"], "-image");
    assert_eq!(
        info[0]["config"]["cmd"],
        serde_json::json!(["echo", "--", "tail"])
    );
}

#[test]
fn named_volume_spellings_normalize_identically() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    for (name, flags) in [
        ("short", vec!["-v", "data:/storage"]),
        (
            "typed",
            vec!["--mount", "type=volume,source=data,target=/storage"],
        ),
    ] {
        let mut args = vec!["create", "--name", name];
        args.extend(flags);
        args.extend(["img", "true"]);
        let out = v(&args);
        assert!(out.status.success(), "{}", text(&out.stderr));
    }
    let a: serde_json::Value =
        serde_json::from_slice(&v(&["inspect", "short", "typed"]).stdout).unwrap();
    assert_eq!(a[0]["host_config"]["mounts"], a[1]["host_config"]["mounts"]);
}

#[test]
fn machine_list_records_match_the_exported_schema() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let out = v(&["--describe-contract"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let contract: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let validator = jsonschema::validator_for(&contract["schemas"]["machine_summary"]).unwrap();

    let created = v(&["create", "--name", "example", "img", "true"]);
    assert!(created.status.success(), "{}", text(&created.stderr));
    let out = v(&["machine", "ls", "-a", "--output", "json"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let records: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["name"], "example");
    validator.validate(&records[0]).unwrap();
}

#[test]
fn explicit_global_values_override_environment() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let out = common::command(
        dir.path(),
        &guestd,
        &[
            "--state-dir",
            other.path().to_str().unwrap(),
            "create",
            "--name",
            "precedence",
            "-e",
            "KEY=first",
            "-e",
            "KEY=last",
            "img",
            "true",
        ],
    )
    .output()
    .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        vmctl(dir.path(), &guestd, &["inspect", "precedence"])
            .status
            .code(),
        Some(1)
    );
    let out = common::command(
        dir.path(),
        &guestd,
        &[
            "--state-dir",
            other.path().to_str().unwrap(),
            "inspect",
            "precedence",
        ],
    )
    .output()
    .unwrap();
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(info[0]["name"], "precedence");
}

#[test]
fn mixed_mount_spellings_preserve_input_order() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let out = vmctl(
        dir.path(),
        &guestd,
        &[
            "create",
            "--mount",
            "type=bind,source=/tmp,target=/a",
            "-v",
            "/tmp:/b:ro",
            "--mount",
            "type=bind,source=/tmp,target=/c",
            "--name",
            "mixed",
            "img",
            "true",
        ],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let info: serde_json::Value =
        serde_json::from_slice(&vmctl(dir.path(), &guestd, &["inspect", "mixed"]).stdout).unwrap();
    let targets: Vec<_> = info[0]["host_config"]["mounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["target"].as_str().unwrap())
        .collect();
    assert_eq!(targets, ["/a", "/b", "/c"]);
}

#[test]
fn foreground_output_is_byte_correct_without_opening_stdin() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let _cleanup = common::cleanup_on_drop(dir.path(), &guestd);
    let out = vmctl(
        dir.path(),
        &guestd,
        &[
            "machine",
            "run",
            "--name",
            "bytes",
            "img",
            "sh",
            "-c",
            "printf '\\377\\000out'; printf '\\376err' >&2; exit 7",
        ],
    );
    assert_eq!(out.status.code(), Some(7), "{}", text(&out.stderr));
    assert_eq!(out.stdout, b"\xff\0out");
    assert_eq!(out.stderr, b"\xfeerr");
    let rejected = vmctl(dir.path(), &guestd, &["exec", "bytes", "true"]);
    assert_eq!(rejected.status.code(), Some(1));
    assert!(text(&rejected.stderr).contains("no such machine"));
}
