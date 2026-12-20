//! Authoritative CLI requests and command metadata. Parsing and help share these definitions.
use crate::{parse, results};
use clap::{Args, Parser, Subcommand};
use libclankerd::{
    DEFAULT_CPUS, DEFAULT_MEMORY, Ipv4Subnet, Mount, PullPolicy, RestartPolicy, SocketBinding,
};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "vmctl", version, about = "Run Linux machines from OCI images")]
struct Cli {
    #[command(flatten)]
    pub engine: EngineOptions,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Args, Default)]
pub struct EngineOptions {
    #[command(flatten)]
    pub common: CommonEngineOptions,
    /// Runtime socket directory.
    #[arg(long, env = "CLANKERD_RUNTIME_DIR", value_name = "DIR")]
    pub runtime_dir: Option<PathBuf>,
    /// Development: run clankerd-guestd from this path as a local process
    /// instead of booting a VM.
    #[arg(long, env = "CLANKERD_DEV_GUESTD", hide = true)]
    pub dev_guestd: Option<PathBuf>,
    /// Image cache directory.
    #[arg(long, env = "CLANKERD_CACHE_DIR", value_name = "DIR")]
    pub cache_dir: Option<PathBuf>,
    /// Boot the machine's `boot/` directory as the guest root instead of an
    /// image's root disk.
    #[arg(long, env = "CLANKERD_BOOT_DIR_ROOT", hide = true)]
    pub boot_dir_root: bool,
    /// Machine launcher executable.
    #[arg(long, env = "CLANKERD_VMSPAWN", value_name = "PATH")]
    pub vmspawn: Option<PathBuf>,
    /// Directory containing the packaged guest management environment.
    #[arg(
        long,
        env = "CLANKERD_GUEST_MANAGEMENT_ENVIRONMENT_SOURCE",
        value_name = "DIR"
    )]
    pub guest_management_environment_source: Option<PathBuf>,
}

#[derive(Args, Default)]
pub struct CommonEngineOptions {
    /// Use this directory for machine state instead of the user default.
    #[arg(long, env = "CLANKERD_STATE_DIR", value_name = "DIR")]
    pub state_dir: Option<PathBuf>,
    /// Use plain HTTP for this registry. Repeat for each registry.
    #[arg(
        long = "insecure-registry",
        env = "CLANKERD_INSECURE_REGISTRIES",
        value_name = "HOST:PORT",
        value_delimiter = ','
    )]
    pub insecure_registries: Vec<String>,
}

#[derive(Subcommand, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Command {
    /// Manage machines.
    #[command(subcommand)]
    Machine(Box<MachineCommand>),
    /// Manage OCI images.
    #[command(subcommand)]
    Image(OciImageCommand),
    /// Manage virtual networks.
    #[command(subcommand)]
    Network(VirtualNetworkCommand),
    /// Manage named volumes.
    #[command(subcommand)]
    Volume(VolumeCommand),
}

#[derive(Subcommand, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OciImageCommand {
    /// Pull a linux/arm64 OCI image into the local cache.
    Pull {
        #[arg(id = "image", value_name = "IMAGE")]
        #[serde(rename = "image")]
        reference: String,
    },
    /// List cached images.
    Ls {
        /// Show full image IDs.
        #[arg(long)]
        #[serde(default)]
        no_trunc: bool,
    },
    /// Remove locally cached images or references.
    Rm {
        /// Remove all references when targeting an image ID.
        #[arg(short, long)]
        #[serde(default)]
        force: bool,
        #[arg(id = "images", value_name = "IMAGES", required = true)]
        #[serde(rename = "images")]
        references: Vec<String>,
    },
}

#[derive(Subcommand, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MachineCommand {
    #[command(about = "Run a command in an ephemeral machine, or keep it with --detach")]
    Run(RunArgs),
    /// Create a machine without starting it.
    Create(CreateArgs),
    /// Start created or exited machines.
    Start {
        #[arg(required = true)]
        machines: Vec<String>,
    },
    /// Patch saved host configuration of stopped machines.
    Update(UpdateArgs),
    /// Replace a stopped machine's root disk using the specified image. Keep volumes and overrides.
    Reimage { machine: String, image: String },
    /// Stop machines gracefully: the workload gets its stop signal (SIGTERM unless the
    /// image's StopSignal or --stop-signal says otherwise), the machine syncs,
    /// unmounts and powers off; it is killed after the timeout.
    Stop {
        /// Seconds to wait before killing.
        #[arg(short = 't', long = "time", default_value_t = default_stop_time())]
        #[serde(default = "default_stop_time")]
        time: u64,
        #[arg(required = true)]
        machines: Vec<String>,
    },
    /// Forcibly terminate machines.
    Kill {
        #[arg(required = true)]
        machines: Vec<String>,
    },
    /// List machines.
    Ls {
        /// Show all machines, not only running ones.
        #[arg(short, long)]
        #[serde(default)]
        all: bool,
    },
    /// Inspect machine configuration and state as JSON.
    Inspect {
        #[arg(required = true)]
        machines: Vec<String>,
    },
    /// Print the console output (kernel, guestd and workload) of a machine.
    Logs { machine: String },
    /// Run a command in a running machine.
    Exec(ExecArgs),
    /// Remove machines, retaining named volumes.
    Rm {
        /// Remove running machines too.
        #[arg(short, long)]
        #[serde(default)]
        force: bool,
        #[arg(required = true)]
        machines: Vec<String>,
    },
}

