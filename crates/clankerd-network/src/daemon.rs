use crate::interface::{self, Interface};
use clankerd_network_ipc::{
    Caller, NetworkAttachmentMode, Reply, Request, Response, Server, Subnet, SubnetSpec,
};
use std::{
    collections::{BTreeMap, HashMap},
    ffi::CStr,
    io::Read,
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
    let (ipv4, ipv6) = match state {
        Some(state) => (state.ipv4, state.ipv6),
        None => {
            let in_use = in_use_subnets();
            let ipv4 = choose_ipv4(mode, has_ipv4, ipv4, &in_use)?;
            let ipv6 = choose_ipv6(mode, has_ipv6, ipv6, &in_use)?;
            (ipv4, ipv6)
        }
    };
    let policy = crate::egress::Policy::new(mode, has_ipv4, has_ipv6, ipv4, ipv6)?;
    let interface_id = interface_identity(&format!("{uid}:{machine_id}"));
    let (interface, _) =
        Interface::create(&interface_id, mode, bridge_interface.as_deref(), ipv4, ipv6)?;
    if state.is_none() {
        network_states()
            .lock()
            .unwrap()
            .insert(network_id.clone(), NetworkState { ipv4, ipv6 });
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

fn overlaps(a: Subnet, b: Subnet) -> bool {
    if a.is_ipv4() != b.is_ipv4() || a.is_link_local() || b.is_link_local() {
        return false;
    }
    if a.is_ipv4() {
        let (IpAddr::V4(address_a), IpAddr::V4(address_b)) = (a.address, b.address) else {
            return false;
        };
        let prefix = a.prefix_len.min(b.prefix_len);
        let mask = u32::MAX << (32 - prefix);
        u32::from(address_a) & mask == u32::from(address_b) & mask
    } else {
        let (IpAddr::V6(address_a), IpAddr::V6(address_b)) = (a.address, b.address) else {
            return false;
        };
        let prefix = a.prefix_len.min(b.prefix_len);
        let mask = u128::MAX << (128 - prefix);
        u128::from(address_a) & mask == u128::from(address_b) & mask
    }
}

fn in_use_error(subnet: Subnet, in_use: &[(Subnet, String)]) -> Option<String> {
    in_use
        .iter()
        .find(|(other, _)| overlaps(subnet, *other))
        .map(|(other, owner)| {
            format!(
                "subnet {}/{} is already in use by {owner}",
                other.address, other.prefix_len
            )
        })
}

fn pick_automatic_ipv4(in_use: &[(Subnet, String)]) -> Result<Subnet, String> {
    (65..=254)
        .map(|third| Subnet {
            address: IpAddr::V4(Ipv4Addr::new(192, 168, third, 0)),
            prefix_len: 24,
        })
        .find(|candidate| in_use_error(*candidate, in_use).is_none())
        .ok_or_else(|| "no free automatic IPv4 subnet".to_owned())
}

fn pick_automatic_ipv6(in_use: &[(Subnet, String)]) -> Result<Subnet, String> {
    for _ in 0..100 {
        let mut bytes = [0u8; 8];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|e| e.to_string())?;
        let candidate = Subnet {
            address: IpAddr::V6(Ipv6Addr::from(
                u128::from((0xfd_u64 << 56) | u64::from_le_bytes(bytes)) << 64,
            )),
            prefix_len: 64,
        };
        if in_use_error(candidate, in_use).is_none() {
            return Ok(candidate);
        }
    }
    Err("no free automatic IPv6 subnet".into())
}

fn choose_ipv4(
    mode: NetworkAttachmentMode,
    has_ipv4: bool,
    spec: Option<SubnetSpec>,
    in_use: &[(Subnet, String)],
) -> Result<Option<Subnet>, String> {
    if !has_ipv4 {
        return Ok(None);
    }
    if mode == NetworkAttachmentMode::Bridged {
        return Ok(None);
    }
    let Some(spec) = spec else {
        // Present but unknown: pick an automatic subnet.
        return pick_automatic_ipv4(in_use).map(Some);
    };
    let subnet = spec.subnet;
    let IpAddr::V4(address) = subnet.address else {
        return Err("IPv4 subnet must be an IPv4 address".into());
    };
    if !(8..=30).contains(&subnet.prefix_len) {
        return Err("IPv4 subnet must be /8 through /30".into());
    }
    let mask = u32::MAX << (32 - subnet.prefix_len);
    if u32::from(address) & !mask != 0 || !address.is_private() {
        return Err("IPv4 subnet must be aligned and private".into());
    }
    if spec.chosen {
        return match in_use_error(subnet, in_use) {
            Some(error) => Err(error),
            None => Ok(Some(subnet)),
        };
    }
    if in_use_error(subnet, in_use).is_none() {
        return Ok(Some(subnet));
    }
    pick_automatic_ipv4(in_use).map(Some)
}

fn choose_ipv6(
    mode: NetworkAttachmentMode,
    has_ipv6: bool,
    spec: Option<SubnetSpec>,
    in_use: &[(Subnet, String)],
) -> Result<Option<Subnet>, String> {
    if !has_ipv6 {
        return Ok(None);
    }
    if mode == NetworkAttachmentMode::Bridged {
        return Ok(None);
    }
    let Some(spec) = spec else {
        // Present but unknown: shared networks get a routable
        // automatic subnet; host-only IPv6 stays link-local only.
        return if mode == NetworkAttachmentMode::HostOnly {
            Ok(None)
        } else {
            pick_automatic_ipv6(in_use).map(Some)
        };
    };
    let subnet = spec.subnet;
    let IpAddr::V6(address) = subnet.address else {
        return Err("IPv6 subnet must be an IPv6 address".into());
    };
    if subnet.prefix_len != 64
        || address.octets()[0] != 0xfd
        || u128::from(address) & u128::from(u64::MAX) != 0
    {
        return Err("IPv6 subnet must be a fd00::/8 /64".into());
    }
    if mode == NetworkAttachmentMode::HostOnly && spec.chosen {
        return Err(
            "chosen IPv6 subnet on a host-only network is not supported yet; create the network without --subnet"
                .into(),
        );
    }
    if spec.chosen {
        return match in_use_error(subnet, in_use) {
            Some(error) => Err(error),
            None => Ok(Some(subnet)),
        };
    }
    if in_use_error(subnet, in_use).is_none() {
        return Ok(Some(subnet));
    }
    pick_automatic_ipv6(in_use).map(Some)
}

/// Subnets already taken: Clankerd's running networks, plus the Mac's
/// own interface subnets (other tools and other state directories).
fn in_use_subnets() -> Vec<(Subnet, String)> {
    let mut in_use = Vec::new();
    for (id, state) in network_states().lock().unwrap().iter() {
        for subnet in [state.ipv4, state.ipv6].into_iter().flatten() {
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
                        if (8..=30).contains(&prefix) {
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
                        if prefix == 64 {
                            let address = Ipv6Addr::from(addr.sin6_addr.s6_addr);
                            let masked = Ipv6Addr::from(u128::from(address) & (u128::MAX << 64));
                            if !masked.is_unicast_link_local() {
                                subnets.push((
                                    Subnet {
                                        address: IpAddr::V6(masked),
                                        prefix_len: 64,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(text: &str) -> Subnet {
        let (address, prefix_len) = text.split_once('/').unwrap();
        Subnet {
            address: address.parse().unwrap(),
            prefix_len: prefix_len.parse().unwrap(),
        }
    }
    fn v6(text: &str) -> Subnet {
        let (address, prefix_len) = text.split_once('/').unwrap();
        Subnet {
            address: address.parse().unwrap(),
            prefix_len: prefix_len.parse().unwrap(),
        }
    }
    fn spec(subnet: Subnet, chosen: bool) -> SubnetSpec {
        SubnetSpec { subnet, chosen }
    }
    fn in_use(entries: Vec<Subnet>) -> Vec<(Subnet, String)> {
        entries
            .into_iter()
            .map(|s| (s, "owner".to_owned()))
            .collect()
    }

    #[test]
    fn automatic_ipv4_uses_a_free_saved_subnet_and_picks_a_new_one_when_taken() {
        let free = choose_ipv4(
            NetworkAttachmentMode::Shared,
            true,
            Some(spec(v4("192.168.105.0/24"), false)),
            &in_use(vec![v4("192.168.106.0/24")]),
        )
        .unwrap();
        assert_eq!(free, Some(v4("192.168.105.0/24")));
        let picked = choose_ipv4(
            NetworkAttachmentMode::Shared,
            true,
            Some(spec(v4("192.168.105.0/24"), false)),
            &in_use(vec![v4("192.168.105.0/24")]),
        )
        .unwrap();
        assert_eq!(picked, Some(v4("192.168.65.0/24")));
    }

    #[test]
    fn chosen_ipv4_that_is_in_use_fails_naming_the_subnet_and_owner() {
        let error = choose_ipv4(
            NetworkAttachmentMode::Shared,
            true,
            Some(spec(v4("192.168.105.0/24"), true)),
            &in_use(vec![v4("192.168.105.0/24")]),
        )
        .unwrap_err();
        assert!(error.contains("192.168.105.0"), "{error}");
        assert!(error.contains("owner"), "{error}");
    }

    #[test]
    fn automatic_ipv6_uses_a_free_saved_subnet_and_picks_a_new_one_when_taken() {
        let free = choose_ipv6(
            NetworkAttachmentMode::Shared,
            true,
            Some(spec(v6("fd42:1::/64"), false)),
            &in_use(vec![v6("fd42:2::/64")]),
        )
        .unwrap();
        assert_eq!(free, Some(v6("fd42:1::/64")));
        let picked = choose_ipv6(
            NetworkAttachmentMode::Shared,
            true,
            Some(spec(v6("fd42:1::/64"), false)),
            &in_use(vec![v6("fd42:1::/64")]),
        )
        .unwrap();
        assert!(picked.is_some_and(|subnet| {
            subnet.is_ipv6()
                && subnet.prefix_len == 64
                && subnet.address != v6("fd42:1::/64").address
        }));
    }

    #[test]
    fn chosen_ipv6_that_is_in_use_fails_and_host_only_chosen_ipv6_is_unsupported() {
        assert!(
            choose_ipv6(
                NetworkAttachmentMode::Shared,
                true,
                Some(spec(v6("fd42:1::/64"), true)),
                &in_use(vec![v6("fd42:1::/64")])
            )
            .unwrap_err()
            .contains("fd42:1::")
        );
        let error = choose_ipv6(
            NetworkAttachmentMode::HostOnly,
            true,
            Some(spec(v6("fd42:1::/64"), true)),
            &[],
        )
        .unwrap_err();
        assert!(error.contains("host-only"), "{error}");
        assert!(error.contains("--subnet"), "{error}");
    }

    #[test]
    fn an_ipv6_only_network_needs_no_ipv4() {
        assert_eq!(
            choose_ipv4(NetworkAttachmentMode::Shared, false, None, &[]).unwrap(),
            None
        );
    }

    #[test]
    fn present_families_without_a_known_subnet_are_picked_by_the_helper() {
        assert_eq!(
            choose_ipv4(NetworkAttachmentMode::Shared, true, None, &[]).unwrap(),
            Some(v4("192.168.65.0/24"))
        );
        assert!(
            choose_ipv6(NetworkAttachmentMode::Shared, true, None, &[])
                .unwrap()
                .is_some()
        );
        // Host-only IPv6 stays link-local only: no routable subnet.
        assert_eq!(
            choose_ipv6(NetworkAttachmentMode::HostOnly, true, None, &[]).unwrap(),
            None
        );
        assert_eq!(
            choose_ipv6(NetworkAttachmentMode::Shared, false, None, &[]).unwrap(),
            None
        );
    }
}
