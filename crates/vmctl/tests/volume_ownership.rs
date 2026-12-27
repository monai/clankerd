mod common;

use std::os::unix::fs::PermissionsExt;
use std::process::{Output, Stdio};

#[test]
fn a_competing_start_conflicts_before_readiness_and_after_the_winning_cli_exits() {
    let dir = tempfile::Builder::new().prefix("vm").tempdir().unwrap();
    let guestd = common::guestd();
    let helper = common::built("clankerd-vmspawn");
    let source = common::guest_management_environment_source();
    let _cleanup = common::cleanup_on_drop(dir.path(), &guestd);
    let wrapper = dir.path().join("start-gate");
    let waiting = dir.path().join("waiting");
    let release = dir.path().join("release");
    std::fs::write(
        &wrapper,
        "#!/bin/sh\nif [ \"$2\" = \"$GATED_SPEC\" ]; then\n  : >\"$WAITING\"\n  while [ ! -e \"$RELEASE\" ]; do sleep 0.02; done\nfi\nexec \"$REAL_HELPER\" \"$@\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();

    let command = |args: &[&str]| {
        let mut cmd = common::command(dir.path(), &guestd, args);
        cmd.env_remove("CLANKERD_INTERNAL_LOCAL_GUESTD")
            .env("CLANKERD_INTERNAL_VMSPAWN", &helper)
            .env(
                "CLANKERD_INTERNAL_GUEST_MANAGEMENT_ENVIRONMENT_SOURCE",
                &source,
            )
            .env("CLANKERD_INTERNAL_VMSPAWN_LOCAL", "1");
        cmd
    };
    for name in ["winner", "contender"] {
        let out = command(&[
            "create",
            "--name",
            name,
            "-v",
            "shared:/data",
            "img",
            "true",
        ])
        .output()
        .unwrap();
        assert_success(&out);
    }
    let info = command(&["inspect", "winner"]).output().unwrap();
    assert_success(&info);
    let info: serde_json::Value = serde_json::from_slice(&info.stdout).unwrap();
    let machine = dir
        .path()
        .join("state/machines")
        .join(info[0]["id"].as_str().unwrap());

    let mut winning_cli = command(&["start", "winner"])
        .env("CLANKERD_INTERNAL_VMSPAWN", &wrapper)
        .env("REAL_HELPER", &helper)
        .env("GATED_SPEC", machine.join("vmspawn.json"))
        .env("WAITING", &waiting)
        .env("RELEASE", &release)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Hold the helper before readiness so the starts overlap.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !waiting.exists()
        && winning_cli.try_wait().unwrap().is_none()
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let during_start = waiting
        .exists()
        .then(|| command(&["start", "contender"]).output());
    std::fs::write(&release, []).unwrap();
    let winner = winning_cli.wait_with_output().unwrap();
    assert_success(&winner);
    assert_volume_conflict(
        &during_start
            .expect("winner did not reach the start gate")
            .unwrap(),
    );

    assert_volume_conflict(&command(&["start", "contender"]).output().unwrap());

    assert_success(&command(&["stop", "winner"]).output().unwrap());
    assert_success(&command(&["start", "contender"]).output().unwrap());
    assert_success(&command(&["stop", "contender"]).output().unwrap());
}

fn assert_success(out: &Output) {
    assert!(out.status.success(), "{}", common::text(&out.stderr));
}

fn assert_volume_conflict(out: &Output) {
    assert_eq!(out.status.code(), Some(1));
    let stderr = common::text(&out.stderr);
    assert!(stderr.contains("volume \"shared\" is in use"), "{stderr}");
}
