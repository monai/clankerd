//! Seam A: failing to switch to the `-u` user is an error rather than
//! silently running the workload as someone else.

use super::common;

use common::*;
use libclankerd::{HostConfig, MachineConfig};

fn run_as(env: &Env, user: &str, script: &str) -> (i32, String) {
    let engine = env.engine();
    let cfg = MachineConfig {
        user: user.into(),
        ..sh(script)
    };
    let m = engine.create(None, cfg, HostConfig::default()).unwrap();
    m.start().unwrap();
    let code = common::finish_workload_and_stop(&m).unwrap().exit_code;
    (
        code,
        String::from_utf8_lossy(&m.logs().unwrap()).into_owned(),
    )
}

#[test]
fn a_user_that_cannot_be_switched_to_fails_the_machine_with_exit_126() {
    let env = Env::new();
    let (code, logs) = run_as(&env, "0", "echo should not run");
    assert_eq!(code, 126, "{logs}");
    assert!(!logs.contains("should not run"));
}