#[derive(Subcommand, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VirtualNetworkCommand {
    /// List virtual networks.
    Ls,
    /// Create a virtual network.
    Create {
        /// Name of the new virtual network.
        name: String,
        /// Virtual network mode: shared or host-only.
        #[arg(long, default_value = default_network_mode().as_str(), value_parser = virtual_network_mode_parser())]
        #[serde(
            default = "default_network_mode",
            deserialize_with = "crate::input::from_str"
        )]
        mode: libclankerd::VirtualNetworkMode,
        /// Aligned RFC1918 IPv4 CIDR; omitted: allocate an unused /24.
        #[arg(long)]
        #[serde(default, deserialize_with = "crate::input::from_str_option")]
        subnet: Option<Ipv4Subnet>,
    },
    /// Inspect virtual networks as JSON.
    Inspect {
        /// Virtual network names, IDs, or unique ID prefixes.
        #[arg(id = "names", value_name = "NAMES", required = true)]
        #[serde(rename = "names")]
        references: Vec<String>,
    },
    /// Remove unused virtual networks.
    Rm {
        /// Virtual network names, IDs, or unique ID prefixes.
        #[arg(id = "names", value_name = "NAMES", required = true)]
        #[serde(rename = "names")]
        references: Vec<String>,
    },
}

#[derive(Subcommand, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VolumeCommand {
    /// List volumes.
    Ls,
    /// Create a named volume with a sparse backing disk.
    Create {
        /// Volume disk size in bytes or integer K/M/G/T, optionally B/iB (powers of 1024); default 16G.
        #[arg(long, value_parser = parse::size)]
        #[serde(default, deserialize_with = "crate::input::size_option")]
        size: Option<u64>,
        /// Name of the new volume.
        name: String,
    },
    /// Inspect volumes as JSON.
    Inspect {
        /// Volume names.
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Remove volumes and their data (not while a machine mounts them).
    Rm {
        /// Volume names.
        #[arg(required = true)]
        names: Vec<String>,
    },
}

#[derive(Args, Deserialize)]
pub struct RunArgs {
    /// Print the machine identifier after startup, without waiting for the image command.
    #[arg(short = 'd', long)]
    #[serde(default)]
    pub detach: bool,
    #[command(flatten)]
    #[serde(flatten)]
    pub create: CreateArgs,
}

#[derive(Args, Clone, Deserialize)]
pub struct CreateArgs {
    /// Machine name; omitted: library-generated name.
    #[arg(long)]
    pub name: Option<String>,
    /// Environment variable, KEY=value.
    #[arg(short = 'e', long = "env")]
    #[serde(default)]
    pub env: Vec<String>,
    /// Guest user (image default when omitted).
    #[arg(short = 'u', long)]
    pub user: Option<String>,
    /// Guest working directory (image default when omitted).
    #[arg(short = 'w', long)]
    pub workdir: Option<String>,
    /// Replace the image entrypoint executable.
    #[arg(long)]
    pub entrypoint: Option<String>,
    /// Keep stdin open (attach it with `vmctl run -i`).
    #[arg(short = 'i', long)]
    #[serde(default)]
    pub interactive: bool,
    /// Allocate a pseudo-terminal for the main process.
    #[arg(short = 't', long)]
    #[serde(default)]
    pub tty: bool,
    /// Signal `vmctl stop` sends the main process (default: the image's StopSignal, else SIGTERM).
    #[arg(long = "stop-signal", value_name = "SIGNAL")]
    pub stop_signal: Option<String>,
    #[command(flatten)]
    #[serde(flatten)]
    pub host: HostArgs,
    /// Typed mount: type=bind|volume,source=SOURCE,target=/GUEST[,readonly][,semantics=simplified|complete]. Bind semantics default to simplified (caller ownership; chmod changes host permissions); complete preserves guest metadata.
    #[arg(long, value_parser = parse::typed_mount)]
    #[serde(default, deserialize_with = "crate::input::mounts")]
    pub mount: Vec<Mount>,
    /// Persist a host Unix socket binding: host=/HOST,guest=/GUEST.
    #[arg(long, value_parser = parse::socket)]
    #[serde(default, deserialize_with = "crate::input::sockets")]
    pub socket: Vec<SocketBinding>,
    pub image: String,
    /// Command and arguments.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    #[serde(default)]
    pub cmd: Vec<String>,
}

#[derive(Args, Default, Clone, Deserialize)]
pub struct HostArgs {
    /// Virtual network name or ID. Omitted on create: default shared network.
    #[arg(
        id = "network",
        long = "network",
        value_name = "NETWORK",
        conflicts_with = "bridge_interface"
    )]
    #[serde(rename = "network")]
    pub virtual_network_reference: Option<String>,
    /// Physical host interface for a bridged attachment.
    #[arg(long)]
    pub bridge_interface: Option<String>,
    #[arg(long, value_parser = clap::value_parser!(u32),
        help = format!("Virtual CPU count (positive integer); create default: {DEFAULT_CPUS}"))]
    pub cpus: Option<u32>,
    #[arg(short = 'm', long, value_parser = parse::size,
        help = format!("Bytes or integer K/M/G/T, optionally B/iB (powers of 1024); create default: {}MiB", DEFAULT_MEMORY / (1 << 20)))]
    #[serde(default, deserialize_with = "crate::input::size_option")]
    pub memory: Option<u64>,
    /// Machine restart policy: no, always, on-failure[:N], unless-stopped. Create default: no.
    #[arg(long)]
    #[serde(default, deserialize_with = "crate::input::from_str_option")]
    pub restart: Option<RestartPolicy>,
    /// Image pull policy: missing, always, never. Create default: missing.
    #[arg(long, value_parser = pull_parser())]
    #[serde(default, deserialize_with = "crate::input::from_str_option")]
    pub pull: Option<PullPolicy>,
}

