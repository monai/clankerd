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
    #[serde(
        serialize_with = "serialize_ip_address",
        deserialize_with = "deserialize_ip_address"
    )]
    pub address: std::net::IpAddr,
    pub prefix_len: u8,
}
fn serialize_ip_address<S: serde::Serializer>(
    address: &std::net::IpAddr,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&address.to_string())
}
fn deserialize_ip_address<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<std::net::IpAddr, D::Error> {
    let address = <String as serde::Deserialize>::deserialize(deserializer)?;
    address
        .parse::<std::net::IpAddr>()
        .map_err(<D::Error as serde::de::Error>::custom)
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
    /// Check a subnet a developer may choose: IPv4 RFC 1918 /8 through
    /// /30, or IPv6 `fd00::/8` /64, aligned in both cases.
    pub fn validate(&self) -> Result<(), String> {
        match self.address {
            std::net::IpAddr::V4(address) => {
                if !(8..=30).contains(&self.prefix_len) {
                    return Err(
                        "IPv4 subnet must be private (RFC1918) with prefix /8 through /30".into(),
                    );
                }
                let mask = u32::MAX << (32 - self.prefix_len);
                let base = u32::from(address);
                let end = std::net::Ipv4Addr::from(base | !mask);
                if base & !mask != 0 || !address.is_private() || !end.is_private() {
                    return Err("IPv4 subnet must be aligned and private (RFC1918)".into());
                }
                Ok(())
            }
            std::net::IpAddr::V6(address) => {
                if self.prefix_len != 64
                    || address.octets()[0] != 0xfd
                    || u128::from(address) & u128::from(u64::MAX) != 0
                {
                    return Err("IPv6 subnet must be an aligned /64 from fd00::/8".into());
                }
                Ok(())
            }
        }
    }
}
impl std::str::FromStr for Subnet {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (address, prefix) = text.split_once('/').ok_or_else(|| {
            "expected a subnet in CIDR notation, e.g. 192.168.109.0/24 or fd42:1::/64".to_owned()
        })?;
        let network = Self {
            address: address.parse().map_err(|_| "subnet needs an IP address")?,
            prefix_len: prefix
                .parse()
                .map_err(|_| "subnet needs a numeric prefix")?,
        };
        network.validate()?;
        Ok(network)
    }
}

/// A subnet as requested for one family: chosen by the developer, or an
/// automatic subnet the helper has already reported and the library
/// saved for the network.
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
    /// interface when that connection drops. `ipv4`/`ipv6` carry a subnet
    /// only when one is known yet; a missing subnet means automatic, and
    /// the helper picks one on first start. Bridged networks carry no
    /// subnets: the LAN supplies addresses.
    Attach {
        network_id: String,
        mode: NetworkAttachmentMode,
        bridge_interface: Option<String>,
        machine_id: String,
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
    use super::{NetworkAttachmentMode, Subnet};

    #[test]
    fn subnet_validate_and_parse_cover_good_bad_unaligned_public_and_wrong_length() {
        fn subnet(address: &str, prefix_len: u8) -> Subnet {
            Subnet {
                address: address.parse().unwrap(),
                prefix_len,
            }
        }
        for good in [subnet("192.168.105.0", 24), subnet("fd42:1::", 64)] {
            good.validate().unwrap();
        }
        assert_eq!(
            "192.168.105.0/24".parse::<Subnet>().unwrap(),
            subnet("192.168.105.0", 24)
        );
        assert_eq!(
            "fd42:1::/64".parse::<Subnet>().unwrap(),
            subnet("fd42:1::", 64)
        );
        for bad in [
            subnet("192.168.105.1", 24),
            subnet("fd42:1::1", 64),
            subnet("8.8.8.0", 24),
            subnet("2001:db8::", 64),
            subnet("192.168.105.0", 31),
            subnet("fd42::", 63),
        ] {
            assert!(bad.validate().is_err(), "{bad:?}");
        }
        for bad in [
            "192.168.105.1/24",
            "fd42:1::1/64",
            "8.8.8.0/24",
            "2001:db8::/64",
            "192.168.105.0/31",
            "fd42::/63",
        ] {
            assert!(bad.parse::<Subnet>().is_err(), "{bad}");
        }
    }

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
