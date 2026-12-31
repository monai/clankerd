//! Internal: not supported. The fake guest daemon.
//!
//! Process groups: the workload and every exec run in their own group. The
//! daemon writes each group id to a watcher process (this program run with
//! `kill-groups`, in a group of its own). The watcher kills every recorded
//! group when its input ends, which happens when the daemon ends for any
//! reason: power-off after a graceful stop, or `SIGKILL` from `machine kill`.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use clankerd_proto::frame::{self, Frame};
use clankerd_proto::guest::{
    AttachParams, ERROR_CONFLICT, ERROR_INVALID_PARAMETER, ERROR_NO_SUCH_EXEC, Event, ExecCreated,
    ExecRef, ExecSpec, ExecState, ExecStatus, ExitAcknowledgment, ExitObserver,
    METHOD_ACKNOWLEDGE_EXIT, METHOD_ATTACH, METHOD_EVENTS, METHOD_EXEC_CREATE, METHOD_EXEC_INSPECT,
    METHOD_EXEC_KILL, METHOD_EXEC_RESIZE, METHOD_EXEC_START, METHOD_KILL, METHOD_LAUNCH_WORKLOAD,
    METHOD_MOUNTS_PREPARED, METHOD_NETWORK_STATUS, METHOD_SET_CLOCK, METHOD_SHUTDOWN,
    METHOD_STARTUP_COMPLETE, METHOD_WORKLOAD_STATE, NetworkStatus, ResizeParams, ShutdownParams,
    SignalParams, Workload, WorkloadState,
};
use clankerd_proto::rootdisk::{
    METHOD_FINISH_POPULATION, METHOD_POPULATE_DISK, PopulateDisk, TarStreamReader,
};
use clankerd_proto::tunnel_server::{self, Dial, Tunnels};
use clankerd_proto::varlink::{self, Call, Reply};
use serde_json::Value;

const LISTEN_FD: i32 = 3;
const DEFAULT_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
const KILL_GROUPS: &str = "kill-groups";
const BACKLOG_LIMIT: usize = 256 * 1024;
const DRAIN_GRACE: Duration = Duration::from_secs(2);
const EXIT_RECORD_LIMIT: Duration = Duration::from_secs(5);

struct Inner {
    launched: bool,
    workload_pid: Option<u32>,
    exit_code: Option<i32>,
    shutdown_requested: bool,
    exit_recorded: bool,
}

struct FakeState {
    inner: Mutex<Inner>,
    cv: Condvar,
    attach: Arc<AttachState>,
    execs: ExecRegistry,
    groups: Groups,
    tunnels: Arc<Tunnels>,
    guest_root: PathBuf,
}

/// The write end of the watcher that kills the process groups.
struct Groups(Mutex<ChildStdin>);

impl Groups {
    fn start() -> std::io::Result<Self> {
        let mut watcher = Command::new(std::env::current_exe()?)
            .arg(KILL_GROUPS)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .process_group(0)
            .spawn()?;
        let input = watcher.stdin.take().expect("watcher stdin is piped");
        Ok(Groups(Mutex::new(input)))
    }

    fn record(&self, group: u32) {
        writeln!(self.0.lock().unwrap(), "{group}").expect("recording a process group");
    }
}

/// The watcher: collects group ids until the daemon is gone, then kills them.
fn kill_groups() -> std::io::Result<()> {
    let mut groups = Vec::new();
    for line in std::io::stdin().lock().lines() {
        groups.push(line?.parse::<i32>().map_err(std::io::Error::other)?);
    }
    for group in groups {
        unsafe { libc::killpg(group, libc::SIGKILL) };
    }
    Ok(())
}

