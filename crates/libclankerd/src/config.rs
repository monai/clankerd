//! Machine configuration, split like Docker's `Config` / `HostConfig`.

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

/// One subnet, for either IP family: its network address and prefix
/// length. An IPv4 subnet is aligned and private (RFC 1918), /8 through
/// /30; an IPv6 subnet is an aligned /64 from `fd00::/8`. Neither family
/// is preferred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The IPv6 link-local subnet (`fe80::/64`), reported after a network
    /// with IPv6 first starts and never chosen by a developer.
    pub const fn is_link_local(self) -> bool {
        self.prefix_len == 64
            && matches!(
                self.address,
                std::net::IpAddr::V6(addr) if addr.is_unicast_link_local()
            )
    }
    /// Check a subnet a developer may choose: IPv4 RFC 1918 /8 through
    /// /30, or IPv6 `fd00::/8` /64, aligned in both cases.
    pub fn validate_chosen(&self) -> crate::Result<()> {
        match self.address {
            std::net::IpAddr::V4(address) => {
                if !(8..=30).contains(&self.prefix_len) {
                    return Err(crate::Error::invalid_parameter(
                        "IPv4 subnet must be private (RFC1918) with prefix /8 through /30",
                    ));
                }
                let mask = u32::MAX << (32 - self.prefix_len);
                let base = u32::from(address);
                let end = std::net::Ipv4Addr::from(base | !mask);
                if base & !mask != 0 || !address.is_private() || !end.is_private() {
                    return Err(crate::Error::invalid_parameter(
                        "IPv4 subnet must be aligned and private (RFC1918)",
                    ));
                }
                Ok(())
            }
            std::net::IpAddr::V6(address) => {
                if self.prefix_len != 64
                    || address.octets()[0] != 0xfd
                    || u128::from(address) & u128::from(u64::MAX) != 0
                {
                    return Err(crate::Error::invalid_parameter(
                        "IPv6 subnet must be an aligned /64 from fd00::/8",
                    ));
                }
                Ok(())
            }
        }
    }
    /// Check a subnet persisted on a network record: a chosen subnet, or
    /// the link-local IPv6 subnet a first start reports.
    pub fn validate_saved(&self) -> crate::Result<()> {
        if self.is_ipv6() && self.is_link_local() {
            return Ok(());
        }
        self.validate_chosen()
    }
}
impl std::str::FromStr for Subnet {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let (address, prefix) = text.split_once('/').ok_or_else(|| {
            "expected a subnet in CIDR notation, e.g. 192.168.109.0/24 or fd42:1::/64".to_owned()
        })?;
        let network = Self {
            address: address.parse().map_err(|_| "subnet needs an IP address")?,
            prefix_len: prefix
                .parse()
                .map_err(|_| "subnet needs a numeric prefix")?,
        };
        network
            .validate_chosen()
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
    /// No network.
    None,
}

/// How the machine is hosted: resources, mounts, ports, policies.
///
/// This is the input form. The family parts are not copied here:
/// they live only on the [`crate::VirtualNetwork`] and are resolved from
/// its ID when the machine starts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HostConfig {
    /// The machine's one network choice: `default`, a reference, or none.
    /// A resolved network's mode, family parts and bridge interface
    /// live only on the [`crate::VirtualNetwork`].
    pub network: NetworkSelection,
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
