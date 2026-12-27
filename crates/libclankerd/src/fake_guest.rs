//! The internal fake guest: serves the real `io.clankerd.Guest` varlink
//! protocol on the machine socket, but runs the workload as a host process
//! in the machine's scratch directory instead of inside a VM. Stdout and
//! stderr are inherited from this process's console file, so `logs` shows
//! real output. Exec and shell arrive with their own ticket; only the
//! lifecycle methods are served here, plus `Attach` for foreground runs.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use clankerd_proto::frame::{self, Frame};
use clankerd_proto::guest::{
    AttachParams, ERROR_CONFLICT, Event, ExitAcknowledgment, ExitObserver, METHOD_ACKNOWLEDGE_EXIT,
    METHOD_ATTACH, METHOD_EVENTS, METHOD_KILL, METHOD_LAUNCH_WORKLOAD, METHOD_MOUNTS_PREPARED,
    METHOD_NETWORK_STATUS, METHOD_SET_CLOCK, METHOD_SHUTDOWN, METHOD_STARTUP_COMPLETE,
    METHOD_WORKLOAD_STATE, NetworkStatus, ShutdownParams, SignalParams, Workload, WorkloadState,
};
use clankerd_proto::varlink::{self, Call, Reply};
use serde_json::Value;

const LISTEN_FD: i32 = 3;
const BACKLOG_LIMIT: usize = 256 * 1024;
const DRAIN_GRACE: Duration = Duration::from_secs(2);

struct Inner {
    launched: bool,
    workload_pid: Option<u32>,
    exit_code: Option<i32>,
    shutdown_requested: bool,
    startup_complete: bool,
    exit_recorded: bool,
    attach_acknowledged: bool,
    expect_attach: bool,
}

struct FakeState {
    inner: Mutex<Inner>,
    cv: Condvar,
    attach: Arc<AttachState>,
}

#[derive(Default)]
struct AttachState {
    state: Mutex<AttachInner>,
}

#[derive(Default)]
struct AttachInner {
    enabled: bool,
    backlog: VecDeque<(u8, Vec<u8>)>,
    backlog_len: usize,
    sink: Option<Arc<Mutex<UnixStream>>>,
    status: Option<clankerd_proto::guest::ExecStatus>,
    stdin: Option<Sender<Vec<u8>>>,
    readers: usize,
    done: Option<mpsc::Receiver<()>>,
}

fn reply(
    out: &mut UnixStream,
    result: Result<Value, (&'static str, String)>,
) -> std::io::Result<()> {
    let reply = match result {
        Ok(parameters) => Reply {
            parameters,
            continues: false,
            error: None,
        },
        Err((name, message)) => Reply {
            parameters: serde_json::json!({ "message": message }),
            continues: false,
            error: Some(name.into()),
        },
    };
    varlink::write(out, &reply)
}

fn params<T: serde::de::DeserializeOwned>(call: &Call) -> Result<T, (&'static str, String)> {
    serde_json::from_value(call.parameters.clone())
        .map_err(|e| (varlink::ERROR_INVALID_PARAMETER, e.to_string()))
}

/// Runs the fake guest. Arguments follow `--internal-fake-guest`:
/// `--config WORKLOAD.json --exit-file PATH --scratch DIR`, with the guest
/// socket inherited on fd 3 via `LISTEN_FDS=1`.
pub fn run_internal_fake_guest(args: &[String]) -> std::io::Result<()> {
    let mut config: Option<PathBuf> = None;
    let mut exit_file: Option<PathBuf> = None;
    let mut scratch: Option<PathBuf> = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--config" => config = iter.next().map(PathBuf::from),
            "--exit-file" => exit_file = iter.next().map(PathBuf::from),
            "--scratch" => scratch = iter.next().map(PathBuf::from),
            other => return Err(std::io::Error::other(format!("unknown argument {other}"))),
        }
    }
    let config = config.ok_or_else(|| std::io::Error::other("--config is required"))?;
    let workload: Workload = serde_json::from_slice(&std::fs::read(&config)?)?;
    if std::env::var("LISTEN_FDS").ok().as_deref() != Some("1") {
        return Err(std::io::Error::other(
            "fake guest needs LISTEN_FDS=1 with a socket on fd 3",
        ));
    }
    let listener = unsafe { UnixListener::from_raw_fd(LISTEN_FD) };
    let shared = Arc::new(FakeState {
        inner: Mutex::new(Inner {
            launched: false,
            workload_pid: None,
            exit_code: None,
            shutdown_requested: false,
            startup_complete: false,
            exit_recorded: false,
            attach_acknowledged: false,
            expect_attach: workload.expect_attach,
        }),
        cv: Condvar::new(),
        attach: Arc::default(),
    });
    let server_shared = shared.clone();
    std::thread::spawn(move || serve_connections(listener, server_shared));

    let scratch_dir = scratch.unwrap_or_else(std::env::temp_dir);
    std::fs::create_dir_all(&scratch_dir)?;
    let (child, spawn_code) = spawn_workload(&workload, &scratch_dir, &shared.attach);
    {
        let mut g = shared.inner.lock().unwrap();
        g.launched = true;
        if let Ok(child) = &child {
            g.workload_pid = Some(child.id());
        }
    }
    shared.cv.notify_all();
    supervise(child, spawn_code, shared, exit_file);
    Ok(())
}

