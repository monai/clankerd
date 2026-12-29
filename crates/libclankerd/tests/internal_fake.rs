//! Internal fake hypervisor cases that neither the `clankerd-ffi` contract test nor
//! `verify-package` drives.

#![cfg(not(clankerd_stable))]

use std::path::{Path, PathBuf};
use std::time::Duration;

use std::io::{Read, Write};
use std::sync::Mutex;

use clankerd_commands::{CommonEngineOptions, EngineOptions};
use libclankerd::{
    BaseDiskPopulator, Engine, ExecConfig, HostConfig, InternalFakePopulator, MachineConfig,
    MachineHandle,
};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn internal_fake_engine(dir: &tempfile::TempDir) -> Engine {
    // SAFETY: every test holds TEST_LOCK while the process-global environment is changed.
    unsafe { std::env::set_var("CLANKERD_INTERNAL_FAKE_HYPERVISOR", "1") };
    let options = EngineOptions {
        common: CommonEngineOptions {
            state_dir: Some(dir.path().join("state")),
            insecure_registries: Vec::new(),
        },
        runtime_dir: Some(dir.path().join("run")),
        cache_dir: None,
        internal_vmspawn: Some(PathBuf::from(env!(
            "CARGO_BIN_EXE_clankerd-internal-fake-vmspawn"
        ))),
        ..Default::default()
    };
    let mut cfg = options.config(false).unwrap();
    cfg.cache_dir = None;
    Engine::new(cfg).unwrap()
}

/// A running internal fake machine whose workload just sleeps, ready for exec.
fn running_internal_fake(engine: &Engine, name: &str) -> MachineHandle {
    let machine = engine
        .create(
            Some(name),
            MachineConfig {
                image: "placeholder:latest".into(),
                entrypoint: vec!["sleep".into()],
                cmd: vec!["600".into()],
                ..Default::default()
            },
            HostConfig::default(),
        )
        .unwrap();
    machine.start().unwrap();
    machine
}

fn read_all(r: &mut impl Read) -> Vec<u8> {
    let mut v = Vec::new();
    r.read_to_end(&mut v).unwrap();
    v
}

fn build_tar(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (name, contents) in entries {
        let mut header = tar::Header::new_ustar();
        header.set_entry_type(tar::EntryType::Regular);
        header.set_size(contents.len() as u64);
        header.set_mode(0o644);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(0);
        builder
            .append_data(&mut header, Path::new(name), contents.as_bytes())
            .unwrap();
    }
    builder.into_inner().unwrap()
}

// Replaces pulling an image with case-clashing paths and reading the error.
#[test]
fn internal_fake_populator_rejects_case_clashes_naming_both() {
    let _guard = TEST_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.ext4");
    std::fs::File::create(&base).unwrap();
    let err = InternalFakePopulator::new()
        .populate(
            &base,
            1 << 30,
            &mut build_tar(&[("Foo", "a"), ("foo", "b")]).as_slice(),
        )
        .unwrap_err();
    assert!(err.message().contains("Foo"), "{}", err.message());
    assert!(err.message().contains("foo"), "{}", err.message());
}

