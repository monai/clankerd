use crate::interface::{self, CreateError, Interface, StopOutcome, discard_interface};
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
        mpsc,
    },
    time::{Duration, Instant},
};

struct Session {
    network_id: String,
    machine_id: String,
    active: Arc<AtomicBool>,
    wake: Arc<UnixDatagram>,
    stop: mpsc::Sender<()>,
}
impl Drop for Session {
    fn drop(&mut self) {
        // Never join the worker or stop vmnet here: that could hold a
        // registry lock across a macOS call or panic on a worker failure.
        // The worker waits for `stop` and removes its interface in the
        // background.
        self.active.store(false, Ordering::Relaxed);
        let _ = self.wake.send(&[0]);
        let _ = self.stop.send(());
    }
}
/// Routable subnets a running network resolved, shared by its machines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NetworkState {
    ipv4: Option<Subnet>,
    ipv6: Option<Subnet>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RemovalProgress {
    InProgress,
    Unfinished,
}
/// A network is either running or waiting for macOS to finish removing
/// its previous run. Its subnets stay in the table and count as in use
/// while removing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NetworkEntry {
    Running(NetworkState),
    Removing {
        state: NetworkState,
        progress: RemovalProgress,
    },
}
impl NetworkEntry {
    fn state(self) -> NetworkState {
        match self {
            Self::Running(state) | Self::Removing { state, .. } => state,
        }
    }
}
/// One machine interface removal not yet confirmed finished by macOS.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MachineRemoval {
    network_id: String,
    progress: RemovalProgress,
}
type Sessions = BTreeMap<u64, Session>;
type Networks = BTreeMap<String, NetworkEntry>;
type MachineRemovals = BTreeMap<String, MachineRemoval>;
static SESSIONS: OnceLock<Mutex<Sessions>> = OnceLock::new();
static NETWORK_STATES: OnceLock<Mutex<Networks>> = OnceLock::new();
static MACHINE_REMOVALS: OnceLock<Mutex<MachineRemovals>> = OnceLock::new();
fn sessions() -> &'static Mutex<Sessions> {
    SESSIONS.get_or_init(Mutex::default)
}
fn network_states() -> &'static Mutex<Networks> {
    NETWORK_STATES.get_or_init(Mutex::default)
}
fn machine_removals() -> &'static Mutex<MachineRemovals> {
    MACHINE_REMOVALS.get_or_init(Mutex::default)
}

#[derive(Default)]
struct PendingStart {
    waiters: usize,
    timeout: Option<String>,
}
/// One lock per network, held across the vmnet call so two machines
/// starting one network at the same time resolve the same subnets
/// without holding the registry locks across the call. A timed-out
/// start records its error here so every machine waiting on the same
/// start fails with that error instead of calling vmnet again.
struct StartSlot {
    guard: Mutex<()>,
    pending: Mutex<PendingStart>,
}
impl StartSlot {
    fn timeout(&self) -> Option<String> {
        self.pending.lock().unwrap().timeout.clone()
    }
    fn set_timeout(&self, message: String) {
        self.pending.lock().unwrap().timeout = Some(message);
    }
}
struct PendingGuard<'a> {
    slot: &'a StartSlot,
}
impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        let mut pending = self.slot.pending.lock().unwrap();
        pending.waiters -= 1;
        if pending.waiters == 0 {
            pending.timeout = None;
        }
    }
}
type Slots = HashMap<String, Arc<StartSlot>>;
static NETWORK_GUARDS: OnceLock<Mutex<Slots>> = OnceLock::new();
fn start_slot(network_id: &str) -> Arc<StartSlot> {
    NETWORK_GUARDS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap()
        .entry(network_id.to_owned())
        .or_insert_with(|| {
            Arc::new(StartSlot {
                guard: Mutex::default(),
                pending: Mutex::default(),
            })
        })
        .clone()
}

const REMOVAL_WAIT: Duration = Duration::from_secs(20);
const REMOVAL_POLL: Duration = Duration::from_millis(25);

