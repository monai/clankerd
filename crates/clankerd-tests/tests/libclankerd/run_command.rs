//! Seam A: running a command in a machine, through the public library API only.

use super::common;

use std::os::unix::net::UnixListener;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use libclankerd::vmm::{BootHandle, BootSpec};
use libclankerd::{Engine, ErrorKind, HostConfig, MachineConfig, MachineStatus, Vmm};

fn wait_script(marker: &std::path::Path, exit: i32) -> String {
    format!(
        "while [ ! -e {} ]; do sleep 0.05; done; exit {exit}",
        marker.display()
    )
}

#[test]
fn state_goes_created_running_exited() {
    let env = Env::new();
    let engine = env.engine();
    let marker = env.root().join("go");
    let m = create(&engine, "life", &wait_script(&marker, 2));
    assert_eq!(m.inspect().unwrap().state.status, MachineStatus::Created);

    m.start().unwrap();
    let state = m.inspect().unwrap().state;
    assert_eq!(state.status, MachineStatus::Running);
    assert!(state.started_at.is_some());
    assert_eq!(engine.list(false).unwrap().len(), 1);

    std::fs::write(&marker, "").unwrap();
    assert_eq!(common::finish_workload_and_stop(&m).unwrap().exit_code, 2);
    let state = m.inspect().unwrap().state;
    assert_eq!(state.status, MachineStatus::Exited);
    assert!(state.finished_at.is_some());
    assert!(engine.list(false).unwrap().is_empty());
    assert_eq!(engine.list(true).unwrap().len(), 1);
}

#[test]
fn remove_deletes_state() {
    let env = Env::new();
    let engine = env.engine();
    let m = create(&engine, "gone", "exit 0");
    m.start().unwrap();
    common::finish_workload_and_stop(&m).unwrap();
    m.remove(false).unwrap();
    assert_eq!(
        engine.get("gone").err().unwrap().kind(),
        ErrorKind::NotFound
    );
    assert!(engine.list(true).unwrap().is_empty());
    assert_eq!(m.inspect().unwrap_err().kind(), ErrorKind::NotFound);
}

#[test]
fn running_machine_needs_force_to_remove() {
    let env = Env::new();
    let engine = env.engine();
    let m = create(&engine, "busy", "sleep 60");
    m.start().unwrap();
    assert_eq!(m.remove(false).unwrap_err().kind(), ErrorKind::Conflict);
    m.remove(true).unwrap();
    assert!(engine.list(true).unwrap().is_empty());
}

#[test]
fn command_exit_is_available_after_library_reattachment_without_stopping_the_machine() {
    let env = Env::new();
    let first = env.engine();
    let machine = create(&first, "away", "exit 9");
    machine.start().unwrap();
    assert_eq!(machine.wait_workload().unwrap().exit_code, 9);
    let pid = machine.inspect().unwrap().state.pid;
    let second = env.engine();
    let reattached = second.get("away").unwrap();
    assert_eq!(reattached.wait_workload().unwrap().exit_code, 9);
    assert_eq!(
        reattached.inspect().unwrap().state.status,
        MachineStatus::Running
    );
    assert_eq!(reattached.inspect().unwrap().state.pid, pid);
    reattached.stop(Duration::from_secs(5)).unwrap();
    assert_eq!(reattached.wait().unwrap().exit_code, 9);
}

#[test]
fn start_times_out_with_a_clear_error_if_guest_never_reports_ready() {
    struct Mute;
    impl Vmm for Mute {
        fn boot(
            &self,
            spec: &BootSpec,
            _locks: &libclankerd::vmm::VolumeLocks,
        ) -> libclankerd::Result<BootHandle> {
            let l = UnixListener::bind(&spec.guest_socket).unwrap();
            std::mem::forget(l);
            Ok(BootHandle { pid: 0x7fff_fff0 })
        }
    }
    let env = Env::new();
    let mut cfg = env.config(Arc::new(Mute));
    cfg.start_timeout = Duration::from_millis(300);
    let engine = Engine::new(cfg).unwrap();
    let m = create(&engine, "mute", "true");
    let err = m.start().unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Unavailable);
    assert!(
        err.message().contains("timed out") && err.message().contains("ready"),
        "{err}"
    );
    let state = m.inspect().unwrap().state;
    assert_eq!(state.status, MachineStatus::Created);
    assert!(state.error.contains("timed out"));
}

#[test]
fn errors_use_docker_kinds() {
    let env = Env::new();
    let engine = env.engine();
    create(&engine, "dup", "true");

    let conflict = engine.create(Some("dup"), sh("true"), HostConfig::default());
    assert_eq!(conflict.err().unwrap().kind(), ErrorKind::Conflict);
    assert_eq!(
        engine.get("nope").err().unwrap().kind(),
        ErrorKind::NotFound
    );

    let bad_name = engine.create(Some("bad name!"), sh("true"), HostConfig::default());
    assert_eq!(bad_name.err().unwrap().kind(), ErrorKind::InvalidParameter);
    let no_image = MachineConfig {
        cmd: vec!["x".into()],
        ..Default::default()
    };
    let no_image = engine.create(None, no_image, HostConfig::default());
    assert_eq!(no_image.err().unwrap().kind(), ErrorKind::InvalidParameter);
    let no_cmd = MachineConfig {
        image: "i".into(),
        ..Default::default()
    };
    let no_cmd = engine.create(None, no_cmd, HostConfig::default());
    assert_eq!(no_cmd.err().unwrap().kind(), ErrorKind::InvalidParameter);

    let m = create(&engine, "twice", "sleep 60");
    m.start().unwrap();
    assert_eq!(m.start().unwrap_err().kind(), ErrorKind::Conflict);
    m.remove(true).unwrap();
}
