use super::NetworkAttachmentSpec;
use crate::{Error, Result};
use clankerd_network_ipc::{Connection, Request, Response, Subnet, SubnetSpec};
use clankerd_proto::spawn::NetworkDeviceSpec;
use std::{net::IpAddr, path::Path, sync::Arc};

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
            has_ipv4: device.has_ipv4,
            has_ipv6: device.has_ipv6,
            ipv4: device.ipv4,
            ipv6: device.ipv6,
        })?;
        if !reply.response.connected {
            return Err(std::io::Error::other(
                "daemon did not acknowledge the requested network attachment",
            ));
        }
        // A missing reported IPv6 subnet is accepted (ticket 03): the
        // helper takes the requested one as granted. A different
        // routable subnet means the machine joined another tool's
        // network. Link-local is not a routable subnet.
        let reported_ipv6 = routable_ipv6(&reply.response);
        if let (Some(reported), Some(requested)) = (reported_ipv6, device.ipv6)
            && reported.address != requested.subnet.address
        {
            return Err(std::io::Error::other(format!(
                "daemon returned IPv6 subnet {}/{} instead of requested {}",
                reported.address, reported.prefix_len, requested.subnet.address
            )));
        }
        // Save the reported subnets before the boot can fail, so the
        // next start sends them.
        save_reported_subnets(&device.state_dir, &device.network_id, &reply.response)?;
        Ok(Self {
            packet: reply
                .packet
                .ok_or_else(|| std::io::Error::other("daemon returned no packet socket"))?,
            connection,
        })
    }
}

/// The routable IPv6 subnet in a reply, ignoring link-local.
fn routable_ipv6(response: &Response) -> Option<Subnet> {
    response
        .ipv6
        .iter()
        .copied()
        .find(|s| s.is_ipv6() && !s.is_link_local())
}

/// Persist the subnets a helper attach reported, under the network
/// lock. IPv6 includes its link-local subnet when the helper reports
/// it; the link-local subnet is never sent back in an attach request.
pub fn save_reported_subnets(
    state_dir: &Path,
    network_id: &str,
    response: &Response,
) -> std::io::Result<()> {
    let ipv4: Vec<crate::Subnet> = response
        .ipv4
        .iter()
        .copied()
        .filter(|subnet| subnet.is_ipv4())
        .map(|subnet| match subnet.address {
            IpAddr::V4(address) => crate::Subnet {
                address: IpAddr::V4(address),
                prefix_len: subnet.prefix_len,
            },
            IpAddr::V6(_) => unreachable!("is_ipv4 checked"),
        })
        .collect();
    let ipv6: Vec<crate::Subnet> = response
        .ipv6
        .iter()
        .copied()
        .filter(|subnet| subnet.is_ipv6())
        .map(|subnet| match subnet.address {
            IpAddr::V6(address) => crate::Subnet {
                address: IpAddr::V6(address),
                prefix_len: subnet.prefix_len,
            },
            IpAddr::V4(_) => unreachable!("is_ipv6 checked"),
        })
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

/// The attach spec for one family part, or `None` when the family is
/// absent or has no subnet known yet (the helper marks the family
/// present and picks an automatic subnet on first start).
fn family_spec(part: Option<&crate::FamilyPart>) -> Option<SubnetSpec> {
    let part = part?;
    let subnet = part.routable_subnet()?;
    Some(SubnetSpec {
        subnet: Subnet {
            address: subnet.address,
            prefix_len: subnet.prefix_len,
        },
        chosen: part.chosen,
    })
}

impl NetworkAttachmentManager {
    pub(crate) fn prepare_device(&self, spec: &NetworkAttachmentSpec) -> Result<NetworkDeviceSpec> {
        let network = spec
            .network
            .as_ref()
            .ok_or_else(|| Error::invalid_parameter("machine has no network to attach"))?;
        let mode = network.mode.network_attachment_mode();
        if mode == clankerd_network_ipc::NetworkAttachmentMode::Bridged {
            let interface = network.bridge_interface.as_deref().ok_or_else(|| {
                Error::invalid_parameter(
                    "bridged networking requires an explicit physical bridge interface name",
                )
            })?;
            let supported = self.request(&Request::List {})?.interfaces;
            super::bridge::validate_interface(interface, &supported)?;
        }
        // No stop first: the connection ends with the previous VM
        // process, and the helper frees its interface when it ends.
        Ok(NetworkDeviceSpec {
            network_id: network.id.clone(),
            mode,
            bridge_interface: network.bridge_interface.clone(),
            machine_id: spec.machine_id.clone(),
            has_ipv4: network.ipv4.is_some(),
            has_ipv6: network.ipv6.is_some(),
            ipv4: family_spec(network.ipv4.as_ref()),
            ipv6: family_spec(network.ipv6.as_ref()),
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
fn identity_bytes(id: &str) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(id.as_bytes()).into()
}
fn machine_mac(id: &str) -> [u8; 6] {
    let hash = identity_bytes(id);
    [0x02, hash[1], hash[2], hash[3], hash[4], hash[5]]
}
