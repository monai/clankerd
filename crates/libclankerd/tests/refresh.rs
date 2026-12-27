//! `Engine::refresh` sees machines created by another engine on the same
//! state directory and reconciles ones whose VMM process died, without
//! reopening the engine.

mod common;

use common::*;
use libclankerd::MachineStatus;

#[test]
fn refresh_sees_second_engines_machine_and_reconciles_a_dead_vmm() {
    let env = Env::new();
    let first = env.engine();
    let second = env.engine();

    let machine = create(&second, "refreshed", "sleep 60");
    machine.start().unwrap();

    // The first engine was opened before the machine existed.
    first.refresh().unwrap();
    let listed = first
        .list(true)
        .unwrap()
        .into_iter()
        .find(|summary| summary.name == "refreshed")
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
            .get("refreshed")
            .unwrap()
            .inspect()
            .unwrap()
            .state
            .status,
        MachineStatus::Dead
    );
}