// Replaces resizing an `exec -it` terminal, pressing Ctrl-C in it and killing an exec.
#[test]
fn internal_fake_exec_tty_has_a_terminal_and_kill_reports_signal_deaths() {
    let _guard = TEST_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let engine = internal_fake_engine(&dir);
    let machine = running_internal_fake(&engine, "exec3");

    // TTY: real terminal with the requested size, then a resize.
    let exec = machine
        .exec_create(ExecConfig {
            cmd: vec![
                "sh".into(),
                "-c".into(),
                "test -t 0 && test -t 1 && echo is-tty; stty size; read x; stty size".into(),
            ],
            tty: true,
            attach_stdin: true,
            size: Some((10, 20)),
            ..Default::default()
        })
        .unwrap();
    let mut streams = exec.start().unwrap();
    let first = {
        let mut seen = Vec::new();
        let mut byte = [0u8; 1];
        while !String::from_utf8_lossy(&seen).contains("10 20") {
            assert!(streams.stdout.read(&mut byte).unwrap() == 1);
            seen.push(byte[0]);
        }
        String::from_utf8_lossy(&seen).into_owned()
    };
    assert!(first.contains("is-tty"), "{first:?}");
    exec.resize(33, 101).unwrap();
    let mut stdin = streams.stdin.take().unwrap();
    stdin.write_all(b"\n").unwrap();
    assert_eq!(streams.wait().unwrap().exit_code, 0);
    assert!(
        read_all(&mut streams.stdout)
            .into_iter()
            .collect::<Vec<_>>()
            .windows(6)
            .any(|w| w == b"33 101"),
        "resized size missing"
    );

    // TTY Ctrl-C (0x03 through the pty line discipline) interrupts the child.
    let exec = machine
        .exec_create(ExecConfig {
            cmd: vec![
                "sh".into(),
                "-c".into(),
                "echo ready; exec sleep 600".into(),
            ],
            tty: true,
            attach_stdin: true,
            size: Some((24, 80)),
            ..Default::default()
        })
        .unwrap();
    let mut streams = exec.start().unwrap();
    {
        let mut seen = Vec::new();
        let mut byte = [0u8; 1];
        while !String::from_utf8_lossy(&seen).contains("ready") {
            assert!(streams.stdout.read(&mut byte).unwrap() == 1);
            seen.push(byte[0]);
        }
    }
    let mut stdin = streams.stdin.take().unwrap();
    stdin.write_all(&[0x03]).unwrap();
    let status = streams.wait().unwrap();
    assert_eq!(status.signal, Some(libc::SIGINT));
    assert_eq!(status.exit_code, 130);

    // Kill: signal the process group, inspect reports the signal death.
    let exec = machine
        .exec_create(ExecConfig {
            cmd: vec!["sh".into(), "-c".into(), "exec sleep 600".into()],
            ..Default::default()
        })
        .unwrap();
    let mut streams = exec.start().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !exec.inspect().unwrap().running {
        assert!(std::time::Instant::now() < deadline, "exec never started");
        std::thread::sleep(Duration::from_millis(10));
    }
    exec.kill(libc::SIGTERM).unwrap();
    let status = streams.wait().unwrap();
    assert_eq!(status.signal, Some(libc::SIGTERM));
    assert_eq!(status.exit_code, 128 + libc::SIGTERM);
    assert_eq!(exec.inspect().unwrap().signal, Some(libc::SIGTERM));

    machine.stop(Duration::from_secs(10)).unwrap();
    machine.remove(false).unwrap();
}

// Replaces exec-ing a missing program and reading exit code 127 and its error.
#[test]
fn internal_fake_exec_applies_env_and_reports_missing_binary_as_127() {
    let _guard = TEST_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let engine = internal_fake_engine(&dir);
    let machine = running_internal_fake(&engine, "exec4");

    let exec = machine
        .exec_create(ExecConfig {
            cmd: vec!["sh".into(), "-c".into(), "echo $GREETING".into()],
            env: vec!["GREETING=hi".into()],
            ..Default::default()
        })
        .unwrap();
    let mut streams = exec.start().unwrap();
    assert_eq!(streams.wait().unwrap().exit_code, 0);
    assert_eq!(read_all(&mut streams.stdout), b"hi\n");

    let exec = machine
        .exec_create(ExecConfig {
            cmd: vec!["/no/such/binary".into()],
            ..Default::default()
        })
        .unwrap();
    let mut streams = exec.start().unwrap();
    assert_eq!(streams.wait().unwrap().exit_code, 127);
    assert!(String::from_utf8_lossy(&read_all(&mut streams.stderr)).contains("cannot run"));

    machine.stop(Duration::from_secs(10)).unwrap();
    machine.remove(false).unwrap();
}
