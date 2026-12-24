//! Machine configuration, split like Docker's `Config` / `HostConfig`.

use crate::NetworkAttachmentMode;
pub use clankerd_proto::tunnel::SocketBinding;

use serde::{Deserialize, Serialize};

use crate::mount::Mount;

pub const DEFAULT_CPUS: u32 = 2;
pub const DEFAULT_MEMORY: u64 = 1024 * 1024 * 1024;

/// What runs: the image and how its main process is invoked.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineConfig {
    pub image: String,
    pub entrypoint: Vec<String>,
    pub cmd: Vec<String>,
    /// `KEY=value` entries.
    pub env: Vec<String>,
    pub user: String,
    pub working_dir: String,
    pub tty: bool,
    pub open_stdin: bool,
    /// Signal `stop` sends the workload (`SIGTERM`, `15`, ...); empty means
    /// the image's `StopSignal`, else SIGTERM.
    pub stop_signal: String,
}

impl MachineConfig {
    /// Names of the fields that differ from `other`.
    pub(crate) fn differing_fields(&self, other: &MachineConfig) -> Vec<&'static str> {
        [
            ("image", self.image != other.image),
            ("entrypoint", self.entrypoint != other.entrypoint),
            ("cmd", self.cmd != other.cmd),
            ("env", self.env != other.env),
            ("user", self.user != other.user),
            ("working_dir", self.working_dir != other.working_dir),
            ("tty", self.tty != other.tty),
            ("open_stdin", self.open_stdin != other.open_stdin),
            ("stop_signal", self.stop_signal != other.stop_signal),
        ]
        .into_iter()
        .filter_map(|(name, differs)| differs.then_some(name))
        .collect()
    }
}

/// When create contacts the registry for an image (Docker's `--pull`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PullPolicy {
    /// Pull only when the image is not cached.
    #[default]
    Missing,
    /// Pull every time.
    Always,
    /// Use the cache only; a missing image is `NotFound`.
    Never,
}

impl std::str::FromStr for PullPolicy {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, String> {
        match s {
            "missing" => Ok(PullPolicy::Missing),
            "always" => Ok(PullPolicy::Always),
            "never" => Ok(PullPolicy::Never),
            _ => Err(format!(
                "invalid pull policy \"{s}\": use missing, always or never"
            )),
        }
    }
}

impl std::fmt::Display for PullPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            PullPolicy::Missing => "missing",
            PullPolicy::Always => "always",
            PullPolicy::Never => "never",
        })
    }
}

/// macOS 15 selects a common vmnet network by its private IPv4 subnet.
/// IPv6 configuration remains automatic and has no global family preference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ipv4Subnet {
    pub address: std::net::Ipv4Addr,
    pub prefix_len: u8,
}
impl Ipv4Subnet {
    pub(crate) fn addresses(
        &self,
    ) -> crate::Result<(std::net::Ipv4Addr, std::net::Ipv4Addr, std::net::Ipv4Addr)> {
        use std::net::Ipv4Addr;
        if !(8..=30).contains(&self.prefix_len) {
            return Err(crate::Error::invalid_parameter(
                "IPv4 subnet must be private (RFC1918) with prefix /8 through /30",
            ));
        }
        let mask = u32::MAX << (32 - self.prefix_len);
        let base = u32::from(self.address);
        let end = Ipv4Addr::from(base | !mask);
        if base & !mask != 0 || !self.address.is_private() || !end.is_private() {
            return Err(crate::Error::invalid_parameter(
                "IPv4 subnet must be aligned and private (RFC1918)",
            ));
        }
        Ok((
            Ipv4Addr::from(base + 1),
            Ipv4Addr::from(u32::from(end) - 1),
            Ipv4Addr::from(mask),
        ))
    }
}
impl std::str::FromStr for Ipv4Subnet {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let (address, prefix) = text.split_once('/').ok_or_else(|| {
            "expected an IPv4 subnet in CIDR notation, e.g. 192.168.109.0/24".to_owned()
        })?;
        let network = Self {
            address: address
                .parse()
                .map_err(|_| "subnet needs an IPv4 address")?,
            prefix_len: prefix
                .parse()
                .map_err(|_| "IPv4 subnet needs a numeric prefix")?,
        };
        network
            .addresses()
            .map_err(|error| error.message().to_owned())?;
        Ok(network)
    }
}

/// How a create or update chooses a machine's network.
///
/// The saved record holds only the resolved network's ID (see
/// `crate::store::StoredHostConfig`); inspection reports that ID as a
/// [`NetworkSelection::Reference`], so a host config taken from inspection
/// can be passed back to `update` unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkSelection {
    /// Join the `default` network, creating it when a machine first needs it.
    #[default]
    Default,
    /// Join an existing network by name, full ID, or unique ID prefix.
    /// The name `default` also creates the network when it is missing.
    Reference(String),
    /// No network. Reserved for ticket 10; bridged machines use this with
    /// [`HostConfig::network_attachment_mode`] set to bridged.
    None,
}

/// How the machine is hosted: resources, mounts, ports, policies.
///
/// This is the input form. The subnet and IPv6 prefix are not copied here:
/// they live only on the [`crate::VirtualNetwork`] and are resolved from
/// its ID when the machine starts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HostConfig {
    pub network: NetworkSelection,
    pub network_attachment_mode: NetworkAttachmentMode,
    /// Explicit physical interface for bridged networking; never follows the host default route.
    pub bridge_interface: Option<String>,
    pub cpus: Option<u32>,
    /// Bytes.
    pub memory: Option<u64>,
    /// Bind mounts and named volumes; each named volume may be mounted at most once per machine.
    pub mounts: Vec<Mount>,
    /// Host unix sockets exposed at paths inside the guest.
    pub socket_bindings: Vec<SocketBinding>,
    /// Applies whenever the machine's image is resolved (create, image change).
    pub pull_policy: PullPolicy,
}

pub(crate) fn validate_bridge_config(host: &HostConfig) -> crate::error::Result<()> {
    match (&host.network_attachment_mode, &host.bridge_interface) {
        (NetworkAttachmentMode::Bridged, Some(interface))
            if !interface.is_empty()
                && interface.len() < libc::IFNAMSIZ
                && interface
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) =>
        {
            Ok(())
        }
        (NetworkAttachmentMode::Bridged, _) => Err(crate::error::Error::invalid_parameter(
            "bridged networking requires an explicit physical bridge interface name",
        )),
        (_, Some(_)) => Err(crate::error::Error::invalid_parameter(
            "bridge interface is only valid for bridged networking",
        )),
        (_, None) => Ok(()),
    }
}
