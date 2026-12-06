//! Guest init owns machine lifetime independently of the OCI command.
mod common;
use common::*;
use libclankerd::{ErrorKind, MachineStatus};
use std::time::Duration;

#[test]
fn completed_commands_leave_the_machine_available_until_explicit_stop() {
    let env = Env::new();
    let engine = env.engine();
    for (code, script) in [
        (0, "exit 0"),
        (7, "exit 7"),
        (0, "exec /bin/sh"),
        (127, "exec /no/such/binary"),
    ] {
        let machine = create(&engine, "member", script);
        machine.start().unwrap();
        assert_eq!(machine.wait_workload().unwrap().exit_code, code);
        assert_eq!(
            machine.inspect().unwrap().state.status,
            MachineStatus::Running
        );
        let exec = machine
            .exec_create(libclankerd::ExecConfig {
                cmd: vec!["/bin/true".into()],
                ..Default::default()
            })
            .unwrap_err();
        assert_eq!(exec.kind(), ErrorKind::Conflict);
        machine.stop(Duration::from_secs(5)).unwrap();
        assert_eq!(
            machine.inspect().unwrap().state.status,
            MachineStatus::Exited
        );
        machine.start().unwrap();
        assert_eq!(
            machine.inspect().unwrap().state.status,
            MachineStatus::Running
        );
        machine.stop(Duration::from_secs(5)).unwrap();
        machine.remove(false).unwrap();
    }
}

#[test]
fn exec_created_before_workload_exit_cannot_start_after_exit() {
    let env = Env::new();
    let engine = env.engine();
    let marker = env.root().join("exit-workload");
    let machine = create(
        &engine,
        "member",
        &format!(
            "while [ ! -e {} ]; do sleep 0.05; done; exit 23",
            marker.display()
        ),
    );
    machine.start().unwrap();
    let exec = machine
        .exec_create(libclankerd::ExecConfig {
            cmd: vec!["/bin/true".into()],
            ..Default::default()
        })
        .unwrap();
    std::fs::write(marker, "").unwrap();
    assert_eq!(machine.wait_workload().unwrap().exit_code, 23);
    assert!(matches!(exec.start(), Err(error) if error.kind() == ErrorKind::Conflict));
    machine.stop(Duration::from_secs(5)).unwrap();
}
