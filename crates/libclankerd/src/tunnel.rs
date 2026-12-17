//! Unix socket relays over the network-independent management transport.

use std::io::BufReader;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use clankerd_proto::forwarding;
use clankerd_proto::tunnel::{
    Connect, ERROR_NOT_ALLOWED, Listen, Listening, METHOD_HOST_CONNECT, METHOD_LISTEN,
    METHOD_UNLISTEN, Target, Unlisten, pump,
};
use clankerd_proto::varlink::{self, Call, Reply};
use serde_json::Value;

use crate::config::SocketBinding;
use crate::error::{Error, Result};

const POLL: Duration = Duration::from_millis(20);

pub(crate) fn validate_socket_bindings(bindings: &[SocketBinding]) -> Result<()> {
    for s in bindings {
        if !s.guest_path.is_absolute() || !s.host_path.is_absolute() {
            return Err(Error::invalid_parameter(
                "socket binding paths must be absolute",
            ));
        }
    }
    Ok(())
}

/// A thread that accepts in a polling loop and can be stopped synchronously,
/// so the listener it owns is closed by the time `stop` returns.
pub(crate) struct Acceptor {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Acceptor {
    pub(crate) fn spawn(mut accept_once: impl FnMut() -> bool + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                if !accept_once() {
                    std::thread::sleep(POLL);
                }
            }
        });
        Acceptor {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Acceptor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Host endpoint the guest dials; only targets in `allowed` may be reached.
struct HostTunnelRelay {
    path: PathBuf,
    _acceptor: Acceptor,
}

type Allowed = Arc<Mutex<Vec<Target>>>;

impl HostTunnelRelay {
    fn start(path: PathBuf, allowed: Allowed) -> Result<Self> {
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)
            .map_err(|e| Error::system(format!("binding {}: {e}", path.display())))?;
        listener.set_nonblocking(true)?;
        let acceptor = Acceptor::spawn(move || match listener.accept() {
            Ok((conn, _)) => {
                let allowed = allowed.clone();
                std::thread::spawn(move || serve_guest(conn, allowed));
                true
            }
            Err(_) => false,
        });
        Ok(HostTunnelRelay {
            path,
            _acceptor: acceptor,
        })
    }
}

impl Drop for HostTunnelRelay {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn serve_guest(conn: UnixStream, allowed: Allowed) {
    if conn.set_nonblocking(false).is_err() {
        return;
    }
    let Ok(mut out) = conn.try_clone() else {
        return;
    };
    let mut input = BufReader::new(conn);
    let Ok(Some(call)) = varlink::read::<Call, _>(&mut input) else {
        return;
    };
    let fail = |out: &mut UnixStream, error: &str| {
        let _ = varlink::write(
            out,
            &Reply {
                parameters: Value::Null,
                continues: false,
                error: Some(error.into()),
            },
        );
    };
    if call.method != METHOD_HOST_CONNECT {
        return fail(&mut out, varlink::ERROR_METHOD_NOT_FOUND);
    }
    let Ok(Connect { target }) = serde_json::from_value(call.parameters) else {
        return fail(&mut out, varlink::ERROR_INVALID_PARAMETER);
    };
    if !allowed.lock().unwrap().contains(&target) {
        return fail(&mut out, ERROR_NOT_ALLOWED);
    }
    let ok = Reply {
        parameters: serde_json::json!({}),
        continues: false,
        error: None,
    };
    match target {
        Target::Unix { path } => match UnixStream::connect(path) {
            Ok(sock) if varlink::write(&mut out, &ok).is_ok() => pump(input, out, sock),
            _ => fail(&mut out, clankerd_proto::tunnel::ERROR_CONNECT_FAILED),
        },
    }
}

/// A listener inside the guest for a socket binding.
/// Dropping it closes the guest listener and revokes the host target.
pub struct GuestBinding {
    guest_socket: PathBuf,
    id: u64,
    connect: Target,
    allowed: Allowed,
    remote: Option<PathBuf>,
}

impl GuestBinding {
    /// Keeps the binding for the life of the guest instead of closing it on drop.
    pub(crate) fn detach(self) {
        let _ = std::mem::ManuallyDrop::new(self);
    }
}

impl Drop for GuestBinding {
    fn drop(&mut self) {
        if let Some(socket) = &self.remote {
            let _ = crate::forwarding::call(
                socket,
                forwarding::METHOD_REMOVE,
                serde_json::json!({"id": self.id}),
            );
            return;
        }
        let _ = crate::guest::call(
            &self.guest_socket,
            METHOD_UNLISTEN,
            &Unlisten { id: self.id },
            None,
        );
        revoke(&self.allowed, &self.connect);
    }
}

fn revoke(allowed: &Allowed, target: &Target) {
    let mut a = allowed.lock().unwrap();
    if let Some(i) = a.iter().position(|t| t == target) {
        a.remove(i);
    }
}

/// Tunnel resources of one running machine.
pub(crate) struct MachineTunnels {
    guest_socket: PathBuf,
    allowed: Allowed,
    _host_relay: Option<HostTunnelRelay>,
    control_socket: Option<PathBuf>,
}

impl MachineTunnels {
    pub fn start(guest_socket: PathBuf, host_socket: PathBuf) -> Result<Arc<Self>> {
        let allowed = Allowed::default();
        let host_relay = HostTunnelRelay::start(host_socket, allowed.clone())?;
        Ok(Arc::new(MachineTunnels {
            guest_socket,
            allowed,
            _host_relay: Some(host_relay),
            control_socket: None,
        }))
    }