#[derive(Args, Deserialize)]
pub struct UpdateArgs {
    #[command(flatten)]
    #[serde(flatten)]
    pub host: HostArgs,
    /// Add a typed mount: type=bind|volume,source=SOURCE,target=/GUEST[,readonly][,semantics=simplified|complete]. Bind semantics default to simplified; semantics and readonly are bind-only.
    #[arg(long, value_parser = parse::typed_mount)]
    #[serde(default, deserialize_with = "crate::input::mounts")]
    pub mount_add: Vec<Mount>,
    /// Ensure the mount at this absolute guest target is detached; absent targets succeed; data is retained.
    #[arg(long, value_parser = parse::guest_mount_target)]
    #[serde(default, deserialize_with = "crate::input::guest_mount_targets")]
    pub mount_remove: Vec<PathBuf>,
    /// Add a persisted socket binding: host=/HOST,guest=/GUEST.
    #[arg(long, value_parser = parse::socket)]
    #[serde(default, deserialize_with = "crate::input::sockets")]
    pub socket_add: Vec<SocketBinding>,
    /// Ensure the socket binding at this absolute guest endpoint is absent; absent targets succeed.
    #[arg(long, value_parser = parse::guest_socket_path)]
    #[serde(default, deserialize_with = "crate::input::guest_socket_paths")]
    pub socket_remove: Vec<PathBuf>,
    #[arg(required = true)]
    pub machines: Vec<String>,
}

impl HostArgs {
    pub fn apply(
        &self,
        engine: &libclankerd::Engine,
        host: &mut libclankerd::HostConfig,
    ) -> Result<(), libclankerd::Error> {
        if let Some(reference) = &self.virtual_network_reference {
            engine
                .inspect_virtual_network(reference)?
                .configure_member(host);
        }
        if let Some(interface) = &self.bridge_interface {
            host.virtual_network = None;
            host.network_attachment_mode = libclankerd::NetworkAttachmentMode::Bridged;
            host.bridge_interface = Some(interface.clone());
            host.subnet = Ipv4Subnet::default();
            host.ipv6_prefix = None;
        }
        if let Some(value) = self.cpus {
            host.cpus = Some(value);
        }
        if let Some(value) = self.memory {
            host.memory = Some(value);
        }
        if let Some(value) = self.restart {
            host.restart_policy = value;
        }
        if let Some(value) = self.pull {
            host.pull_policy = value;
        }
        Ok(())
    }
    fn is_empty(&self) -> bool {
        self.virtual_network_reference.is_none()
            && self.bridge_interface.is_none()
            && self.cpus.is_none()
            && self.memory.is_none()
            && self.restart.is_none()
            && self.pull.is_none()
    }
}

impl UpdateArgs {
    pub fn apply(
        &self,
        engine: &libclankerd::Engine,
        host: &mut libclankerd::HostConfig,
    ) -> Result<(), libclankerd::Error> {
        self.host.apply(engine, host)?;
        for target in &self.mount_remove {
            host.mounts.retain(|m| m.target() != target);
        }
        host.mounts.extend(self.mount_add.clone());
        for target in &self.socket_remove {
            host.socket_bindings.retain(|s| &s.guest_path != target);
        }
        host.socket_bindings.extend(self.socket_add.clone());
        Ok(())
    }
}

pub enum Invocation {
    Describe,
    Execute {
        engine: Box<EngineOptions>,
        command: Command,
        output: results::Output,
    },
}

pub struct InvocationError {
    pub error: clap::Error,
    pub json: bool,
}

pub fn parse_invocation(mut args: Vec<std::ffi::OsString>) -> Result<Invocation, InvocationError> {
    let mut definition = definition();
    let mut i = 1;
    while i < args.len() {
        let token = args[i].to_string_lossy();
        if !token.starts_with('-') {
            break;
        }
        let name = token.split('=').next().unwrap();
        let option = definition
            .get_arguments()
            .find(|a| a.get_long().is_some_and(|long| name == format!("--{long}")));
        i += if option.is_some_and(|a| a.get_action().takes_values()) && !token.contains('=') {
            2
        } else {
            1
        };
    }
    if i < args.len() {
        let name = args[i].to_string_lossy();
        let canonical = definition
            .get_subcommands()
            .filter(|c| matches!(c.get_name(), "machine" | "image"))
            .find_map(|resource| {
                resource
                    .get_subcommands()
                    .find(|a| shortcut(resource.get_name(), a.get_name()) == name)
                    .map(|a| (resource.get_name().to_owned(), a.get_name().to_owned()))
            });
        if let Some((resource, action)) = canonical {
            args.splice(i..=i, [resource.into(), action.into()]);
        }
    }
    definition.build();
    if args.len() == 2 && args[1] == "--describe-contract" {
        return Ok(Invocation::Describe);
    }
    let mut json = false;
    if let Some(index) = validate_order(&definition, &args, &mut json)
        .map_err(|error| InvocationError { error, json })?
    {
        args.insert(index, "--".into());
    }
    let matches = definition
        .try_get_matches_from(args)
        .map_err(|error| InvocationError { error, json })?;
    let mut leaf = &matches;
    while let Some((_, child)) = leaf.subcommand() {
        leaf = child;
    }
    let output = match leaf
        .try_get_one::<String>("output")
        .ok()
        .flatten()
        .map(String::as_str)
    {
        Some("table") => results::Output::Table,
        Some("json") => results::Output::Json,
        None => results::Output::Default,
        Some(format) => unreachable!("unexpected output format: {format}"),
    };
    use clap::FromArgMatches;
    let mut cli =
        Cli::from_arg_matches(&matches).map_err(|error| InvocationError { error, json })?;
    if let Some(create) = create_args(&mut cli.command) {
        let mut mounts: Vec<_> = ["mount", "volume"]
            .into_iter()
            .flat_map(|id| {
                leaf.indices_of(id)
                    .into_iter()
                    .flatten()
                    .zip(leaf.get_many::<Mount>(id).into_iter().flatten())
            })
            .collect();
        mounts.sort_by_key(|(index, _)| *index);
        create.mount = mounts.into_iter().map(|(_, mount)| mount.clone()).collect();
    }
    validate_command(&cli.command).map_err(|error| InvocationError { error, json })?;
    if output == results::Output::Json
        && matches!(&cli.command, Command::Machine(command) if matches!(command.as_ref(), MachineCommand::Run(a) if !a.detach))
    {
        return Err(InvocationError {
            error: clap::Error::raw(
                clap::error::ErrorKind::ArgumentConflict,
                "--output json requires detached run (--detach)",
            ),
            json,
        });
    }
    Ok(Invocation::Execute {
        engine: Box::new(cli.engine),
        command: cli.command,
        output,
    })
}

