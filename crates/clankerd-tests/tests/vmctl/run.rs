//! CLI smoke: a detached `vmctl run` with logs, ps, inspect and rm, and a missing
//! helper binary. guestd runs as a local process behind clankerd-vmspawn.

use super::common;

use std::io::{Read, Write};

use common::{command, guestd, vmctl};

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
fn a_missing_helper_binary_is_reported_by_path() {
    let dir = tempfile::Builder::new().prefix("vm").tempdir().unwrap();
    let out = command(dir.path(), &guestd(), &["run", "img", "true"])
        .env(
            "CLANKERD_INTERNAL_HYPERVISOR_VMSPAWN",
            "/no/such/clankerd-vmspawn",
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

/// The dev app runs machines on the internal fake guestd.
#[test]
fn fake_guestd_records_a_requested_stop_as_exited() {
    let dir = tempfile::Builder::new().prefix("vm").tempdir().unwrap();
    let fake = test_support::prebuilt_binary("clankerd-internal-fake-guestd");
    let _cleanup = common::cleanup_on_drop(dir.path(), &fake);
    let v = |args: &[&str]| vmctl(dir.path(), &fake, args);
    let run = v(&["run", "-d", "--name", "plain", "img", "sleep", "100"]);
    assert!(run.status.success(), "{}", common::text(&run.stderr));
    let stop = v(&["stop", "plain"]);
    assert!(stop.status.success(), "{}", common::text(&stop.stderr));
    let inspected: serde_json::Value =
        serde_json::from_slice(&v(&["inspect", "plain"]).stdout).unwrap();
    assert_eq!(inspected[0]["state"]["status"], "exited");
    assert_eq!(inspected[0]["state"]["exit_code"], 143);
}

#[test]
fn fake_guestd_starts_a_machine_with_a_socket_binding() {
    let dir = tempfile::Builder::new().prefix("vm").tempdir().unwrap();
    let fake = test_support::prebuilt_binary("clankerd-internal-fake-guestd");
    let _cleanup = common::cleanup_on_drop(dir.path(), &fake);
    let v = |args: &[&str]| vmctl(dir.path(), &fake, args);
    let host = dir.path().join("h.sock");
    let listener = std::os::unix::net::UnixListener::bind(&host).unwrap();
    std::thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let mut seen = String::new();
        conn.read_to_string(&mut seen).unwrap();
        write!(conn, "host got {seen}").unwrap();
    });
    let socket = format!("host={},guest=/run/g.sock", host.display());
    let run = v(&[
        "run", "-d", "--name", "bound", "--socket", &socket, "img", "sleep", "100",
    ]);
    assert!(run.status.success(), "{}", common::text(&run.stderr));
    let inspected: serde_json::Value =
        serde_json::from_slice(&v(&["inspect", "bound"]).stdout).unwrap();
    assert_eq!(inspected[0]["state"]["status"], "running");

    let id = inspected[0]["id"].as_str().unwrap();
    let guest = dir
        .path()
        .join("run")
        .join(format!("{}.guest/run/g.sock", &id[..12]));
    common::wait_for("the guest socket", || guest.exists());
    let mut conn = std::os::unix::net::UnixStream::connect(&guest).unwrap();
    conn.write_all(b"through the tunnel").unwrap();
    conn.shutdown(std::net::Shutdown::Write).unwrap();
    let mut reply = String::new();
    conn.read_to_string(&mut reply).unwrap();
    assert_eq!(reply, "host got through the tunnel");
}
