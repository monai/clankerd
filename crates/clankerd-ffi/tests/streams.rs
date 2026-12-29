//! Streams and engine exports: `async next()` on events, logs and exec,
//! the exec stdin writer, `engine_open` / `refresh` and `helper_status`.
//!
//! Seam: the public `clankerd-ffi` engine against the internal fake,
//! the same seam as `bridge.rs`. The async `next()` methods are driven
//! with a tiny polling `block_on`: they block internally until a chunk
//! is ready, so one poll runs each call to completion.

use clankerd_ffi::*;
use std::path::PathBuf;
use std::process::Command;
use std::task::{Context, Poll, Waker};
// Poll is used by name in block_on below.

const IMAGE: &str = "alpine:3.20";

// Both tests drive the process-global CLANKERD_* environment; run serially.
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    match std::pin::pin!(future).poll(&mut cx) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("async next() must complete on poll"),
    }
}

fn setup() -> (
    tempfile::TempDir,
    PathBuf,
    PathBuf,
    PathBuf,
    PathBuf,
    PathBuf,
) {
    let scratch = tempfile::tempdir().expect("scratch dir");
    let state = scratch.path().join("state");
    let runtime = scratch.path().join("runtime");
    let cache = scratch.path().join("cache");
    let vmctl = test_support::build_binary("vmctl");
    let fake_vmspawn = test_support::built_fake_vmspawn();
    // SAFETY: single test in this binary.
    unsafe {
        std::env::set_var("CLANKERD_INTERNAL_FAKE_HYPERVISOR", "1");
        std::env::set_var("CLANKERD_INTERNAL_VMSPAWN", &fake_vmspawn);
        std::env::set_var("CLANKERD_STATE_DIR", &state);
        std::env::set_var("CLANKERD_RUNTIME_DIR", &runtime);
        std::env::set_var("CLANKERD_CACHE_DIR", &cache);
    }
    (scratch, state, runtime, cache, vmctl, fake_vmspawn)
}

fn run_args(name: &str, cmd: &[&str]) -> MachineRunArgs {
    MachineRunArgs {
        detach: true,
        name: Some(name.to_owned()),
        env: Vec::new(),
        user: None,
        workdir: None,
        entrypoint: None,
        interactive: false,
        tty: false,
        stop_signal: None,
        network: Some("none".to_owned()),
        cpus: None,
        memory: None,
        pull: None,
        mount: Vec::new(),
        volume: Vec::new(),
        socket: Vec::new(),
        image: IMAGE.to_owned(),
        cmd: cmd.iter().map(|arg| (*arg).to_owned()).collect(),
    }
}

#[test]
fn engine_open_refresh_events_and_helper_status() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (_scratch, state, _runtime, _cache, _vmctl, _fake_vmspawn) = setup();
    std::fs::create_dir_all(&state).expect("state dir");

    let engine = engine_open(BridgeEngineOptions {
        state_dir: Some(state.to_string_lossy().into_owned()),
        cache_dir: None,
        runtime_dir: None,
        insecure_registries: None,
        internal_local_guestd: None,
        internal_vmspawn: None,
        internal_guest_management_environment_source: None,
    })
    .expect("engine_open with explicit state dir");
    assert!(
        engine
            .machine_ls(MachineLsArgs { all: true })
            .expect("engine machine_ls")
            .is_empty()
    );

    let created = engine
        .machine_run(run_args("ev-stream", &["sleep", "600"]))
        .expect("detached run");
    assert!(matches!(created, MachineRunResult::Detached(_)));
    engine.refresh().expect("refresh");
    assert!(
        engine
            .machine_ls(MachineLsArgs { all: true })
            .expect("machine_ls after refresh")
            .iter()
            .any(|m| m.name == "ev-stream"),
        "refresh must keep listing the created machine"
    );

    let events = engine.events().expect("events stream");
    let _ = engine
        .machine_kill(MachineKillArgs {
            machines: vec!["ev-stream".to_owned()],
        })
        .expect("kill");
    let mut saw_exit = false;
    for _ in 0..4 {
        let event = block_on(events.next()).expect("event");
        if event.machine_name == "ev-stream"
            && matches!(event.action.as_str(), "exited" | "killed" | "dead")
        {
            saw_exit = true;
            break;
        }
    }
    assert!(saw_exit, "events stream must report ev-stream exiting");
    assert!(
        engine
            .machine_rm(MachineRmArgs {
                force: true,
                machines: vec!["ev-stream".to_owned()],
            })
            .expect("rm")
            .iter()
            .all(|op| op.success)
    );

    let status = engine
        .helper_status(HelperStatusArgs::default())
        .expect("helper_status");
    assert_eq!(status.version, env!("CARGO_PKG_VERSION"));
    if !status.installed {
        assert_eq!(status.installed_version, None);
        assert!(!status.matches);
    }
    assert_eq!(
        status.matches,
        status.installed_version.as_deref() == Some(status.version.as_str())
    );
}

