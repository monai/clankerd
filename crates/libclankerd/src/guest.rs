//! Host-side client for the guest's `io.clankerd.Guest` varlink interface.

use std::io::{BufReader, Read, Write};

mod deadline;
use deadline::DeadlineStream;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Instant;

use clankerd_proto::guest::{
    ERROR_CONFLICT, ERROR_INVALID_PARAMETER, ERROR_NO_SUCH_EXEC, Event, METHOD_EVENTS,
};
use clankerd_proto::varlink::{self, Call, Reply};
use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result};

/// A live `Events` stream.
pub(crate) struct EventStream {
    reader: BufReader<UnixStream>,
}

pub(crate) enum Next {
    Event(Event),
    Closed,
    TimedOut,
}

impl EventStream {
    /// Connects to the guest socket and subscribes to events.
    pub fn connect(socket: &Path) -> std::io::Result<Self> {
        let mut conn = UnixStream::connect(socket)?;
        varlink::write(
            &mut conn,
            &Call {
                method: METHOD_EVENTS.into(),
                parameters: serde_json::Value::Null,
                more: true,
                upgrade: false,
            },
        )?;
        Ok(EventStream {
            reader: BufReader::new(conn),
        })
    }

    pub fn next(&mut self, deadline: Option<Instant>) -> Result<Next> {
        let timeout = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
        if timeout == Some(std::time::Duration::ZERO) {
            return Ok(Next::TimedOut);
        }
        self.reader.get_ref().set_read_timeout(timeout)?;
        match varlink::read::<Reply, _>(&mut self.reader) {
            Ok(Some(reply)) => Ok(Next::Event(serde_json::from_value(reply_result(reply)?)?)),
            Ok(None) => Ok(Next::Closed),
            Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => Ok(Next::Closed),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Ok(Next::TimedOut)
            }
            Err(error) => Err(error.into()),
        }
    }
}

/// Sends one call and returns the reply's parameters; guest errors map to [`Error`].
pub(crate) fn call(
    socket: &Path,
    method: &str,
    params: &impl Serialize,
    deadline: Option<Instant>,
) -> Result<Value> {
    match deadline {
        Some(deadline) => Ok(exchange(
            DeadlineStream::connect(socket, deadline)?,
            method,
            params,
            false,
        )?
        .0),
        None => Ok(send(socket, method, params, false)?.0),
    }
}

/// Sends a call with `upgrade`. On success the returned reader carries the raw
/// framed stream (it may already hold buffered frames); the write half is
/// reachable through `get_ref`.
pub(crate) fn upgrade(
    socket: &Path,
    method: &str,
    params: &impl Serialize,
) -> Result<BufReader<UnixStream>> {
    Ok(send(socket, method, params, true)?.1)
}

fn send(
    socket: &Path,
    method: &str,
    params: &impl Serialize,
    upgrade: bool,
) -> Result<(Value, BufReader<UnixStream>)> {
    let conn = UnixStream::connect(socket)
        .map_err(|e| Error::unavailable(format!("cannot reach the guest: {e}")))?;
    exchange(conn, method, params, upgrade)
}

fn exchange<S: Read + Write>(
    mut conn: S,
    method: &str,
    params: &impl Serialize,
    upgrade: bool,
) -> Result<(Value, BufReader<S>)> {
    varlink::write(
        &mut conn,
        &Call {
            method: method.into(),
            parameters: serde_json::to_value(params)?,
            more: false,
            upgrade,
        },
    )?;
    let mut reader = BufReader::new(conn);
    let reply: Reply = varlink::read(&mut reader)?
        .ok_or_else(|| Error::unavailable("the guest closed the connection"))?;
    Ok((reply_result(reply)?, reader))
}

pub(crate) fn reply_result(reply: Reply) -> Result<Value> {
    use crate::ErrorKind;
    use clankerd_proto::tunnel::{ERROR_NO_SUCH_LISTENER, ERROR_NOT_ALLOWED};

    let Some(name) = reply.error else {
        return Ok(reply.parameters);
    };
    let kind = match name.as_str() {
        varlink::ERROR_METHOD_NOT_FOUND
        | varlink::ERROR_INVALID_PARAMETER
        | ERROR_INVALID_PARAMETER
        | "io.clankerd.Forwarding.InvalidParameter" => ErrorKind::InvalidParameter,
        ERROR_NO_SUCH_EXEC | ERROR_NO_SUCH_LISTENER | "io.clankerd.Forwarding.NotFound" => {
            ErrorKind::NotFound
        }
        ERROR_CONFLICT | ERROR_NOT_ALLOWED | "io.clankerd.Forwarding.Conflict" => {
            ErrorKind::Conflict
        }
        "io.clankerd.Forwarding.Unavailable" => ErrorKind::Unavailable,
        _ => ErrorKind::System,
    };
    let message = match reply.parameters["message"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        Some(detail) => format!("{name}: {detail}"),
        None => name,
    };
    Err(Error::new(kind, message))
}
