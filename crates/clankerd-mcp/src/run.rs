use crate::{error_record, jobs::Output};
use clankerd_commands::{RunArgs, create, run_detached};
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
        "description":"Limit execution to this many seconds after startup. For foreground runs only."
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
    if args.detach {
        let target = args.create.name.clone();
        return Ok(match run_detached(engine, args.create) {
            Ok(id) => (json!({"target":target,"id":id,"state":"started"}), false),
            Err(error) => (
                json!({"target":target,"id":null,"error":error_record(&error)}),
                true,
            ),
        });
    }
    let machine = create(engine, args.create)?;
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
