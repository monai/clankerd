//! The `io.clankerd.Guest` varlink interface served by clankerd-guestd.

pub use clankerd_network_ipc::NetworkAttachmentMode;
use serde::{Deserialize, Serialize};

pub const INTERFACE: &str = "io.clankerd.Guest";

/// Streaming method: replies `ready` first, then `exited` when the workload ends.
pub const METHOD_EVENTS: &str = "io.clankerd.Guest.Events";
pub const METHOD_WORKLOAD_STATE: &str = "io.clankerd.Guest.WorkloadState";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum WorkloadState {
    Running,
    Exited { exit_code: i32 },
}

/// The library has completed startup and can recover the workload's exit result.
pub const METHOD_STARTUP_COMPLETE: &str = "io.clankerd.Guest.StartupComplete";
pub const METHOD_MOUNTS_PREPARED: &str = "io.clankerd.Guest.MountsPrepared";
/// The host calls this after saving mount state.
pub const METHOD_LAUNCH_WORKLOAD: &str = "io.clankerd.Guest.LaunchWorkload";
/// Confirms the helper recorded an exit code, or an attached client received it.
pub const METHOD_ACKNOWLEDGE_EXIT: &str = "io.clankerd.Guest.AcknowledgeExit";

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitObserver {
    Recorded,
    Attached,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ExitAcknowledgment {
    pub exit_code: i32,
    pub observer: ExitObserver,
}

/// Sends an exit acknowledgment while keeping the connection open for delivery.
/// Power-off may close the reply transport after the guest consumes the acknowledgment.
pub fn acknowledge_exit(socket: &std::path::Path, ack: ExitAcknowledgment) -> std::io::Result<()> {
    use crate::varlink::{self, Call, Reply};
    use std::io::{self, BufReader};
    use std::os::unix::net::UnixStream;
    let mut connection = UnixStream::connect(socket)?;
    connection.set_read_timeout(Some(std::time::Duration::from_secs(2)))?;
    varlink::write(
        &mut connection,
        &Call {
            method: METHOD_ACKNOWLEDGE_EXIT.into(),
            parameters: serde_json::to_value(ack)?,
            more: false,
            upgrade: false,
        },
    )?;
    let reply = match varlink::read::<Reply, _>(&mut BufReader::new(connection)) {
        Ok(reply) => reply,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::UnexpectedEof
            ) =>
        {
            None
        }
        Err(e) => return Err(e),
    };
    match reply {
        Some(reply) if reply.error.is_some() => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "guest rejected exit acknowledgment",
        )),
        _ => Ok(()),
    }
}

/// What guestd runs as the machine's main process.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Workload {
    /// Entrypoint followed by cmd, already combined.
    pub argv: Vec<String>,
    /// `KEY=value` entries.
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default)]
    pub working_dir: String,
    /// Docker `user[:group]` spec resolved against the image's passwd and
    /// group files; empty runs as root.
    #[serde(default)]
    pub user: String,
    /// The host's wall clock when the machine was started; guestd sets the
    /// guest clock from it when it boots a root disk.
    #[serde(default)]
    pub clock: Option<Clock>,
    /// Volume and bind mounts guestd sets up after pivoting into the root disk.
    #[serde(default)]
    pub mounts: Vec<GuestMount>,
    /// The machine's hostname; guestd sets it on boot whether or not the
    /// machine has a network. Empty when the host did not supply one.
    #[serde(default)]
    pub hostname: String,
    /// Present when the machine has a virtio NIC: what guestd configures on it.
    #[serde(default)]
    pub network: Option<NetworkConfig>,
    /// Run the workload on a pseudo-terminal that `Attach` connects to.
    #[serde(default)]
    pub tty: bool,
    /// Give the workload a stdin that `Attach` feeds. With neither this nor
    /// `tty` the workload's output goes to the console only.
    #[serde(default)]
    pub open_stdin: bool,
    /// Reserve a foreground attachment until its client consumes terminal status.
    #[serde(default)]
    pub expect_attach: bool,
}

impl Workload {
    pub fn has_pending_volume_attachments(&self) -> bool {
        self.mounts.iter().any(|mount| {
            matches!(
                mount,
                GuestMount::Volume {
                    initialize: true,
                    ..
                }
            )
        })
    }
}