fn start_timeout_error(network_id: &str) -> String {
    format!("network {network_id} start timed out after 15 seconds")
}
fn removal_unfinished_error(network_id: &str) -> String {
    format!(
        "network {network_id} is still being removed; the previous vmnet removal has not finished; restart the network helper if it remains stuck"
    )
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
            ipv4,
            ipv6,
        } => attach(
            uid,
            connection,
            network_id,
            mode,
            bridge_interface,
            machine_id,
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
    ipv4: Option<SubnetSpec>,
    ipv6: Option<SubnetSpec>,
) -> Result<Reply, String> {
    validate(
        &network_id,
        mode,
        &bridge_interface,
        &machine_id,
        ipv4,
        ipv6,
    )?;
    remove_previous_machine_session(&machine_id);
    let slot = start_slot(&network_id);
    {
        let mut pending = slot.pending.lock().unwrap();
        pending.waiters += 1;
    }
    let _guard = slot.guard.lock().unwrap();
    let _pending = PendingGuard { slot: &slot };
    if let Some(error) = slot.timeout() {
        return Err(error);
    }

    let deadline = Instant::now() + REMOVAL_WAIT;
    let state = wait_for_ready(&network_id, &machine_id, deadline)?;
    let (ipv4, ipv6) = match state {
        Some(state) => (state.ipv4, state.ipv6),
        None => {
            let claimed = claim_subnets(&network_id, mode, ipv4, ipv6)?;
            (claimed.ipv4, claimed.ipv6)
        }
    };
    let claim = Claim {
        network_id: &network_id,
        release: state.is_none(),
    };
    let policy = crate::egress::Policy::new(mode, ipv4, ipv6);
    let interface_id = interface_identity(&format!("{uid}:{machine_id}"));
    let interface =
        match Interface::create(&interface_id, mode, bridge_interface.as_deref(), ipv4, ipv6) {
            Ok(created) => created,
            Err(CreateError::TimedOut) => {
                let error = start_timeout_error(&network_id);
                slot.set_timeout(error.clone());
                return Err(error);
            }
            Err(CreateError::Other(error)) => {
                return Err(format!("network {network_id}: {error}"));
            }
        };
    let wake = interface.wake();
    let (socket, guest) = match crate::packets::socket_pair() {
        Ok(pair) => pair,
        Err(error) => {
            discard_interface(interface);
            return Err(format!(
                "network {network_id}: cannot create packet socket: {error}"
            ));
        }
    };
    let active = Arc::new(AtomicBool::new(true));
    let running = active.clone();
    let forward_active = running.clone();
    let (stop_tx, stop_rx) = mpsc::channel();
    let worker_network = network_id.clone();
    let worker_machine = machine_id.clone();
    let _worker = std::thread::spawn(move || {
        let mut interface = interface;
        match crate::packets::forward(&mut interface, socket, forward_active, policy) {
            Ok(counters) => eprintln!("clankerd-network: packets {counters:?}"),
            Err(error) => eprintln!("clankerd-network: packet forwarding: {error}"),
        }
        running.store(false, Ordering::Relaxed);
        let _ = stop_rx.recv();
        let late_network = worker_network.clone();
        let late_machine = worker_machine.clone();
        match interface.stop(move |success| removal_finished(&late_network, &late_machine, success))
        {
            Ok(StopOutcome::Stopped) => removal_finished(&worker_network, &worker_machine, true),
            Ok(StopOutcome::TimedOut) => {
                mark_removal_unfinished(
                    &worker_network,
                    &worker_machine,
                    "timed out after 15 seconds",
                );
            }
            Err(error) => mark_removal_unfinished(&worker_network, &worker_machine, &error),
        }
    });
    claim.keep();
    let mut response = Response {
        ipv4: ipv4.into_iter().collect(),
        ipv6: ipv6.into_iter().collect(),
        ..Response::default()
    };
    // Link-local is reported after any routable IPv6. Host-only
    // networks report only it.
    if mode != NetworkAttachmentMode::Bridged {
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
            wake,
            stop: stop_tx,
        },
    );
    Ok(Reply {
        response,
        packet: Some(guest.into()),
    })
}

struct Claim<'a> {
    network_id: &'a str,
    release: bool,
}
impl Claim<'_> {
    fn keep(mut self) {
        self.release = false;
    }
}
impl Drop for Claim<'_> {
    fn drop(&mut self) {
        if self.release {
            network_states().lock().unwrap().remove(self.network_id);
        }
    }
}

fn claim_subnets(
    network_id: &str,
    mode: NetworkAttachmentMode,
    ipv4: Option<SubnetSpec>,
    ipv6: Option<SubnetSpec>,
) -> Result<NetworkState, String> {
    let mut states = network_states().lock().unwrap();
    let in_use = in_use_subnets(&states)?;
    let ipv4 = crate::subnets::choose(&in_use, crate::subnets::Family::Ipv4, mode, ipv4)?;
    let ipv6 = crate::subnets::choose(&in_use, crate::subnets::Family::Ipv6, mode, ipv6)?;
    let state = NetworkState { ipv4, ipv6 };
    states.insert(network_id.to_owned(), NetworkEntry::Running(state));
    Ok(state)
}

