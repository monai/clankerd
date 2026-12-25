use crate::interface::{self, Interface};
use clankerd_network_ipc::{
    Caller, NetworkAttachmentMode, Reply, Request, Response, Server, Subnet, SubnetSpec,
};
use std::{
    collections::{BTreeMap, HashMap},
    ffi::CStr,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    os::unix::net::UnixDatagram,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

struct Session {
    network_id: String,
    machine_id: String,
    active: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    wake: Arc<UnixDatagram>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Relaxed);
        let _ = self.wake.send(&[0]);
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap();
        }
    }
}
/// Routable subnets a running network resolved, shared by its machines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NetworkState {
    ipv4: Option<Subnet>,
    ipv6: Option<Subnet>,
    /// Private IPv4 range an IPv6-only network needs for vmnet. Kept
    /// only in the helper table and never reported or saved.
    internal_ipv4: Option<Subnet>,
}
type Sessions = BTreeMap<u64, Session>;
type Networks = BTreeMap<String, NetworkState>;
static SESSIONS: OnceLock<Mutex<Sessions>> = OnceLock::new();
static NETWORK_STATES: OnceLock<Mutex<Networks>> = OnceLock::new();
static NETWORK_GUARDS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
fn sessions() -> &'static Mutex<Sessions> {
    SESSIONS.get_or_init(Mutex::default)
}
fn network_states() -> &'static Mutex<Networks> {
    NETWORK_STATES.get_or_init(Mutex::default)
}
/// One lock per network, held across the vmnet call so two machines
/// starting one network at the same time resolve the same subnets
/// without holding the registry locks across the call.
fn network_guard(network_id: &str) -> Arc<Mutex<()>> {
    NETWORK_GUARDS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap()
        .entry(network_id.to_owned())
        .or_default()
        .clone()
}

