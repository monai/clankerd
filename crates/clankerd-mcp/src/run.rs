use crate::jobs::Output;
use clankerd_commands::{RunArgs, create};
use libclankerd::{Engine, Error};
use serde_json::{Map, Value, json};
use std::time::Duration;

const DEFAULT_TIMEOUT: u64 = 30;
const MAX_TIMEOUT: u64 = 300;

pub(crate) fn timeout_schema() -> Value {
    json!({
        "type":"integer",
        "minimum":1,
        "maximum":MAX_TIMEOUT,
        "default":DEFAULT_TIMEOUT,
        "description":"Limit foreground execution to this many seconds after the machine starts."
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
    let mut stdout = Output::default();
    let mut stderr = Output::default();
    let outcome = machine.start_and_capture(
        timeout.unwrap_or(Duration::from_secs(DEFAULT_TIMEOUT)),
        |bytes| stdout.append(bytes),
        |bytes| stderr.append(bytes),
    );
    let stop = if matches!(outcome, Ok(Some(_))) {
        machine.stop(Duration::from_secs(10))
    } else {
        Ok(())
    };
    machine.remove(true)?;
    stop?;
    let (state, exit_code, failed) = match outcome? {
        Some(status) => ("exited", Some(status.exit_code), status.exit_code != 0),
        None => ("timed_out", None, true),
    };
    Ok((
        json!({"state":state,"exit_code":exit_code,"stdout":stdout.view(0)?,"stderr":stderr.view(0)?}),
        failed,
    ))
}
