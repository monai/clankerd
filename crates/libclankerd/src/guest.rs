//! Host-side client for the guest's `io.clankerd.Guest` varlink interface.

use std::io::{BufReader, Read, Write};

mod deadline;
pub(crate) use deadline::DeadlineStream;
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
        match self.reader.get_ref().set_read_timeout(timeout) {
            Ok(()) => {}
            // macOS refuses options on a closed connection but still delivers its data.
            Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {}
            Err(error) => return Err(error.into()),
        }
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

// The helper accepts connections before guestd listens.
pub(crate) fn wait_mounts_prepared(
    socket: &Path,
    deadline: Instant,
    alive: &dyn Fn() -> Result<()>,
) -> Result<()> {
    let request = Call {
        method: clankerd_proto::guest::METHOD_MOUNTS_PREPARED.into(),
        parameters: Value::Null,
        more: false,
        upgrade: false,
    };
    loop {
        let response = (|| {
            let mut connection = DeadlineStream::connect(socket, deadline)?;
            varlink::write(&mut connection, &request)?;
            varlink::read::<Reply, _>(&mut BufReader::new(connection))
        })();
        match response {
            Ok(Some(reply)) => return reply_result(reply).map(|_| ()),
            Ok(None) => (),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound
                        | std::io::ErrorKind::ConnectionRefused
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::BrokenPipe
                ) => {}
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => break,
            Err(error) => return Err(error.into()),
        }
        alive()?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        std::thread::sleep(remaining.min(std::time::Duration::from_millis(20)));
    }
    alive()?;
    Err(Error::unavailable(
        "timed out waiting for guest mount preparation",
    ))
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

pub(crate) fn upgrade_before(
    socket: &Path,
    method: &str,
    params: &impl Serialize,
    deadline: Instant,
) -> Result<BufReader<DeadlineStream>> {
    Ok(exchange(
        DeadlineStream::connect(socket, deadline)?,
        method,
        params,
        true,
    )?
    .1)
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

fn reply_result(reply: Reply) -> Result<Value> {
    use crate::ErrorKind;

    crate::error::varlink_result(reply, |name| match name {
        ERROR_NO_SUCH_EXEC => ErrorKind::NotFound,
        ERROR_INVALID_PARAMETER => ErrorKind::InvalidParameter,
        ERROR_CONFLICT => ErrorKind::Conflict,
        _ => ErrorKind::System,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn an_event_sent_before_the_guest_closed_is_still_read() {
        let (host, mut guest) = UnixStream::pair().unwrap();
        let reply = serde_json::json!({"parameters": Event::Ready});
        varlink::write(&mut guest, &reply).unwrap();
        drop(guest);
        let mut stream = EventStream {
            reader: BufReader::new(host),
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        assert!(matches!(
            stream.next(Some(deadline)).unwrap(),
            Next::Event(_)
        ));
        assert!(matches!(stream.next(Some(deadline)).unwrap(), Next::Closed));
    }
}
