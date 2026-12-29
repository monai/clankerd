//! Seam A: attaching to a machine's main process (`docker run -it`) through
//! the public library API only.

use super::common;

use std::io::Read;

use common::*;
use libclankerd::{HostConfig, MachineConfig};

fn interactive(script: &str, tty: bool) -> MachineConfig {
    MachineConfig {
        tty,
        open_stdin: true,
        ..sh(script)
    }
}

#[test]
fn attached_status_and_output_survive_machine_shutdown() {
    let env = Env::new();
    let machine = env
        .engine()
        .create(
            Some("attached"),
            interactive("printf output; exit 7", false),
            HostConfig::default(),
        )
        .unwrap();
    let mut streams = machine.start_attached(None).unwrap();
    let stopped = common::finish_workload_and_stop(&machine).unwrap();
    assert_eq!(stopped.exit_code, 7);
    assert_eq!(streams.wait().unwrap().exit_code, 7);
    assert_eq!(streams.wait().unwrap().exit_code, 7);
    let mut output = String::new();
    streams.stdout.read_to_string(&mut output).unwrap();
    assert_eq!(output, "output");
}

/// Reads until `needle` shows up (or the stream ends), returning what was read.
fn read_until(r: &mut impl Read, needle: &str) -> String {
    let mut seen = Vec::new();
    let mut byte = [0u8; 1];
    while !String::from_utf8_lossy(&seen).contains(needle) {
        if r.read(&mut byte).unwrap() == 0 {
            break;
        }
        seen.push(byte[0]);
    }
    String::from_utf8_lossy(&seen).into_owned()
}

#[test]
fn output_written_before_attaching_is_replayed() {
    let env = Env::new();
    let engine = env.engine();
    let m = engine
        .create(
            Some("a3"),
            interactive("echo early; sleep 600", true),
            HostConfig::default(),
        )
        .unwrap();
    m.start().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));

    let mut streams = m.attach(None).unwrap();
    assert!(read_until(&mut streams.stdout, "early").contains("early"));
    m.kill(libc::SIGKILL).unwrap();
}

#[test]
fn attach_to_a_machine_without_stdin_or_tty_is_refused() {
    let env = Env::new();
    let engine = env.engine();
    let m = create(&engine, "a4", "sleep 600");
    m.start().unwrap();
    let err = m.attach(None).err().expect("refused");
    assert_eq!(err.kind(), libclankerd::ErrorKind::Conflict);
}