fn create_args(command: &mut Command) -> Option<&mut CreateArgs> {
    match command {
        Command::Machine(command) => match command.as_mut() {
            MachineCommand::Create(create) | MachineCommand::Run(RunArgs { create, .. }) => {
                Some(create)
            }
            _ => None,
        },
        _ => None,
    }
}

fn validate_command(command: &Command) -> Result<(), clap::Error> {
    use clap::error::ErrorKind;
    let Command::Machine(command) = command else {
        return Ok(());
    };
    let host = match command.as_ref() {
        MachineCommand::Create(a) | MachineCommand::Run(RunArgs { create: a, .. }) => &a.host,
        MachineCommand::Update(a) => &a.host,
        _ => return Ok(()),
    };
    if host.virtual_network_reference.is_some() && host.bridge_interface.is_some() {
        return Err(clap::Error::raw(
            ErrorKind::ArgumentConflict,
            "--network cannot be used with --bridge-interface",
        ));
    }
    if host.cpus == Some(0) {
        return Err(clap::Error::raw(
            ErrorKind::ValueValidation,
            "--cpus must be positive",
        ));
    }
    if let MachineCommand::Update(a) = command.as_ref()
        && a.host.is_empty()
        && a.mount_add.is_empty()
        && a.mount_remove.is_empty()
        && a.socket_add.is_empty()
        && a.socket_remove.is_empty()
    {
        return Err(clap::Error::raw(
            clap::error::ErrorKind::MissingRequiredArgument,
            "update requires at least one configuration change",
        ));
    }
    if let MachineCommand::Run(a) = command.as_ref()
        && !a.detach
        && matches!(a.create.host.restart, Some(policy) if policy != RestartPolicy::No)
    {
        return Err(clap::Error::raw(
            clap::error::ErrorKind::ArgumentConflict,
            "--restart other than no requires detached run (--detach)",
        ));
    }
    Ok(())
}

pub fn parse_command(
    resource: &str,
    action: &str,
    arguments: &serde_json::Map<String, serde_json::Value>,
) -> Result<Command, String> {
    use serde_json::Value;

    let mut root = request_definition();
    root.build();
    let leaf = root
        .find_subcommand(resource)
        .and_then(|resource| resource.find_subcommand(action))
        .ok_or_else(|| format!("unknown command {resource} {action}"))?;
    let fields = || leaf.get_arguments().filter(|arg| arg.get_id() != "help");
    for name in arguments.keys() {
        if !fields().any(|arg| arg.get_id() == name.as_str()) {
            return Err(format!("unknown argument {name}"));
        }
    }
    for field in fields() {
        let name = field.get_id().as_str();
        match arguments.get(name) {
            Some(Value::Null) => return Err(format!("invalid value for {name}")),
            Some(Value::Array(values)) if field.is_required_set() && values.is_empty() => {
                return Err(format!("invalid value for {name}"));
            }
            _ => {}
        }
    }

    let mut arguments = arguments.clone();
    let shorthand = arguments
        .remove("volume")
        .map(crate::input::volume_mounts)
        .transpose()
        .map_err(|error| format!("invalid value for volume: {error}"))?;
    let action_value = if fields().count() == 0 {
        Value::String(action.to_owned())
    } else {
        Value::Object(
            [(action.to_owned(), Value::Object(arguments))]
                .into_iter()
                .collect(),
        )
    };
    let mut command = serde_json::from_value(Value::Object(
        [(resource.to_owned(), action_value)].into_iter().collect(),
    ))
    .map_err(|error| error.to_string())?;
    if let Some(shorthand) = shorthand
        && let Some(create) = create_args(&mut command)
    {
        create.mount.extend(shorthand);
    }
    validate_command(&command).map_err(|error| error.to_string())?;
    Ok(command)
}

fn default_stop_time() -> u64 {
    10
}

fn default_network_mode() -> libclankerd::VirtualNetworkMode {
    libclankerd::VirtualNetworkMode::Shared
}

fn request_definition() -> clap::Command {
    use clap::CommandFactory;
    Cli::command().mut_subcommands(|resource| {
        if resource.get_name() != "machine" {
            return resource;
        }
        resource.mut_subcommands(|action| {
            if !matches!(action.get_name(), "create" | "run") {
                return action;
            }
            action
                .arg(
                    clap::Arg::new("volume")
                        .value_name("VOLUME")
                        .short('v')
                        .long("volume")
                        .action(clap::ArgAction::Append)
                        .value_parser(parse::parse_mount)
                        .help("Mount SOURCE:/GUEST[:ro|rw]; bind semantics default to simplified. Use --mount for complete semantics; repeat to accumulate mounts."),
                )
        })
    })
}