fn serve_connections(listener: UnixListener, shared: Arc<FakeState>) {
    for conn in listener.incoming() {
        let Ok(conn) = conn else { continue };
        let shared = shared.clone();
        std::thread::spawn(move || serve(conn, shared));
    }
}

fn spawn_workload(
    w: &Workload,
    scratch: &Path,
    attach: &Arc<AttachState>,
) -> (Result<Child, i32>, Option<i32>) {
    let Some((prog, rest)) = w.argv.split_first() else {
        eprintln!("clankerd-fake-guest: no command to run");
        return (Err(127), None);
    };
    let mut cmd = Command::new(prog);
    cmd.args(rest)
        .current_dir(scratch)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for kv in &w.env {
        if let Some((k, v)) = kv.split_once('=') {
            cmd.env(k, v);
        }
    }
    let attach_wanted = w.tty || w.open_stdin || w.expect_attach;
    if w.open_stdin {
        cmd.stdin(Stdio::piped());
    }
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            eprintln!("clankerd-fake-guest: cannot run {prog}: {e}");
            let code = if e.kind() == std::io::ErrorKind::NotFound {
                127
            } else {
                126
            };
            return (Err(code), None);
        }
    };
    let (done_tx, done_rx) = mpsc::channel();
    if attach_wanted {
        if let Some(stdin) = child.stdin.take() {
            let (tx, rx) = mpsc::channel::<Vec<u8>>();
            std::thread::spawn(move || {
                let mut stdin = File::from(OwnedFd::from(stdin));
                while let Ok(data) = rx.recv() {
                    if stdin.write_all(&data).is_err() {
                        break;
                    }
                }
            });
            attach.state.lock().unwrap().stdin = Some(tx);
        }
        attach.state.lock().unwrap().enabled = true;
    }
    // Reader threads tee output to the console and, when an attach is
    // expected, to the backlog / attached sink. This also keeps a
    // pipe-filling workload from blocking.
    if let Some(stdout) = child.stdout.take() {
        let this = attach.clone();
        let done = done_tx.clone();
        std::thread::spawn(move || {
            read_output(stdout, false, attach_wanted.then_some(this));
            let _ = done.send(());
        });
    }
    if let Some(stderr) = child.stderr.take() {
        let this = attach.clone();
        let done = done_tx.clone();
        std::thread::spawn(move || {
            read_output(stderr, true, attach_wanted.then_some(this));
            let _ = done.send(());
        });
    }
    if attach_wanted {
        let mut st = attach.state.lock().unwrap();
        st.readers = 2;
        st.done = Some(done_rx);
    }
    (Ok(child), None)
}

fn read_output<R: Read + Send + 'static>(
    mut reader: R,
    stderr: bool,
    attach: Option<Arc<AttachState>>,
) {
    let channel = if stderr {
        frame::CHANNEL_STDERR
    } else {
        frame::CHANNEL_STDOUT
    };
    let mut buf = vec![0u8; 32 * 1024];
    while let Ok(n) = reader.read(&mut buf) {
        if n == 0 {
            break;
        }
        if stderr {
            let _ = std::io::stderr().write_all(&buf[..n]);
            let _ = std::io::stderr().flush();
        } else {
            let _ = std::io::stdout().write_all(&buf[..n]);
            let _ = std::io::stdout().flush();
        }
        if let Some(attach) = &attach {
            attach.output(channel, &buf[..n]);
        }
    }
}

fn supervise(
    child: Result<Child, i32>,
    _spawn_code: Option<i32>,
    shared: Arc<FakeState>,
    exit_file: Option<PathBuf>,
) {
    let code = match child {
        Ok(mut c) => {
            let status = c.wait();
            match status {
                Ok(s) => s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0)),
                Err(_) => 255,
            }
        }
        Err(code) => code,
    };
    {
        let mut g = shared.inner.lock().unwrap();
        g.exit_code = Some(code);
    }
    shared.attach.finish(clankerd_proto::guest::ExecStatus {
        exit_code: code,
        signal: None,
    });
    if let Some(exit_file) = &exit_file {
        let tmp = exit_file.with_extension("tmp");
        if let Err(e) =
            std::fs::write(&tmp, code.to_string()).and_then(|()| std::fs::rename(&tmp, exit_file))
        {
            eprintln!("clankerd-fake-guest: recording workload exit: {e}");
        }
    }
    shared.cv.notify_all();
    let mut g = shared.inner.lock().unwrap();
    while !g.shutdown_requested {
        g = shared.cv.wait(g).unwrap();
    }
    drop(g);
    std::process::exit(0);
}

