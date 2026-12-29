//! `Engine::refresh` leaves a machine alone while its VMM process is alive,
//! even after the workload exits, and reconciles one whose VMM died,
//! without reopening the engine.

use super::common;

use std::time::Duration;

use common::*;
use libclankerd::{MachineStatus, WorkloadState};

#[test]
fn refresh_keeps_workload_exited_machine_running_and_reconciles_a_dead_vmm() {
    let env = Env::new();
    let first = env.engine();

    // Workload exits while the VMM stays up: refresh must not mark it dead.
    let exited = create(&first, "refresh-workload-exited", "exit 3");
    exited.start().unwrap();
    wait_for("the workload exit", || {
        exited
            .inspect()
            .is_ok_and(|info| info.workload == Some(WorkloadState::Exited { exit_code: 3 }))
    });
    let second = env.engine();
    second.refresh().unwrap();
    let inspected = second
        .get("refresh-workload-exited")
        .unwrap()
        .inspect()
        .unwrap();
    assert_eq!(inspected.state.status, MachineStatus::Running);
    assert!(inspected.state.pid.is_some());
    assert_eq!(
        inspected.workload,
        Some(WorkloadState::Exited { exit_code: 3 })
    );
    let socket = env
        .root()
        .join("run")
        .join(format!("{}.sock", &exited.id()[..12]));
    assert!(socket.exists());
    exited.stop(Duration::from_secs(10)).unwrap();

    // A machine whose VMM process died is reconciled to dead by refresh.
    let machine = create(&second, "refresh-dead-vmm", "sleep 60");
    machine.start().unwrap();

    // The first engine was opened before the machine existed.
    first.refresh().unwrap();
    let listed = first
        .list(true)
        .unwrap()
        .into_iter()
        .find(|summary| summary.name == "refresh-dead-vmm")
        .expect("refresh lists the second engine's machine");
    assert_eq!(listed.state.status, MachineStatus::Running);

    let state_path = env
        .root()
        .join("state/machines")
        .join(machine.id())
        .join("state.json");
    let persisted = std::fs::read(&state_path).unwrap();
    let pid = serde_json::from_slice::<serde_json::Value>(&persisted).unwrap()["pid"]
        .as_u64()
        .unwrap() as i32;
    assert_eq!(unsafe { libc::kill(-pid, libc::SIGKILL) }, 0);
    // The starting engine's monitor records the death; restore the running
    // record so only refresh can turn it back to dead.
    wait_for("the VMM death", || {
        machine.inspect().unwrap().state.status == MachineStatus::Dead
    });
    std::fs::write(&state_path, &persisted).unwrap();

    first.refresh().unwrap();
    assert_eq!(
        first
            .get("refresh-dead-vmm")
            .unwrap()
            .inspect()
            .unwrap()
            .state
            .status,
        MachineStatus::Dead
    );
}

/// The `clankerd-ffi` events stream lists and refreshes in a loop; one error ends it.
#[test]
fn list_and_refresh_never_see_a_half_created_or_half_removed_machine() {
    let env = Env::new();
    let writer = env.engine();
    let reader = env.engine();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let churn = {
        let done = done.clone();
        std::thread::spawn(move || {
            for i in 0..200 {
                create(&writer, &format!("churn-{i}"), "exit 0")
                    .remove(false)
                    .unwrap();
            }
            done.store(true, std::sync::atomic::Ordering::Relaxed);
        })
    };
    while !done.load(std::sync::atomic::Ordering::Relaxed) {
        reader.refresh().unwrap();
        reader.list(true).unwrap();
    }
    churn.join().unwrap();
}
