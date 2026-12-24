//! CLI smoke: `vmctl run` returns the command's exit code; ps/inspect/rm work.
//! The VMM is the local-process stand-in (see libclankerd::vmm).

mod common;

use std::process::Command;

use common::{built, command, guestd, vmctl};

#[test]
fn immediate_foreground_commands_preserve_output_and_exit_codes() {
    let dir = tempfile::Builder::new().prefix("vm").tempdir().unwrap();
    let guestd = guestd();
    let _cleanup = common::cleanup_on_drop(dir.path(), &guestd);
    let helper = built("clankerd-vmspawn");
    for i in 0..10 {
        let name = format!("quick-{i}");
        let mut run = command(
            dir.path(),
            &guestd,
            &[
                "run",
                "-i",
                "--name",
                &name,
                "img",
                "/bin/sh",
                "-c",
                "printf quick-output; exit 7",
            ],
        );
        if i >= 5 {
            run.env_remove("CLANKERD_DEV_GUESTD")
                .env("CLANKERD_VMSPAWN", &helper)
                .env(
                    "CLANKERD_GUEST_MANAGEMENT_ENVIRONMENT_SOURCE",
                    common::guest_management_environment_source(),
                )
                .env("CLANKERD_VMSPAWN_DEV_LOCAL", "1");
        }
        let output = run.output().unwrap();
        assert_eq!(
            output.status.code(),
            Some(7),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "quick-output");
        let listed = vmctl(dir.path(), &guestd, &["ps", "-a", "--output", "json"]);
        assert!(listed.status.success(), "{}", common::text(&listed.stderr));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&listed.stdout).unwrap(),
            serde_json::json!([])
        );
    }
}

#[test]
fn logs_show_workload_output() {
    let dir = tempfile::Builder::new().prefix("vm").tempdir().unwrap();
    let guestd = guestd();
    let _cleanup = common::cleanup_on_drop(dir.path(), &guestd);
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let run = [
        "run",
        "-d",
        "--name",
        "talker",
        "img",
        "sh",
        "-c",
        "echo from-guest",
    ];
    assert!(v(&run).status.success());
    common::wait_for("console output", || {
        let out = v(&["logs", "talker"]);
        out.status.success() && common::text(&out.stdout).contains("from-guest")
    });
    assert_eq!(v(&["logs", "nope"]).status.code(), Some(1));
}

#[test]
fn detached_run_ps_inspect_rm() {
    let dir = tempfile::Builder::new().prefix("vm").tempdir().unwrap();
    let guestd = guestd();
    let _cleanup = common::cleanup_on_drop(dir.path(), &guestd);
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);

    for (name, code) in [("ok", 0), ("three", 3)] {
        let script = format!("exit {code}");
        assert!(
            v(&["run", "-d", "--name", name, "img", "sh", "-c", &script])
                .status
                .success()
        );
    }
    common::wait_for("workload exit", || {
        let out = v(&["inspect", "three"]);
        let inspected: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        inspected[0]["workload"]["status"] == "exited"
    });

    assert!(
        v(&["ps"]).stdout.iter().filter(|b| **b == b'\n').count() == 3,
        "both machines remain running after their commands finish"
    );
    let all = String::from_utf8(v(&["ps", "-a"]).stdout).unwrap();
    assert!(
        all.contains("three") && all.contains("ok") && all.contains("Up"),
        "{all}"
    );

    let inspect: serde_json::Value =
        serde_json::from_slice(&v(&["inspect", "three"]).stdout).unwrap();
    assert_eq!(inspect[0]["state"]["status"], "running");
    assert_eq!(inspect[0]["state"]["exit_code"], 0);
    assert_eq!(inspect[0]["workload"]["status"], "exited");
    assert_eq!(inspect[0]["workload"]["exit_code"], 3);
    let listed = v(&["ps", "--output", "json"]);
    assert!(listed.status.success(), "{}", common::text(&listed.stderr));
    let summaries: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    let three = summaries
        .as_array()
        .unwrap()
        .iter()
        .find(|summary| summary["name"] == "three")
        .expect("the running machine remains listed after its workload exits");
    assert_eq!(three["id"], inspect[0]["id"]);
    assert_eq!(three["state"], inspect[0]["state"]);
    assert!(three.get("workload").is_none());

    let rejected = v(&["exec", "three", "true"]);
    assert_eq!(rejected.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("workload is not running"));

    assert!(v(&["stop", "ok", "three"]).status.success());
    assert!(v(&["rm", "ok", "three"]).status.success());
    let all = String::from_utf8(v(&["ps", "-a"]).stdout).unwrap();
    assert_eq!(all.lines().count(), 1, "{all}");
}