fn serve(conn: UnixStream, shared: Arc<FakeState>) {
    let Ok(mut out) = conn.try_clone() else {
        return;
    };
    let mut input = BufReader::new(conn);
    let Ok(Some(call)) = varlink::read::<Call, _>(&mut input) else {
        return;
    };
    match call.method.as_str() {
        METHOD_MOUNTS_PREPARED | METHOD_LAUNCH_WORKLOAD => {
            let _ = reply(&mut out, Ok(serde_json::json!({})));
        }
        METHOD_STARTUP_COMPLETE => {
            let mut g = shared.inner.lock().unwrap();
            let _ = reply(&mut out, Ok(serde_json::json!({})));
            g.startup_complete = true;
            drop(g);
            shared.cv.notify_all();
        }
        METHOD_ACKNOWLEDGE_EXIT => match params::<ExitAcknowledgment>(&call) {
            Ok(ack) => {
                let mut g = shared.inner.lock().unwrap();
                if g.exit_code != Some(ack.exit_code) {
                    let _ = reply(
                        &mut out,
                        Err((
                            ERROR_CONFLICT,
                            "exit code is not available or does not match".into(),
                        )),
                    );
                } else {
                    let _ = reply(&mut out, Ok(serde_json::json!({})));
                    match ack.observer {
                        ExitObserver::Recorded => g.exit_recorded = true,
                        ExitObserver::Attached => g.attach_acknowledged = true,
                    }
                }
                drop(g);
                shared.cv.notify_all();
            }
            Err(e) => {
                let _ = reply(&mut out, Err(e));
            }
        },
        METHOD_EVENTS => {
            let _ = events(&mut out, &shared);
        }
        METHOD_WORKLOAD_STATE => {
            let workload = {
                let g = shared.inner.lock().unwrap();
                if let Some(exit_code) = g.exit_code {
                    Some(WorkloadState::Exited { exit_code })
                } else if g.workload_pid.is_some() {
                    Some(WorkloadState::Running)
                } else {
                    None
                }
            };
            let _ = reply(&mut out, Ok(serde_json::to_value(workload).unwrap()));
        }
        METHOD_SHUTDOWN | METHOD_KILL => {
            let result = signal_workload(&call, &shared);
            let shutdown = call.method == METHOD_SHUTDOWN && result.is_ok();
            let _ = reply(&mut out, result);
            if shutdown {
                let mut g = shared.inner.lock().unwrap();
                g.expect_attach = false;
                g.shutdown_requested = true;
                drop(g);
                shared.cv.notify_all();
            }
        }
        METHOD_NETWORK_STATUS => {
            let _ = reply(
                &mut out,
                Ok(serde_json::to_value(NetworkStatus::default()).unwrap()),
            );
        }
        METHOD_SET_CLOCK => {
            let _ = reply(&mut out, Ok(serde_json::json!({})));
        }
        METHOD_ATTACH => attach(input, out, call.parameters, &shared),
        _ => {
            let _ = reply(
                &mut out,
                Err((varlink::ERROR_METHOD_NOT_FOUND, String::new())),
            );
        }
    }
}

fn signal_workload(call: &Call, shared: &FakeState) -> Result<Value, (&'static str, String)> {
    let signal = if call.method == METHOD_SHUTDOWN {
        if call.parameters.is_null() {
            libc::SIGTERM
        } else {
            params::<ShutdownParams>(call)?.signal
        }
    } else {
        params::<SignalParams>(call)?.signal
    };
    let pid = shared.inner.lock().unwrap().workload_pid;
    if let Some(pid) = pid {
        if unsafe { libc::kill(pid as i32, signal) } < 0 {
            let e = std::io::Error::last_os_error();
            if !(call.method == METHOD_SHUTDOWN && e.raw_os_error() == Some(libc::ESRCH)) {
                return Err((ERROR_CONFLICT, format!("signalling the workload: {e}")));
            }
        }
    } else if call.method != METHOD_SHUTDOWN {
        return Err((ERROR_CONFLICT, "the workload is not running".into()));
    }
    Ok(serde_json::json!({}))
}

