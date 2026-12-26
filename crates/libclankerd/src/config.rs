//! Machine configuration, split like Docker's `Config` / `HostConfig`.

pub use clankerd_network_ipc::Subnet;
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