impl FakeState {
    fn workload_running(&self) -> bool {
        self.inner.lock().unwrap().workload_pid.is_some()
    }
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
    master: Option<Arc<OwnedFd>>,
    sink: Option<Arc<Mutex<UnixStream>>>,
    status: Option<ExecStatus>,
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

pub fn run() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == [KILL_GROUPS] {
        return kill_groups();
    }
    let mut config: Option<PathBuf> = None;
    let mut populate = false;
    let mut host_socket: Option<PathBuf> = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--config" => config = iter.next().map(PathBuf::from),
            "--populate" => populate = true,
            "--lenient-ownership" => {}
            "--host-socket" => host_socket = iter.next().map(PathBuf::from),
            "--guest-management-environment-root" => {
                iter.next();
            }
            other => return Err(std::io::Error::other(format!("unknown argument {other}"))),
        }
    }
    if std::env::var("LISTEN_FDS").ok().as_deref() != Some("1") {
        return Err(std::io::Error::other(
            "clankerd-internal-fake-guestd needs LISTEN_FDS=1 with a socket on fd 3",
        ));
    }
    if unsafe { libc::fcntl(LISTEN_FD, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let listener = unsafe { UnixListener::from_raw_fd(LISTEN_FD) };
    // The fake guest's filesystem is a directory next to its socket.
    let guest_root = listener
        .local_addr()?
        .as_pathname()
        .map(|socket| socket.with_extension("guest"))
        .ok_or_else(|| std::io::Error::other("the guest socket has no path"))?;
    if populate {
        return serve_population(listener);
    }
    let config = config.ok_or_else(|| std::io::Error::other("--config is required"))?;
    let workload: Workload = serde_json::from_slice(&std::fs::read(&config)?)?;
    let scratch_dir = config.with_file_name("scratch");
    let shared = Arc::new(FakeState {
        inner: Mutex::new(Inner {
            launched: false,
            workload_pid: None,
            exit_code: None,
            shutdown_requested: false,
            exit_recorded: false,
        }),
        cv: Condvar::new(),
        attach: Arc::default(),
        execs: ExecRegistry::new(scratch_dir.clone(), workload.env.clone()),
        groups: Groups::start()?,
        guest_root: guest_root.clone(),
        tunnels: Arc::new(Tunnels::new(
            host_socket.map(|path| -> Dial { Arc::new(move || UnixStream::connect(&path)) }),
            Box::new(move |path| guest_path(&guest_root, path)),
        )),
    });
    let server_shared = shared.clone();
    std::thread::spawn(move || serve_connections(listener, server_shared));
    std::fs::create_dir_all(&scratch_dir)?;
    let child = spawn_workload(&workload, &scratch_dir, &shared.attach);
    {
        let mut g = shared.inner.lock().unwrap();
        g.launched = true;
        if let Ok(child) = &child {
            shared.groups.record(child.id());
            g.workload_pid = Some(child.id());
        }
    }
    shared.cv.notify_all();
    supervise(child, shared);
    Ok(())
}

fn serve_population(listener: UnixListener) -> std::io::Result<()> {
    for conn in listener.incoming() {
        let mut out = conn?;
        let mut input = BufReader::new(out.try_clone()?);
        let Ok(Some(call)) = varlink::read::<Call, _>(&mut input) else {
            continue;
        };
        match call.method.as_str() {
            METHOD_EVENTS => {
                let ready = Reply {
                    parameters: serde_json::to_value(&Event::Ready).unwrap(),
                    continues: true,
                    error: None,
                };
                let _ = varlink::write(&mut out, &ready);
            }
            METHOD_POPULATE_DISK => {
                let result = params::<PopulateDisk>(&call).and_then(|p| {
                    crate::populate::populate(
                        Path::new(&p.device),
                        TarStreamReader::new(&mut input),
                    )
                    .map(|summary| serde_json::to_value(summary).unwrap())
                    .map_err(|e| (clankerd_proto::rootdisk::ERROR_FAILED, e.to_string()))
                });
                let _ = reply(&mut out, result);
            }
            METHOD_FINISH_POPULATION => return Ok(()),
            _ => {
                let _ = reply(
                    &mut out,
                    Err((varlink::ERROR_METHOD_NOT_FOUND, String::new())),
                );
            }
        }
    }
    Ok(())
}

fn serve_connections(listener: UnixListener, shared: Arc<FakeState>) {
    for conn in listener.incoming() {
        let Ok(conn) = conn else { continue };
        let shared = shared.clone();
        std::thread::spawn(move || serve(conn, shared));
    }
}

fn spawn_workload(w: &Workload, scratch: &Path, attach: &Arc<AttachState>) -> Result<Child, i32> {
    let Some((prog, rest)) = w.argv.split_first() else {
        eprintln!("clankerd-internal-fake-guestd: no command to run");
        return Err(127);
    };
    let mut cmd = Command::new(prog);
    cmd.args(rest)
        .current_dir(scratch)
        .env_clear()
        .env("PATH", DEFAULT_PATH);
    for kv in &w.env {
        if let Some((k, v)) = kv.split_once('=') {
            cmd.env(k, v);
        }
    }
    let WorkloadIo {
        child,
        stdin,
        outputs,
        master,
    } = spawn_stdio(cmd, w).map_err(|e| {
        eprintln!("clankerd-internal-fake-guestd: cannot run {prog}: {e}");
        if e.kind() == std::io::ErrorKind::NotFound {
            127
        } else {
            126
        }
    })?;
    let attach_wanted = w.tty || w.open_stdin || w.expect_attach;
    let (done_tx, done_rx) = mpsc::channel();
    if attach_wanted {
        let mut st = attach.state.lock().unwrap();
        st.enabled = true;
        st.readers = outputs.len();
        st.done = Some(done_rx);
        st.master = master;
        st.stdin = stdin.map(|f| spawn_stdin_writer(f, w.tty));
    }
    // Reader threads tee output to the console and, when an attach is
    // expected, to the backlog / attached sink. This also keeps a
    // pipe-filling workload from blocking.
    for (channel, file) in outputs {
        let this = attach_wanted.then(|| attach.clone());
        let done = done_tx.clone();
        std::thread::spawn(move || {
            read_output(file, channel, this);
            let _ = done.send(());
        });
    }
    Ok(child)
}

/// A spawned workload and the host ends of its stdio.
struct WorkloadIo {
    child: Child,
    stdin: Option<File>,
    outputs: Vec<(u8, File)>,
    master: Option<Arc<OwnedFd>>,
}

/// Spawns on a PTY or pipes, in a process group of its own. Takes the command
/// by value so that its copies of the PTY slave close on return.
fn spawn_stdio(mut cmd: Command, w: &Workload) -> std::io::Result<WorkloadIo> {
    if w.tty {
        let (master, slave) = open_pty(None)?;
        cmd.stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn()?;
        let stdin = if w.open_stdin {
            Some(File::from(master.try_clone()?))
        } else {
            None
        };
        let output = File::from(master.try_clone()?);
        Ok(WorkloadIo {
            child,
            stdin,
            outputs: vec![(frame::CHANNEL_STDOUT, output)],
            master: Some(Arc::new(master)),
        })
    } else {
        cmd.stdin(if w.open_stdin {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
        let mut child = cmd.spawn()?;
        let stdin = child.stdin.take().map(|p| File::from(OwnedFd::from(p)));
        let out = File::from(OwnedFd::from(child.stdout.take().unwrap()));
        let err = File::from(OwnedFd::from(child.stderr.take().unwrap()));
        Ok(WorkloadIo {
            child,
            stdin,
            outputs: vec![(frame::CHANNEL_STDOUT, out), (frame::CHANNEL_STDERR, err)],
            master: None,
        })
    }
}

fn read_output(mut reader: File, channel: u8, attach: Option<Arc<AttachState>>) {
    let mut buf = vec![0u8; 32 * 1024];
    while let Ok(n) = reader.read(&mut buf) {
        if n == 0 {
            break;
        }
        if channel == frame::CHANNEL_STDERR {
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

/// The exit status in the guest's terms: Linux signal numbers and `128+n`.
fn exit_status(waited: std::io::Result<ExitStatus>) -> ExecStatus {
    match waited {
        Ok(s) => {
            let signal = s.signal().map(guest_signal);
            ExecStatus {
                exit_code: s.code().unwrap_or_else(|| 128 + signal.unwrap_or(0)),
                signal,
            }
        }
        Err(_) => ExecStatus {
            exit_code: 255,
            signal: None,
        },
    }
}

fn supervise(child: Result<Child, i32>, shared: Arc<FakeState>) {
    let status = match child {
        Ok(mut c) => exit_status(c.wait()),
        Err(code) => ExecStatus {
            exit_code: code,
            signal: None,
        },
    };
    let code = status.exit_code;
    {
        let mut g = shared.inner.lock().unwrap();
        g.exit_code = Some(code);
        g.workload_pid = None;
    }
    shared.attach.finish(status);
    shared.cv.notify_all();
    let mut g = shared.inner.lock().unwrap();
    while !g.shutdown_requested {
        g = shared.cv.wait(g).unwrap();
    }
    // Like the real guestd, power off only once the host has recorded the exit.
    let deadline = std::time::Instant::now() + EXIT_RECORD_LIMIT;
    let mut status = 0;
    while !g.exit_recorded {
        let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) else {
            eprintln!("clankerd-internal-fake-guestd: the host did not record the exit");
            status = 1;
            break;
        };
        g = shared.cv.wait_timeout(g, left).unwrap().0;
    }
    drop(g);
    let _ = std::fs::remove_dir_all(&shared.guest_root);
    std::process::exit(status);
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
            let _ = reply(&mut out, Ok(serde_json::json!({})));
        }
        METHOD_ACKNOWLEDGE_EXIT => match params::<ExitAcknowledgment>(&call) {
            Ok(ack) => {
                let exit_code = shared.inner.lock().unwrap().exit_code;
                if exit_code != Some(ack.exit_code) {
                    let _ = reply(
                        &mut out,
                        Err((
                            ERROR_CONFLICT,
                            "exit code is not available or does not match".into(),
                        )),
                    );
                } else {
                    let _ = reply(&mut out, Ok(serde_json::json!({})));
                    if matches!(ack.observer, ExitObserver::Recorded) {
                        shared.inner.lock().unwrap().exit_recorded = true;
                        shared.cv.notify_all();
                    }
                }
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
                shared.inner.lock().unwrap().shutdown_requested = true;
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
        METHOD_EXEC_START => exec_start(input, out, call.parameters, &shared),
        METHOD_EXEC_CREATE | METHOD_EXEC_RESIZE | METHOD_EXEC_KILL | METHOD_EXEC_INSPECT => {
            let _ = reply(&mut out, exec_call(&call, &shared));
        }
        METHOD_ATTACH => attach(input, out, call.parameters, &shared),
        method if tunnel_server::handles(method) => shared.tunnels.handle(call, input, out),
        _ => {
            let _ = reply(
                &mut out,
                Err((varlink::ERROR_METHOD_NOT_FOUND, String::new())),
            );
        }
    }
}

fn guest_path(root: &Path, path: &Path) -> std::io::Result<PathBuf> {
    let relative = path
        .strip_prefix("/")
        .map_err(|_| std::io::Error::other("guest paths are absolute"))?;
    Ok(root.join(relative))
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
        if unsafe { libc::kill(pid as i32, host_signal(signal)) } < 0 {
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
    shared.attach.run(params, input, out, shared);
}

// Attach implementation lives in the same module so it can share `AttachState`.
impl AttachState {
    fn run(
        self: &Arc<Self>,
        params: AttachParams,
        input: BufReader<UnixStream>,
        out: UnixStream,
        shared: &Arc<FakeState>,
    ) {
        let mut conn = match out.try_clone() {
            Ok(c) => c,
            Err(_) => return,
        };
        let sink = Arc::new(Mutex::new(out));
        let (stdin, master) = {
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
            if let (Some(size), Some(master)) = (&params.size, &st.master) {
                set_winsize(master.as_raw_fd(), size.rows, size.cols);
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
            (st.stdin.take(), st.master.clone())
        };
        let stdin = pump_input(
            input,
            |rows, cols| {
                if let Some(master) = &master {
                    set_winsize(master.as_raw_fd(), rows, cols);
                }
            },
            |signal| {
                if let Some(pid) = shared.inner.lock().unwrap().workload_pid {
                    unsafe { libc::kill(pid as i32, host_signal(signal)) };
                }
            },
            stdin,
        );
        let mut st = self.state.lock().unwrap();
        st.sink = None;
        st.stdin = stdin;
    }

    fn finish(self: &Arc<Self>, status: ExecStatus) {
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

// Exec: the guest protocol's ExecCreate/ExecStart/ExecResize/ExecKill/
// ExecInspect, running host processes in the scratch directory. The
// protocol's signal numbers are Linux ABI numbers; `host_signal` translates
// them for the host (on Linux this is the identity).

type Failure = (&'static str, String);

/// Translates a Linux guest ABI signal number to a host signal number.
#[cfg(target_os = "macos")]
fn host_signal(signal: i32) -> i32 {
    match signal {
        7 => libc::SIGBUS,
        10 => libc::SIGUSR1,
        12 => libc::SIGUSR2,
        17 => libc::SIGCHLD,
        18 => libc::SIGCONT,
        19 => libc::SIGSTOP,
        20 => libc::SIGTSTP,
        23 => libc::SIGURG,
        29 => libc::SIGIO,
        31 => libc::SIGSYS,
        other => other,
    }
}

#[cfg(not(target_os = "macos"))]
fn host_signal(signal: i32) -> i32 {
    signal
}

/// The inverse of [`host_signal`].
#[cfg(target_os = "macos")]
fn guest_signal(signal: i32) -> i32 {
    match signal {
        libc::SIGBUS => 7,
        libc::SIGUSR1 => 10,
        libc::SIGUSR2 => 12,
        libc::SIGCHLD => 17,
        libc::SIGCONT => 18,
        libc::SIGSTOP => 19,
        libc::SIGTSTP => 20,
        libc::SIGURG => 23,
        libc::SIGIO => 29,
        libc::SIGSYS => 31,
        other => other,
    }
}

#[cfg(not(target_os = "macos"))]
fn guest_signal(signal: i32) -> i32 {
    signal
}

struct ExecRegistry {
    scratch: PathBuf,
    base_env: Vec<String>,
    sessions: Mutex<HashMap<String, Arc<ExecSession>>>,
}

struct ExecSession {
    spec: ExecSpec,
    state: Mutex<ExecSessionState>,
}

#[derive(Default)]
struct ExecSessionState {
    started: bool,
    pid: Option<i32>,
    exit: Option<ExecStatus>,
    master: Option<Arc<OwnedFd>>,
}

impl ExecRegistry {
    fn new(scratch: PathBuf, base_env: Vec<String>) -> Self {
        ExecRegistry {
            scratch,
            base_env,
            sessions: Mutex::new(HashMap::new()),
        }
    }

    fn get(&self, id: &str) -> Result<Arc<ExecSession>, Failure> {
        self.sessions
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or((ERROR_NO_SUCH_EXEC, format!("no such exec {id}")))
    }

    fn create(&self, spec: ExecSpec) -> Result<ExecCreated, Failure> {
        if spec.argv.is_empty() {
            return Err((ERROR_INVALID_PARAMETER, "exec needs a command".into()));
        }
        let id = new_id();
        self.sessions.lock().unwrap().insert(
            id.clone(),
            Arc::new(ExecSession {
                spec,
                state: Mutex::default(),
            }),
        );
        Ok(ExecCreated { id })
    }

    fn resize(&self, p: &ResizeParams) -> Result<(), Failure> {
        self.get(&p.id)?.resize(p.rows, p.cols)
    }

    fn kill(&self, p: &SignalParams) -> Result<(), Failure> {
        self.get(&p.id)?.kill(p.signal)
    }

    fn inspect(&self, r: &ExecRef) -> Result<ExecState, Failure> {
        let session = self.get(&r.id)?;
        let st = session.state.lock().unwrap();
        Ok(ExecState {
            running: st.pid.is_some() && st.exit.is_none(),
            exit_code: st.exit.as_ref().map(|e| e.exit_code),
            signal: st.exit.as_ref().and_then(|e| e.signal),
            pid: st.pid,
        })
    }

    fn claim(&self, id: &str) -> Result<ExecHandle, Failure> {
        let session = self.get(id)?;
        let mut st = session.state.lock().unwrap();
        if st.started {
            return Err((ERROR_CONFLICT, format!("exec {id} was already started")));
        }
        st.started = true;
        drop(st);
        Ok(ExecHandle {
            session,
            scratch: self.scratch.clone(),
            base_env: self.base_env.clone(),
        })
    }
}

fn new_id() -> String {
    let mut b = [0u8; 16];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .expect("reading /dev/urandom");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl ExecSession {
    fn resize(&self, rows: u16, cols: u16) -> Result<(), Failure> {
        let st = self.state.lock().unwrap();
        let Some(master) = &st.master else {
            return Err((ERROR_CONFLICT, "exec has no terminal".into()));
        };
        set_winsize(master.as_raw_fd(), rows, cols);
        Ok(())
    }

    /// Signals the process group (the exec is its own session leader).
    fn kill(&self, signal: i32) -> Result<(), Failure> {
        let st = self.state.lock().unwrap();
        match (st.pid, &st.exit) {
            (Some(pid), None) => {
                unsafe { libc::kill(-pid, host_signal(signal)) };
                Ok(())
            }
            _ => Err((ERROR_CONFLICT, "exec is not running".into())),
        }
    }
}

fn set_winsize(fd: i32, rows: u16, cols: u16) {
    let ws = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &ws) };
}

/// Serialises frame writes and drops anything sent after the stream was
/// closed, which keeps the status frame last.
struct ExecSink(Mutex<Option<UnixStream>>);

impl ExecSink {
    fn new(conn: UnixStream) -> Self {
        ExecSink(Mutex::new(Some(conn)))
    }

    fn send(&self, frame: &Frame) {
        let mut g = self.0.lock().unwrap();
        if let Some(conn) = g.as_mut()
            && frame::write_frame(conn, frame).is_err()
        {
            *g = None;
        }
    }

    fn output(&self, channel: u8, data: &[u8]) {
        for chunk in data.chunks(frame::MAX_PAYLOAD) {
            self.send(&Frame::new(channel, chunk));
        }
    }

    fn finish(&self, status: &ExecStatus) {
        self.send(&Frame::new(
            frame::CHANNEL_STATUS,
            serde_json::to_vec(status).unwrap(),
        ));
        if let Some(conn) = self.0.lock().unwrap().take() {
            let _ = conn.shutdown(std::net::Shutdown::Both);
        }
    }
}

struct ExecHandle {
    session: Arc<ExecSession>,
    scratch: PathBuf,
    base_env: Vec<String>,
}

struct Spawned {
    child: Child,
    stdin: Option<File>,
    outputs: Vec<(u8, File)>,
}

impl ExecHandle {
    fn run(self, input: BufReader<UnixStream>, mut out: UnixStream, groups: &Groups) {
        let Spawned {
            mut child,
            stdin,
            outputs,
        } = match self.spawn() {
            Ok(spawned) => spawned,
            Err((code, message)) => {
                let status = ExecStatus {
                    exit_code: code,
                    signal: None,
                };
                self.session.state.lock().unwrap().exit = Some(status.clone());
                if reply(&mut out, Ok(serde_json::json!({}))).is_ok() {
                    let sink = ExecSink::new(out);
                    sink.output(frame::CHANNEL_STDERR, format!("{message}\n").as_bytes());
                    sink.finish(&status);
                }
                return;
            }
        };
        groups.record(child.id());
        self.session.state.lock().unwrap().pid = Some(child.id() as i32);
        if reply(&mut out, Ok(serde_json::json!({}))).is_err() {
            let _ = self.session.kill(libc::SIGKILL);
        }
        let sink = Arc::new(ExecSink::new(out));

        let (done_tx, done_rx) = mpsc::channel::<()>();
        let readers = outputs.len();
        for (channel, mut file) in outputs {
            let (sink, done) = (sink.clone(), done_tx.clone());
            std::thread::spawn(move || {
                let mut buf = vec![0u8; 32 * 1024];
                while let Ok(n) = file.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    sink.output(channel, &buf[..n]);
                }
                let _ = done.send(());
            });
        }
        drop(done_tx);

        let stdin_tx = stdin.map(|f| spawn_stdin_writer(f, self.session.spec.tty));
        {
            let session = self.session.clone();
            std::thread::spawn(move || {
                pump_input(
                    input,
                    |rows, cols| {
                        let _ = session.resize(rows, cols);
                    },
                    |signal| {
                        let _ = session.kill(signal);
                    },
                    stdin_tx,
                );
                // The host hung up: end the exec like guestd does.
                let _ = session.kill(libc::SIGHUP);
            });
        }

        let status = exit_status(child.wait());
        let deadline = std::time::Instant::now() + DRAIN_GRACE;
        for _ in 0..readers {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if done_rx.recv_timeout(left).is_err() {
                break;
            }
        }
        {
            let mut st = self.session.state.lock().unwrap();
            st.exit = Some(status.clone());
            st.master = None;
        }
        sink.finish(&status);
    }

    fn spawn(&self) -> Result<Spawned, (i32, String)> {
        let spec = &self.session.spec;
        let Some((prog, rest)) = spec.argv.split_first() else {
            return Err((127, "exec needs a command".into()));
        };
        let mut cmd = Command::new(prog);
        cmd.args(rest).current_dir(if spec.working_dir.is_empty() {
            self.scratch.as_path()
        } else {
            Path::new(&spec.working_dir)
        });
        cmd.env_clear().env("PATH", DEFAULT_PATH);
        if spec.tty {
            cmd.env("TERM", "xterm");
        }
        for kv in self.base_env.iter().chain(&spec.env) {
            if let Some((k, v)) = kv.split_once('=') {
                cmd.env(k, v);
            }
        }
        let tty = spec.tty;
        unsafe {
            cmd.pre_exec(move || {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if tty && libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let fail = |e: std::io::Error| {
            let code = if e.kind() == std::io::ErrorKind::NotFound {
                127
            } else {
                126
            };
            (code, format!("cannot run {prog}: {e}"))
        };
        if spec.tty {
            let (master, slave) = open_pty(spec.size.as_ref().map(|s| (s.rows, s.cols)))
                .map_err(|e| (126, format!("opening pty: {e}")))?;
            let dup = |fd: &OwnedFd| fd.try_clone().map_err(|e| (126, e.to_string()));
            cmd.stdin(Stdio::from(dup(&slave)?))
                .stdout(Stdio::from(dup(&slave)?))
                .stderr(Stdio::from(slave));
            let read = File::from(dup(&master)?);
            let write = File::from(dup(&master)?);
            let child = cmd.spawn().map_err(fail)?;
            self.session.state.lock().unwrap().master = Some(Arc::new(master));
            Ok(Spawned {
                child,
                stdin: Some(write),
                outputs: vec![(frame::CHANNEL_STDOUT, read)],
            })
        } else {
            cmd.stdin(if spec.attach_stdin {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
            let mut child = cmd.spawn().map_err(fail)?;
            let stdin = child.stdin.take().map(|p| File::from(OwnedFd::from(p)));
            let out = File::from(OwnedFd::from(child.stdout.take().unwrap()));
            let err = File::from(OwnedFd::from(child.stderr.take().unwrap()));
            Ok(Spawned {
                child,
                stdin,
                outputs: vec![(frame::CHANNEL_STDOUT, out), (frame::CHANNEL_STDERR, err)],
            })
        }
    }
}

fn open_pty(size: Option<(u16, u16)>) -> std::io::Result<(OwnedFd, OwnedFd)> {
    let (mut m, mut s) = (-1, -1);
    let rc = unsafe {
        libc::openpty(
            &mut m,
            &mut s,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if rc < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(m), OwnedFd::from_raw_fd(s)) };
    for fd in [&master, &slave] {
        unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    if let Some((rows, cols)) = size {
        set_winsize(master.as_raw_fd(), rows, cols);
    }
    Ok((master, slave))
}

/// Writes queued stdin data on its own thread so a process that does not read
/// cannot stall resize and signal handling. Dropping the sender is EOF.
fn spawn_stdin_writer(mut file: File, tty: bool) -> Sender<Vec<u8>> {
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        for data in rx {
            if file.write_all(&data).is_err() {
                return;
            }
        }
        if tty {
            let _ = file.write_all(&[0x04]);
        }
    });
    tx
}

/// Handles frames from the host until the connection ends, then returns the
/// stdin sender if the host did not close it.
fn pump_input(
    mut input: BufReader<UnixStream>,
    resize: impl Fn(u16, u16),
    kill: impl Fn(i32),
    mut stdin: Option<Sender<Vec<u8>>>,
) -> Option<Sender<Vec<u8>>> {
    loop {
        match frame::read_frame(&mut input) {
            Ok(Some(f)) => match f.channel {
                frame::CHANNEL_STDIN => {
                    if let Some(tx) = &stdin {
                        let _ = tx.send(f.payload);
                    }
                }
                frame::CHANNEL_CLOSE if f.payload == [frame::CHANNEL_STDIN] => stdin = None,
                frame::CHANNEL_RESIZE => {
                    if let Ok(r) = serde_json::from_slice::<ResizeParams>(&f.payload) {
                        resize(r.rows, r.cols);
                    }
                }
                frame::CHANNEL_SIGNAL => {
                    if let Ok(s) = serde_json::from_slice::<SignalParams>(&f.payload) {
                        kill(s.signal);
                    }
                }
                _ => {}
            },
            Ok(None) | Err(_) => return stdin,
        }
    }
}

fn exec_call(call: &Call, shared: &FakeState) -> Result<Value, Failure> {
    match call.method.as_str() {
        METHOD_EXEC_CREATE => {
            let spec = params(call)?;
            if !shared.workload_running() {
                return Err((ERROR_CONFLICT, "the workload is not running".into()));
            }
            Ok(serde_json::to_value(shared.execs.create(spec)?).unwrap())
        }
        METHOD_EXEC_RESIZE => {
            shared.execs.resize(&params(call)?)?;
            Ok(serde_json::json!({}))
        }
        METHOD_EXEC_KILL => {
            shared.execs.kill(&params(call)?)?;
            Ok(serde_json::json!({}))
        }
        _ => Ok(serde_json::to_value(shared.execs.inspect(&params(call)?)?).unwrap()),
    }
}

fn exec_start(input: BufReader<UnixStream>, mut out: UnixStream, p: Value, shared: &FakeState) {
    let handle = serde_json::from_value::<ExecRef>(p)
        .map_err(|e| (varlink::ERROR_INVALID_PARAMETER, e.to_string()))
        .and_then(|r| {
            if !shared.workload_running() {
                return Err((ERROR_CONFLICT, "the workload is not running".into()));
            }
            shared.execs.claim(&r.id)
        });
    match handle {
        Err(e) => {
            let _ = reply(&mut out, Err(e));
        }
        Ok(handle) => handle.run(input, out, &shared.groups),
    }
}
