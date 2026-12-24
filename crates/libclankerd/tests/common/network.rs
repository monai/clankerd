use clankerd_network_ipc::{NetworkAttachmentMode, Request, Response, Subnet, SubnetSpec};
use libclankerd::network::NetworkHelperTransport;
use std::{collections::BTreeMap, io, net::IpAddr, sync::Mutex};

/// One attach request, as the simulated helper saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachRecord {
    pub network_id: String,
    pub mode: NetworkAttachmentMode,
    pub bridge_interface: Option<String>,
    pub machine_id: String,
    pub has_ipv4: bool,
    pub has_ipv6: bool,
    pub ipv4: Option<SubnetSpec>,
    pub ipv6: Option<SubnetSpec>,
}

#[derive(Default)]
pub struct Service {
    /// Machine ID -> network ID for machines with a live attachment.
    pub entries: Mutex<BTreeMap<String, String>>,
    pub history: Mutex<Vec<AttachRecord>>,
    pub failure: Mutex<Option<String>>,
    pub wrong_prefix: bool,
    pub missing_prefix: bool,
    /// When set, attach replies report this IPv4 subnet instead of
    /// the requested one, as if the helper picked a new subnet.
    pub reported_ipv4: Option<Subnet>,
}
impl Service {
    pub fn last(&self) -> AttachRecord {
        self.history.lock().unwrap().last().unwrap().clone()
    }
    pub fn count(&self) -> usize {
        self.entries.lock().unwrap().len()
    }
}
impl NetworkHelperTransport for Service {
    fn request(&self, request: &Request) -> io::Result<Response> {
        if let Some(error) = self.failure.lock().unwrap().as_ref() {
            return Err(io::Error::other(error.clone()));
        }
        let mut response = Response::default();
        match request {
            Request::List {} => response.interfaces = vec!["en0".into(), "en1".into()],
            Request::Attach {
                network_id,
                mode,
                bridge_interface,
                machine_id,
                has_ipv4,
                has_ipv6,
                ipv4,
                ipv6,
            } => {
                self.history.lock().unwrap().push(AttachRecord {
                    network_id: network_id.clone(),
                    mode: *mode,
                    bridge_interface: bridge_interface.clone(),
                    machine_id: machine_id.clone(),
                    has_ipv4: *has_ipv4,
                    has_ipv6: *has_ipv6,
                    ipv4: *ipv4,
                    ipv6: *ipv6,
                });
                response.ipv4 = self
                    .reported_ipv4
                    .map(|subnet| vec![subnet])
                    .unwrap_or_else(|| ipv4.map(|spec| vec![spec.subnet]).unwrap_or_default());
                response.ipv6 = if self.wrong_prefix {
                    vec![Subnet {
                        address: "fd42:bad::".parse::<IpAddr>().unwrap(),
                        prefix_len: 64,
                    }]
                } else if self.missing_prefix {
                    Vec::new()
                } else {
                    ipv6.map(|spec| vec![spec.subnet]).unwrap_or_default()
                };
                // Like the daemon, a reply for a network with IPv6
                // also carries its link-local subnet.
                if *has_ipv6 && *mode != NetworkAttachmentMode::Bridged {
                    response.ipv6.push(Subnet {
                        address: "fe80::".parse::<IpAddr>().unwrap(),
                        prefix_len: 64,
                    });
                }
                response.connected = true;
                // A wrong reported prefix fails the attach in the
                // daemon, so the machine never becomes attached.
                if !self.wrong_prefix {
                    self.entries
                        .lock()
                        .unwrap()
                        .insert(machine_id.clone(), network_id.clone());
                }
            }
            Request::Status { machine_id } => {
                response.connected = self.entries.lock().unwrap().contains_key(machine_id);
            }
        }
        Ok(response)
    }
}