/// One mount guestd performs at boot (`--boot` only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum GuestMount {
    /// A sparse raw ext4 file attached as a block device: formatted when
    /// blank, grown to `size` bytes when smaller, mounted at `target`.
    Volume {
        device: String,
        target: String,
        size: u64,
        initialize: bool,
    },
    /// A host directory shared over virtio-fs under `tag`.
    Bind {
        tag: String,
        target: String,
        #[serde(default)]
        read_only: bool,
    },
}

/// Which IP families a network carries. The guest needs this only to
/// decide whether dhcpcd runs IPv4, IPv6, or both; the interface itself
/// is always `eth0` and is not part of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkFamilies {
    Ipv4Only,
    Ipv6Only,
    Both,
}
impl NetworkFamilies {
    pub const fn has_ipv4(self) -> bool {
        !matches!(self, Self::Ipv6Only)
    }
    pub const fn has_ipv6(self) -> bool {
        !matches!(self, Self::Ipv4Only)
    }
    /// The families named by `has_ipv4`/`has_ipv6`, or `None` when
    /// neither is named (a network always has at least one family).
    pub const fn from_parts(has_ipv4: bool, has_ipv6: bool) -> Option<Self> {
        match (has_ipv4, has_ipv6) {
            (true, false) => Some(Self::Ipv4Only),
            (false, true) => Some(Self::Ipv6Only),
            (true, true) => Some(Self::Both),
            (false, false) => None,
        }
    }
}

/// Guest network setup done before the workload starts (DHCP, resolv.conf
/// and forwarding sysctls). The mode and families come from the machine's
/// host configuration; boot succeeds once the interface is up and
/// addresses may arrive later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkConfig {
    pub mode: NetworkAttachmentMode,
    pub families: NetworkFamilies,
}

pub const METHOD_NETWORK_STATUS: &str = "io.clankerd.Guest.NetworkStatus";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkStatus {
    /// Live assigned addresses, retaining their standard application ordering.
    pub addresses: Vec<std::net::IpAddr>,
    pub address_details: Vec<NetworkAddress>,
    pub routes: Vec<NetworkRoute>,
    pub nameservers: Vec<String>,
    pub search: Vec<String>,
    /// `None` when the network lacks that family.
    pub ipv4: Option<FamilyConnectivity>,
    pub ipv6: Option<FamilyConnectivity>,
    pub diagnostic: String,
}
impl Default for NetworkStatus {
    // Families are unknown before a boot reports them, so both are
    // present (and unavailable) rather than absent; a snapshot taken
    // for a known network sets an absent family to `None`.
    fn default() -> Self {
        Self {
            addresses: Vec::new(),
            address_details: Vec::new(),
            routes: Vec::new(),
            nameservers: Vec::new(),
            search: Vec::new(),
            ipv4: Some(FamilyConnectivity::default()),
            ipv6: Some(FamilyConnectivity::default()),
            diagnostic: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkAddress {
    pub address: std::net::IpAddr,
    pub prefix_len: u8,
    pub interface: String,
    /// Required zone when connecting to a link-local IPv6 address.
    pub scope_id: u32,
    pub tentative: bool,
    pub dad_failed: bool,
    pub deprecated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkRoute {
    pub destination: std::net::IpAddr,
    pub prefix_len: u8,
    pub gateway: Option<std::net::IpAddr>,
    pub interface: String,
    pub metric: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FamilyConnectivity {
    /// The interface is up and the family has a usable address.
    pub local_available: bool,
    pub default_route: bool,
}

/// A point in time as seconds and nanoseconds since the Unix epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    pub secs: i64,
    pub nanos: u32,
}

impl Clock {
    pub fn now() -> Self {
        let d = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        Clock {
            secs: d.as_secs() as i64,
            nanos: d.subsec_nanos(),
        }
    }
}

/// Graceful stop: signals the workload (parameters: [`ShutdownParams`]) and
/// returns at once. The
/// machine then follows its normal end (the workload's exit is reported through
/// `Events`, then processes are stopped, disks synced and unmounted and the
/// machine powered off). The caller escalates to killing the VMM on a timeout.
pub const METHOD_SHUTDOWN: &str = "io.clankerd.Guest.Shutdown";
/// Parameters of [`METHOD_SHUTDOWN`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShutdownParams {
    /// The machine's stop signal, using Linux guest ABI numbers on every host.
    #[serde(default = "default_stop_signal")]
    pub signal: i32,
}

fn default_stop_signal() -> i32 {
    15
}

/// Sets the guest's wall clock (parameters: [`Clock`]); the host calls it after
/// it woke from sleep, when the guest clock stopped with the host.
pub const METHOD_SET_CLOCK: &str = "io.clankerd.Guest.SetClock";
/// Signals the workload (parameters: [`SignalParams`], `id` unused).
pub const METHOD_KILL: &str = "io.clankerd.Guest.Kill";

/// Parameters of each reply of [`METHOD_EVENTS`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum Event {
    Ready,
    Exited { exit_code: i32 },
}

/// Exec lifecycle (Docker naming). `ExecStart` is called with `upgrade`: after
/// its reply the connection carries frames (see [`crate::frame`]).
pub const METHOD_EXEC_CREATE: &str = "io.clankerd.Guest.ExecCreate";
pub const METHOD_EXEC_START: &str = "io.clankerd.Guest.ExecStart";
pub const METHOD_EXEC_RESIZE: &str = "io.clankerd.Guest.ExecResize";
pub const METHOD_EXEC_KILL: &str = "io.clankerd.Guest.ExecKill";
pub const METHOD_EXEC_INSPECT: &str = "io.clankerd.Guest.ExecInspect";

pub const ERROR_NO_SUCH_EXEC: &str = "io.clankerd.Guest.NoSuchExec";
pub const ERROR_INVALID_PARAMETER: &str = "io.clankerd.Guest.InvalidParameter";
pub const ERROR_CONFLICT: &str = "io.clankerd.Guest.Conflict";

/// Connects to the workload's terminal or stdio (Docker's attach). Called with
/// `upgrade` like `ExecStart`, so the connection then carries frames; parameters:
/// [`AttachParams`]. Output produced before the first attach is replayed. Hanging
/// up detaches without touching the workload; the status frame ends the stream
/// when the workload exits. Needs `Workload::tty` or `Workload::open_stdin`.
pub const METHOD_ATTACH: &str = "io.clankerd.Guest.Attach";

/// Parameters of [`METHOD_ATTACH`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AttachParams {
    /// Terminal size `(rows, cols)` to set when the workload has a terminal.
    #[serde(default)]
    pub size: Option<ResizeParams>,
}

/// Parameters of `ExecCreate`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExecSpec {
    pub argv: Vec<String>,
    /// `KEY=value` entries, layered over the machine's environment.
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default)]
    pub working_dir: String,
    /// Docker `user[:group]` spec; empty means the machine's user (the workload's).
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub tty: bool,
    #[serde(default)]
    pub attach_stdin: bool,
    /// Initial terminal size (tty only).
    #[serde(default)]
    pub size: Option<ResizeParams>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecCreated {
    pub id: String,
}