#[test]
fn foreground_run_streams_through_the_vmspawn_helper() {
    let dir = tempfile::Builder::new().prefix("vm").tempdir().unwrap();
    let (guestd, vmspawn) = (guestd(), built("clankerd-vmspawn"));
    let _cleanup = common::cleanup_on_drop(dir.path(), &guestd);
    let v = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_vmctl"))
            .args(args)
            .env("CLANKERD_STATE_DIR", dir.path().join("state"))
            .env("CLANKERD_RUNTIME_DIR", dir.path().join("run"))
            .env("CLANKERD_VMSPAWN", &vmspawn)
            .env(
                "CLANKERD_GUEST_MANAGEMENT_ENVIRONMENT_SOURCE",
                common::guest_management_environment_source(),
            )
            .env("CLANKERD_VMSPAWN_DEV_LOCAL", "1")
            .output()
            .unwrap()
    };
    let run = [
        "run",
        "--name",
        "m",
        "img",
        "sh",
        "-c",
        "echo hi-vm; exit 4",
    ];
    let out = v(&run);
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(out.stdout, b"hi-vm\n");
    assert_eq!(v(&["inspect", "m"]).status.code(), Some(1));
}

#[test]
fn a_missing_helper_binary_is_reported_by_path() {
    let dir = tempfile::Builder::new().prefix("vm").tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_vmctl"))
        .args(["run", "img", "true"])
        .env("CLANKERD_STATE_DIR", dir.path().join("state"))
        .env("CLANKERD_RUNTIME_DIR", dir.path().join("run"))
        .env("CLANKERD_VMSPAWN", "/no/such/clankerd-vmspawn")
        .env("CLANKERD_VMSPAWN_DEV_LOCAL", "1")
        .env(
            "CLANKERD_GUEST_MANAGEMENT_ENVIRONMENT_SOURCE",
            common::guest_management_environment_source(),
        )
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("/no/such/clankerd-vmspawn"), "{err}");
    let listed = vmctl(dir.path(), &guestd(), &["ps", "-a", "--output", "json"]);
    assert!(listed.status.success(), "{}", common::text(&listed.stderr));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&listed.stdout).unwrap(),
        serde_json::json!([])
    );
}

#[test]
fn cpus_and_memory_are_recorded_in_the_machine_config() {
    let dir = tempfile::Builder::new().prefix("vm").tempdir().unwrap();
    let guestd = guestd();
    let _cleanup = common::cleanup_on_drop(dir.path(), &guestd);
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let created = v(&[
        "create", "--name", "sized", "--cpus", "2", "--memory", "512M", "img", "true",
    ]);
    assert!(created.status.success(), "{created:?}");
    let inspect = String::from_utf8(v(&["inspect", "sized"]).stdout).unwrap();
    let info: serde_json::Value = serde_json::from_str(&inspect).unwrap();
    assert_eq!(info[0]["host_config"]["cpus"], 2);
    assert_eq!(info[0]["host_config"]["memory"], 512 * 1024 * 1024);

    for bad in [["--cpus", "0"], ["--memory", "lots"]] {
        let out = v(&["create", bad[0], bad[1], "img", "true"]);
        assert!(!out.status.success(), "{bad:?}");
    }
}

#[test]
fn virtual_network_creation_owns_subnet_validation() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    assert!(
        v(&[
            "network",
            "create",
            "--subnet",
            "192.168.109.0/24",
            "selected"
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
            "selected",
            "img",
            "true"
        ])
        .status
        .success()
    );
    // The subnet lives on the network record; the machine holds only its ID.
    let network: serde_json::Value =
        serde_json::from_slice(&v(&["network", "inspect", "selected"]).stdout).unwrap();
    assert_eq!(
        network[0]["ipv4"],
        serde_json::json!({"subnets": [{"address":"192.168.109.0","prefix_len":24}]})
    );
    assert!(network[0]["ipv6"].is_null()); // a subnet alone selects its family
    let output = v(&["inspect", "member"]);
    let info: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(info[0]["host_config"]["virtual_network"], network[0]["id"]);
    assert!(info[0]["host_config"].get("subnet").is_none());
    assert_eq!(
        v(&[
            "network",
            "create",
            "--subnet",
            "192.168.109.3/24",
            "invalid"
        ])
        .status
        .code(),
        Some(2)
    );
}

#[test]
fn host_only_cli_persists_membership_by_network_id() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let _cleanup = common::cleanup_on_drop(dir.path(), &guestd);
    assert!(
        vmctl(
            dir.path(),
            &guestd,
            &["network", "create", "--mode", "host-only", "local"]
        )
        .status
        .success()
    );
    let created = vmctl(
        dir.path(),
        &guestd,
        &[
            "create",
            "--name",
            "host-only",
            "--network",
            "local",
            "img",
            "true",
        ],
    );
    assert!(
        created.status.success(),
        "{}",
        String::from_utf8_lossy(&created.stderr)
    );
    let inspected = vmctl(dir.path(), &guestd, &["inspect", "host-only"]);
    let info: serde_json::Value = serde_json::from_slice(&inspected.stdout).unwrap();
    assert!(
        info[0]["host_config"]
            .get("network_attachment_mode")
            .is_none()
    );
    let network: serde_json::Value = serde_json::from_slice(
        &vmctl(dir.path(), &guestd, &["network", "inspect", "local"]).stdout,
    )
    .unwrap();
    assert_eq!(info[0]["host_config"]["virtual_network"], network[0]["id"]);
}