/// Remove the machine's previous session under its own network's guard,
/// before this attach takes the requested network's guard. A machine
/// moving networks therefore never holds two network guards. The old
/// worker removes its interface in the background; this start waits for
/// it in `wait_for_ready` (ticket 12) and fails if it times out.
fn remove_previous_machine_session(machine_id: &str) {
    let network_id = sessions()
        .lock()
        .unwrap()
        .iter()
        .find(|(_, session)| session.machine_id == machine_id)
        .map(|(_, session)| session.network_id.clone());
    let Some(network_id) = network_id else {
        return;
    };
    let slot = start_slot(&network_id);
    let _guard = slot.guard.lock().unwrap();
    if let Some((session, last_of_network)) = take_machine_session(machine_id) {
        begin_machine_removal(&session.machine_id, &session.network_id);
        if last_of_network {
            begin_network_removal(&session.network_id);
        }
        drop(session);
    }
}

fn take_machine_session(machine_id: &str) -> Option<(Session, bool)> {
    let mut entries = sessions().lock().unwrap();
    let connection = entries
        .iter()
        .find(|(_, session)| session.machine_id == machine_id)
        .map(|(connection, _)| *connection)?;
    let session = entries.remove(&connection)?;
    let last_of_network = !entries
        .values()
        .any(|other| other.network_id == session.network_id);
    Some((session, last_of_network))
}

fn begin_network_removal(network_id: &str) {
    let mut states = network_states().lock().unwrap();
    if let Some(NetworkEntry::Running(state)) = states.get(network_id).copied() {
        states.insert(
            network_id.to_owned(),
            NetworkEntry::Removing {
                state,
                progress: RemovalProgress::InProgress,
            },
        );
    }
}
fn begin_machine_removal(machine_id: &str, network_id: &str) {
    machine_removals().lock().unwrap().insert(
        machine_id.to_owned(),
        MachineRemoval {
            network_id: network_id.to_owned(),
            progress: RemovalProgress::InProgress,
        },
    );
}

/// Wait for a previous network run and the machine's own previous
/// interface to finish removing. An in-flight removal waits; a timed-out
/// or failed removal fails the start immediately. No registry lock is
/// held between polls.
fn wait_for_ready(
    network_id: &str,
    machine_id: &str,
    deadline: Instant,
) -> Result<Option<NetworkState>, String> {
    loop {
        // Only this machine's own removal and the network's own
        // `Removing` entry gate the start; a peer machine's removal on
        // this network is its own interface, not this start's.
        let own_removal = machine_removals().lock().unwrap().get(machine_id).cloned();
        let entry = network_states().lock().unwrap().get(network_id).copied();
        if let Some(NetworkEntry::Removing {
            progress: RemovalProgress::Unfinished,
            ..
        }) = entry
        {
            return Err(removal_unfinished_error(network_id));
        }
        if let Some(removal) = &own_removal
            && removal.progress == RemovalProgress::Unfinished
        {
            return Err(removal_unfinished_error(&removal.network_id));
        }
        let network_removing = matches!(entry, Some(NetworkEntry::Removing { .. }));
        match entry {
            Some(NetworkEntry::Running(state)) if own_removal.is_none() => {
                return Ok(Some(state));
            }
            None if own_removal.is_none() => return Ok(None),
            _ => {}
        }
        if Instant::now() >= deadline {
            let error_network = if network_removing {
                network_id
            } else {
                own_removal
                    .as_ref()
                    .map_or(network_id, |removal| removal.network_id.as_str())
            };
            eprintln!(
                "clankerd-network: network {error_network} vmnet removal has not finished after {} seconds; the network stays in the helper table until macOS finishes removing it or the helper restarts",
                REMOVAL_WAIT.as_secs()
            );
            return Err(removal_unfinished_error(error_network));
        }
        std::thread::sleep(REMOVAL_POLL);
    }
}

fn mark_removal_unfinished(network_id: &str, machine_id: &str, reason: &str) {
    let mut still_in_table = false;
    {
        let mut removals = machine_removals().lock().unwrap();
        if let Some(removal) = removals.get_mut(machine_id)
            && removal.network_id == network_id
        {
            removal.progress = RemovalProgress::Unfinished;
            still_in_table = true;
        }
    }
    {
        let mut states = network_states().lock().unwrap();
        if let Some(NetworkEntry::Removing { progress, .. }) = states.get_mut(network_id) {
            *progress = RemovalProgress::Unfinished;
            still_in_table = true;
        }
    }
    if still_in_table {
        eprintln!(
            "clankerd-network: network {network_id} vmnet interface removal {reason}; the network stays in the helper table until macOS finishes removing it or the helper restarts"
        );
    } else {
        eprintln!(
            "clankerd-network: network {network_id} vmnet interface removal {reason}; macOS has already finished removing it"
        );
    }
}

