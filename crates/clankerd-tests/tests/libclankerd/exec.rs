//! Seam A: the Docker exec lifecycle through the public library API only.

use super::common;

use std::io::{Read, Write};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use common::*;
use libclankerd::{Engine, ErrorKind, Exec, ExecConfig, ExecStreams, MachineHandle};

fn cfg(script: &str) -> ExecConfig {
    ExecConfig {
        cmd: vec!["/bin/sh".into(), "-c".into(), script.into()],
        ..Default::default()
    }
}

fn tty(script: &str) -> ExecConfig {
    ExecConfig {
        tty: true,
        attach_stdin: true,
        ..cfg(script)
    }
}

/// A running machine whose main process just sleeps, ready for exec.
struct Running {
    machine: MachineHandle,
    engine: Engine,
    env: Env,
}

fn running() -> Arc<Running> {
    static SHARED: Mutex<Weak<Running>> = Mutex::new(Weak::new());
    crate::shared(&SHARED, || {
        let env = Env::new();
        let engine = env.engine();
        let machine = create(&engine, "exec", "sleep 600");
        machine.start().unwrap();
        Running {
            machine,
            engine,
            env,
        }
    })
}

fn read_all(r: &mut impl Read) -> Vec<u8> {
    let mut v = Vec::new();
    r.read_to_end(&mut v).unwrap();
    v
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

fn wait_running(exec: &Exec) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !exec.inspect().unwrap().running {
        assert!(Instant::now() < deadline, "exec never started");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn started(m: &MachineHandle, config: ExecConfig) -> (Exec, ExecStreams) {
    let exec = m.exec_create(config).unwrap();
    let streams = exec.start().unwrap();
    (exec, streams)
}

#[test]
fn output_is_fully_drained_before_the_status() {
    let shared = running();
    let m = &shared.machine;
    let (_exec, mut streams) = started(m, cfg("head -c 3000000 /dev/zero; echo e >&2; exit 3"));
    let status = streams.wait().unwrap();
    assert_eq!(status.exit_code, 3);
    assert_eq!(read_all(&mut streams.stdout).len(), 3_000_000);
    assert_eq!(read_all(&mut streams.stderr), b"e\n");
}

#[test]
fn kill_delivers_signals_and_reports_signal_deaths() {
    let shared = running();
    let m = &shared.machine;

    let (exec, mut streams) = started(
        m,
        cfg("trap 'echo got-int; exit 5' INT; echo ready; while :; do sleep 0.05; done"),
    );
    read_until(&mut streams.stdout, "ready");
    exec.kill(libc::SIGINT).unwrap();
    assert_eq!(streams.wait().unwrap().exit_code, 5);
    assert_eq!(read_all(&mut streams.stdout), b"\ngot-int\n");

    let (exec, mut streams) = started(m, cfg("exec sleep 600"));
    wait_running(&exec);
    exec.kill(libc::SIGTERM).unwrap();
    let status = streams.wait().unwrap();
    assert_eq!(status.signal, Some(libc::SIGTERM));
    assert_eq!(status.exit_code, 128 + libc::SIGTERM);
    assert_eq!(exec.inspect().unwrap().signal, Some(libc::SIGTERM));

    assert_eq!(
        exec.kill(libc::SIGTERM).unwrap_err().kind(),
        ErrorKind::Conflict
    );
}

#[test]
fn tty_stdin_eof_ends_cat() {
    let shared = running();
    let m = &shared.machine;
    let (_exec, mut streams) = started(m, tty("cat"));
    let mut stdin = streams.stdin.take().unwrap();
    stdin.write_all(b"ping\n").unwrap();
    assert!(read_until(&mut streams.stdout, "ping").contains("ping"));
    stdin.close();
    assert_eq!(streams.wait().unwrap().exit_code, 0);
}

#[test]
fn four_sessions_run_concurrently_and_independently() {
    let shared = running();
    let m = &shared.machine;
    let gate = shared.env.root().join("gate");
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let m = m.clone();
            let gate = gate.clone();
            std::thread::spawn(move || {
                let script = format!(
                    "touch {g}.{i}; while [ $(ls {g}.* | wc -l) -lt 4 ]; do sleep 0.05; done; \
                     read line; echo \"s{i}:$line\"; echo err{i} >&2; exit {i}",
                    g = gate.display()
                );
                let config = ExecConfig {
                    attach_stdin: true,
                    ..cfg(&script)
                };
                let (_exec, mut streams) = started(&m, config);
                let mut stdin = streams.stdin.take().unwrap();
                writeln!(stdin, "input{i}").unwrap();
                let status = streams.wait().unwrap();
                assert_eq!(status.exit_code, i);
                assert_eq!(
                    read_all(&mut streams.stdout),
                    format!("s{i}:input{i}\n").as_bytes()
                );
                assert_eq!(
                    read_all(&mut streams.stderr),
                    format!("err{i}\n").as_bytes()
                );
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

#[test]
fn user_resolution_runs_as_the_requested_user() {
    let shared = running();
    let m = &shared.machine;
    let uid = unsafe { libc::getuid() };
    let config = ExecConfig {
        user: uid.to_string(),
        ..cfg("id -u")
    };
    let (_exec, mut streams) = started(m, config);
    assert_eq!(streams.wait().unwrap().exit_code, 0);
    assert_eq!(read_all(&mut streams.stdout), format!("{uid}\n").as_bytes());

    let config = ExecConfig {
        user: "no-such-user-here".into(),
        ..cfg("id -u")
    };
    let (_exec, mut streams) = started(m, config);
    assert_eq!(streams.wait().unwrap().exit_code, 126);
    let err = String::from_utf8(read_all(&mut streams.stderr)).unwrap();
    assert!(err.contains("no-such-user-here"), "{err}");
}

#[test]
fn env_and_working_dir_apply_and_missing_binary_is_127() {
    let shared = running();
    let m = &shared.machine;
    let config = ExecConfig {
        env: vec!["GREETING=hi".into()],
        working_dir: "/tmp".into(),
        ..cfg("echo $GREETING; pwd")
    };
    let (_exec, mut streams) = started(m, config);
    streams.wait().unwrap();
    assert_eq!(read_all(&mut streams.stdout), b"hi\n/tmp\n");

    let config = ExecConfig {
        cmd: vec!["/no/such/binary".into()],
        ..Default::default()
    };
    let (_exec, mut streams) = started(m, config);
    assert_eq!(streams.wait().unwrap().exit_code, 127);
}

#[test]
fn lifecycle_errors_use_docker_kinds() {
    let shared = running();
    let stopped = create(&shared.engine, "idle", "exit 0");
    let err = stopped.exec_create(cfg("true")).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Conflict);

    let m = &shared.machine;
    let err = m.exec_create(ExecConfig::default()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidParameter);

    let (exec, mut streams) = started(m, cfg("true"));
    streams.wait().unwrap();
    assert_eq!(exec.start().err().unwrap().kind(), ErrorKind::Conflict);
}
