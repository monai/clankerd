use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use clankerd_commands::{Command, MachineCommand, parse_command};
use libclankerd::{Engine, Error, ErrorKind, Exec, ExecConfig, ExecStatus, Result};
use serde::Deserialize;
use serde_json::{Value, json};

const DEFAULT_WAIT: u64 = 10;
const DEFAULT_TIMEOUT: u64 = 30;
const MAX_TIMEOUT: u64 = 3600;
const JOB_LIMIT: usize = 32;
const COMPLETED_TTL: Duration = Duration::from_secs(300);
const OUTPUT_LIMIT: usize = 64 * 1024;
const SIGNAL_BUDGET: Duration = Duration::from_secs(1);

pub fn exec_schema(mut base: Value) -> Value {
    base["properties"]["wait_seconds"] = json!({
        "type":"integer", "minimum":0, "maximum":MAX_TIMEOUT, "default":DEFAULT_WAIT,
        "description":"Wait up to this many seconds for completion. If a job ID is returned, pass it to machine_exec_result. Use 0 to return a job ID immediately."
    });
    base["properties"]["timeout_seconds"] = json!({
        "type":"integer", "minimum":1, "maximum":MAX_TIMEOUT, "default":DEFAULT_TIMEOUT,
        "description":"Stop the guest command after this many seconds."
    });
    base
}

