use crate::{
    Handshake, PROTOCOL_VERSION, Reply, Request, Response, Server, caller, channel, codec, ffi,
    protocol_version_mismatch,
    xpc::{Object, Ref},
};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    collections::HashSet,
    ffi::CStr,
    io,
    os::fd::{AsFd, BorrowedFd},
    sync::Mutex,
};

const BODY_KEY: &CStr = c"body";
const PACKET_FD_KEY: &CStr = c"packet_fd";

pub struct Connection(Object);
unsafe impl Send for Connection {}
impl Connection {
    pub fn connect() -> io::Result<Self> {
        let connection = unsafe { Object::from_owned(ffi::clankerd_xpc_connect()) }?;
        let helper: Result<Handshake, String> =
            exchange(connection.as_raw(), &Handshake::current())?;
        let helper = helper.map_err(io::Error::other)?;
        if helper.protocol_version != PROTOCOL_VERSION {
            return Err(io::Error::other(protocol_version_mismatch(
                PROTOCOL_VERSION,
                helper.protocol_version,
            )));
        }
        Ok(Self(connection))
    }
    pub fn request(&self, request: &Request) -> io::Result<Reply> {
        let message = Object::dictionary()?;
        unsafe { write_message(message.borrow(), request, None) }?;
        let reply = unsafe {
            Object::from_owned(ffi::xpc_connection_send_message_with_reply_sync(
                self.0.as_raw(),
                message.as_raw(),
            ))
        }?;
        let result: Result<Response, String> = read_message(reply.borrow())?;
        Ok(Reply {
            response: result.map_err(io::Error::other)?,
            packet: reply.borrow().receive_fd(PACKET_FD_KEY)?,
        })
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        unsafe { ffi::xpc_connection_cancel(self.0.as_raw()) }
    }
}

fn exchange<T: Serialize + ?Sized, U: DeserializeOwned>(
    connection: ffi::Raw,
    body: &T,
) -> io::Result<U> {
    let message = Object::dictionary()?;
    unsafe { write_message(message.borrow(), body, None) }?;
    let reply = unsafe {
        Object::from_owned(ffi::xpc_connection_send_message_with_reply_sync(
            connection,
            message.as_raw(),
        ))
    }?;
    read_message(reply.borrow())
}

/// The dictionary must have no outstanding borrowed descendants while it is filled.
unsafe fn write_message<T: Serialize + ?Sized>(
    message: Ref<'_>,
    body: &T,
    packet: Option<BorrowedFd<'_>>,
) -> Result<(), codec::Error> {
    let body = codec::to_object(body)?;
    unsafe { message.set(BODY_KEY, &body) }?;
    if let Some(packet) = packet {
        unsafe { message.attach_fd(PACKET_FD_KEY, packet) }?;
    }
    Ok(())
}
fn read_message<T: DeserializeOwned>(message: Ref<'_>) -> io::Result<T> {
    if message.is(&raw const ffi::_xpc_type_error) {
        return Err(io::Error::new(
            io::ErrorKind::ConnectionAborted,
            format!(
                "network daemon did not answer (unavailable); run `sudo {} helper install` first; restart VMs after daemon failure",
                channel::CLI_PROGRAM
            ),
        ));
    }
    let body = message
        .get(BODY_KEY)?
        .ok_or_else(|| codec::Error("missing network IPC body".into()))?;
    Ok(codec::from_object(body)?)
}

pub fn serve(server: Server) -> ! {
    unsafe {
        ffi::clankerd_xpc_serve(
            (&server as *const Server).cast_mut().cast(),
            request,
            disconnected,
            peer,
        )
    }
}

static HELPER_TEAM_ID: std::sync::LazyLock<Option<String>> = std::sync::LazyLock::new(|| {
    let raw = unsafe { ffi::clankerd_own_team_id() };
    if raw.is_null() {
        None
    } else {
        // Lossy, never dropped: a non-UTF-8 Team ID must not read as
        // ad hoc (no Team ID) and weaken the check.
        unsafe { std::ffi::CString::from_raw(raw) }
            .to_string_lossy()
            .into_owned()
            .into()
    }
});
static WEAK_CHECK_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Called by the C listener before a new XPC connection is resumed, so a
// rejected peer gets no reply: the connection is cancelled instead.
extern "C" fn peer(
    pid: i64,
    identifier: *const std::ffi::c_char,
    team_id: *const std::ffi::c_char,
    _context: ffi::Raw,
) -> bool {
    // peer() returns only bool, so non-UTF-8 values cannot propagate:
    // they become a lossy string that matches no allowed identifier
    // (identifier) or no Team ID (team_id) -- fail-closed either way.
    let identifier = if identifier.is_null() {
        String::new()
    } else {
        unsafe { std::ffi::CStr::from_ptr(identifier) }
            .to_string_lossy()
            .into_owned()
    };
    let peer_team_id = if team_id.is_null() {
        None
    } else {
        Some(
            unsafe { std::ffi::CStr::from_ptr(team_id) }
                .to_string_lossy()
                .into_owned(),
        )
    };
    let peer_team_id = peer_team_id.as_deref();
    let helper_team_id = HELPER_TEAM_ID.as_deref();
    let allowed = caller::allowed_identifiers();
    let allowed_refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
    let accepted = caller::peer_accepted(helper_team_id, &allowed_refs, peer_team_id, &identifier);
    if accepted {
        if helper_team_id.is_none()
            && !WEAK_CHECK_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            eprintln!(
                "clankerd-network: weak caller check: helper has no Team ID, so only the signing identifier is checked"
            );
        }
    } else {
        eprintln!("clankerd-network: rejected peer pid {pid} identifier {identifier}");
    }
    accepted
}
static HANDSHAKED: std::sync::LazyLock<Mutex<HashSet<u64>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashSet::new()));
fn is_handshaked(connection: u64) -> bool {
    HANDSHAKED.lock().unwrap().contains(&connection)
}
fn mark_handshaked(connection: u64) {
    HANDSHAKED.lock().unwrap().insert(connection);
}
fn forget_handshaked(connection: u64) {
    HANDSHAKED.lock().unwrap().remove(&connection);
}

