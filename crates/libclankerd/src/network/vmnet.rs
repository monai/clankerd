use super::NetworkAttachmentSpec;
use crate::{Error, NetworkAttachmentMode, Result};
use clankerd_network_ipc::{Connection, NetworkInterfaceSettings, Request, Response};
use clankerd_proto::spawn::NetworkDeviceSpec;
use std::{fs, path::Path, sync::Arc};

pub trait NetworkHelperTransport: Send + Sync {
    fn request(&self, request: &Request) -> std::io::Result<Response>;
}
struct SystemNetworkHelperTransport;
impl NetworkHelperTransport for SystemNetworkHelperTransport {
    fn request(&self, request: &Request) -> std::io::Result<Response> {
        Connection::connect()?
            .request(request)
            .map(|reply| reply.response)
    }
}
/// Controls native interfaces owned by the system network helper.
pub struct NetworkAttachmentManager {
    transport: Arc<dyn NetworkHelperTransport>,
}
impl Default for NetworkAttachmentManager {
    fn default() -> Self {
        Self {
            transport: Arc::new(SystemNetworkHelperTransport),
        }
    }
}
impl NetworkAttachmentManager {
    pub fn with_transport(transport: Arc<dyn NetworkHelperTransport>) -> Self {
        Self { transport }
    }
    fn request(&self, request: &Request) -> Result<Response> {
        self.transport
            .request(request)
            .map_err(|e| Error::unavailable(e.to_string()))
    }
}
#[derive(serde::Serialize, serde::Deserialize)]
struct NetworkAttachmentLease {
    machine_dir: String,
    generation: String,
}
const LEASE_FILE: &str = "network-attachment-lease.json";
pub struct NetworkInterfaceHandle {
    pub packet: std::os::fd::OwnedFd,
    pub connection: Connection,
}
impl NetworkInterfaceHandle {
    pub fn open(device: &NetworkDeviceSpec) -> std::io::Result<Self> {
        let connection = Connection::connect()?;
        let reply = connection.request(&Request::Create {
            key: device.key.clone(),
            settings: device.settings.clone(),
        })?;
        if !reply.response.connected {
            return Err(std::io::Error::other(
                "daemon did not acknowledge the requested network prefix",
            ));
        }
        let requested = device
            .settings
            .ipv6_prefix
            .as_deref()
            .map(str::parse::<std::net::Ipv6Addr>)
            .transpose()
            .map_err(std::io::Error::other)?;
        let returned = reply
            .response
            .ipv6_prefix
            .as_deref()
            .map(str::parse::<std::net::Ipv6Addr>)
            .transpose()
            .map_err(std::io::Error::other)?;
        if let Some(returned) = returned
            && Some(returned) != requested
        {
            return Err(std::io::Error::other(format!(
                "daemon returned IPv6 prefix {returned} instead of requested {requested:?}"
            )));
        }
        let generation = reply
            .response
            .generation
            .filter(|g| !g.is_empty())
            .ok_or_else(|| std::io::Error::other("daemon returned no interface generation"))?;
        let temporary = Path::new(&device.key).join("network-attachment-lease.tmp");
        fs::write(
            &temporary,
            serde_json::to_vec(&NetworkAttachmentLease {
                machine_dir: device.key.clone(),
                generation,
            })?,
        )?;
        fs::rename(temporary, Path::new(&device.key).join(LEASE_FILE))?;
        Ok(Self {
            packet: reply
                .packet
                .ok_or_else(|| std::io::Error::other("daemon returned no packet socket"))?,
            connection,
        })
    }
}
fn read_lease(dir: &Path) -> Option<NetworkAttachmentLease> {
    serde_json::from_slice(&fs::read(dir.join(LEASE_FILE)).ok()?).ok()
}
impl NetworkAttachmentManager {
    pub(crate) fn prepare_device(&self, spec: &NetworkAttachmentSpec) -> Result<NetworkDeviceSpec> {
        // The network's mode is authoritative; a bridged machine has no
        // network, so fall back to the stored attachment mode.
        let mode = spec
            .network
            .as_ref()
            .map(|network| network.mode.network_attachment_mode())
            .unwrap_or(spec.network_attachment_mode);
        if mode == NetworkAttachmentMode::Shared
            && spec
                .network
                .as_ref()
                .and_then(|network| network.ipv6_prefix)
                .is_none()
        {
            return Err(Error::invalid_parameter(
                "shared attachment requires its virtual network's persisted IPv6 prefix",
            ));
        }
        if mode == NetworkAttachmentMode::Bridged {
            let interface = spec.bridge_interface.as_deref().unwrap();
            let supported = self.request(&Request::List {})?.interfaces;
            super::bridge::validate_interface(interface, &supported)?;
        }
        self.stop(spec)?;
        let key = spec.machine_dir.to_string_lossy().into_owned();
        let settings = interface_settings(spec, mode)?;
        Ok(NetworkDeviceSpec {
            key,
            settings,
            mac: machine_mac(&spec.machine_id),
        })
    }

    pub(crate) fn stop(&self, spec: &NetworkAttachmentSpec) -> Result<()> {
        if let Some(lease) = read_lease(&spec.machine_dir) {
            self.request(&Request::Stop {
                key: lease.machine_dir,
                generation: lease.generation,
            })?;
            match fs::remove_file(spec.machine_dir.join(LEASE_FILE)) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    pub(crate) fn connected(&self, spec: &NetworkAttachmentSpec) -> bool {
        read_lease(&spec.machine_dir).is_some_and(|lease| {
            self.request(&Request::Status {
                key: lease.machine_dir,
                generation: lease.generation,
            })
            .is_ok_and(|response| response.connected)
        })
    }
}
fn interface_settings(
    spec: &NetworkAttachmentSpec,
    mode: NetworkAttachmentMode,
) -> Result<NetworkInterfaceSettings> {
    let bridged = mode == NetworkAttachmentMode::Bridged;
    // Bridged machines take their addresses from the LAN, so the subnet
    // string is only a placeholder for the egress policy; the address
    // range itself is left unset below.
    let subnet = match &spec.network {
        Some(network) => network.subnet.clone(),
        None if bridged => crate::Ipv4Subnet {
            address: std::net::Ipv4Addr::new(192, 168, 105, 0),
            prefix_len: 24,
        },
        None => {
            return Err(Error::invalid_parameter("machine has no network to attach"));
        }
    };
    let (start, end, mask) = subnet.addresses()?;
    Ok(NetworkInterfaceSettings {
        interface_id: interface_identity(&format!(
            "{}:{}",
            unsafe { libc::getuid() },
            spec.machine_id
        )),
        network_attachment_mode: mode,
        start_address: (!bridged).then(|| start.to_string()),
        end_address: (!bridged).then(|| end.to_string()),
        subnet_mask: (!bridged).then(|| mask.to_string()),
        ipv6_prefix: spec
            .network
            .as_ref()
            .and_then(|network| network.ipv6_prefix)
            .map(|p| p.to_string()),
        bridge_interface: spec.bridge_interface.clone(),
        subnet: format!("{}/{}", subnet.address, subnet.prefix_len),
    })
}
fn identity_bytes(id: &str) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(id.as_bytes()).into()
}
fn machine_mac(id: &str) -> [u8; 6] {
    let hash = identity_bytes(id);
    [0x02, hash[1], hash[2], hash[3], hash[4], hash[5]]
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