fn events(out: &mut UnixStream, shared: &FakeState) -> std::io::Result<()> {
    {
        let mut g = shared.inner.lock().unwrap();
        while !g.launched {
            g = shared.cv.wait(g).unwrap();
        }
    }
    varlink::write(
        out,
        &Reply {
            parameters: serde_json::to_value(&Event::Ready).unwrap(),
            continues: true,
            error: None,
        },
    )?;
    let mut g = shared.inner.lock().unwrap();
    while g.exit_code.is_none() {
        g = shared.cv.wait(g).unwrap();
    }
    let code = g.exit_code.unwrap();
    drop(g);
    varlink::write(
        out,
        &Reply {
            parameters: serde_json::to_value(&Event::Exited { exit_code: code }).unwrap(),
            continues: false,
            error: None,
        },
    )
}

fn attach(input: BufReader<UnixStream>, out: UnixStream, p: Value, shared: &Arc<FakeState>) {
    let params = match serde_json::from_value::<AttachParams>(p) {
        Ok(p) => p,
        Err(e) => {
            let mut conn = out;
            let _ = reply(
                &mut conn,
                Err((varlink::ERROR_INVALID_PARAMETER, e.to_string())),
            );
            return;
        }
    };
    let _ = params;
    shared.attach.run(input, out, shared);
}

// Attach implementation lives in the same module so it can share `AttachState`.
impl AttachState {
    fn run(
        self: &Arc<Self>,
        input: BufReader<UnixStream>,
        out: UnixStream,
        shared: &Arc<FakeState>,
    ) {
        let mut conn = match out.try_clone() {
            Ok(c) => c,
            Err(_) => return,
        };
        let sink = Arc::new(Mutex::new(out));
        {
            let mut st = self.state.lock().unwrap();
            if !st.enabled {
                let _ = reply(
                    &mut conn,
                    Err((
                        ERROR_CONFLICT,
                        "the workload has neither a terminal nor an open stdin".into(),
                    )),
                );
                return;
            }
            if st.sink.is_some() {
                let _ = reply(
                    &mut conn,
                    Err((ERROR_CONFLICT, "the workload is already attached".into())),
                );
                return;
            }
            if reply(&mut conn, Ok(serde_json::json!({}))).is_err() {
                return;
            }
            for (channel, data) in std::mem::take(&mut st.backlog) {
                let _ = frame::write_chunks(&mut *sink.lock().unwrap(), channel, &data);
            }
            st.backlog_len = 0;
            if let Some(status) = st.status.clone() {
                let _ = frame::write_frame(
                    &mut *sink.lock().unwrap(),
                    &Frame::new(frame::CHANNEL_STATUS, serde_json::to_vec(&status).unwrap()),
                );
                return;
            }
            st.sink = Some(sink.clone());
        }
        // Pump input frames until EOF: stdin, resize (no PTY) and signals.
        let mut input = input;
        while let Ok(Some(frame)) = frame::read_frame(&mut input) {
            match frame.channel {
                frame::CHANNEL_STDIN => {
                    if let Some(tx) = self.state.lock().unwrap().stdin.clone() {
                        let _ = tx.send(frame.payload);
                    }
                }
                frame::CHANNEL_SIGNAL => {
                    if let Ok(p) = serde_json::from_slice::<SignalParams>(&frame.payload)
                        && let Some(pid) = shared.inner.lock().unwrap().workload_pid
                    {
                        unsafe { libc::kill(pid as i32, p.signal) };
                    }
                }
                _ => {}
            }
        }
        self.state.lock().unwrap().sink = None;
    }

    fn finish(self: &Arc<Self>, status: clankerd_proto::guest::ExecStatus) {
        let (done, readers) = {
            let mut st = self.state.lock().unwrap();
            if !st.enabled {
                return;
            }
            (st.done.take(), st.readers)
        };
        if let Some(done) = done {
            let deadline = std::time::Instant::now() + DRAIN_GRACE;
            for _ in 0..readers {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                if done.recv_timeout(left).is_err() {
                    break;
                }
            }
        }
        let sink = {
            let mut st = self.state.lock().unwrap();
            st.status = Some(status.clone());
            st.sink.clone()
        };
        if let Some(sink) = sink
            && let Ok(mut guard) = sink.lock()
        {
            let _ = frame::write_frame(
                &mut *guard,
                &Frame::new(frame::CHANNEL_STATUS, serde_json::to_vec(&status).unwrap()),
            );
        }
    }

    fn output(self: &Arc<Self>, channel: u8, data: &[u8]) {
        let mut st = self.state.lock().unwrap();
        match st.sink.clone() {
            Some(sink) => {
                if let Ok(mut guard) = sink.lock() {
                    let _ = frame::write_chunks(&mut *guard, channel, data);
                }
            }
            None => {
                st.backlog_len += data.len();
                st.backlog.push_back((channel, data.to_vec()));
                while st.backlog_len > BACKLOG_LIMIT {
                    match st.backlog.pop_front() {
                        Some((_, old)) => st.backlog_len -= old.len(),
                        None => break,
                    }
                }
            }
        }
    }
}
