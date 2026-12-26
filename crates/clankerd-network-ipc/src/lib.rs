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
    use super::{NetworkAttachmentMode, Request, Response, Subnet, SubnetSpec};
    use serde::ser::{
        Serialize, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant,
        SerializeTuple, SerializeTupleStruct, SerializeTupleVariant, Serializer,
    };
    use serde_json::Value;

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

    #[test]
    fn attach_with_subnets_round_trips_across_non_human_readable_serialization_and_content_replay()
    {
        let request = Request::Attach {
            network_id: "network-1".into(),
            mode: NetworkAttachmentMode::HostOnly,
            bridge_interface: None,
            machine_id: "machine-1".into(),
            ipv4: Some(SubnetSpec {
                subnet: Subnet {
                    address: "192.168.231.0".parse().unwrap(),
                    prefix_len: 24,
                },
                chosen: true,
            }),
            ipv6: Some(SubnetSpec {
                subnet: Subnet {
                    address: "fd42::".parse().unwrap(),
                    prefix_len: 64,
                },
                chosen: false,
            }),
        };
        let wire = request.serialize(WireSerializer).unwrap();
        assert_eq!(
            serde_json::from_value::<Request>(wire.clone()).unwrap(),
            request
        );
        assert_eq!(wire["action"], Value::from("attach"));
        assert_eq!(
            wire["ipv4"]["subnet"]["address"],
            Value::from("192.168.231.0")
        );
        assert_eq!(wire["ipv6"]["subnet"]["address"], Value::from("fd42::"));

        let response = Response {
            ipv4: vec![Subnet {
                address: "192.168.231.0".parse().unwrap(),
                prefix_len: 24,
            }],
            ipv6: vec![Subnet {
                address: "fd42::".parse().unwrap(),
                prefix_len: 64,
            }],
            connected: true,
            interfaces: vec!["bridge1".into()],
        };
        let wire = response.serialize(WireSerializer).unwrap();
        assert_eq!(
            serde_json::from_value::<Response>(wire.clone()).unwrap(),
            response
        );
        assert_eq!(wire["ipv4"][0]["address"], Value::from("192.168.231.0"));
        assert_eq!(wire["ipv6"][0]["address"], Value::from("fd42::"));
    }

    struct WireSerializer;

    fn wire_error(message: &'static str) -> serde_json::Error {
        <serde_json::Error as serde::ser::Error>::custom(message)
    }

    macro_rules! wire_number {
        ($method:ident, $ty:ty) => {
            fn $method(self, value: $ty) -> Result<Value, serde_json::Error> {
                Ok(Value::from(value))
            }
        };
    }

    impl Serializer for WireSerializer {
        type Ok = Value;
        type Error = serde_json::Error;
        type SerializeSeq = WireSeq;
        type SerializeTuple = WireSeq;
        type SerializeTupleStruct = WireSeq;
        type SerializeTupleVariant = WireSeq;
        type SerializeMap = WireDict;
        type SerializeStruct = WireDict;
        type SerializeStructVariant = WireDict;

        wire_number!(serialize_bool, bool);
        wire_number!(serialize_i8, i8);
        wire_number!(serialize_i16, i16);
        wire_number!(serialize_i32, i32);
        wire_number!(serialize_i64, i64);
        wire_number!(serialize_u8, u8);
        wire_number!(serialize_u16, u16);
        wire_number!(serialize_u32, u32);
        wire_number!(serialize_u64, u64);
        wire_number!(serialize_f32, f32);
        wire_number!(serialize_f64, f64);

        fn serialize_i128(self, value: i128) -> Result<Value, Self::Error> {
            Ok(Value::from(
                i64::try_from(value).map_err(|_| wire_error("i128 out of range"))?,
            ))
        }
        fn serialize_u128(self, value: u128) -> Result<Value, Self::Error> {
            Ok(Value::from(
                u64::try_from(value).map_err(|_| wire_error("u128 out of range"))?,
            ))
        }
        fn serialize_char(self, value: char) -> Result<Value, Self::Error> {
            Ok(Value::String(value.to_string()))
        }
        fn serialize_str(self, value: &str) -> Result<Value, Self::Error> {
            Ok(Value::String(value.to_owned()))
        }
        fn serialize_bytes(self, value: &[u8]) -> Result<Value, Self::Error> {
            Ok(Value::Array(
                value.iter().map(|byte| Value::from(*byte)).collect(),
            ))
        }
        fn serialize_none(self) -> Result<Value, Self::Error> {
            Ok(Value::Null)
        }
        fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<Value, Self::Error> {
            value.serialize(WireSerializer)
        }
        fn serialize_unit(self) -> Result<Value, Self::Error> {
            Ok(Value::Null)
        }
        fn serialize_unit_struct(self, _: &'static str) -> Result<Value, Self::Error> {
            Ok(Value::Null)
        }
        fn serialize_unit_variant(
            self,
            _: &'static str,
            _: u32,
            variant: &'static str,
        ) -> Result<Value, Self::Error> {
            Ok(Value::String(variant.to_owned()))
        }
        fn serialize_newtype_struct<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            value: &T,
        ) -> Result<Value, Self::Error> {
            value.serialize(WireSerializer)
        }
        fn serialize_newtype_variant<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: u32,
            variant: &'static str,
            value: &T,
        ) -> Result<Value, Self::Error> {
            let mut dict = serde_json::Map::new();
            dict.insert(variant.to_owned(), value.serialize(WireSerializer)?);
            Ok(Value::Object(dict))
        }
        fn serialize_seq(self, _: Option<usize>) -> Result<WireSeq, Self::Error> {
            Ok(WireSeq::new(None))
        }
        fn serialize_tuple(self, _: usize) -> Result<WireSeq, Self::Error> {
            Ok(WireSeq::new(None))
        }
        fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<WireSeq, Self::Error> {
            Ok(WireSeq::new(None))
        }
        fn serialize_tuple_variant(
            self,
            _: &'static str,
            _: u32,
            variant: &'static str,
            _: usize,
        ) -> Result<WireSeq, Self::Error> {
            Ok(WireSeq::new(Some(variant)))
        }
        fn serialize_map(self, _: Option<usize>) -> Result<WireDict, Self::Error> {
            Ok(WireDict::new(None))
        }
        fn serialize_struct(self, _: &'static str, _: usize) -> Result<WireDict, Self::Error> {
            Ok(WireDict::new(None))
        }
        fn serialize_struct_variant(
            self,
            _: &'static str,
            _: u32,
            variant: &'static str,
            _: usize,
        ) -> Result<WireDict, Self::Error> {
            Ok(WireDict::new(Some(variant)))
        }
        fn collect_str<T: ?Sized + std::fmt::Display>(
            self,
            value: &T,
        ) -> Result<Value, Self::Error> {
            Ok(Value::String(value.to_string()))
        }
        fn is_human_readable(&self) -> bool {
            false
        }
    }

    struct WireSeq {
        values: Vec<Value>,
        variant: Option<&'static str>,
    }
    impl WireSeq {
        fn new(variant: Option<&'static str>) -> Self {
            Self {
                values: Vec::new(),
                variant,
            }
        }
        fn push<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), serde_json::Error> {
            self.values.push(value.serialize(WireSerializer)?);
            Ok(())
        }
        fn finish(self) -> Result<Value, serde_json::Error> {
            let array = Value::Array(self.values);
            Ok(match self.variant {
                Some(key) => {
                    let mut dict = serde_json::Map::new();
                    dict.insert(key.to_owned(), array);
                    Value::Object(dict)
                }
                None => array,
            })
        }
    }
    impl SerializeSeq for WireSeq {
        type Ok = Value;
        type Error = serde_json::Error;
        fn serialize_element<T: ?Sized + Serialize>(
            &mut self,
            value: &T,
        ) -> Result<(), Self::Error> {
            self.push(value)
        }
        fn end(self) -> Result<Value, Self::Error> {
            self.finish()
        }
    }
    impl SerializeTuple for WireSeq {
        type Ok = Value;
        type Error = serde_json::Error;
        fn serialize_element<T: ?Sized + Serialize>(
            &mut self,
            value: &T,
        ) -> Result<(), Self::Error> {
            self.push(value)
        }
        fn end(self) -> Result<Value, Self::Error> {
            self.finish()
        }
    }
    impl SerializeTupleStruct for WireSeq {
        type Ok = Value;
        type Error = serde_json::Error;
        fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
            self.push(value)
        }
        fn end(self) -> Result<Value, Self::Error> {
            self.finish()
        }
    }
    impl SerializeTupleVariant for WireSeq {
        type Ok = Value;
        type Error = serde_json::Error;
        fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
            self.push(value)
        }
        fn end(self) -> Result<Value, Self::Error> {
            self.finish()
        }
    }

    struct WireDict {
        values: serde_json::Map<String, Value>,
        key: Option<String>,
        variant: Option<&'static str>,
    }
    impl WireDict {
        fn new(variant: Option<&'static str>) -> Self {
            Self {
                values: serde_json::Map::new(),
                key: None,
                variant,
            }
        }
        fn insert<T: ?Sized + Serialize>(
            &mut self,
            key: &str,
            value: &T,
        ) -> Result<(), serde_json::Error> {
            self.values
                .insert(key.to_owned(), value.serialize(WireSerializer)?);
            Ok(())
        }
        fn finish(self) -> Result<Value, serde_json::Error> {
            if self.key.is_some() {
                return Err(wire_error("map key without value"));
            }
            let dict = Value::Object(self.values);
            Ok(match self.variant {
                Some(key) => {
                    let mut outer = serde_json::Map::new();
                    outer.insert(key.to_owned(), dict);
                    Value::Object(outer)
                }
                None => dict,
            })
        }
    }
    impl SerializeMap for WireDict {
        type Ok = Value;
        type Error = serde_json::Error;
        fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Self::Error> {
            match key.serialize(WireSerializer)? {
                Value::String(key) => {
                    self.key = Some(key);
                    Ok(())
                }
                _ => Err(wire_error("wire map keys must serialize as strings")),
            }
        }
        fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
            let key = self
                .key
                .take()
                .ok_or_else(|| wire_error("map key missing"))?;
            self.insert(&key, value)
        }
        fn end(self) -> Result<Value, Self::Error> {
            self.finish()
        }
    }
    impl SerializeStruct for WireDict {
        type Ok = Value;
        type Error = serde_json::Error;
        fn serialize_field<T: ?Sized + Serialize>(
            &mut self,
            key: &'static str,
            value: &T,
        ) -> Result<(), Self::Error> {
            self.insert(key, value)
        }
        fn end(self) -> Result<Value, Self::Error> {
            self.finish()
        }
    }
    impl SerializeStructVariant for WireDict {
        type Ok = Value;
        type Error = serde_json::Error;
        fn serialize_field<T: ?Sized + Serialize>(
            &mut self,
            key: &'static str,
            value: &T,
        ) -> Result<(), Self::Error> {
            self.insert(key, value)
        }
        fn end(self) -> Result<Value, Self::Error> {
            self.finish()
        }
    }
}
