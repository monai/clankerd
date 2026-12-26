use crate::{
    interface::{self, CreateError, Interface, StopOutcome},
    registry::{Attach, Registry, Step, removal_unfinished_error, start_timeout_error},
};
use clankerd_network_ipc::{
    Caller, NetworkAttachmentMode, Reply, Request, Response, Server, Subnet, SubnetSpec,
};
use std::{
    ffi::CStr,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    os::unix::net::UnixDatagram,
    sync::{
        Arc, Condvar, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

struct Session {
    active: Arc<AtomicBool>,
    wake: Arc<UnixDatagram>,
    stop: mpsc::Sender<()>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Relaxed);
        let _ = self.wake.send(&[0]);
        let _ = self.stop.send(());
    }
}

// Never held across a vmnet call.
static REGISTRY: LazyLock<Mutex<Registry<Session>>> = LazyLock::new(Mutex::default);
static CHANGED: Condvar = Condvar::new();
fn registry() -> MutexGuard<'static, Registry<Session>> {
    REGISTRY.lock().unwrap()
}
fn update<T>(change: impl FnOnce(&mut Registry<Session>) -> T) -> T {
    let result = change(&mut registry());
    CHANGED.notify_all();
    result
}

const REMOVAL_WAIT: Duration = Duration::from_secs(20);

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
        Request::Status { machine_id } => Ok(Reply {
            response: Response {
                connected: registry()
                    .session(&machine_id)
                    .is_some_and(|session| session.active.load(Ordering::Relaxed)),
                ..Response::default()
            },
            packet: None,
        }),
        Request::Attach {
            network_id,
            mode,
            bridge_interface,
            machine_id,
            ipv4,
            ipv6,
        } => attach(
            uid,
            connection,
            Attach {
                machine_id,
                network_id,
                mode,
                ipv4,
                ipv6,
            },
            bridge_interface,
        ),
    }
}

fn attach(
    uid: u32,
    connection: u64,
    request: Attach,
    bridge_interface: Option<String>,
) -> Result<Reply, String> {
    validate(
        &request.network_id,
        request.mode,
        &bridge_interface,
        &request.machine_id,
        request.ipv4,
        request.ipv6,
    )?;
    let network_id = &request.network_id;
    let (socket, guest) = crate::packets::socket_pair()
        .map_err(|error| format!("network {network_id}: cannot create packet socket: {error}"))?;
    let (id, network) = wait_for_start(&request)?;
    let interface = match Interface::create(
        &interface_identity(&format!("{uid}:{}", request.machine_id)),
        request.mode,
        bridge_interface.as_deref(),
        network.ipv4,
        network.ipv6,
        move |success| late_removal(id, success),
    ) {
        Ok(interface) => interface,
        Err(CreateError::TimedOut) => {
            update(|registry| registry.unfinished(id));
            return Err(start_timeout_error(network_id));
        }
        Err(CreateError::Failed(error)) => {
            update(|registry| registry.removed(id));
            return Err(format!("network {network_id}: {error}"));
        }
        Err(CreateError::Unusable(interface, error)) => {
            update(|registry| registry.removing(id));
            std::thread::spawn(move || remove(id, interface));
            return Err(format!("network {network_id}: {error}"));
        }
    };
    let policy = crate::egress::Policy::new(request.mode, network.ipv4, network.ipv6);
    let active = Arc::new(AtomicBool::new(true));
    let (stop, stopped) = mpsc::channel();
    let session = Session {
        active: active.clone(),
        wake: interface.wake(),
        stop,
    };
    std::thread::spawn(move || {
        let mut interface = interface;
        match crate::packets::forward(&mut interface, socket, active.clone(), policy) {
            Ok(counters) => eprintln!("clankerd-network: packets {counters:?}"),
            Err(error) => eprintln!("clankerd-network: packet forwarding: {error}"),
        }
        active.store(false, Ordering::Relaxed);
        let _ = stopped.recv();
        remove(id, interface);
    });
    update(|registry| registry.connected(id, connection, session));
    let mut response = Response {
        ipv4: network.ipv4.into_iter().collect(),
        ipv6: network.ipv6.into_iter().collect(),
        connected: true,
        ..Response::default()
    };
    if request.mode != NetworkAttachmentMode::Bridged {
        response.ipv6.push(Subnet {
            address: IpAddr::V6("fe80::".parse::<Ipv6Addr>().unwrap()),
            prefix_len: 64,
        });
    }
    Ok(Reply {
        response,
        packet: Some(guest.into()),
    })
}

fn wait_for_start(request: &Attach) -> Result<(u64, crate::registry::Network), String> {
    let mut registry = registry();
    let mut awaited = None;
    let mut deadline = None;
    loop {
        match registry.attach(request, awaited, local_subnets)? {
            Step::Start(id, network) => return Ok((id, network)),
            Step::WaitForStart(id) => {
                awaited = Some(id);
                deadline = None;
                registry = CHANGED.wait(registry).unwrap();
            }
            Step::WaitForRemoval(network_id) => {
                awaited = None;
                let deadline = *deadline.get_or_insert_with(|| Instant::now() + REMOVAL_WAIT);
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(removal_unfinished_error(&network_id));
                }
                registry = CHANGED.wait_timeout(registry, left).unwrap().0;
            }
        }
    }
}

fn remove(id: u64, interface: Interface) {
    let reason = match interface.stop(move |success| late_removal(id, success)) {
        Ok(StopOutcome::Stopped) => {
            update(|registry| registry.removed(id));
            return;
        }
        Ok(StopOutcome::TimedOut) => "timed out after 15 seconds".to_owned(),
        Err(error) => error,
    };
    if update(|registry| registry.unfinished(id)) {
        eprintln!(
            "clankerd-network: vmnet interface removal {reason}; its subnets count as in use until macOS finishes it or the helper restarts"
        );
    }
}

fn late_removal(id: u64, success: bool) {
    if success {
        update(|registry| registry.removed(id));
    } else {
        update(|registry| registry.unfinished(id));
        eprintln!(
            "clankerd-network: late vmnet interface removal did not succeed; its subnets count as in use until the helper restarts"
        );
    }
}

fn validate(
    network_id: &str,
    mode: NetworkAttachmentMode,
    bridge_interface: &Option<String>,
    machine_id: &str,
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
        }
    }
    if let Some(spec) = ipv4 {
        crate::subnets::validate(crate::subnets::Family::Ipv4, spec.subnet)?;
    }
    if let Some(spec) = ipv6 {
        crate::subnets::validate(crate::subnets::Family::Ipv6, spec.subnet)?;
    }
    Ok(())
}

fn local_subnets() -> Result<Vec<(Subnet, String)>, String> {
    let mut head = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return Err(format!(
            "cannot list the Mac's network addresses: {}",
            std::io::Error::last_os_error()
        ));
    }
    if head.is_null() {
        return Ok(Vec::new());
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
    Ok(subnets)
}

fn disconnected(connection: u64) {
    update(|registry| registry.disconnect(connection));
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
            let stopped: Vec<u64> = registry()
                .sessions()
                .filter(|(_, session)| !session.active.load(Ordering::Relaxed))
                .map(|(connection, _)| connection)
                .collect();
            for connection in stopped {
                disconnected(connection);
            }
        }
    });
    clankerd_network_ipc::serve(Server {
        request,
        disconnected,
    })
}