#[test]
fn exec_next_chunks_stdin_and_logs_next() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (_scratch, state, runtime, cache, vmctl, fake_vmspawn) = setup();
    std::fs::create_dir_all(&state).expect("state dir");
    let engine = engine_open(BridgeEngineOptions::default()).expect("engine open");
    assert!(matches!(
        engine
            .machine_run(run_args("s1", &["sleep", "600"]))
            .expect("detached run"),
        MachineRunResult::Detached(_)
    ));

    let exec = engine
        .machine_exec(MachineExecArgs {
            interactive: false,
            tty: false,
            user: None,
            workdir: None,
            env: Vec::new(),
            machine: "s1".to_owned(),
            cmd: vec![
                "sh".to_owned(),
                "-c".to_owned(),
                "echo a; sleep 1; echo b; exit 5".to_owned(),
            ],
        })
        .expect("machine exec");
    let mut stdout = Vec::new();
    let mut exit_code = None;
    while let Some(chunk) = block_on(exec.next()).expect("exec next") {
        match chunk {
            OutputChunk::Stdout(bytes) => stdout.extend(bytes),
            OutputChunk::Stderr(bytes) => panic!("unexpected stderr: {bytes:?}"),
            OutputChunk::Exit(code) => exit_code = Some(code),
        }
    }
    assert_eq!(stdout, b"a\nb\n");
    assert_eq!(exit_code, Some(5));
    assert!(
        block_on(exec.next())
            .expect("exec next after exit")
            .is_none()
    );

    let exec = engine
        .machine_exec(MachineExecArgs {
            interactive: true,
            tty: false,
            user: None,
            workdir: None,
            env: Vec::new(),
            machine: "s1".to_owned(),
            cmd: vec!["cat".to_owned()],
        })
        .expect("machine exec cat");
    let stdin = exec
        .stdin_writer()
        .expect("stdin attached for interactive exec");
    stdin.write(b"hello\n".to_vec()).expect("stdin write");
    stdin.close();
    let mut stdout = Vec::new();
    let mut exit_code = None;
    while let Some(chunk) = block_on(exec.next()).expect("exec next cat") {
        match chunk {
            OutputChunk::Stdout(bytes) => stdout.extend(bytes),
            OutputChunk::Stderr(bytes) => panic!("unexpected stderr: {bytes:?}"),
            OutputChunk::Exit(code) => exit_code = Some(code),
        }
    }
    assert_eq!(stdout, b"hello\n");
    assert_eq!(exit_code, Some(0));

    let logs = engine
        .machine_logs(MachineLogsArgs {
            machine: "s1".to_owned(),
        })
        .expect("machine logs");
    let mut bytes = Vec::new();
    while let Some(chunk) = block_on(logs.next()).expect("logs next") {
        bytes.extend(chunk);
    }
    let cli = Command::new(&vmctl)
        .args(["--state-dir", state.to_str().unwrap()])
        .args(["--runtime-dir", runtime.to_str().unwrap()])
        .args(["--cache-dir", cache.to_str().unwrap()])
        .args(["machine", "logs", "s1"])
        .env("CLANKERD_INTERNAL_FAKE_HYPERVISOR", "1")
        .env("CLANKERD_INTERNAL_VMSPAWN", &fake_vmspawn)
        .output()
        .expect("vmctl logs");
    assert!(cli.status.success());
    assert_eq!(bytes, cli.stdout, "logs chunks must equal CLI bytes");

    let stream = match engine
        .machine_run(MachineRunArgs {
            detach: false,
            name: Some("fg-stream".to_owned()),
            env: Vec::new(),
            user: None,
            workdir: None,
            entrypoint: Some("/bin/sh".to_owned()),
            interactive: false,
            tty: false,
            stop_signal: None,
            network: Some("none".to_owned()),
            cpus: None,
            memory: None,
            pull: None,
            mount: Vec::new(),
            volume: Vec::new(),
            socket: Vec::new(),
            image: IMAGE.to_owned(),
            cmd: vec![
                "-c".to_owned(),
                "echo fg-out; echo fg-err >&2; exit 3".to_owned(),
            ],
        })
        .expect("foreground run")
    {
        MachineRunResult::Foreground(stream) => stream,
        _ => panic!("expected foreground run"),
    };
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut exit_code = None;
    while let Some(chunk) = block_on(stream.next()).expect("run next") {
        match chunk {
            OutputChunk::Stdout(bytes) => stdout.extend(bytes),
            OutputChunk::Stderr(bytes) => stderr.extend(bytes),
            OutputChunk::Exit(code) => exit_code = Some(code),
        }
    }
    assert_eq!(stdout, b"fg-out\n");
    assert_eq!(stderr, b"fg-err\n");
    assert_eq!(exit_code, Some(3));
    let err = engine
        .machine_inspect(MachineInspectArgs {
            machines: vec!["fg-stream".to_owned()],
        })
        .expect_err("foreground machine removed after exit");
    assert_eq!(err.kind(), "NotFound");

    assert!(
        engine
            .machine_rm(MachineRmArgs {
                force: true,
                machines: vec!["s1".to_owned()],
            })
            .expect("rm s1")
            .iter()
            .all(|op| op.success)
    );
}

