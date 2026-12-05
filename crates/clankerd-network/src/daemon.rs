use crate::interface::{self, Interface};
use clankerd_network_ipc::{Caller, Reply, Request, Response, Server};
use std::{
    collections::BTreeMap,
    io::Read,
    os::unix::net::UnixDatagram,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

struct InterfaceSession {
    generation: String,
    active: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    wake: Arc<UnixDatagram>,
    connection: u64,
}
impl Drop for InterfaceSession {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Relaxed);
        let _ = self.wake.send(&[0]);
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap();
        }
    }
}
type Registry = BTreeMap<(u32, String), InterfaceSession>;
static INTERFACES: OnceLock<Mutex<Registry>> = OnceLock::new();
fn registry() -> &'static Mutex<Registry> {
    INTERFACES.get_or_init(Mutex::default)
}
fn request(request: Request, caller: Caller) -> Result<Reply, String> {
    let Caller {
        uid, connection, ..
    } = caller;
    let mut entries = registry().lock().unwrap();
    let mut response = Response::default();
    match request {
        Request::List {} => {
            response.interfaces = interface::list()?;
        }
        Request::Create { key, settings } => {
            let key = (uid, key);
            if entries.contains_key(&key) {
                return Err("network already exists; stop the VM before restarting it".into());
            }
            let policy = crate::egress::Policy::new(&settings)?;
            let (interface, prefix) = Interface::create(&settings)?;
            let wake = interface.wake();
            let (socket, guest) = crate::packets::socket_pair().map_err(|e| e.to_string())?;
            let mut random = [0u8; 16];
            std::fs::File::open("/dev/urandom")
                .and_then(|mut f| f.read_exact(&mut random))
                .map_err(|e| e.to_string())?;
            let generation: String = random.iter().map(|b| format!("{b:02x}")).collect();
            let active = Arc::new(AtomicBool::new(true));
            let running = active.clone();
            let worker = std::thread::spawn(move || {
                match crate::packets::forward(interface, socket, running.clone(), policy) {
                    Ok(counters) => eprintln!("clankerd-network: packets {counters:?}"),
                    Err(error) => eprintln!("clankerd-network: packet forwarding: {error}"),
                }
                running.store(false, Ordering::Relaxed);
            });
            response.generation = Some(generation.clone());
            response.ipv6_prefix = prefix.map(|prefix| prefix.to_string());
            response.connected = true;
            entries.insert(
                key,
                InterfaceSession {
                    generation,
                    active,
                    worker: Some(worker),
                    wake,
                    connection,
                },
            );
            return Ok(Reply {
                response,
                packet: Some(guest.into()),
            });
        }
        Request::Stop { key, generation } => {
            let key = (uid, key);
            if entries
                .get(&key)
                .is_some_and(|e| e.generation == generation)
            {
                entries.remove(&key);
            }
        }
        Request::Status { key, generation } => {
            response.connected = entries
                .get(&(uid, key))
                .is_some_and(|e| e.generation == generation && e.active.load(Ordering::Relaxed));
        }
    }
    Ok(Reply {
        response,
        packet: None,
    })
}
fn disconnected(connection: u64) {
    let mut entries = registry().lock().unwrap();
    let keys: Vec<_> = entries
        .iter()
        .filter(|(_, e)| e.connection == connection)
        .map(|(k, _)| k.clone())
        .collect();
    for key in keys {
        entries.remove(&key);
    }
}
fn shutdown() {
    let mut entries = registry().lock().unwrap();
    entries.clear();
}
pub fn run() -> ! {
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let mut entries = registry().lock().unwrap();
            let stopped: Vec<_> = entries
                .iter()
                .filter(|(_, e)| !e.active.load(Ordering::Relaxed))
                .map(|(k, _)| k.clone())
                .collect();
            for key in stopped {
                entries.remove(&key);
            }
        }
    });
    clankerd_network_ipc::serve(Server {
        request,
        disconnected,
        shutdown,
    })
}