fn definition() -> clap::Command {
    let mut root = request_definition();
    root = root.arg(
        clap::Arg::new("describe-contract")
            .long("describe-contract")
            .action(clap::ArgAction::SetTrue)
            .help("Print command metadata and result schemas as JSON")
            .exclusive(true),
    );
    root = decorate(root, 0);
    let mut shortcuts = Vec::new();
    for resource in root.get_subcommands() {
        if matches!(resource.get_name(), "machine" | "image") {
            for action in resource.get_subcommands() {
                let name = shortcut(resource.get_name(), action.get_name());
                shortcuts.push(action.clone().name(name).about(format!(
                    "Shortcut for {} {}",
                    resource.get_name(),
                    action.get_name()
                )));
            }
        }
    }
    let resource_count = root.get_subcommands().count();
    for (index, action) in shortcuts.into_iter().enumerate() {
        root = root.subcommand(action.display_order(resource_count + index));
    }
    root.after_help("Global options precede the resource or shortcut. Action options precede operands.\nCreate/run: IMAGE [COMMAND [ARG...]]; exec: MACHINE COMMAND [ARG...].\nAfter IMAGE or exec MACHINE all tokens belong to the guest, with no shell interpretation.\nUse -- before operands to end option parsing; a -- in the guest tail is passed literally.\nThe launcher and packaged guest management environment are located automatically when omitted.\nCLI values override environment values, which override documented defaults.")
}
fn shortcut(resource: &str, action: &str) -> String {
    match (resource, action) {
        ("machine", "ls") => "ps".into(),
        ("image", "ls") => "images".into(),
        ("image", "rm") => "rmi".into(),
        _ => action.into(),
    }
}
fn decorate(mut command: clap::Command, depth: usize) -> clap::Command {
    let name = command.get_name().to_owned();
    if depth == 2
        && let Some(kind) = result_kind(&name)
    {
        let policy = kind.policy(None);
        if !policy.formats.is_empty() {
            let help = match kind {
                ResultKind::Run => "Select JSON output for detached runs (--detach only)".into(),
                _ if policy.formats.contains(&policy.default_stdout) => {
                    format!("Result representation (default: {})", policy.default_stdout)
                }
                _ => format!(
                    "Result representation. When omitted, prints {}",
                    policy.default_stdout
                ),
            };
            command = command.arg(
                clap::Arg::new("output")
                    .long("output")
                    .value_name("FORMAT")
                    .value_parser(policy.formats.to_vec())
                    .help(help),
            );
        }
    }
    command = command.next_display_order(Some(0));
    let mut ids: Vec<_> = command
        .get_arguments()
        .map(|a| a.get_id().clone())
        .collect();
    if let Some(volume) = ids.iter().position(|id| id == "volume")
        && let Some(socket) = ids.iter().position(|id| id == "socket")
    {
        ids[socket..=volume].rotate_right(1);
    }
    for (order, id) in ids.into_iter().enumerate() {
        command = command.mut_arg(id, |arg| {
            let arg = if arg.get_help().is_none() {
                let help = match arg.get_id().as_str() {
                    "image" => "OCI image reference.",
                    "images" => "Cached image ID or reference.",
                    "machine" | "machines" => "Existing machine name or identifier.",
                    "name" | "names" => "Resource name.",
                    _ => "Command operand.",
                };
                arg.help(help)
            } else {
                arg
            };
            let arg = if name == "run" && arg.get_id() == "restart" {
                let help = format!(
                    "{}. Policies other than `no` require `--detach`.",
                    arg.get_help()
                        .expect("restart policy help")
                        .to_string()
                        .trim_end_matches('.')
                );
                arg.long_help(help)
            } else {
                arg
            };
            let arg = if depth == 0 {
                arg.hide_env_values(true)
            } else {
                arg
            };
            let group = if depth == 0 {
                match arg.get_id().as_str() {
                    "vmspawn" | "guest_management_environment_source" => {
                        "Runtime overrides (global)"
                    }
                    _ => "Global options",
                }
            } else {
                match arg.get_id().as_str() {
                    "cpus" | "memory" | "restart" | "pull" => "Host configuration",
                    "network" | "bridge_interface" | "mode" | "subnet" => "Networking",
                    "mount" | "volume" | "socket" | "mount_add" | "mount_remove" | "socket_add"
                    | "socket_remove" => "Storage and sockets",
                    "output" => "Output",
                    _ => "Action options",
                }
            };
            if arg.is_positional() {
                arg.display_order(order)
            } else {
                arg.help_heading(group).display_order(order)
            }
        });
    }
    let children: Vec<_> = command
        .get_subcommands()
        .map(|c| c.get_name().to_owned())
        .collect();
    for (order, name) in children.into_iter().enumerate() {
        command = command.mut_subcommand(name, |c| decorate(c, depth + 1).display_order(order));
    }
    command
}

