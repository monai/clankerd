//! Seam A: a restarted library picks running machines up where it left them.

use super::common;

use common::*;
use libclankerd::MachineStatus;

#[test]
fn temporary_management_loss_does_not_end_a_live_machine_on_reattach() {
    let env = Env::new();
    let first = env.engine();
    let machine = create(&first, "management-gap", "sleep 60");
    machine.start().unwrap();
    let socket = env
        .root()
        .join("run")
        .join(format!("{}.sock", &machine.id()[..12]));
    let hidden = socket.with_extension("hidden");
    std::fs::rename(&socket, &hidden).unwrap();
    let second = env.engine();
    let status = second
        .get("management-gap")
        .unwrap()
        .inspect()
        .unwrap()
        .state
        .status;
    std::fs::rename(&hidden, &socket).unwrap();
    assert_eq!(
        status,
        MachineStatus::Running,
        "management loss must not be recorded as guest death"
    );
}