pub fn result_schema() -> Value {
    json!({
        "type":"object", "additionalProperties": false, "required":["job_id"],
        "properties":{
            "job_id":{"type":"string"},
            "stdout_offset":{"type":"integer","minimum":0,"default":0},
            "stderr_offset":{"type":"integer","minimum":0,"default":0},
            "wait_seconds":{
                "type":"integer","minimum":0,"maximum":MAX_TIMEOUT,"default":0,
                "description":"Wait up to this many seconds for output or completion. Use 0 to poll."
            },
            "cancel":{"type":"boolean","default":false,"description":"Request cancellation of the guest process group."}
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Poll {
    job_id: String,
    #[serde(default)]
    stdout_offset: usize,
    #[serde(default)]
    stderr_offset: usize,
    #[serde(default)]
    wait_seconds: u64,
    #[serde(default)]
    cancel: bool,
}

#[derive(Default)]
pub(crate) struct Output {
    data: Vec<u8>,
    total: u64,
}

impl Output {
    pub(crate) fn append(&mut self, bytes: &[u8]) {
        self.total += bytes.len() as u64;
        let keep = bytes.len().min(OUTPUT_LIMIT - self.data.len());
        self.data.extend_from_slice(&bytes[..keep]);
    }

    pub(crate) fn view(&self, offset: usize) -> Result<Value> {
        let data = self.data.get(offset..).ok_or_else(|| {
            Error::invalid_parameter(format!(
                "output offset {offset} exceeds retained output length {}",
                self.data.len()
            ))
        })?;
        Ok(json!({
            "text": String::from_utf8_lossy(data),
            "base64": STANDARD.encode(data),
            "offset": offset,
            "next_offset": self.data.len(),
            "total_bytes": self.total,
            "truncated": self.total > self.data.len() as u64,
        }))
    }
}

enum State {
    Starting,
    CancelPending,
    Running(Exec),
    Cancelling,
    Finished { at: Instant, outcome: Outcome },
}

enum Outcome {
    Exited(ExecStatus),
    Cancelled(ExecStatus),
    TimedOut,
    Failed(Error),
}

struct Capture {
    state: State,
    stdout: Output,
    stderr: Output,
}

impl Capture {
    fn snapshot(&self, job_id: Option<&str>, stdout: usize, stderr: usize) -> Result<Value> {
        let (state, status, error) = match &self.state {
            State::Finished { outcome, .. } => match outcome {
                Outcome::Exited(status) => ("exited", Some(status), None),
                Outcome::Cancelled(status) => ("cancelled", Some(status), None),
                Outcome::TimedOut => ("timed_out", None, None),
                Outcome::Failed(error) => ("failed", None, Some(error.to_string())),
            },
            _ => ("running", None, None),
        };
        Ok(json!({
            "job_id": job_id,
            "state": state,
            "exit_code": status.map(|value| value.exit_code),
            "signal": status.and_then(|value| value.signal),
            "error": error,
            "stdout": self.stdout.view(stdout)?,
            "stderr": self.stderr.view(stderr)?,
        }))
    }

    fn cancel(&mut self, deadline: Instant) -> Result<()> {
        match &self.state {
            State::Starting => self.state = State::CancelPending,
            State::Running(exec) => match exec.kill_before(libc::SIGKILL, deadline) {
                Ok(()) => self.state = State::Cancelling,
                Err(error) if error.kind() == ErrorKind::Conflict => {}
                Err(error) => return Err(error),
            },
            _ => (),
        }
        Ok(())
    }
}

struct Job {
    id: String,
    capture: Arc<(Mutex<Capture>, Condvar)>,
    worker: std::thread::JoinHandle<()>,
}

#[derive(Default)]
pub struct Jobs {
    closed: bool,
    next_id: u64,
    jobs: VecDeque<Job>,
}

impl Jobs {
    pub fn exec(jobs: &Mutex<Self>, engine: &Engine, args: Value) -> Result<Value> {
        let started = Instant::now();
        let mut args = args
            .as_object()
            .cloned()
            .ok_or_else(|| Error::invalid_parameter("arguments must be an object"))?;
        let wait = seconds(args.remove("wait_seconds"), "wait_seconds", DEFAULT_WAIT, 0)?;
        let timeout = seconds(
            args.remove("timeout_seconds"),
            "timeout_seconds",
            DEFAULT_TIMEOUT,
            1,
        )?;
        if args.contains_key("interactive") || args.contains_key("tty") {
            return Err(Error::invalid_parameter(
                "machine_exec does not accept interactive or tty",
            ));
        }
        let Command::Machine(machine) =
            parse_command("machine", "exec", &args).map_err(Error::invalid_parameter)?
        else {
            unreachable!("machine exec command");
        };
        let MachineCommand::Exec(args) = *machine else {
            unreachable!("exec command");
        };
        let machine = engine.get(&args.machine)?;
        let config = ExecConfig {
            cmd: args.cmd,
            env: args.env,
            user: args.user.unwrap_or_default(),
            working_dir: args.workdir.unwrap_or_default(),
            ..Default::default()
        };

        let mut registry = jobs.lock().unwrap();
        if registry.closed {
            return Err(Error::unavailable("exec job connection closed"));
        }
        registry.prune();
        if registry.jobs.len() == JOB_LIMIT {
            let oldest_done = registry
                .jobs
                .iter()
                .position(|job| job.worker.is_finished())
                .ok_or_else(|| Error::conflict("too many active exec jobs"))?;
            registry.jobs.remove(oldest_done);
        }

        let capture = Arc::new((
            Mutex::new(Capture {
                state: State::Starting,
                stdout: Output::default(),
                stderr: Output::default(),
            }),
            Condvar::new(),
        ));
        let worker_capture = capture.clone();
        let deadline = started + timeout;
        let worker = std::thread::Builder::new().spawn(move || {
            let (capture, finished) = &*worker_capture;
            let load = || {
                let exec = machine.exec_create_before(config, deadline)?;
                let mut stream = match exec.start_capture(deadline) {
                    Ok(stream) => stream,
                    Err(error) => {
                        let _ = exec.kill_before(libc::SIGKILL, Instant::now() + SIGNAL_BUDGET);
                        return Err(error);
                    }
                };
                {
                    let mut capture = capture.lock().unwrap();
                    let pending = matches!(capture.state, State::CancelPending);
                    capture.state = State::Running(exec.clone());
                    if pending {
                        capture.cancel(Instant::now() + SIGNAL_BUDGET)?;
                    }
                }
                let result = stream.read(
                    |bytes| {
                        capture.lock().unwrap().stdout.append(bytes);
                        finished.notify_all();
                    },
                    |bytes| {
                        capture.lock().unwrap().stderr.append(bytes);
                        finished.notify_all();
                    },
                );
                if matches!(result, Ok(None)) {
                    match exec.kill_before(libc::SIGKILL, Instant::now() + SIGNAL_BUDGET) {
                        Ok(()) => (),
                        Err(error) if error.kind() == ErrorKind::Conflict => (),
                        Err(error) => return Err(error),
                    }
                }
                result
            };
            let result = load();
            let at = Instant::now();
            let mut capture = capture.lock().unwrap();
            let outcome = match result {
                Ok(Some(status)) if matches!(capture.state, State::Cancelling) => {
                    Outcome::Cancelled(status)
                }
                Ok(Some(status)) => Outcome::Exited(status),
                Ok(None) => Outcome::TimedOut,
                Err(_)
                    if at >= deadline
                        && matches!(capture.state, State::Starting | State::CancelPending) =>
                {
                    Outcome::TimedOut
                }
                Err(error) => Outcome::Failed(error),
            };
            capture.state = State::Finished { at, outcome };
            finished.notify_all();
        })?;

        registry.next_id += 1;
        let id = format!("{}-{}", std::process::id(), registry.next_id);
        registry.jobs.push_back(Job {
            id: id.clone(),
            capture: capture.clone(),
            worker,
        });
        drop(registry);

        let (state, finished) = &*capture;
        let state = state.lock().unwrap();
        if wait.is_zero() {
            return state.snapshot(Some(&id), 0, 0);
        }
        let (state, _) = finished
            .wait_timeout_while(
                state,
                (started + wait).saturating_duration_since(Instant::now()),
                |capture| !matches!(capture.state, State::Finished { .. }),
            )
            .unwrap();
        let result = match &state.state {
            State::Finished {
                outcome: Outcome::Failed(error),
                ..
            } => Err(error.clone()),
            State::Finished { .. } => state.snapshot(None, 0, 0),
            _ => return state.snapshot(Some(&id), 0, 0),
        };
        drop(state);
        jobs.lock().unwrap().jobs.retain(|job| job.id != id);
        result
    }

    pub fn result(jobs: &Mutex<Self>, args: Value) -> Result<Value> {
        let poll: Poll = serde_json::from_value(args)
            .map_err(|error| Error::invalid_parameter(error.to_string()))?;
        if poll.wait_seconds > MAX_TIMEOUT {
            return Err(Error::invalid_parameter(format!(
                "wait_seconds must be an integer from 0 to {MAX_TIMEOUT}"
            )));
        }
        let job = {
            let mut jobs = jobs.lock().unwrap();
            jobs.prune();
            jobs.jobs
                .iter()
                .find(|job| job.id == poll.job_id)
                .map(|job| job.capture.clone())
                .ok_or_else(|| Error::not_found(format!("no such exec job: {}", poll.job_id)))?
        };
        let (capture, updated) = &*job;
        let mut state = capture.lock().unwrap();
        let snapshot =
            state.snapshot(Some(&poll.job_id), poll.stdout_offset, poll.stderr_offset)?;
        if poll.cancel {
            state.cancel(Instant::now() + SIGNAL_BUDGET)?;
        }
        if poll.wait_seconds == 0 {
            return Ok(snapshot);
        }
        let stdout_total = state.stdout.total;
        let stderr_total = state.stderr.total;
        let (state, _) = updated
            .wait_timeout_while(state, Duration::from_secs(poll.wait_seconds), |state| {
                !matches!(state.state, State::Finished { .. })
                    && state.stdout.data.len() == poll.stdout_offset
                    && state.stderr.data.len() == poll.stderr_offset
                    && state.stdout.total == stdout_total
                    && state.stderr.total == stderr_total
            })
            .unwrap();
        state.snapshot(Some(&poll.job_id), poll.stdout_offset, poll.stderr_offset)
    }

    fn prune(&mut self) {
        self.jobs.retain(|job| {
            let capture = job.capture.0.lock().unwrap();
            !matches!(capture.state, State::Finished { at, .. } if at.elapsed() >= COMPLETED_TTL)
        });
    }

    pub fn close(&mut self) {
        self.closed = true;
        let deadline = Instant::now() + SIGNAL_BUDGET;
        for job in &self.jobs {
            let _ = job.capture.0.lock().unwrap().cancel(deadline);
        }
    }
}

fn seconds(value: Option<Value>, field: &str, default: u64, min: u64) -> Result<Duration> {
    let value = match value {
        Some(value) => value
            .as_u64()
            .filter(|n| (min..=MAX_TIMEOUT).contains(n))
            .ok_or_else(|| {
                Error::invalid_parameter(format!(
                    "{field} must be an integer from {min} to {MAX_TIMEOUT}"
                ))
            })?,
        None => default,
    };
    Ok(Duration::from_secs(value))
}
