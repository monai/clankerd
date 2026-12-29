use libclankerd::{
    BindSemantics, Error, ImageInfo, MachineInfo, MachineSummary, Mount, VirtualNetwork, VolumeInfo,
};
use schemars::JsonSchema;
use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Diagnostic {
    pub origin: String,
    pub target: Option<String>,
    pub kind: String,
    pub message: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Operation {
    #[schemars(
        description = "Supplied resource reference or requested creation name. Null for unnamed creation."
    )]
    pub target: Option<String>,
    #[schemars(
        description = "Canonical resource ID. The full machine or virtual network ID, OCI image digest, volume name, or network helper label. Null on failure."
    )]
    pub id: Option<String>,
    pub success: bool,
    pub error: Option<Diagnostic>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MachineRecord {
    #[serde(flatten)]
    pub summary: MachineSummaryRecord,
    pub workload: Option<WorkloadRecord>,
}
pub type EpochMillis = u64;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MachineSummaryRecord {
    pub id: String,
    pub name: String,
    /// Milliseconds since Unix epoch (UTC).
    pub created: EpochMillis,
    pub image_id: String,
    pub config: ConfigRecord,
    pub host_config: HostRecord,
    pub state: StateRecord,
    pub network_status: Option<NetworkStatusRecord>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConfigRecord {
    pub image: String,
    pub entrypoint: Vec<String>,
    pub cmd: Vec<String>,
    pub env: Vec<String>,
    pub user: String,
    pub working_dir: String,
    pub tty: bool,
    pub open_stdin: bool,
    pub stop_signal: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct HostRecord {
    /// The virtual network's ID, or null when the machine has no network
    /// (`--network none`). Its mode, family parts and bridge
    /// interface are on the network record, not copied here.
    pub virtual_network: Option<String>,
    pub cpus: Option<u32>,
    pub memory: Option<u64>,
    pub mounts: Vec<MountRecord>,
    pub socket_bindings: Vec<SocketRecord>,
    pub pull_policy: String,
}
/// UniFFI-friendly form of [`BindSemantics`], which has no UniFFI derive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "lowercase")]
pub enum BindSemanticsRecord {
    Simplified,
    Complete,
}

impl From<BindSemantics> for BindSemanticsRecord {
    fn from(semantics: BindSemantics) -> Self {
        match semantics {
            BindSemantics::Simplified => Self::Simplified,
            BindSemantics::Complete => Self::Complete,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum MountRecord {
    Bind {
        source: String,
        target: String,
        read_only: bool,
        semantics: BindSemanticsRecord,
    },
    Volume {
        name: String,
        target: String,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SocketRecord {
    pub host_path: String,
    pub guest_path: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct StateRecord {
    pub status: String,
    pub exit_code: i32,
    pub error: String,
    pub pid: Option<u32>,
    pub started_at: Option<EpochMillis>,
    pub finished_at: Option<EpochMillis>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum WorkloadRecord {
    Running,
    Exited { exit_code: i32 },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NetworkStatusRecord {
    pub addresses: Vec<String>,
    pub address_details: Vec<AddressRecord>,
    pub routes: Vec<RouteRecord>,
    pub nameservers: Vec<String>,
    pub search: Vec<String>,
    pub ipv4: FamilyRecord,
    pub ipv6: FamilyRecord,
    pub diagnostic: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct AddressRecord {
    pub address: String,
    pub prefix_len: u8,
    pub interface: String,
    pub scope_id: u32,
    pub tentative: bool,
    pub dad_failed: bool,
    pub deprecated: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct RouteRecord {
    pub destination: String,
    pub prefix_len: u8,
    pub gateway: Option<String>,
    pub interface: String,
    pub metric: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FamilyRecord {
    pub local_available: bool,
    pub default_route: bool,
}
impl From<clankerd_proto::guest::FamilyConnectivity> for FamilyRecord {
    fn from(f: clankerd_proto::guest::FamilyConnectivity) -> Self {
        Self {
            local_available: f.local_available,
            default_route: f.default_route,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SubnetRecord {
    pub address: String,
    pub prefix_len: u8,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FamilyPartRecord {
    pub subnets: Vec<SubnetRecord>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct VirtualNetworkRecord {
    pub id: String,
    pub name: String,
    pub mode: String,
    /// Subnets are empty until the network first starts, except for a
    /// subnet the developer chose.
    pub ipv4: FamilyPartRecord,
    pub ipv6: FamilyPartRecord,
    /// The physical host interface for a bridged network; null otherwise.
    pub bridge_interface: Option<String>,
    pub created: EpochMillis,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct VolumeRecord {
    pub name: String,
    pub disk_path: String,
    pub disk_size: u64,
    pub created: EpochMillis,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[schemars(rename = "ImageRecord")]
pub struct OciImageRecord {
    pub id: String,
    pub references: Vec<String>,
    pub layers: Vec<LayerRecord>,
    pub config: String,
    pub size: u64,
    pub pulled: EpochMillis,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct LayerRecord {
    pub digest: String,
    pub media_type: String,
    pub size: u64,
}
/// The channel's network helper, as `helper status` reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct HelperStatusRecord {
    pub installed: bool,
    pub running: bool,
    pub installed_version: Option<String>,
    pub version: String,
    pub matches: bool,
}
fn timestamp(t: SystemTime) -> EpochMillis {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}
impl From<MachineInfo> for MachineRecord {
    fn from(i: MachineInfo) -> Self {
        let MachineInfo {
            id,
            name,
            created,
            config,
            host_config,
            image_id,
            image_config,
            state,
            workload,
            network_status,
        } = i;
        Self {
            summary: MachineSummary {
                id,
                name,
                created,
                config,
                host_config,
                image_id,
                image_config,
                state,
                network_status,
            }
            .into(),
            workload: workload.map(|workload| match workload {
                libclankerd::WorkloadState::Running => WorkloadRecord::Running,
                libclankerd::WorkloadState::Exited { exit_code } => {
                    WorkloadRecord::Exited { exit_code }
                }
            }),
        }
    }
}
impl From<MachineSummary> for MachineSummaryRecord {
    fn from(i: MachineSummary) -> Self {
        let c = i.config;
        let h = i.host_config;
        let s = i.state;
        Self {
            id: i.id,
            name: i.name,
            created: timestamp(i.created),
            image_id: i.image_id,
            config: ConfigRecord {
                image: c.image,
                entrypoint: c.entrypoint,
                cmd: c.cmd,
                env: c.env,
                user: c.user,
                working_dir: c.working_dir,
                tty: c.tty,
                open_stdin: c.open_stdin,
                stop_signal: c.stop_signal,
            },
            host_config: HostRecord {
                virtual_network: match h.network {
                    libclankerd::NetworkSelection::Reference(id) => Some(id),
                    libclankerd::NetworkSelection::Default
                    | libclankerd::NetworkSelection::None => None,
                },
                cpus: h.cpus,
                memory: h.memory,
                mounts: h
                    .mounts
                    .into_iter()
                    .map(|m| match m {
                        Mount::Bind {
                            source,
                            target,
                            read_only,
                            semantics,
                        } => MountRecord::Bind {
                            source: source.display().to_string(),
                            target: target.display().to_string(),
                            read_only,
                            semantics: semantics.into(),
                        },
                        Mount::Volume { name, target, .. } => MountRecord::Volume {
                            name,
                            target: target.display().to_string(),
                        },
                    })
                    .collect(),
                socket_bindings: h
                    .socket_bindings
                    .into_iter()
                    .map(|s| SocketRecord {
                        host_path: s.host_path.display().to_string(),
                        guest_path: s.guest_path.display().to_string(),
                    })
                    .collect(),
                pull_policy: h.pull_policy.to_string(),
            },
            state: StateRecord {
                status: s.status.to_string(),
                exit_code: s.exit_code,
                error: s.error,
                pid: s.pid,
                started_at: s.started_at.map(timestamp),
                finished_at: s.finished_at.map(timestamp),
            },
            network_status: i.network_status.map(|n| NetworkStatusRecord {
                addresses: n.addresses.into_iter().map(|a| a.to_string()).collect(),
                address_details: n
                    .address_details
                    .into_iter()
                    .map(|a| AddressRecord {
                        address: a.address.to_string(),
                        prefix_len: a.prefix_len,
                        interface: a.interface,
                        scope_id: a.scope_id,
                        tentative: a.tentative,
                        dad_failed: a.dad_failed,
                        deprecated: a.deprecated,
                    })
                    .collect(),
                routes: n
                    .routes
                    .into_iter()
                    .map(|r| RouteRecord {
                        destination: r.destination.to_string(),
                        prefix_len: r.prefix_len,
                        gateway: r.gateway.map(|g| g.to_string()),
                        interface: r.interface,
                        metric: r.metric,
                    })
                    .collect(),
                nameservers: n.nameservers,
                search: n.search,
                ipv4: n.ipv4.into(),
                ipv6: n.ipv6.into(),
                diagnostic: n.diagnostic,
            }),
        }
    }
}
fn family_part_record(part: libclankerd::FamilyPart) -> FamilyPartRecord {
    FamilyPartRecord {
        subnets: part
            .subnets
            .into_iter()
            .map(|subnet| SubnetRecord {
                address: subnet.address.to_string(),
                prefix_len: subnet.prefix_len,
            })
            .collect(),
    }
}
impl From<VirtualNetwork> for VirtualNetworkRecord {
    fn from(n: VirtualNetwork) -> Self {
        Self {
            id: n.id,
            name: n.name,
            mode: n.mode.as_str().into(),
            ipv4: family_part_record(n.ipv4),
            ipv6: family_part_record(n.ipv6),
            bridge_interface: n.bridge_interface,
            created: timestamp(n.created),
        }
    }
}
impl From<VolumeInfo> for VolumeRecord {
    fn from(v: VolumeInfo) -> Self {
        Self {
            name: v.name,
            disk_path: v.disk_path.display().to_string(),
            disk_size: v.disk_size,
            created: timestamp(v.created),
        }
    }
}
impl From<ImageInfo> for OciImageRecord {
    fn from(i: ImageInfo) -> Self {
        let size = i.size();
        Self {
            id: i.id,
            references: i.references,
            config: i.config,
            size,
            pulled: timestamp(i.pulled),
            layers: i
                .layers
                .into_iter()
                .map(|l| LayerRecord {
                    digest: l.digest,
                    media_type: l.media_type,
                    size: l.size,
                })
                .collect(),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Output {
    #[default]
    Default,
    Table,
    Json,
}
impl Diagnostic {
    pub fn operation(target: Option<&str>, error: &Error) -> Self {
        Self {
            origin: "operation".to_owned(),
            target: target.map(str::to_owned),
            kind: format!("{:?}", error.kind()),
            message: error.to_string(),
        }
    }
}

pub trait TableRecord {
    const COLUMNS: &'static [&'static str];
    fn cells(&self) -> Vec<String>;
}
impl TableRecord for MachineSummaryRecord {
    const COLUMNS: &'static [&'static str] = &["MACHINE ID", "IMAGE", "STATUS", "NAMES"];
    fn cells(&self) -> Vec<String> {
        vec![
            libclankerd::short_generated_id(&self.id).to_owned(),
            self.config.image.clone(),
            match self.state.status.as_str() {
                "running" => "Up".into(),
                "exited" => format!("Exited ({})", self.state.exit_code),
                other => {
                    let mut chars = other.chars();
                    chars
                        .next()
                        .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                        .unwrap_or_default()
                }
            },
            self.name.clone(),
        ]
    }
}
fn family_cell(part: &FamilyPartRecord) -> String {
    if part.subnets.is_empty() {
        "automatic".to_owned()
    } else {
        part.subnets
            .iter()
            .map(|subnet| format!("{}/{}", subnet.address, subnet.prefix_len))
            .collect::<Vec<_>>()
            .join(", ")
    }
}
impl TableRecord for VirtualNetworkRecord {
    const COLUMNS: &'static [&'static str] =
        &["NETWORK ID", "NETWORK NAME", "MODE", "IPV4", "IPV6"];
    fn cells(&self) -> Vec<String> {
        vec![
            libclankerd::short_generated_id(&self.id).to_owned(),
            self.name.clone(),
            self.mode.clone(),
            family_cell(&self.ipv4),
            family_cell(&self.ipv6),
        ]
    }
}
impl TableRecord for HelperStatusRecord {
    const COLUMNS: &'static [&'static str] = &[
        "INSTALLED",
        "RUNNING",
        "INSTALLED VERSION",
        "VERSION",
        "MATCHES",
    ];
    fn cells(&self) -> Vec<String> {
        vec![
            self.installed.to_string(),
            self.running.to_string(),
            self.installed_version
                .clone()
                .unwrap_or_else(|| "<none>".to_owned()),
            self.version.clone(),
            self.matches.to_string(),
        ]
    }
}
fn binary_size(bytes: u64) -> String {
    for (shift, unit) in [(40, "T"), (30, "G"), (20, "M"), (10, "K")] {
        if bytes >= 1 << shift {
            return format!("{:.1}{unit}", bytes as f64 / (1u64 << shift) as f64);
        }
    }
    format!("{bytes}B")
}

impl TableRecord for VolumeRecord {
    const COLUMNS: &'static [&'static str] = &["VOLUME NAME", "SIZE"];
    fn cells(&self) -> Vec<String> {
        vec![self.name.clone(), binary_size(self.disk_size)]
    }
}
impl OciImageRecord {
    pub const COLUMNS: &'static [&'static str] = &["IMAGE ID", "REFERENCE", "SIZE"];

    pub fn rows<'a>(&'a self, id: &'a str) -> impl Iterator<Item = Vec<String>> + 'a {
        let size = binary_size(self.size);
        self.references
            .iter()
            .map(String::as_str)
            .chain(self.references.is_empty().then_some("<none>"))
            .map(move |reference| vec![id.to_owned(), reference.to_owned(), size.clone()])
    }
}
