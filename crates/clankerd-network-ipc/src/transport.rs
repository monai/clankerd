use crate::{
    Caller, Reply, Request, Response, Server, codec, ffi,
    xpc::{Object, Ref},
};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    ffi::CStr,
    io,
    os::fd::{AsFd, BorrowedFd},
};

const BODY_KEY: &CStr = c"body";
const PACKET_FD_KEY: &CStr = c"packet_fd";

pub struct Connection(Object);
unsafe impl Send for Connection {}
impl Connection {
    pub fn connect() -> io::Result<Self> {
        let connection = unsafe { Object::from_owned(ffi::clankerd_xpc_connect()) }?;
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
            "network daemon unavailable; install-network-helper first; restart VMs after daemon failure",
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
            shutdown,
        )
    }
}
extern "C" fn request(
    message: ffi::Raw,
    reply: ffi::Raw,
    uid: u32,
    pid: i32,
    connection: u64,
    context: ffi::Raw,
) -> bool {
    let server = unsafe { &*context.cast::<Server>() };
    let message = unsafe { Ref::from_raw(message) }.expect("libXPC supplied a null request");
    let reply = unsafe { Ref::from_raw(reply) }.expect("libXPC supplied a null reply");
    let outcome = read_message::<Request>(message)
        .map_err(|error| format!("invalid network IPC request: {error}"))
        .and_then(|request| {
            (server.request)(
                request,
                Caller {
                    uid,
                    pid,
                    connection,
                },
            )
        });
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
extern "C" fn disconnected(connection: u64, context: ffi::Raw) {
    let server = unsafe { &*context.cast::<Server>() };
    (server.disconnected)(connection);
}
extern "C" fn shutdown(context: ffi::Raw) {
    let server = unsafe { &*context.cast::<Server>() };
    (server.shutdown)();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(request: fn(Request, Caller) -> Result<Reply, String>) -> Server {
        Server {
            request,
            disconnected: |_| {},
            shutdown: || {},
        }
    }
    fn dispatch(message: &Object, server: &Server) -> Object {
        let reply = Object::dictionary().unwrap();
        assert!(request(
            message.as_raw(),
            reply.as_raw(),
            501,
            1234,
            7,
            (server as *const Server).cast_mut().cast()
        ));
        reply
    }

    #[test]
    fn malformed_requests_receive_a_complete_typed_error_reply() {
        let server = service(|_, _| panic!("malformed request reached domain handler"));
        let reply = dispatch(&Object::dictionary().unwrap(), &server);
        let result: Result<Response, String> = read_message(reply.borrow()).unwrap();
        assert!(
            result
                .unwrap_err()
                .starts_with("invalid network IPC request:")
        );
    }

    #[test]
    fn domain_errors_are_returned_to_the_client() {
        let message = Object::dictionary().unwrap();
        unsafe { write_message(message.borrow(), &Request::List {}, None) }.unwrap();
        let server = service(|_, caller| {
            assert_eq!((caller.uid, caller.pid, caller.connection), (501, 1234, 7));
            Err("network is already attached".into())
        });
        let reply = dispatch(&message, &server);
        let result: Result<Response, String> = read_message(reply.borrow()).unwrap();
        assert_eq!(result.unwrap_err(), "network is already attached");
    }
}
