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

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkInterfaceSettings {
    pub interface_id: String,
    pub network_attachment_mode: NetworkAttachmentMode,
    pub start_address: Option<String>,
    pub end_address: Option<String>,
    pub subnet_mask: Option<String>,
    pub ipv6_prefix: Option<String>,
    pub bridge_interface: Option<String>,
    pub subnet: String,
}

#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Create {
        key: String,
        settings: NetworkInterfaceSettings,
    },
    Stop {
        key: String,
        generation: String,
    },
    Status {
        key: String,
        generation: String,
    },
    List {},
}

#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub generation: Option<String>,
    pub ipv6_prefix: Option<String>,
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
    pub pid: i32,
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
