#[cfg(not(target_os = "macos"))]
use std::io;
use std::os::fd::OwnedFd;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NetworkAttachmentMode {
    #[default]
    Shared,
    HostOnly,
    Bridged,
}
impl NetworkAttachmentMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::HostOnly => "host-only",
            Self::Bridged => "bridged",
        }
    }
}

impl std::str::FromStr for NetworkAttachmentMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = serde::de::value::StrDeserializer::<serde::de::value::Error>::new(value);
        serde::Deserialize::deserialize(value)
            .map_err(|_| "network attachment mode must be shared, host-only or bridged".into())
    }
}

/// One subnet, for either IP family. `address` is the network address
/// and `prefix_len` its prefix length (a /24 for IPv4, a /64 for IPv6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subnet {
    pub address: std::net::IpAddr,
    pub prefix_len: u8,
}
impl Subnet {
    pub const fn is_ipv4(self) -> bool {
        matches!(self.address, std::net::IpAddr::V4(_))
    }
    pub const fn is_ipv6(self) -> bool {
        matches!(self.address, std::net::IpAddr::V6(_))
    }
    /// The IPv6 link-local subnet (`fe80::/64`); present in a reply when
    /// the network has IPv6, and never sent back in an attach request.
    pub fn is_link_local(self) -> bool {
        self.prefix_len == 64
            && matches!(self.address, std::net::IpAddr::V6(addr) if addr.is_unicast_link_local())
    }
}

/// A subnet as requested for one family: chosen by the developer, or an
/// automatic subnet the helper/library has already saved for the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubnetSpec {
    pub subnet: Subnet,
    pub chosen: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    /// Attach one machine to a network. The VM process makes this request
    /// so the connection ends with it; the helper frees the machine's
    /// interface when that connection drops. `has_ipv4`/`has_ipv6` mark
    /// which families the network has; `ipv4`/`ipv6` carry a subnet only
    /// when one is known yet (a present family with no subnet is
    /// automatic, and the helper picks one on first start). Bridged
    /// networks carry no subnets: the LAN supplies addresses.
    Attach {
        network_id: String,
        mode: NetworkAttachmentMode,
        bridge_interface: Option<String>,
        machine_id: String,
        has_ipv4: bool,
        has_ipv6: bool,
        ipv4: Option<SubnetSpec>,
        ipv6: Option<SubnetSpec>,
    },
    Status {
        machine_id: String,
    },
    List {},
}

#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    /// Subnets the network has, per family. IPv6 includes its link-local
    /// subnet when the network has IPv6, after any routable subnet.
    pub ipv4: Vec<Subnet>,
    pub ipv6: Vec<Subnet>,
    pub connected: bool,
    pub interfaces: Vec<String>,
}

#[cfg(target_os = "macos")]
mod codec;
#[cfg(target_os = "macos")]
mod ffi;
#[cfg(target_os = "macos")]
mod transport;
#[cfg(target_os = "macos")]
mod xpc;

#[derive(Debug, Clone, Copy)]
pub struct Caller {
    pub uid: u32,
    pub connection: u64,
}

/// A successful domain reply, owning any socket until XPC duplicates it.
pub struct Reply {
    pub response: Response,
    pub packet: Option<OwnedFd>,
}

/// Rust hooks; the IPC crate owns decoding, errors, ownership and C callbacks.
/// Hooks must not panic: unwinding across the C callback boundary aborts the process.
pub struct Server {
    pub request: fn(Request, Caller) -> Result<Reply, String>,
    pub disconnected: fn(u64),
    pub shutdown: fn(),
}

#[cfg(target_os = "macos")]
pub use transport::{Connection, serve};

#[cfg(not(target_os = "macos"))]
pub struct Connection;
#[cfg(not(target_os = "macos"))]
impl Connection {
    pub fn connect() -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "network daemon requires macOS",
        ))
    }
    pub fn request(&self, _: &Request) -> io::Result<Reply> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "network daemon requires macOS",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::NetworkAttachmentMode;

    #[test]
    fn network_attachment_modes_use_canonical_wire_names() {
        for (mode, name) in [
            (NetworkAttachmentMode::Shared, "shared"),
            (NetworkAttachmentMode::HostOnly, "host-only"),
            (NetworkAttachmentMode::Bridged, "bridged"),
        ] {
            assert_eq!(mode.as_str(), name);
            assert_eq!(name.parse::<NetworkAttachmentMode>().unwrap(), mode);
            let wire = serde_json::to_value(mode).unwrap();
            assert_eq!(wire, name);
            assert_eq!(
                serde_json::from_value::<NetworkAttachmentMode>(wire).unwrap(),
                mode
            );
        }
    }
}