#[test]
fn engine_options_apply_to_commands() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (scratch, env_state, ..) = setup();
    let state = scratch.path().join("explicit-state");
    let engine = engine_open(BridgeEngineOptions {
        state_dir: Some(state.to_string_lossy().into_owned()),
        ..Default::default()
    })
    .expect("engine open");

    let created = engine
        .volume_create(VolumeCreateArgs {
            size: Some(1 << 20),
            name: "opt-vol".to_owned(),
        })
        .expect("volume create");
    assert!(created[0].success, "{created:?}");

    let found = engine
        .volume_inspect(VolumeInspectArgs {
            names: vec!["opt-vol".to_owned()],
        })
        .expect("volume inspect");
    let disk = PathBuf::from(&found.records[0].disk_path);
    assert!(disk.starts_with(&state), "{disk:?} not under {state:?}");
    assert!(disk.exists(), "{disk:?} missing");
    assert!(!env_state.exists(), "env state dir was used: {env_state:?}");
}

#[test]
fn inspect_returns_records_and_diagnostics_together() {
    let _guard = TEST_LOCK.lock().unwrap();
    let _scratch = setup();
    let engine = engine_open(BridgeEngineOptions::default()).expect("engine open");
    let created = engine
        .machine_create(MachineCreateArgs {
            name: Some("a".to_owned()),
            network: Some("none".to_owned()),
            image: IMAGE.to_owned(),
            ..Default::default()
        })
        .expect("machine create");
    assert!(created[0].success, "{created:?}");

    let inspection = engine
        .machine_inspect(MachineInspectArgs {
            machines: vec!["a".to_owned(), "missing".to_owned()],
        })
        .expect("partial inspect");
    let names: Vec<_> = inspection
        .records
        .iter()
        .map(|record| record.summary.name.as_str())
        .collect();
    assert_eq!(names, ["a"]);
    let [diagnostic] = &inspection.diagnostics[..] else {
        panic!("one diagnostic: {:?}", inspection.diagnostics);
    };
    assert_eq!(diagnostic.target.as_deref(), Some("missing"));
    assert_eq!(diagnostic.kind, "NotFound");
}

#[test]
fn failed_foreground_run_leaves_no_machine() {
    let _guard = TEST_LOCK.lock().unwrap();
    let _scratch = setup();
    let engine = engine_open(BridgeEngineOptions::default()).expect("engine open");
    let mut args = run_args("fg-fail", &[]);
    args.detach = false;
    args.entrypoint = Some("/no/such/program".to_owned());
    assert!(
        engine.machine_run(args).is_err(),
        "a workload that cannot start must fail the run"
    );
    let left: Vec<_> = engine
        .machine_ls(MachineLsArgs { all: true })
        .expect("machine ls")
        .into_iter()
        .map(|machine| (machine.name, machine.state.status))
        .collect();
    assert!(left.is_empty(), "machines left behind: {left:?}");
}