/// Enforce scopes before clap parses values. Insert `--` at the guest tail so even
/// management-looking tokens immediately after the leading operand stay literal.
fn validate_order(
    command: &clap::Command,
    args: &[std::ffi::OsString],
    json: &mut bool,
) -> Result<Option<usize>, clap::Error> {
    let mut current = command;
    let mut operands = false;
    let mut ended = false;
    let mut index = 1;
    while index < args.len() {
        let token = args[index].to_string_lossy();
        if token == "--" {
            ended = true;
            index += 1;
            continue;
        }
        if !ended && token.starts_with('-') && token != "-" {
            if operands {
                return Err(clap::Error::raw(
                    clap::error::ErrorKind::UnknownArgument,
                    "action options must precede operands",
                ));
            }
            let takes_next_value = if token.starts_with("--") {
                let name = token.trim_start_matches('-').split('=').next().unwrap();
                if let Some(arg) = current.get_arguments().find(|a| a.get_long() == Some(name)) {
                    if name == "output"
                        && (token == "--output=json"
                            || (token == "--output"
                                && args.get(index + 1).is_some_and(|v| v == "json")))
                    {
                        *json = true;
                    }
                    arg.get_action().takes_values() && !token.contains('=')
                } else {
                    false
                }
            } else {
                token[1..]
                    .char_indices()
                    .find(|&(_, short)| {
                        current.get_arguments().any(|arg| {
                            arg.get_short() == Some(short) && arg.get_action().takes_values()
                        })
                    })
                    .is_some_and(|(offset, short)| offset + short.len_utf8() == token.len() - 1)
            };
            if takes_next_value
                && args
                    .get(index + 1)
                    .is_some_and(|next| next == "-" || !next.to_string_lossy().starts_with('-'))
            {
                index += 1;
            }
        } else if !ended
            && !operands
            && let Some(child) = current.find_subcommand(token.as_ref())
        {
            current = child;
        } else {
            operands = true;
            if matches!(current.get_name(), "run" | "create" | "exec")
                && current.get_arguments().any(|a| a.get_id() == "cmd")
            {
                return Ok((!ended).then_some(index));
            }
        }
        index += 1;
    }
    Ok(None)
}

pub fn describe_contract() -> serde_json::Value {
    let mut command = definition();
    command.build();
    metadata(&command)
}

fn metadata(command: &clap::Command) -> serde_json::Value {
    use serde_json::json;
    fn node(root: &clap::Command, c: &clap::Command, resource: Option<&str>) -> serde_json::Value {
        let canonical = resource.map(|r| (r, c.get_name())).or_else(|| {
            root.get_subcommands()
                .filter(|r| matches!(r.get_name(), "machine" | "image"))
                .find_map(|r| {
                    r.get_subcommands()
                        .find(|a| shortcut(r.get_name(), a.get_name()) == c.get_name())
                        .map(|a| (r.get_name(), a.get_name()))
                })
        });
        let (resource, action) = canonical
            .map(|(r, a)| (Some(r), a))
            .unwrap_or((resource, c.get_name()));
        json!({ "name": c.get_name(), "summary": c.get_about().map(|s| s.to_string()),
            "arguments": c.get_arguments().filter(|a| a.get_id() != "help").map(|a| json!({
                "name": a.get_id().as_str(), "long": a.get_long(), "short": a.get_short(),
                "value_names": a.get_value_names().map(|v| v.iter().map(|s| s.as_str()).collect::<Vec<_>>()),
                "summary": a.get_help().map(|s| s.to_string()), "group": a.get_help_heading(),
                "order": a.get_display_order(), "operand": a.is_positional(), "required": a.is_required_set(),
                "cardinality": a.get_num_args().map(|n| json!({"min": n.min_values(), "max": if n.max_values() == usize::MAX { None } else { Some(n.max_values()) }})),
                "repetition": if matches!(a.get_action(), clap::ArgAction::Append) { "accumulate" } else { "reject" },
                "input": input_contract(a),
                "values": string_values(a),
                "condition": argument_condition(action, a.get_id().as_str()),
                "effective_default": effective_default(a, resource, action),
                "hidden": a.is_hide_set(),
                "defaults": a.get_default_values().iter().map(|v| v.to_string_lossy()).collect::<Vec<_>>(),
                "environment": a.get_env().map(|s| s.to_string_lossy()),
                "conflicts": argument_conflicts(c, a)
            })).collect::<Vec<_>>(),
            "result": result_contract(c, resource, action),
            "commands": c.get_subcommands().filter(|c| c.get_name() != "help").map(|child| node(root, child, if matches!(c.get_name(), "machine" | "image" | "network" | "volume") { Some(c.get_name()) } else { resource })).collect::<Vec<_>>() })
    }
    fn result_schema<T: schemars::JsonSchema>() -> schemars::Schema {
        schemars::generate::SchemaSettings::default()
            .for_serialize()
            .into_generator()
            .root_schema_for::<T>()
    }

    json!({"version": 1, "command": node(command, command, None),
    "aliases": command.get_subcommands().filter(|c| matches!(c.get_name(), "machine" | "image")).flat_map(|r| r.get_subcommands().filter(|a| a.get_name() != "help").map(move |a| json!({"shortcut":shortcut(r.get_name(),a.get_name()),"canonical":[r.get_name(),a.get_name()]}))).collect::<Vec<_>>(),
    "grammar": {"global_options": "before resource or shortcut", "action_options": "before operands", "guest_tail": "after create/run IMAGE or exec MACHINE; literal argv, including --", "end_of_options": "-- before operands ends management option parsing"},
    "precedence": ["CLI", "environment", "default"], "timestamps": "UTC milliseconds since Unix epoch; absent timestamps are null",
    "exit_codes": {"success":0,"operation_or_partial_failure":1,"invalid_invocation":2,"process":"foreground run/exec return process exit status when available"},
    "empty_operation_results":"[] on setup failure; image pull uses null when no image result exists",
    "identifiers":{"machine":"full generated machine ID", "image":"OCI image digest", "network":"full generated virtual network ID", "volume":"volume name"},
    "collections": {"env":"key-based library override", "mounts":"unique guest targets and named volume sources; multiple named volumes supported", "sockets":"unique guest endpoints", "update":"remove then add; omitted fields preserved; at least one change required", "removal":{"absent_target":"success", "duplicates":"idempotent", "eligibility":"existing stopped machine"}},
    "eligibility": {"update":"stopped", "reimage":"stopped", "exec":"running"},
    "schemas": {
        "machine": result_schema::<results::MachineRecord>(),
        "machine_summary": result_schema::<results::MachineSummaryRecord>(),
        "image": result_schema::<results::OciImageRecord>(),
        "network": result_schema::<results::VirtualNetworkRecord>(),
        "volume": result_schema::<results::VolumeRecord>(),
        "operation": result_schema::<results::Operation>(),
        "diagnostic": result_schema::<results::Diagnostic>()
    }})
}