extern "C" fn request(
    message: ffi::Raw,
    reply: ffi::Raw,
    connection: u64,
    context: ffi::Raw,
) -> bool {
    let server = unsafe { &*context.cast::<Server>() };
    let message = unsafe { Ref::from_raw(message) }.expect("libXPC supplied a null request");
    let reply = unsafe { Ref::from_raw(reply) }.expect("libXPC supplied a null reply");
    if !is_handshaked(connection) {
        return handshake(message, reply, connection);
    }
    let outcome = read_message::<Request>(message)
        .map_err(|error| format!("invalid network IPC request: {error}"))
        .and_then(|request| (server.request)(request, connection));
    let (result, packet) = match outcome {
        Ok(reply) => (Ok(reply.response), reply.packet),
        Err(error) => (Err(error), None),
    };
    match unsafe { write_message(reply, &result, packet.as_ref().map(AsFd::as_fd)) } {
        Ok(()) => true,
        Err(error) => {
            eprintln!("cannot encode network reply: {error}");
            false
        }
    }
}
fn handshake(message: Ref<'_>, reply: Ref<'_>, connection: u64) -> bool {
    let outcome = read_message::<Handshake>(message)
        .map_err(|error| format!("invalid network IPC handshake: {error}"))
        .and_then(|handshake| match handshake.check() {
            Ok(()) => Ok(Handshake::current()),
            Err(error) => {
                eprintln!("clankerd-network: {error}");
                Err(error)
            }
        });
    if outcome.is_ok() {
        mark_handshaked(connection);
    }
    match unsafe { write_message(reply, &outcome, None) } {
        Ok(()) => true,
        Err(error) => {
            eprintln!("cannot encode network handshake reply: {error}");
            false
        }
    }
}

extern "C" fn disconnected(connection: u64, context: ffi::Raw) {
    forget_handshaked(connection);
    let server = unsafe { &*context.cast::<Server>() };
    (server.disconnected)(connection);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(request: fn(Request, u64) -> Result<Reply, String>) -> Server {
        Server {
            request,
            disconnected: |_| {},
        }
    }
    fn dispatch(message: &Object, server: &Server, connection: u64) -> Object {
        let reply = Object::dictionary().unwrap();
        assert!(request(
            message.as_raw(),
            reply.as_raw(),
            connection,
            (server as *const Server).cast_mut().cast()
        ));
        reply
    }
    fn dispatch_handshake(handshake: &Handshake, server: &Server, connection: u64) -> Object {
        let message = Object::dictionary().unwrap();
        unsafe { write_message(message.borrow(), handshake, None) }.unwrap();
        dispatch(&message, server, connection)
    }

    #[test]
    fn matching_handshake_precedes_requests() {
        let server = service(|_, connection| {
            assert_eq!(connection, 13);
            Ok(Reply {
                response: Response::default(),
                packet: None,
            })
        });
        let reply = dispatch_handshake(&Handshake::current(), &server, 13);
        let result: Result<Handshake, String> = read_message(reply.borrow()).unwrap();
        assert_eq!(result.unwrap(), Handshake::current());
        let message = Object::dictionary().unwrap();
        unsafe { write_message(message.borrow(), &Request::List {}, None) }.unwrap();
        let reply = dispatch(&message, &server, 13);
        let result: Result<Response, String> = read_message(reply.borrow()).unwrap();
        assert_eq!(result.unwrap(), Response::default());
    }

    #[test]
    fn mismatched_handshake_fails_before_any_request_is_decoded() {
        let server = service(|_, _| panic!("mismatched handshake reached domain handler"));
        let reply = dispatch_handshake(
            &Handshake {
                protocol_version: PROTOCOL_VERSION + 1,
            },
            &server,
            14,
        );
        let result: Result<Handshake, String> = read_message(reply.borrow()).unwrap();
        let error = result.unwrap_err();
        assert!(
            error.contains(&(PROTOCOL_VERSION + 1).to_string()),
            "{error}"
        );
        assert!(error.contains(&PROTOCOL_VERSION.to_string()), "{error}");
        assert!(
            error.contains(&format!(
                "sudo {} helper install",
                crate::channel::CLI_PROGRAM
            )),
            "{error}"
        );
    }

    #[test]
    fn malformed_requests_receive_a_complete_typed_error_reply() {
        let server = service(|_, _| panic!("malformed request reached domain handler"));
        dispatch_handshake(&Handshake::current(), &server, 11);
        let reply = dispatch(&Object::dictionary().unwrap(), &server, 11);
        let result: Result<Response, String> = read_message(reply.borrow()).unwrap();
        assert!(
            result
                .unwrap_err()
                .starts_with("invalid network IPC request:")
        );
    }

    #[test]
    fn domain_errors_are_returned_to_the_client() {
        dispatch_handshake(&Handshake::current(), &service(|_, _| unreachable!()), 12);
        let message = Object::dictionary().unwrap();
        unsafe { write_message(message.borrow(), &Request::List {}, None) }.unwrap();
        let server = service(|_, connection| {
            assert_eq!(connection, 12);
            Err("network is already attached".into())
        });
        let reply = dispatch(&message, &server, 12);
        let result: Result<Response, String> = read_message(reply.borrow()).unwrap();
        assert_eq!(result.unwrap_err(), "network is already attached");
    }
}
