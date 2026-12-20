use crate::jobs::Output;
use clankerd_commands::{RunArgs, create};
use libclankerd::{Engine, Error, ExecOutput};
use serde_json::{Map, Value, json};
use std::io::Read;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const DEFAULT_TIMEOUT: u64 = 30;
const MAX_TIMEOUT: u64 = 300;

pub(crate) fn timeout_schema() -> Value {
    json!({
        "type":"integer",
        "minimum":1,
        "maximum":MAX_TIMEOUT,
        "default":DEFAULT_TIMEOUT,
        "description":"Maximum seconds to wait for the foreground workload after startup."
    })
}

pub(crate) fn take_timeout(args: &mut Map<String, Value>) -> Result<Option<Duration>, Error> {
    args.remove("timeout_seconds")
        .map(|value| {
            value
                .as_u64()
                .filter(|seconds| (1..=MAX_TIMEOUT).contains(seconds))
                .map(Duration::from_secs)
                .ok_or_else(|| {
                    Error::invalid_parameter(format!(
                        "timeout_seconds must be an integer from 1 to {MAX_TIMEOUT}"
                    ))
                })
        })
        .transpose()
}

pub(crate) fn run(
    engine: &Engine,
    args: RunArgs,
    timeout: Option<Duration>,
) -> Result<(Value, bool), Error> {
    if args.detach && timeout.is_some() {
        return Err(Error::invalid_parameter(
            "timeout_seconds requires a foreground run",
        ));
    }
    let machine = create(engine, args.create)?;
    if args.detach {
        machine.start()?;
        return Ok((json!({"id":machine.id(),"state":"started"}), false));
    }
    let mut streams = match machine.start_attached(None) {
        Ok(streams) => streams,
        Err(error) => {
            machine.remove(true)?;
            return Err(error);
        }
    };

    let (done, status) = mpsc::channel();
    let stdout = std::mem::replace(&mut streams.stdout, ExecOutput::empty());
    let stderr = std::mem::replace(&mut streams.stderr, ExecOutput::empty());
    let stdout = thread::spawn(move || read_output(stdout));
    let stderr = thread::spawn(move || read_output(stderr));
    let waiter = thread::spawn(move || {
        let _ = done.send(streams.wait());
    });
    let outcome = status.recv_timeout(timeout.unwrap_or(Duration::from_secs(DEFAULT_TIMEOUT)));
    let stop = if matches!(outcome, Ok(Ok(_))) {
        machine.stop(Duration::from_secs(10))
    } else {
        Ok(())
    };
    machine.remove(true)?;
    stop?;
    let stdout = join(stdout)??;
    let stderr = join(stderr)??;
    join(waiter)?;
    let (state, exit_code, failed) = match outcome {
        Ok(status) => {
            let code = status?.exit_code;
            ("exited", Some(code), code != 0)
        }
        Err(mpsc::RecvTimeoutError::Timeout) => ("timed_out", None, true),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            return Err(Error::system("workload waiter ended without a result"));
        }
    };
    Ok((
        json!({"state":state,"exit_code":exit_code,"stdout":stdout.view(0)?,"stderr":stderr.view(0)?}),
        failed,
    ))
}

fn read_output(mut stream: ExecOutput) -> Result<Output, Error> {
    let mut output = Output::default();
    let mut buffer = [0; 8192];
    loop {
        let count = stream.read(&mut buffer)?;
        if count == 0 {
            return Ok(output);
        }
        output.append(&buffer[..count]);
    }
}

fn join<T>(thread: thread::JoinHandle<T>) -> Result<T, Error> {
    thread
        .join()
        .map_err(|_| Error::system("workload reader failed"))
}