fn string_values(arg: &clap::Arg) -> Option<Vec<String>> {
    if arg.get_value_parser().type_id() == std::any::TypeId::of::<bool>() {
        return None;
    }
    arg.get_value_parser()
        .possible_values()
        .map(|values| values.map(|value| value.get_name().to_owned()).collect())
}

fn argument_condition(action: &str, name: &str) -> serde_json::Value {
    use serde_json::json;
    match (action, name) {
        ("run", "output") => json!({"requires":{"detach":true}}),
        ("run", "restart") => json!({
            "requires":{"detach":true}, "unless_value":RestartPolicy::No.to_string()
        }),
        _ => serde_json::Value::Null,
    }
}

fn argument_conflicts<'a>(command: &'a clap::Command, arg: &clap::Arg) -> Vec<&'a str> {
    let declared = command.get_arg_conflicts_with(arg);
    command
        .get_arguments()
        .filter(|other| {
            declared
                .iter()
                .any(|conflict| conflict.get_id() == other.get_id())
                || command
                    .get_arg_conflicts_with(other)
                    .iter()
                    .any(|conflict| conflict.get_id() == arg.get_id())
        })
        .map(|other| other.get_id().as_str())
        .collect()
}

pub(crate) fn binary_size(bytes: u64) -> String {
    for (shift, unit) in [(40, "T"), (30, "G"), (20, "M"), (10, "K")] {
        if bytes >= 1 << shift {
            return format!("{:.1}{unit}", bytes as f64 / (1u64 << shift) as f64);
        }
    }
    format!("{bytes}B")
}

#[derive(Args, Deserialize)]
pub struct ExecArgs {
    /// Keep stdin open and forward it.
    #[arg(short = 'i', long)]
    #[serde(default)]
    pub interactive: bool,
    /// Allocate a pseudo-terminal.
    #[arg(short = 't', long)]
    #[serde(default)]
    pub tty: bool,
    /// Guest user (image default when omitted).
    #[arg(short = 'u', long)]
    pub user: Option<String>,
    /// Guest working directory (image default when omitted).
    #[arg(short = 'w', long)]
    pub workdir: Option<String>,
    /// Environment variable, KEY=value.
    #[arg(short = 'e', long = "env")]
    #[serde(default)]
    pub env: Vec<String>,
    pub machine: String,
    /// Command and arguments.
    #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
    pub cmd: Vec<String>,
}

fn pull_parser() -> impl clap::builder::TypedValueParser<Value = PullPolicy> {
    use clap::builder::TypedValueParser;
    clap::builder::PossibleValuesParser::new(["missing", "always", "never"])
        .map(|s| s.parse().expect("declared pull policy"))
}
fn virtual_network_mode_parser()
-> impl clap::builder::TypedValueParser<Value = libclankerd::VirtualNetworkMode> {
    use clap::builder::TypedValueParser;
    clap::builder::PossibleValuesParser::new(
        libclankerd::VirtualNetworkMode::ALL.map(libclankerd::VirtualNetworkMode::as_str),
    )
    .map(|s| s.parse().expect("declared virtual network mode"))
}

#[derive(serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum ResultKind {
    List,
    Inspect,
    Mutation,
    #[serde(rename = "image")]
    OciImage,
    Stream,
    Run,
}
fn result_kind(action: &str) -> Option<ResultKind> {
    Some(match action {
        "ls" | "ps" | "images" => ResultKind::List,
        "inspect" => ResultKind::Inspect,
        "pull" => ResultKind::OciImage,
        "logs" | "exec" => ResultKind::Stream,
        "run" => ResultKind::Run,
        "create" | "start" | "stop" | "kill" | "update" | "reimage" | "rm" | "rmi" => {
            ResultKind::Mutation
        }
        _ => return None,
    })
}
fn input_contract(arg: &clap::Arg) -> serde_json::Value {
    use serde_json::json;
    use std::any::TypeId;
    let t = arg.get_value_parser().type_id();
    if t == TypeId::of::<bool>() {
        return json!({"type":"boolean"});
    }
    if t == TypeId::of::<u32>() {
        return json!({"type":"integer", "minimum":1});
    }
    if t == TypeId::of::<u64>() {
        return if matches!(arg.get_id().as_str(), "memory" | "size") {
            json!({"type":"size", "grammar":"integer with optional K/M/G/T suffix, optionally B/iB; powers of 1024"})
        } else {
            json!({"type":"integer", "minimum":0})
        };
    }
    if t == TypeId::of::<Mount>() {
        return json!({"type":"mount", "syntax": if arg.get_id() == "volume" {"SOURCE:/GUEST[:ro|rw]"} else {"type=bind|volume,source=SOURCE,target=/GUEST[,readonly[=true|false]][,semantics=simplified|complete]"},"target":"absolute non-root guest path without dot components", "bind_source":"host path; ~/ expands HOME; relative paths resolve against current directory", "readonly":"bind only; explicit readonly fields are invalid for named volumes, including readonly=false; named-volume shorthand accepts :rw", "semantics":{"scope":"bind only", "values":["simplified","complete"], "default":"simplified", "simplified":"requesting guest ownership; chown does not persist ownership; chmod changes host permissions", "complete":"guest ownership and permissions stored in host extended attributes", "shorthand":"simplified; use --mount to select complete"}, "shorthand_bind_prefixes":["/","./","../","~/"]});
    }
    if t == TypeId::of::<SocketBinding>() {
        return json!({"type":"socket_binding", "syntax":"host=/HOST,guest=/GUEST", "endpoints":"absolute non-root paths without . or .. components"});
    }
    if t == TypeId::of::<RestartPolicy>() {
        return json!({"type":"restart_policy", "values":["no","always","unless-stopped","on-failure[:N]"],"retry_count":"u32"});
    }
    if t == TypeId::of::<PullPolicy>() {
        return json!({"type":"pull_policy"});
    }
    if t == TypeId::of::<Ipv4Subnet>() {
        return json!({"type":"IPv4 CIDR", "constraints":"aligned RFC1918, prefix /8 through /30"});
    }
    if t == TypeId::of::<libclankerd::VirtualNetworkMode>() {
        return json!({"type":"network_kind"});
    }
    if t == TypeId::of::<PathBuf>() {
        return json!({"type":"path"});
    }
    json!({"type":"string", "reference": match arg.get_id().as_str() { "machine" | "machines" => Some("machine name, full ID, or unique ID prefix"), "network" => Some("virtual network name, full ID, or unique ID prefix"), _ => None }})
}