fn removal_finished(network_id: &str, machine_id: &str, success: bool) {
    let last_removal = {
        let mut removals = machine_removals().lock().unwrap();
        let matches_machine = removals
            .get(machine_id)
            .is_some_and(|removal| removal.network_id == network_id);
        if matches_machine {
            if success {
                removals.remove(machine_id);
            } else if let Some(removal) = removals.get_mut(machine_id) {
                removal.progress = RemovalProgress::Unfinished;
            }
        }
        !removals
            .values()
            .any(|removal| removal.network_id == network_id)
    };
    let mut states = network_states().lock().unwrap();
    let removing = matches!(states.get(network_id), Some(NetworkEntry::Removing { .. }));
    if success {
        if removing && last_removal {
            states.remove(network_id);
        }
    } else {
        if let Some(NetworkEntry::Removing { progress, .. }) = states.get_mut(network_id) {
            *progress = RemovalProgress::Unfinished;
        }
        eprintln!(
            "clankerd-network: late vmnet removal for network {network_id} did not succeed; the network stays in the helper table until the helper restarts"
        );
    }
}

#[allow(clippy::too_many_arguments)]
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
    // Every present subnet, chosen or automatic, in every request:
    // `choose` is skipped on a running network, so this is the only
    // range check a second machine's subnet gets. The family check
    // inside `validate` also rejects a subnet in the wrong field.
    // Each field holds at most one subnet, so there is at most one
    // per family to check.
    if let Some(spec) = ipv4 {
        crate::subnets::validate(crate::subnets::Family::Ipv4, spec.subnet)?;
    }
    if let Some(spec) = ipv6 {
        crate::subnets::validate(crate::subnets::Family::Ipv6, spec.subnet)?;
    }
    Ok(())
}

/// Subnets already taken: Clankerd's running or removing networks, plus
/// the Mac's own interface subnets (other tools and other state
/// directories). A network remains in the table until macOS finishes
/// removing it, so its subnets count as in use until then or until the
/// helper restarts.
fn in_use_subnets(states: &Networks) -> Result<Vec<(Subnet, String)>, String> {
    let mut in_use = Vec::new();
    for (id, entry) in states {
        let state = entry.state();
        for subnet in [state.ipv4, state.ipv6].into_iter().flatten() {
            in_use.push((subnet, format!("Clankerd network {id}")));
        }
    }
    in_use.extend(local_subnets()?);
    Ok(in_use)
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
    let network_id = sessions()
        .lock()
        .unwrap()
        .get(&connection)
        .map(|session| session.network_id.clone());
    let Some(network_id) = network_id else {
        return;
    };
    let slot = start_slot(&network_id);
    let _guard = slot.guard.lock().unwrap();
    let (session, last_of_network) = {
        let mut entries = sessions().lock().unwrap();
        let session = entries.remove(&connection);
        let last_of_network = session.as_ref().is_some_and(|session| {
            !entries
                .values()
                .any(|other| other.network_id == session.network_id)
        });
        (session, last_of_network)
    };
    if let Some(session) = session {
        begin_machine_removal(&session.machine_id, &session.network_id);
        if last_of_network {
            begin_network_removal(&session.network_id);
        }
        drop(session);
    }
}

fn shutdown() {
    sessions().lock().unwrap().clear();
    network_states().lock().unwrap().clear();
    machine_removals().lock().unwrap().clear();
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

    #[test]
    fn a_network_ends_with_its_last_machine_removal() {
        let network = "last-removal";
        let subnets = NetworkState {
            ipv4: None,
            ipv6: None,
        };
        network_states()
            .lock()
            .unwrap()
            .insert(network.into(), NetworkEntry::Running(subnets));
        begin_machine_removal("last-removal-a", network);
        begin_machine_removal("last-removal-b", network);
        begin_network_removal(network);
        removal_finished(network, "last-removal-a", true);
        assert!(network_states().lock().unwrap().contains_key(network));
        removal_finished(network, "last-removal-b", true);
        assert!(!network_states().lock().unwrap().contains_key(network));
    }

    #[test]
    fn starting_networks_reserve_different_subnets() {
        let first = "reserve-first";
        let second = "reserve-second";
        let third = "reserve-third";
        let first_state = claim_subnets(first, NetworkAttachmentMode::Shared, None, None).unwrap();
        let second_state =
            claim_subnets(second, NetworkAttachmentMode::Shared, None, None).unwrap();
        assert!(first_state.ipv4.is_some());
        assert!(second_state.ipv4.is_some());
        assert!(first_state.ipv6.is_some());
        assert!(second_state.ipv6.is_some());
        assert_ne!(first_state.ipv4, second_state.ipv4);
        assert_ne!(first_state.ipv6, second_state.ipv6);
        drop(Claim {
            network_id: first,
            release: true,
        });
        let third_state = claim_subnets(
            third,
            NetworkAttachmentMode::Shared,
            Some(SubnetSpec {
                subnet: first_state.ipv4.unwrap(),
                chosen: true,
            }),
            None,
        )
        .unwrap();
        assert_eq!(third_state.ipv4, first_state.ipv4);
        network_states().lock().unwrap().remove(second);
        network_states().lock().unwrap().remove(third);
    }
}
