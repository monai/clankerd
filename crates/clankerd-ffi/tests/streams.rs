//! Streams and engine options: `async next()` on exec and events, the exec
//! stdin writer and `engine_open`.
//!
//! Seam: the public `clankerd-ffi` engine against the internal fake,
//! the same seam as `contract.rs`. The async `next()` methods are driven
//! with a tiny `block_on` that parks until the stream wakes it.

#![cfg(not(clankerd_stable))]

use clankerd_commands::results::WorkloadRecord;
use clankerd_ffi::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

const IMAGE: &str = "alpine:3.20";

// The tests drive the process-global CLANKERD_* environment; run serially.
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct ThreadWaker(std::thread::Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
            return output;
        }
        std::thread::park();
    }
}

fn setup() -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::tempdir().expect("scratch dir");
    let state = scratch.path().join("state");
    // SAFETY: every test holds TEST_LOCK while the environment is changed.
    unsafe {
        std::env::set_var("CLANKERD_INTERNAL_FAKE_HYPERVISOR", "1");
        std::env::set_var(
            "CLANKERD_INTERNAL_VMSPAWN",
            test_support::build_binary("clankerd-internal-fake-vmspawn"),
        );
        std::env::set_var("CLANKERD_STATE_DIR", &state);
        std::env::set_var("CLANKERD_RUNTIME_DIR", scratch.path().join("runtime"));
        std::env::set_var("CLANKERD_CACHE_DIR", scratch.path().join("cache"));
    }
    (scratch, state)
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
fn exec_next_delivers_chunks_as_produced_until_cancelled() {
    let _guard = TEST_LOCK.lock().unwrap();
    let _scratch = setup();
    let engine = engine_open(ClankerdEngineOptions::default()).expect("engine open");
    engine
        .machine_run(run_args("s1", &["sleep", "600"]))
        .expect("detached run");
    let exec = |script: &str| {
        engine
            .machine_exec(MachineExecArgs {
                interactive: true,
                machine: "s1".to_owned(),
                cmd: vec!["sh".to_owned(), "-c".to_owned(), script.to_owned()],
                ..Default::default()
            })
            .expect("machine exec")
    };

    let session = exec("echo err >&2; cat; exit 5");
    let next = || block_on(session.next()).expect("exec next");
    let stdin = session.stdin_writer().expect("stdin writer");
    // `cat` still waits for input, so these arrive while the process runs.
    assert_eq!(next(), Some(OutputChunk::Stderr(b"err\n".to_vec())));
    stdin.write(b"hello\n".to_vec()).expect("stdin write");
    assert_eq!(next(), Some(OutputChunk::Stdout(b"hello\n".to_vec())));
    stdin.close();
    assert_eq!(next(), Some(OutputChunk::Exit(5)));
    assert_eq!(next(), None);

    let session = exec("sleep 300");
    let mut pending = std::pin::pin!(session.next());
    let mut cx = Context::from_waker(Waker::noop());
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    session.cancel();
    assert_eq!(pending.as_mut().poll(&mut cx), Poll::Ready(Ok(None)));
    remove(&engine, vec!["s1".to_owned()]);
}

#[test]
fn engine_options_apply_to_commands() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (scratch, env_state) = setup();
    let state = scratch.path().join("explicit-state");
    let engine = engine_open(ClankerdEngineOptions {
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

fn remove(engine: &ClankerdEngine, machines: Vec<String>) {
    let removed = engine
        .machine_rm(MachineRmArgs {
            force: true,
            machines,
        })
        .expect("machine rm");
    assert!(removed.iter().all(|op| op.success), "{removed:?}");
}

#[test]
fn events_report_every_state_change_including_a_run_between_two_polls() {
    let _guard = TEST_LOCK.lock().unwrap();
    let _scratch = setup();
    let engine = engine_open(ClankerdEngineOptions::default()).expect("engine open");
    let events = engine.events().expect("events stream");

    // More unread events than the stream holds: its poller blocks, so it
    // does not poll again until they are read.
    let fillers: Vec<String> = (0..9).map(|index| format!("filler{index}")).collect();
    for name in &fillers {
        engine
            .machine_create(MachineCreateArgs {
                name: Some(name.clone()),
                network: Some("none".to_owned()),
                image: IMAGE.to_owned(),
                ..Default::default()
            })
            .expect("machine create");
    }
    std::thread::sleep(Duration::from_millis(500));

    let second = engine_open(ClankerdEngineOptions::default()).expect("second engine");
    second
        .machine_run(run_args("quick", &["true"]))
        .expect("detached run");
    // The fake keeps a machine running after its workload exits, so the
    // second engine stops it: its whole run is then between the two polls.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let found = second
            .machine_inspect(MachineInspectArgs {
                machines: vec!["quick".to_owned()],
            })
            .expect("inspect quick");
        let workload = &found.records[0].workload;
        if matches!(workload, Some(WorkloadRecord::Exited { .. })) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "quick did not exit: {workload:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let stopped = second
        .machine_stop(MachineStopArgs {
            time: Some(10),
            machines: vec!["quick".to_owned()],
        })
        .expect("stop quick");
    assert!(stopped[0].success, "{stopped:?}");

    let mut seen = Vec::new();
    while !seen
        .iter()
        .any(|event: &EngineEvent| event.machine_name == "quick" && event.action == "exited")
    {
        let event = block_on(events.next()).expect("event");
        seen.push(event.expect("stream not ended"));
    }
    let listed: Vec<String> = seen
        .iter()
        .map(|e| format!("{} {} {:?}", e.action, e.machine_name, e.exit_code))
        .collect();
    println!("events:\n{}", listed.join("\n"));
    let quick: Vec<_> = listed
        .iter()
        .filter(|line| line.contains("quick"))
        .collect();
    assert_eq!(
        quick,
        [
            "created quick None",
            "started quick None",
            "exited quick Some(0)"
        ],
        "all events: {listed:#?}"
    );

    remove(&second, [fillers, vec!["quick".to_owned()]].concat());
}