/// Parameters of `ExecStart`, `ExecInspect`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecRef {
    pub id: String,
}

/// Parameters of `ExecResize` and payload of the resize channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResizeParams {
    #[serde(default)]
    pub id: String,
    pub rows: u16,
    pub cols: u16,
}

/// Parameters of `ExecKill` and payload of the signal channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalParams {
    #[serde(default)]
    pub id: String,
    /// Linux guest ABI signal number; host-native libc numbers must not be sent.
    pub signal: i32,
}

/// Reply of `ExecInspect`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecState {
    pub running: bool,
    /// `None` until the process exited.
    pub exit_code: Option<i32>,
    /// Set when the process died from a signal (exit code is then 128+signal).
    pub signal: Option<i32>,
    pub pid: Option<i32>,
}

/// Payload of the status channel, the last frame before the stream closes.
/// Always sent after all output frames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecStatus {
    pub exit_code: i32,
    #[serde(default)]
    pub signal: Option<i32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_config_carries_mode_and_families_not_an_interface() {
        // The host sends this on every boot; the guest reads mode and
        // families only. A hostname belongs to Workload, not the network.
        let config = NetworkConfig {
            mode: NetworkAttachmentMode::HostOnly,
            families: NetworkFamilies::Ipv4Only,
        };
        let wire = serde_json::to_string(&config).unwrap();
        assert_eq!(wire, r#"{"mode":"host-only","families":"ipv4_only"}"#);
        assert_eq!(
            serde_json::from_str::<NetworkConfig>(&wire).unwrap(),
            config
        );
        assert!(!wire.contains("eth0") && !wire.contains("hostname"));
    }

    #[test]
    fn events_use_the_documented_shape() {
        assert_eq!(
            serde_json::to_string(&Event::Exited { exit_code: 3 }).unwrap(),
            r#"{"event":"exited","exit_code":3}"#
        );
        assert_eq!(
            serde_json::from_str::<Event>(r#"{"event":"ready"}"#).unwrap(),
            Event::Ready
        );
    }
}
