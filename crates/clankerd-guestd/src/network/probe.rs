//! Observe IPv6 link reachability and TCP connectivity for each address family.
use clankerd_proto::guest::{
    ExternalConnectivity, NetworkProbeEndpoints, NetworkProbeObservation, NetworkStatus,
};
use std::ffi::CString;
use std::io;
use std::net::TcpStream;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TIMEOUT: Duration = Duration::from_secs(2);
const INTERVAL: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_secs(1);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static RESULTS: Mutex<[Option<(String, NetworkProbeObservation)>; 2]> = Mutex::new([None, None]);

pub fn start_without_interface(endpoints: NetworkProbeEndpoints) {
    start_on(None, endpoints);
}

pub fn start_on_interface(interface: String, endpoints: NetworkProbeEndpoints) {
    start_on(Some(interface), endpoints);
}

fn start_on(interface: Option<String>, endpoints: NetworkProbeEndpoints) {
    for (index, destination) in [endpoints.ipv4, endpoints.ipv6].into_iter().enumerate() {
        let interface = interface.clone();
        std::thread::spawn(move || {
            let mut previous = String::new();
            let mut next = std::time::Instant::now();
            loop {
                let key = interface
                    .as_ref()
                    .map(|interface| configuration(&super::snapshot::read(interface), index))
                    .unwrap_or_default();
                if key == previous && std::time::Instant::now() < next {
                    std::thread::sleep(POLL);
                    continue;
                }
                previous = key.clone();
                next = std::time::Instant::now() + INTERVAL;
                let mapped_ipv4 = matches!(destination.ip(), std::net::IpAddr::V6(address) if address.to_ipv4_mapped().is_some());
                let result = if destination.is_ipv4() == (index == 0) && !mapped_ipv4 {
                    TcpStream::connect_timeout(&destination, TIMEOUT).map(|_| ())
                } else {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "destination belongs to the wrong IP family",
                    ))
                };
                let checked_at_unix_seconds = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                let diagnostic = match &result {
                    Ok(()) => format!(
                        "TCP connection to {destination} succeeded; other destinations are unverified"
                    ),
                    Err(error) => format!(
                        "TCP connection to {destination} failed: {error}; other destinations are unverified"
                    ),
                };
                RESULTS.lock().unwrap_or_else(|error| error.into_inner())[index] = Some((
                    key,
                    NetworkProbeObservation {
                        destination,
                        connected: result.is_ok(),
                        checked_at_unix_seconds,
                        diagnostic,
                    },
                ));
                std::thread::sleep(POLL);
            }
        });
    }
}

fn configuration(status: &NetworkStatus, index: usize) -> String {
    let v4 = index == 0;
    let family = if v4 { &status.ipv4 } else { &status.ipv6 };
    serde_json::to_string(&(
        status
            .address_details
            .iter()
            .filter(|a| a.address.is_ipv4() == v4)
            .collect::<Vec<_>>(),
        status
            .routes
            .iter()
            .filter(|r| r.destination.is_ipv4() == v4)
            .collect::<Vec<_>>(),
        &status.nameservers,
        family.local_available,
        family.default_route,
        super::client_running(),
        GENERATION.load(Ordering::Relaxed),
    ))
    .unwrap_or_default()
}

pub fn invalidate() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    *RESULTS.lock().unwrap_or_else(|error| error.into_inner()) = [None, None];
}

pub fn apply(status: &mut NetworkStatus) {
    let keys = [configuration(status, 0), configuration(status, 1)];
    let mut results = RESULTS.lock().unwrap_or_else(|error| error.into_inner());
    for (index, family) in [&mut status.ipv4, &mut status.ipv6].into_iter().enumerate() {
        if results[index]
            .as_ref()
            .is_some_and(|(key, _)| !key.is_empty() && *key != keys[index])
        {
            results[index] = None;
        }
        if let Some((key, observation)) = &results[index] {
            if !key.is_empty() && !family.local_available {
                family.external = ExternalConnectivity::Unavailable;
                continue;
            }
            family.external = if observation.connected {
                ExternalConnectivity::Available
            } else {
                ExternalConnectivity::Unavailable
            };
            family.probe = Some(observation.clone());
        }
    }
}

/// An echo reply from another address provides IPv6 link evidence without router advertisements.
pub fn ipv6_link_reachable(interface: &str) -> io::Result<bool> {
    let name = CString::new(interface).map_err(io::Error::other)?;
    unsafe {
        let index = libc::if_nametoindex(name.as_ptr());
        if index == 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = libc::socket(
            libc::AF_INET6,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            libc::IPPROTO_ICMPV6,
        );
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let socket = OwnedFd::from_raw_fd(fd);
        let timeout = libc::timeval {
            tv_sec: 0,
            tv_usec: 200_000,
        };
        if libc::setsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            &timeout as *const _ as _,
            std::mem::size_of_val(&timeout) as _,
        ) != 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut destination: libc::sockaddr_in6 = std::mem::zeroed();
        destination.sin6_family = libc::AF_INET6 as _;
        destination.sin6_scope_id = index;
        destination.sin6_addr.s6_addr = [0xff, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        let mut request = [0u8; 24];
        request[0] = 128;
        use std::io::Read;
        std::fs::File::open("/dev/urandom")?.read_exact(&mut request[8..])?;
        if libc::sendto(
            socket.as_raw_fd(),
            request.as_ptr() as _,
            request.len(),
            0,
            &destination as *const _ as _,
            std::mem::size_of_val(&destination) as _,
        ) < 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut response = [0u8; 2048];
        let mut source: libc::sockaddr_in6 = std::mem::zeroed();
        let mut size = std::mem::size_of_val(&source) as libc::socklen_t;
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(200);
        loop {
            if std::time::Instant::now() >= deadline {
                return Ok(false);
            }
            let count = libc::recvfrom(
                socket.as_raw_fd(),
                response.as_mut_ptr() as _,
                response.len(),
                0,
                &mut source as *mut _ as _,
                &mut size,
            );
            if count < 0 {
                return Ok(false);
            }
            if count as usize == request.len()
                && response[0] == 129
                && response[8..24] == request[8..]
            {
                let local = super::snapshot::read_addresses(interface);
                let responder =
                    std::net::IpAddr::V6(std::net::Ipv6Addr::from(source.sin6_addr.s6_addr));
                if !local.contains(&responder) {
                    return Ok(true);
                }
            }
        }
    }
}