    pub(crate) fn remote(socket: PathBuf) -> Result<Arc<Self>> {
        crate::forwarding::wait_ready(&socket)?;
        Ok(Arc::new(Self {
            guest_socket: PathBuf::new(),
            allowed: Allowed::default(),
            _host_relay: None,
            control_socket: Some(socket),
        }))
    }

    /// Sets up the configured guest listeners for socket bindings.
    /// Only done on a fresh boot: after a reattach the guest still has them.
    pub fn listen_configured(&self, bindings: &[SocketBinding]) -> Result<()> {
        for s in bindings {
            self.bind_socket(&s.guest_path, &s.host_path)?.detach();
        }
        Ok(())
    }

    pub fn bind_socket(&self, guest_path: &Path, host_path: &Path) -> Result<GuestBinding> {
        self.listen(
            Target::Unix {
                path: guest_path.to_owned(),
            },
            Target::Unix {
                path: host_path.to_owned(),
            },
        )
    }

    fn listen(&self, bind: Target, connect: Target) -> Result<GuestBinding> {
        if let Some(socket) = &self.control_socket {
            let reply = crate::forwarding::call(
                socket,
                forwarding::METHOD_LISTEN,
                serde_json::to_value(Listen {
                    bind,
                    connect: connect.clone(),
                })?,
            )?;
            return Ok(GuestBinding {
                guest_socket: PathBuf::new(),
                id: serde_json::from_value(reply)?,
                connect,
                allowed: self.allowed.clone(),
                remote: Some(socket.clone()),
            });
        }
        self.allowed.lock().unwrap().push(connect.clone());
        let reply = crate::guest::call(
            &self.guest_socket,
            METHOD_LISTEN,
            &Listen {
                bind,
                connect: connect.clone(),
            },
            None,
        );
        match reply.and_then(|v| {
            serde_json::from_value::<Listening>(v).map_err(|e| Error::system(e.to_string()))
        }) {
            Ok(Listening { id }) => Ok(GuestBinding {
                guest_socket: self.guest_socket.clone(),
                id,
                connect,
                allowed: self.allowed.clone(),
                remote: None,
            }),
            Err(e) => {
                revoke(&self.allowed, &connect);
                Err(e)
            }
        }
    }
}
