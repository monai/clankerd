//! Forwarding owned by the VM helper, with a host-only control socket for library callers.

use std::collections::HashMap;
use std::io::BufReader;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clankerd_proto::forwarding::{
    ERROR_CONFLICT, ERROR_INVALID_PARAMETER, ERROR_NOT_FOUND, ERROR_SYSTEM, ERROR_UNAVAILABLE,
    METHOD_LISTEN, METHOD_READY, METHOD_REMOVE,
};
use clankerd_proto::guest::Event;
use clankerd_proto::spawn::ForwardingConfig;
use clankerd_proto::tunnel::{Listen, Target};
use clankerd_proto::varlink::{self, Call, Reply};
use serde_json::{Value, json};

use crate::guest::{EventStream, Next};
use crate::tunnel::{Acceptor, GuestBinding, MachineTunnels, validate_host_config};
use crate::{Error, ErrorKind, HostConfig, Result};

struct ForwardingState {
    tunnels: Arc<MachineTunnels>,
    bindings: Mutex<HashMap<u64, GuestBinding>>,
    next_binding_id: AtomicU64,
    init_result: Mutex<Option<Result<()>>>,
}

/// Kept alive by clankerd-vmspawn for the entire VM lifetime.
pub struct ForwardingServer {
    _acceptor: Acceptor,
    path: PathBuf,
}

impl ForwardingServer {
    pub fn start(
        config: &ForwardingConfig,
        guest_socket: PathBuf,
        host_socket: PathBuf,
    ) -> Result<Self> {
        let host_config = HostConfig {
            socket_bindings: config.socket_bindings.clone(),
            ..Default::default()
        };
        validate_host_config(&host_config)?;
        let tunnels = MachineTunnels::start(guest_socket.clone(), host_socket)?;
        match std::fs::remove_file(&config.control_socket) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let listener = UnixListener::bind(&config.control_socket)?;
        std::fs::set_permissions(
            &config.control_socket,
            std::fs::Permissions::from_mode(0o600),
        )?;
        listener.set_nonblocking(true)?;
        let state = Arc::new(ForwardingState {
            tunnels,
            bindings: Mutex::default(),
            next_binding_id: AtomicU64::new(1),
            init_result: Mutex::new(None),
        });
        let initialization = state.clone();
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(120);
            let result = loop {
                if let Ok(mut stream) = EventStream::connect(&guest_socket) {
                    match stream.next(Some(Instant::now() + Duration::from_millis(250))) {
                        Ok(Next::Event(Event::Ready)) => {
                            drop(stream);
                            break initialization.tunnels.listen_configured(&host_config);
                        }
                        Err(error) => break Err(error),
                        _ => {}
                    }
                }
                if Instant::now() >= deadline {
                    break Err(Error::unavailable(
                        "guest did not become ready for forwarding",
                    ));
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            *initialization.init_result.lock().unwrap() = Some(result);
        });
        let acceptor = Acceptor::spawn(move || match listener.accept() {
            Ok((connection, _)) => {
                let state = state.clone();
                std::thread::spawn(move || serve(connection, &state));
                true
            }
            Err(_) => false,
        });
        Ok(Self {
            _acceptor: acceptor,
            path: config.control_socket.clone(),
        })
    }
}

impl Drop for ForwardingServer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn serve(mut connection: UnixStream, state: &ForwardingState) {
    if connection.set_nonblocking(false).is_err() {
        return;
    }
    let _ = connection.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(Some(request)) = varlink::read::<Call, _>(&mut BufReader::new(&mut connection)) else {
        return;
    };
    let result = dispatch(request, state);
    let reply = match result {
        Ok(parameters) => Reply {
            parameters,
            continues: false,
            error: None,
        },
        Err((name, message)) => Reply {
            parameters: json!({"message": message}),
            continues: false,
            error: Some(name),
        },
    };
    let _ = varlink::write(&mut connection, &reply);
}

fn dispatch(
    request: Call,
    state: &ForwardingState,
) -> std::result::Result<Value, (String, String)> {
    let invalid =
        |error: serde_json::Error| (varlink::ERROR_INVALID_PARAMETER.into(), error.to_string());
    let rejected = |error: Error| {
        let name = match error.kind() {
            ErrorKind::InvalidParameter => ERROR_INVALID_PARAMETER,
            ErrorKind::NotFound => ERROR_NOT_FOUND,
            ErrorKind::Conflict => ERROR_CONFLICT,
            ErrorKind::Unavailable => ERROR_UNAVAILABLE,
            ErrorKind::System => ERROR_SYSTEM,
        };
        (name.into(), error.message().to_owned())
    };

    match request.method.as_str() {
        METHOD_READY => match &*state.init_result.lock().unwrap() {
            None => Ok(json!(false)),
            Some(Ok(())) => Ok(json!(true)),
            Some(Err(error)) => Err(rejected(error.clone())),
        },
        METHOD_LISTEN => {
            let listen: Listen = serde_json::from_value(request.parameters).map_err(invalid)?;
            let Target::Unix { path: guest } = listen.bind;
            let Target::Unix { path: host } = listen.connect;
            if !guest.is_absolute() || !host.is_absolute() {
                return Err(rejected(Error::invalid_parameter(
                    "invalid forwarding listener",
                )));
            }
            let binding = state.tunnels.bind_socket(&guest, &host).map_err(rejected)?;
            let id = state.next_binding_id.fetch_add(1, Ordering::Relaxed);
            state.bindings.lock().unwrap().insert(id, binding);
            Ok(json!(id))
        }
        METHOD_REMOVE => {
            let id: u64 =
                serde_json::from_value(request.parameters["id"].clone()).map_err(invalid)?;
            let binding = state.bindings.lock().unwrap().remove(&id);
            drop(binding);
            Ok(json!({}))
        }
        _ => Err((
            varlink::ERROR_METHOD_NOT_FOUND.into(),
            "unknown forwarding method".into(),
        )),
    }
}

pub(crate) fn call(socket: &Path, method: &str, parameters: Value) -> Result<Value> {
    let mut connection = UnixStream::connect(socket)
        .map_err(|e| Error::unavailable(format!("forwarding helper {}: {e}", socket.display())))?;
    connection.set_read_timeout(Some(Duration::from_secs(10)))?;
    connection.set_write_timeout(Some(Duration::from_secs(10)))?;
    varlink::write(
        &mut connection,
        &Call {
            method: method.into(),
            parameters,
            more: false,
            upgrade: false,
        },
    )?;
    let reply: Reply = varlink::read(&mut BufReader::new(connection))?
        .ok_or_else(|| Error::unavailable("forwarding helper closed the connection"))?;
    crate::error::varlink_result(reply, |name| match name {
        ERROR_INVALID_PARAMETER => ErrorKind::InvalidParameter,
        ERROR_NOT_FOUND => ErrorKind::NotFound,
        ERROR_CONFLICT => ErrorKind::Conflict,
        ERROR_UNAVAILABLE => ErrorKind::Unavailable,
        _ => ErrorKind::System,
    })
}

pub(crate) fn wait_ready(socket: &Path) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if call(socket, METHOD_READY, json!({}))?.as_bool() == Some(true) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(Error::unavailable(
                "timed out waiting for forwarding initialization",
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