fn request(request: Request, caller: Caller) -> Result<Reply, String> {
    let Caller { uid, connection } = caller;
    match request {
        Request::List {} => Ok(Reply {
            response: Response {
                interfaces: interface::list()?,
                ..Response::default()
            },
            packet: None,
        }),
        Request::Status { machine_id } => {
            let entries = sessions().lock().unwrap();
            Ok(Reply {
                response: Response {
                    connected: entries
                        .values()
                        .any(|s| s.machine_id == machine_id && s.active.load(Ordering::Relaxed)),
                    ..Response::default()
                },
                packet: None,
            })
        }
        Request::Attach {
            network_id,
            mode,
            bridge_interface,
            machine_id,
            has_ipv4,
            has_ipv6,
            ipv4,
            ipv6,
        } => attach(
            uid,
            connection,
            network_id,
            mode,
            bridge_interface,
            machine_id,
            has_ipv4,
            has_ipv6,
            ipv4,
            ipv6,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn attach(
    uid: u32,
    connection: u64,
    network_id: String,
    mode: NetworkAttachmentMode,
    bridge_interface: Option<String>,
    machine_id: String,
    has_ipv4: bool,
    has_ipv6: bool,
    ipv4: Option<SubnetSpec>,
    ipv6: Option<SubnetSpec>,
) -> Result<Reply, String> {
    validate(
        &network_id,
        mode,
        &bridge_interface,
        &machine_id,
        has_ipv4,
        has_ipv6,
        ipv4,
        ipv6,
    )?;
    let guard = network_guard(&network_id);
    let _guard = guard.lock().unwrap();
    // A previous interface for this machine is gone once its session
    // drop joins the worker, which stops the vmnet interface.
    {
        let mut entries = sessions().lock().unwrap();
        if let Some((connection, _)) = entries
            .iter()
            .find(|(_, s)| s.machine_id == machine_id)
            .map(|(c, s)| (*c, s))
        {
            entries.remove(&connection);
        }
    }
    let state = network_states().lock().unwrap().get(&network_id).copied();
    let (ipv4, ipv6, internal_ipv4) = match state {
        Some(state) => (state.ipv4, state.ipv6, state.internal_ipv4),
        None => {
            let in_use = in_use_subnets();
            let ipv4 = if has_ipv4 {
                crate::subnets::choose(&in_use, crate::subnets::Family::Ipv4, mode, ipv4)?
            } else {
                None
            };
            let ipv6 = if has_ipv6 {
                crate::subnets::choose(&in_use, crate::subnets::Family::Ipv6, mode, ipv6)?
            } else {
                None
            };
            let internal_ipv4 = if !has_ipv4 && mode != NetworkAttachmentMode::Bridged {
                crate::subnets::choose(&in_use, crate::subnets::Family::Ipv4, mode, None)?
            } else {
                None
            };
            if let Some(subnet) = internal_ipv4 {
                eprintln!(
                    "clankerd-network: IPv6-only network {network_id} uses internal IPv4 subnet {}/{}",
                    subnet.address, subnet.prefix_len
                );
            }
            (ipv4, ipv6, internal_ipv4)
        }
    };
    let interface_ipv4 = ipv4.or(internal_ipv4);
    let policy = crate::egress::Policy::new(mode, has_ipv4, has_ipv6, ipv4, ipv6)?;
    let interface_id = interface_identity(&format!("{uid}:{machine_id}"));
    let (interface, _) = Interface::create(
        &interface_id,
        mode,
        bridge_interface.as_deref(),
        interface_ipv4,
        ipv6,
    )?;
    if state.is_none() {
        network_states().lock().unwrap().insert(
            network_id.clone(),
            NetworkState {
                ipv4,
                ipv6,
                internal_ipv4,
            },
        );
    }
    let wake = interface.wake();
    let (socket, guest) = crate::packets::socket_pair().map_err(|e| e.to_string())?;
    let active = Arc::new(AtomicBool::new(true));
    let running = active.clone();
    let worker = std::thread::spawn(move || {
        match crate::packets::forward(interface, socket, running.clone(), policy) {
            Ok(counters) => eprintln!("clankerd-network: packets {counters:?}"),
            Err(error) => eprintln!("clankerd-network: packet forwarding: {error}"),
        }
        running.store(false, Ordering::Relaxed);
    });
    let mut response = Response {
        ipv4: ipv4.into_iter().collect(),
        ipv6: ipv6.into_iter().collect(),
        ..Response::default()
    };
    // Link-local is reported after any routable IPv6, on networks
    // with IPv6. Host-only networks report only it.
    if mode != NetworkAttachmentMode::Bridged && has_ipv6 {
        response.ipv6.push(Subnet {
            address: IpAddr::V6("fe80::".parse::<Ipv6Addr>().unwrap()),
            prefix_len: 64,
        });
    }
    response.connected = true;
    sessions().lock().unwrap().insert(
        connection,
        Session {
            network_id,
            machine_id,
            active,
            worker: Some(worker),
            wake,
        },
    );
    Ok(Reply {
        response,
        packet: Some(guest.into()),
    })
}

#[allow(clippy::too_many_arguments)]
fn validate(
    network_id: &str,
    mode: NetworkAttachmentMode,
    bridge_interface: &Option<String>,
    machine_id: &str,
    has_ipv4: bool,
    has_ipv6: bool,
    ipv4: Option<SubnetSpec>,
    ipv6: Option<SubnetSpec>,
) -> Result<(), String> {
    if network_id.is_empty() || network_id.len() > 128 {
        return Err("network id must be non-empty and at most 128 bytes".into());
    }
    if machine_id.is_empty() || machine_id.len() > 128 {
        return Err("machine id must be non-empty and at most 128 bytes".into());
    }
    match mode {
        NetworkAttachmentMode::Bridged => {
            let Some(interface) = bridge_interface else {
                return Err("bridged attach requires a bridge interface".into());
            };
            if interface.is_empty()
                || interface.len() >= libc::IFNAMSIZ
                || !interface
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            {
                return Err("bridged attach requires a valid bridge interface name".into());
            }
            if ipv4.is_some() || ipv6.is_some() {
                return Err("bridged attach carries no subnets".into());
            }
        }
        NetworkAttachmentMode::Shared | NetworkAttachmentMode::HostOnly => {
            if bridge_interface.is_some() {
                return Err("bridge interface is only valid for bridged attach".into());
            }
            if !has_ipv4 && !has_ipv6 {
                return Err("attach requires at least one IP family".into());
            }
            if ipv4.is_some() && !has_ipv4 || ipv6.is_some() && !has_ipv6 {
                return Err("attach subnet for a family the network lacks".into());
            }
        }
    }
    Ok(())
}

/// Subnets already taken: Clankerd's running networks, plus the Mac's
/// own interface subnets (other tools and other state directories).
/// A network's state is dropped only when its last session ends, so
/// a network macOS has not finished removing still counts as in use
/// (and a re-attach under the per-network guard reuses its state).
fn in_use_subnets() -> Vec<(Subnet, String)> {
    let mut in_use = Vec::new();
    for (id, state) in network_states().lock().unwrap().iter() {
        for subnet in [state.ipv4, state.ipv6, state.internal_ipv4]
            .into_iter()
            .flatten()
        {
            in_use.push((subnet, format!("Clankerd network {id}")));
        }
    }
    in_use.extend(local_subnets());
    in_use
}

fn local_subnets() -> Vec<(Subnet, String)> {
    let mut head = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut head) } != 0 || head.is_null() {
        return Vec::new();
    }
    let mut subnets = Vec::new();
    unsafe {
        let mut current = head;
        while !current.is_null() {
            let item = &*current;
            if !item.ifa_name.is_null() && !item.ifa_addr.is_null() && !item.ifa_netmask.is_null() {
                let name = CStr::from_ptr(item.ifa_name).to_string_lossy().into_owned();
                match (*item.ifa_addr).sa_family as i32 {
                    libc::AF_INET => {
                        let addr = &*(item.ifa_addr as *const libc::sockaddr_in);
                        let mask = &*(item.ifa_netmask as *const libc::sockaddr_in);
                        let prefix = mask.sin_addr.s_addr.count_ones() as u8;
                        if (1..=32).contains(&prefix) {
                            let address = Ipv4Addr::from(addr.sin_addr.s_addr.to_ne_bytes());
                            let masked =
                                Ipv4Addr::from(u32::from(address) & (u32::MAX << (32 - prefix)));
                            subnets.push((
                                Subnet {
                                    address: IpAddr::V4(masked),
                                    prefix_len: prefix,
                                },
                                format!("Mac network interface {name} (not a Clankerd network)"),
                            ));
                        }
                    }
                    libc::AF_INET6 => {
                        let addr = &*(item.ifa_addr as *const libc::sockaddr_in6);
                        let mask = &*(item.ifa_netmask as *const libc::sockaddr_in6);
                        let prefix = mask
                            .sin6_addr
                            .s6_addr
                            .iter()
                            .map(|b| b.count_ones())
                            .sum::<u32>() as u8;
                        if (1..=128).contains(&prefix) {
                            let address = Ipv6Addr::from(addr.sin6_addr.s6_addr);
                            let masked =
                                Ipv6Addr::from(u128::from(address) & (u128::MAX << (128 - prefix)));
                            if !masked.is_unicast_link_local() {
                                subnets.push((
                                    Subnet {
                                        address: IpAddr::V6(masked),
                                        prefix_len: prefix,
                                    },
                                    format!(
                                        "Mac network interface {name} (not a Clankerd network)"
                                    ),
                                ));
                            }
                        }
                    }
                    _ => {}
                }
            }
            current = item.ifa_next;
        }
        libc::freeifaddrs(head);
    }
    subnets
}

fn disconnected(connection: u64) {
    let network_ids: Vec<String> = sessions()
        .lock()
        .unwrap()
        .iter()
        .filter(|(c, _)| **c == connection)
        .map(|(_, s)| s.network_id.clone())
        .collect();
    for network_id in network_ids {
        let guard = network_guard(&network_id);
        let _guard = guard.lock().unwrap();
        sessions().lock().unwrap().remove(&connection);
        let still_used = sessions()
            .lock()
            .unwrap()
            .values()
            .any(|s| s.network_id == network_id);
        if !still_used {
            network_states().lock().unwrap().remove(&network_id);
        }
    }
}

fn shutdown() {
    sessions().lock().unwrap().clear();
    network_states().lock().unwrap().clear();
}

fn identity_bytes(id: &str) -> [u8; 32] {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut bytes = [0u8; 32];
    for (i, chunk) in bytes.chunks_mut(8).enumerate() {
        let mut hasher = DefaultHasher::new();
        i.hash(&mut hasher);
        id.hash(&mut hasher);
        chunk.copy_from_slice(&hasher.finish().to_le_bytes());
    }
    bytes
}
fn interface_identity(id: &str) -> String {
    let h = identity_bytes(id);
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-4{:01x}{:02x}-8{:01x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        h[0],
        h[1],
        h[2],
        h[3],
        h[4],
        h[5],
        h[6] & 15,
        h[7],
        h[8] & 15,
        h[9],
        h[10],
        h[11],
        h[12],
        h[13],
        h[14],
        h[15]
    )
}

pub fn run() -> ! {
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let stopped: Vec<u64> = sessions()
                .lock()
                .unwrap()
                .iter()
                .filter(|(_, s)| !s.active.load(Ordering::Relaxed))
                .map(|(c, _)| *c)
                .collect();
            for connection in stopped {
                disconnected(connection);
            }
        }
    });
    clankerd_network_ipc::serve(Server {
        request,
        disconnected,
        shutdown,
    })
}
