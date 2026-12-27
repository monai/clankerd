use super::NetworkAttachmentSpec;
use crate::{Error, Result};
use clankerd_network_ipc::{Connection, Request, Response, Subnet, SubnetSpec};
use clankerd_proto::spawn::NetworkDeviceSpec;
use std::{path::Path, sync::Arc};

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
pub struct NetworkInterfaceHandle {
    pub packet: std::os::fd::OwnedFd,
    pub connection: Connection,
}
impl NetworkInterfaceHandle {
    pub fn open(device: &NetworkDeviceSpec) -> std::io::Result<Self> {
        let connection = Connection::connect()?;
        let reply = connection.request(&Request::Attach {
            network_id: device.network_id.clone(),
            mode: device.mode,
            bridge_interface: device.bridge_interface.clone(),
            machine_id: device.machine_id.clone(),
            ipv4: device.ipv4,
            ipv6: device.ipv6,
        })?;
        if !reply.response.connected {
            return Err(std::io::Error::other(
                "daemon did not acknowledge the requested network attachment",
            ));
        }
        save_reported_subnets(&device.state_dir, &device.network_id, &reply.response)?;
        Ok(Self {
            packet: reply
                .packet
                .ok_or_else(|| std::io::Error::other("daemon returned no packet socket"))?,
            connection,
        })
    }
}

/// Persist the subnets a helper attach reported, under the network
/// lock. IPv6 includes its link-local subnet when the helper reports
/// it; the link-local subnet is never sent back in an attach request.
pub fn save_reported_subnets(
    state_dir: &Path,
    network_id: &str,
    response: &Response,
) -> std::io::Result<()> {
    let ipv4: Vec<Subnet> = response
        .ipv4
        .iter()
        .copied()
        .filter(|subnet| subnet.is_ipv4())
        .collect();
    let ipv6: Vec<Subnet> = response
        .ipv6
        .iter()
        .copied()
        .filter(|subnet| subnet.is_ipv6())
        .collect();
    if ipv4.is_empty() && ipv6.is_empty() {
        return Ok(());
    }
    let store = crate::store::Store::open(state_dir).map_err(std::io::Error::other)?;
    let networks =
        crate::networks::VirtualNetworkStore::lock(&store).map_err(std::io::Error::other)?;
    networks
        .save_reported_subnets(network_id, ipv4, ipv6)
        .map_err(std::io::Error::other)
}

/// The attach spec for one family part, or `None` when it has no
/// subnet known yet (a missing subnet means automatic).
fn family_spec(part: &crate::FamilyPart) -> Option<SubnetSpec> {
    let subnet = part.routable_subnet()?;
    Some(SubnetSpec {
        subnet,
        chosen: part.chosen,
    })
}

impl NetworkAttachmentManager {
    pub(crate) fn prepare_device(&self, spec: &NetworkAttachmentSpec) -> Result<NetworkDeviceSpec> {
        let network = spec
            .network
            .as_ref()
            .expect("attached machine has a network");
        // Contact the helper for every networked boot, not only bridged
        // ones: the helper checks this process's code signature before
        // handling any message, so a rejected caller fails here instead
        // of only in the vmspawn process it starts next.
        let response = self.request(&Request::List {})?;
        if let Some(interface) = &network.bridge_interface {
            super::bridge::validate_interface(interface, &response.interfaces)?;
        }
        Ok(NetworkDeviceSpec {
            network_id: network.id.clone(),
            mode: network.mode.network_attachment_mode(),
            bridge_interface: network.bridge_interface.clone(),
            machine_id: spec.machine_id.clone(),
            ipv4: family_spec(&network.ipv4),
            ipv6: family_spec(&network.ipv6),
            state_dir: spec.state_dir.clone(),
            mac: machine_mac(&spec.machine_id),
        })
    }

    pub(crate) fn connected(&self, machine_id: &str) -> bool {
        self.request(&Request::Status {
            machine_id: machine_id.to_owned(),
        })
        .is_ok_and(|response| response.connected)
    }
}
fn machine_mac(id: &str) -> [u8; 6] {
    let mut mac = [0x02, 0, 0, 0, 0, 0];
    for (i, byte) in mac[1..].iter_mut().enumerate() {
        *byte = u8::from_str_radix(&id[2 * i..2 * i + 2], 16).unwrap();
    }
    mac
}