fn result_contract(
    command: &clap::Command,
    resource: Option<&str>,
    action: &str,
) -> serde_json::Value {
    use results::TableRecord;
    use serde_json::json;
    let Some(kind) = result_kind(action) else {
        return serde_json::Value::Null;
    };
    let policy = kind.policy(resource);
    let columns: &[&str] = match policy
        .formats
        .contains(&"table")
        .then_some(resource)
        .flatten()
    {
        Some("machine") => results::MachineSummaryRecord::COLUMNS,
        Some("image") => results::OciImageRecord::COLUMNS,
        Some("network") => results::VirtualNetworkRecord::COLUMNS,
        Some("volume") => results::VolumeRecord::COLUMNS,
        _ => &[],
    };
    let batch = command
        .get_positionals()
        .next()
        .and_then(clap::Arg::get_num_args)
        .is_some_and(|count| count.max_values() > 1)
        .then_some("every independent supplied target attempted in input order; no rollback");
    json!({"kind":kind,"default_stdout":policy.default_stdout,"json_shape":policy.shape,"schema":policy.schema,"allowed_output":policy.formats,"table_columns":columns,
        "eligibility":match action { "update" | "reimage" => "stopped", "exec" => "running", _ => "library lifecycle rules" },
        "batch":batch})
}

struct ResultPolicy<'a> {
    default_stdout: &'static str,
    shape: &'static str,
    schema: Option<&'a str>,
    formats: &'static [&'static str],
}
impl ResultKind {
    fn policy<'a>(&self, resource: Option<&'a str>) -> ResultPolicy<'a> {
        let (default_stdout, shape, schema, formats): (_, _, _, &[&str]) = match self {
            Self::List => {
                let schema = match resource {
                    Some("machine") => Some("machine_summary"),
                    other => other,
                };
                ("table", "array", schema, &["table", "json"])
            }
            Self::Inspect => ("json", "array", resource, &["json"]),
            Self::Mutation => (
                "identifier per success",
                "array",
                Some("operation"),
                &["json"],
            ),
            Self::OciImage => (
                "image digest",
                "object or null on failure",
                Some("image"),
                &["json"],
            ),
            Self::Stream => ("original bytes", "unavailable", None, &[]),
            Self::Run => (
                "original bytes; detached: identifier",
                "detached only: array",
                Some("operation"),
                &["json"],
            ),
        };
        ResultPolicy {
            default_stdout,
            shape,
            schema,
            formats,
        }
    }
}
fn effective_default(arg: &clap::Arg, resource: Option<&str>, action: &str) -> serde_json::Value {
    use serde_json::json;
    let field = arg.get_id().as_str();
    if action == "update"
        && matches!(
            field,
            "cpus"
                | "memory"
                | "pull"
                | "restart"
                | "network"
                | "bridge_interface"
                | "mount_add"
                | "mount_remove"
                | "socket_add"
                | "socket_remove"
        )
    {
        return json!({"source":"preserve_saved_value"});
    }
    if resource == Some("machine") && matches!(action, "create" | "run") {
        let host = libclankerd::HostConfig::default();
        match field {
            "pull" => return json!({"source":"library", "value":host.pull_policy.to_string()}),
            "restart" => {
                return json!({"source":"library", "value":host.restart_policy.to_string()});
            }
            "network" => {
                return json!({"source":"library", "value":format!("{}-{}-{}", host.network_attachment_mode.as_str(), host.subnet.address, host.subnet.prefix_len), "unless_explicit":"bridge_interface"});
            }
            "name" => return json!({"source":"generated_name"}),
            "cpus" => return json!({"source":"backend_default", "value":DEFAULT_CPUS}),
            "memory" => return json!({"source":"backend_default", "value":DEFAULT_MEMORY}),
            "stop_signal" => return json!({"source":"OCI_image_defaults", "fallback":"SIGTERM"}),
            "cmd" | "entrypoint" | "user" | "workdir" | "env" => {
                return json!({"source":"OCI_image_defaults"});
            }
            "mount" | "volume" | "socket" => {
                return json!({"source":"empty_collection", "value":[]});
            }
            _ => {}
        }
    }
    if resource == Some("volume") && action == "create" && field == "size" {
        return json!({"source":"library", "value":libclankerd::DEFAULT_VOLUME_SIZE});
    }
    if resource == Some("network") && action == "create" && field == "subnet" {
        return json!({"source":"library_allocation", "range":"unused /24 in 192.168.64.0/24 through 192.168.254.0/24, reserving 105 and 128"});
    }
    let values: Vec<_> = arg
        .get_default_values()
        .iter()
        .map(|v| v.to_string_lossy())
        .collect();
    if values.is_empty() {
        json!({"source":"absent"})
    } else {
        json!({"source":"parser", "values":values})
    }
}
