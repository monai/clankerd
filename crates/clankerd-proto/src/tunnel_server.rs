//! The guest side of tunnels: Unix socket relays between the guest's
//! filesystem and the host. The guest daemons differ only in how they
//! resolve guest paths and reach the host.

use std::collections::HashMap;
use std::io::BufReader;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::tunnel::{
    Connect, Duplex, ERROR_CONNECT_FAILED, ERROR_LISTEN_FAILED, ERROR_NO_SUCH_LISTENER, Listen,
    Listening, METHOD_CONNECT, METHOD_HOST_CONNECT, METHOD_LISTEN, METHOD_UNLISTEN, Target,
    Unlisten, pump,
};
use crate::varlink::{self, Call, Reply};
use serde_json::{Value, json};

const POLL: Duration = Duration::from_millis(20);

pub struct Tunnels {
    host: Option<Dial>,
    resolve: Resolve,
    next_id: AtomicU64,
    listeners: Mutex<HashMap<u64, ListenerHandle>>,
}

struct ListenerHandle {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

pub fn handles(method: &str) -> bool {
    matches!(method, METHOD_CONNECT | METHOD_LISTEN | METHOD_UNLISTEN)
}

fn reply(out: &mut UnixStream, parameters: Value, error: Option<&str>) -> std::io::Result<()> {
    varlink::write(
        out,
        &Reply {
            parameters,
            continues: false,
            error: error.map(str::to_owned),
        },
    )
}

/// Opens a connection to the host's tunnel server.
pub type Dial = Arc<dyn Fn() -> std::io::Result<UnixStream> + Send + Sync>;

/// Maps a guest path to the filesystem path that serves it.
pub type Resolve = Box<dyn Fn(&Path) -> std::io::Result<PathBuf> + Send + Sync>;

impl Tunnels {
    pub fn new(host: Option<Dial>, resolve: Resolve) -> Self {
        Tunnels {
            host,
            resolve,
            next_id: AtomicU64::new(1),
            listeners: Mutex::default(),
        }
    }

    /// Serves one tunnel-related call on `conn`.
    pub fn handle(self: &Arc<Self>, call: Call, input: BufReader<UnixStream>, mut out: UnixStream) {
        let _ = match call.method.as_str() {
            METHOD_CONNECT => self.connect(call.parameters, input, out),
            METHOD_LISTEN => self.listen(call.parameters, &mut out),
            _ => self.unlisten(call.parameters, &mut out),
        };
    }

    fn connect(
        &self,
        params: Value,
        input: BufReader<UnixStream>,
        mut out: UnixStream,
    ) -> std::io::Result<()> {
        let Ok(Connect { target }) = serde_json::from_value(params) else {
            return reply(
                &mut out,
                Value::Null,
                Some(varlink::ERROR_INVALID_PARAMETER),
            );
        };
        match target {
            Target::Unix { path } => match UnixStream::connect((self.resolve)(&path)?) {
                Ok(sock) => {
                    reply(&mut out, json!({}), None)?;
                    pump(input, out, sock);
                    Ok(())
                }
                Err(e) => reply(
                    &mut out,
                    json!({"message": e.to_string()}),
                    Some(ERROR_CONNECT_FAILED),
                ),
            },
        }
    }

    fn listen(self: &Arc<Self>, params: Value, out: &mut UnixStream) -> std::io::Result<()> {
        let Ok(Listen { bind, connect }) = serde_json::from_value::<Listen>(params) else {
            return reply(out, Value::Null, Some(varlink::ERROR_INVALID_PARAMETER));
        };
        let Some(host_socket) = self.host.clone() else {
            return reply(
                out,
                json!({"message": "no host endpoint configured"}),
                Some(ERROR_LISTEN_FAILED),
            );
        };
        let stop = Arc::new(AtomicBool::new(false));
        let thread = match self.start_listener(&bind, connect, host_socket, stop.clone()) {
            Ok(t) => t,
            Err(e) => {
                return reply(
                    out,
                    json!({"message": e.to_string()}),
                    Some(ERROR_LISTEN_FAILED),
                );
            }
        };
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.listeners
            .lock()
            .unwrap()
            .insert(id, ListenerHandle { stop, thread });
        reply(out, serde_json::to_value(Listening { id }).unwrap(), None)
    }

    fn start_listener(
        &self,
        bind: &Target,
        connect: Target,
        host_socket: Dial,
        stop: Arc<AtomicBool>,
    ) -> std::io::Result<std::thread::JoinHandle<()>> {
        match bind {
            Target::Unix { path } => {
                let path = (self.resolve)(path)?;
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let _ = std::fs::remove_file(&path);
                let l = UnixListener::bind(&path)?;
                l.set_nonblocking(true)?;
                let path = path.clone();
                Ok(std::thread::spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        match l.accept() {
                            Ok((sock, _)) => carry(sock, &host_socket, &connect),
                            Err(_) => std::thread::sleep(POLL),
                        }
                    }
                    drop(l);
                    let _ = std::fs::remove_file(path);
                }))
            }
        }
    }

    fn unlisten(&self, params: Value, out: &mut UnixStream) -> std::io::Result<()> {
        let Ok(Unlisten { id }) = serde_json::from_value(params) else {
            return reply(out, Value::Null, Some(varlink::ERROR_INVALID_PARAMETER));
        };
        let handle = self.listeners.lock().unwrap().remove(&id);
        match handle {
            Some(h) => {
                h.stop.store(true, Ordering::Relaxed);
                let _ = h.thread.join();
                reply(out, json!({}), None)
            }
            None => reply(out, Value::Null, Some(ERROR_NO_SUCH_LISTENER)),
        }
    }
}

/// Carries one guest connection to `connect` on the host.
fn carry<S: Duplex>(sock: S, host_socket: &Dial, connect: &Target) {
    let host_socket = host_socket.clone();
    let connect = connect.clone();
    std::thread::spawn(move || {
        let Ok(mut conn) = host_socket() else {
            return;
        };
        let call = Call {
            method: METHOD_HOST_CONNECT.into(),
            parameters: serde_json::to_value(Connect { target: connect }).unwrap(),
            more: false,
            upgrade: true,
        };
        if varlink::write(&mut conn, &call).is_err() {
            return;
        }
        let Ok(out) = conn.try_clone() else { return };
        let mut input = BufReader::new(conn);
        match varlink::read::<Reply, _>(&mut input) {
            Ok(Some(r)) if r.error.is_none() => pump(input, out, sock),
            _ => {}
        }
    });
}
