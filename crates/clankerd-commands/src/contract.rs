use crate::{parse, results};
use clap::{Args, FromArgMatches, Parser, Subcommand};
use libclankerd::{
    DEFAULT_CPUS, DEFAULT_MEMORY, Ipv4Subnet, Mount, PullPolicy, RestartPolicy, SocketBinding,
};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Parser)]
/// Run Linux machines from OCI images.
#[command(name = "vmctl", version)]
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
    /// Run clankerd-guestd as a local process.
    #[arg(long, env = "CLANKERD_DEV_GUESTD", hide = true)]
    pub dev_guestd: Option<PathBuf>,
    /// Image cache directory.
    #[arg(long, env = "CLANKERD_CACHE_DIR", value_name = "DIR")]
    pub cache_dir: Option<PathBuf>,
    /// Boot the machine's `boot/` directory as the guest root.
    #[arg(long, env = "CLANKERD_BOOT_DIR_ROOT", hide = true)]
    pub boot_dir_root: bool,
    /// Path to the clankerd-vmspawn launcher.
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
    /// Machine state directory.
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
        /// OCI image reference to pull.
        #[arg(id = "image", value_name = "IMAGE")]
        #[serde(rename = "image")]
        reference: String,
    },
    /// List cached OCI images.
    Ls {
        /// Show full image IDs.
        #[arg(long)]
        #[serde(default)]
        no_trunc: bool,
    },
    /// Remove cached OCI images or references.
    Rm {
        /// Remove all references when targeting an image ID.
        #[arg(short, long)]
        #[serde(default)]
        force: bool,
        /// Cached OCI image references, full IDs, or unique ID prefixes of at least six hex digits.
        #[arg(id = "images", value_name = "IMAGES", required = true)]
        #[serde(rename = "images")]
        references: Vec<String>,
    },
}

#[derive(Subcommand, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MachineCommand {
    /// Run a workload in a machine that is removed on exit unless detached.
    ///
    /// Foreground runs stream output and return the workload exit code. Use --detach to keep the machine after exit.
    /// JSON output and restart policies other than `no` require --detach.
    Run(RunArgs),
    /// Create a machine without starting it.
    Create(CreateArgs),
    /// Start created or exited machines.
    Start {
        #[arg(required = true, help = machine_operand_help())]
        machines: Vec<String>,
    },
    /// Update stopped machines. Omitted settings keep their saved values.
    /// Choosing a virtual network replaces the saved bridge interface and vice versa.
    Update(UpdateArgs),
    /// Replace a stopped machine's root disk from an OCI image. Keep volumes and overrides.
    Reimage {
        #[arg(help = machine_operand_help())]
        machine: String,
        /// OCI image reference for the replacement root disk.
        image: String,
    },
    /// Stop machines gracefully. The workload receives its configured stop signal
    /// (the image's StopSignal or SIGTERM by default). Each machine syncs, unmounts
    /// and powers off. Machines still running at the timeout are killed.
    Stop {
        /// Seconds to wait before forcibly killing a machine.
        #[arg(short = 't', long = "time", default_value_t = default_stop_time())]
        #[serde(default = "default_stop_time")]
        time: u64,
        #[arg(required = true, help = machine_operand_help())]
        machines: Vec<String>,
    },
    /// Forcibly terminate machines.
    Kill {
        #[arg(required = true, help = machine_operand_help())]
        machines: Vec<String>,
    },
    /// List machines.
    Ls {
        /// List machines in every state. By default, only running machines are listed.
        #[arg(short, long)]
        #[serde(default)]
        all: bool,
    },
    /// Inspect machine configuration and state.
    Inspect {
        #[arg(required = true, help = machine_operand_help())]
        machines: Vec<String>,
    },
    /// Print a machine's console output from the kernel, guestd and workload.
    Logs {
        #[arg(help = machine_operand_help())]
        machine: String,
    },
    /// Run a command in a running machine.
    Exec(ExecArgs),
    /// Remove machines, retaining named volumes.
    Rm {
        /// Kill running machines before removal.
        #[arg(short, long)]
        #[serde(default)]
        force: bool,
        #[arg(required = true, help = machine_operand_help())]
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
        /// Virtual network mode.
        #[arg(long, default_value = default_network_mode().as_str(), value_parser = virtual_network_mode_parser())]
        #[serde(
            default = "default_network_mode",
            deserialize_with = "crate::input::from_str"
        )]
        mode: libclankerd::VirtualNetworkMode,
        /// Allocate an unused /24 if omitted.
        #[arg(long)]
        #[serde(default, deserialize_with = "crate::input::from_str_option")]
        subnet: Option<Ipv4Subnet>,
    },
    /// Inspect virtual network configuration and state.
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
    /// List named volumes.
    Ls,
    /// Create a named volume with a sparse backing disk.
    Create {
        #[arg(long, value_parser = parse::size,
            help = format!("Volume disk size (minimum {}M, default {}G)",
                libclankerd::MIN_VOLUME_SIZE >> 20, libclankerd::DEFAULT_VOLUME_SIZE >> 30))]
        #[serde(default, deserialize_with = "crate::input::size_option")]
        size: Option<u64>,
        /// Name of the new volume.
        name: String,
    },
    /// Inspect named volumes.
    Inspect {
        /// Volume names.
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Remove named volumes and their data. Volumes attached to machines are protected.
    Rm {
        /// Volume names.
        #[arg(required = true)]
        names: Vec<String>,
    },
}

const FOREGROUND_RESTART: RestartPolicy = RestartPolicy::No;
const CPU_HELP: &str = "Virtual CPU count (positive integer)";
const MEMORY_HELP: &str = "Guest memory size";
const SIZE_FORMAT: &str = "Use bytes or an integer with K/M/G/T and optional B/iB (powers of 1024)";
const MACHINE_REFERENCE: &str = "machine name, full ID, or unique ID prefix";

const SUBNET_CONSTRAINTS: &str = "aligned RFC1918, prefix /8 through /30";
const MOUNT_SYNTAX: &str = "type=bind|volume,source=SOURCE,target=/GUEST[,readonly[=true|false]][,semantics=simplified|complete]";
const VOLUME_SYNTAX: &str = "SOURCE:/GUEST[:ro|rw]";
const SOCKET_SYNTAX: &str = "host=/HOST,guest=/GUEST";
const MOUNT_READONLY: &str = "Only bind mounts accept semantics or readonly, even readonly=false";
const BIND_DEFAULT: &str = "simplified";
const BIND_SHORTHAND: &str = "Shorthand uses simplified bind semantics";
const VOLUME_READONLY: &str = "Only bind mounts accept :ro";
const RESTART_VALUES: &[&str] = &["no", "always", "unless-stopped", "on-failure[:N]"];
const BIND_SIMPLIFIED: &str = "In simplified mode, files appear owned by the guest user. chown does not persist ownership. chmod changes host permissions";
const BIND_COMPLETE: &str =
    "Complete mode stores guest ownership and permissions in host extended attributes";

#[derive(Args, Deserialize)]
pub struct RunArgs {
    /// Return the machine ID after startup and retain the machine.
    #[arg(short = 'd', long)]
    #[serde(default)]
    pub detach: bool,
    #[command(flatten)]
    #[serde(flatten)]
    pub create: CreateArgs,
}

#[derive(Args, Clone, Deserialize)]
pub struct CreateArgs {
    /// Machine name (generated if omitted).
    #[arg(long)]
    pub name: Option<String>,
    /// Set an environment variable as KEY=value.
    #[arg(short = 'e', long = "env")]
    #[serde(default)]
    pub env: Vec<String>,
    /// Guest user (defaults to the image's user).
    #[arg(short = 'u', long)]
    pub user: Option<String>,
    /// Guest working directory (defaults to the image's working directory).
    #[arg(short = 'w', long)]
    pub workdir: Option<String>,
    /// Replace the image entrypoint executable.
    #[arg(long)]
    pub entrypoint: Option<String>,
    /// Keep workload stdin open.
    #[arg(short = 'i', long)]
    #[serde(default)]
    pub interactive: bool,
    /// Allocate a pseudo-terminal for the main process.
    #[arg(short = 't', long)]
    #[serde(default)]
    pub tty: bool,
    /// Signal to send the workload on stop. Defaults to the image's StopSignal or SIGTERM.
    #[arg(long = "stop-signal", value_name = "SIGNAL")]
    pub stop_signal: Option<String>,
    #[command(flatten)]
    #[serde(flatten)]
    pub host: HostArgs,
    /// Bind a host directory or attach a named volume.
    #[arg(long, value_parser = parse::typed_mount)]
    #[serde(default, deserialize_with = "crate::input::mounts")]
    pub mount: Vec<Mount>,
    /// Bind a host Unix socket to a guest endpoint.
    #[arg(long, value_parser = parse::socket)]
    #[serde(default, deserialize_with = "crate::input::sockets")]
    pub socket: Vec<SocketBinding>,
    #[arg(skip)]
    pub image: String,
    /// Guest command and arguments.
    #[arg(required = true, trailing_var_arg = true, num_args = 1..)]
    #[serde(default)]
    pub cmd: Vec<String>,
}

#[derive(Args, Default, Clone, PartialEq, Deserialize)]
pub struct HostArgs {
    /// Virtual network name, full ID, or unique ID prefix.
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
        help = format!("{CPU_HELP}. Defaults to {DEFAULT_CPUS}"))]
    pub cpus: Option<u32>,
    #[arg(short = 'm', long, value_parser = parse::size,
        help = format!("{MEMORY_HELP}. Defaults to {}MiB", DEFAULT_MEMORY / (1 << 20)))]
    #[serde(default, deserialize_with = "crate::input::size_option")]
    pub memory: Option<u64>,
    /// Machine restart policy.
    #[arg(long)]
    #[serde(default, deserialize_with = "crate::input::from_str_option")]
    pub restart: Option<RestartPolicy>,
    /// OCI image pull policy.
    #[arg(long, value_parser = pull_parser())]
    #[serde(default, deserialize_with = "crate::input::from_str_option")]
    pub pull: Option<PullPolicy>,
}

#[derive(Args, Deserialize)]
pub struct UpdateArgs {
    #[command(flatten)]
    #[serde(flatten)]
    pub host: HostArgs,
    /// Add a bind mount or named volume.
    #[arg(long, value_parser = parse::typed_mount)]
    #[serde(default, deserialize_with = "crate::input::mounts")]
    pub mount_add: Vec<Mount>,
    /// Detach the mount at this absolute guest path. Absent targets succeed. Data is retained.
    #[arg(long, value_parser = parse::guest_mount_target)]
    #[serde(default, deserialize_with = "crate::input::guest_mount_targets")]
    pub mount_remove: Vec<PathBuf>,
    /// Add a host Unix socket binding.
    #[arg(long, value_parser = parse::socket)]
    #[serde(default, deserialize_with = "crate::input::sockets")]
    pub socket_add: Vec<SocketBinding>,
    /// Remove the socket binding at this absolute guest endpoint. Absent endpoints succeed.
    #[arg(long, value_parser = parse::guest_socket_path)]
    #[serde(default, deserialize_with = "crate::input::guest_socket_paths")]
    pub socket_remove: Vec<PathBuf>,
    #[arg(required = true, help = machine_operand_help())]
    pub machines: Vec<String>,
}

#[derive(Args, Deserialize)]
pub struct ExecArgs {
    /// Forward stdin to the guest command.
    #[arg(short = 'i', long)]
    #[serde(default)]
    pub interactive: bool,
    /// Allocate a pseudo-terminal and forward terminal input.
    #[arg(short = 't', long)]
    #[serde(default)]
    pub tty: bool,
    /// Guest user (defaults to the machine's configured workload user).
    #[arg(short = 'u', long)]
    pub user: Option<String>,
    /// Guest working directory (defaults to the machine's configured workload directory).
    #[arg(short = 'w', long)]
    pub workdir: Option<String>,
    /// Environment variable, KEY=value.
    #[arg(short = 'e', long = "env")]
    #[serde(default)]
    pub env: Vec<String>,
    #[arg(skip)]
    pub machine: String,
    /// Command and arguments.
    #[arg(required = true, trailing_var_arg = true, num_args = 2..)]
    pub cmd: Vec<String>,
}

pub enum Invocation {
    Describe(serde_json::Value),
    Execute {
        engine: Box<EngineOptions>,
        command: Command,
        output: results::Output,
    },
}

pub fn parse_invocation(args: Vec<std::ffi::OsString>) -> Result<Invocation, clap::Error> {
    if args.len() == 2 && args[1] == "--describe-contract" {
        return Ok(Invocation::Describe(describe_contract()));
    }
    let mut root = definition(Definition::Cli);
    let matches = root.try_get_matches_from_mut(args)?;
    let (name, action) = matches.subcommand().expect("required command");
    let leaf = action.subcommand().map_or(action, |(_, leaf)| leaf);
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
    let engine = EngineOptions::from_arg_matches(&matches)?;
    let mut command = match resolve_shortcut(&root, name) {
        None => Command::from_arg_matches(&matches)?,
        Some(("machine", "ls")) => Command::Machine(Box::new(MachineCommand::Ls {
            all: leaf.get_flag("all"),
        })),
        Some(("image", "ls")) => Command::Image(OciImageCommand::Ls {
            no_trunc: leaf.get_flag("no_trunc"),
        }),
        Some(("image", "rm")) => Command::Image(OciImageCommand::Rm {
            force: leaf.get_flag("force"),
            references: leaf
                .get_many::<String>("images")
                .expect("required images")
                .cloned()
                .collect(),
        }),
        Some(("image", _)) => Command::Image(OciImageCommand::from_arg_matches(&matches)?),
        _ => Command::Machine(Box::new(MachineCommand::from_arg_matches(&matches)?)),
    };
    if let Some(create) = create_args(&mut command) {
        create.image = create.cmd.remove(0);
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
    if let Command::Machine(machine) = &mut command
        && let MachineCommand::Exec(exec) = machine.as_mut()
    {
        exec.machine = exec.cmd.remove(0);
    }
    validate_command(&command, output).map_err(|error| {
        let invoked = root.find_subcommand_mut(name).expect("matched command");
        let invoked = match action.subcommand_name() {
            Some(action) => invoked.find_subcommand_mut(action).expect("matched action"),
            None => invoked,
        };
        error.format(invoked)
    })?;
    Ok(Invocation::Execute {
        engine: Box::new(engine),
        command,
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

fn validate_command(command: &Command, output: results::Output) -> Result<(), clap::Error> {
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
        && a.host == HostArgs::default()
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
    if let MachineCommand::Run(run) = command.as_ref()
        && !run.detach
    {
        if run
            .create
            .host
            .restart
            .is_some_and(|policy| policy != FOREGROUND_RESTART)
        {
            return Err(clap::Error::raw(
                ErrorKind::ArgumentConflict,
                format!(
                    "--restart other than {FOREGROUND_RESTART} requires detached run (--detach)"
                ),
            ));
        }
        if output == results::Output::Json {
            return Err(clap::Error::raw(
                ErrorKind::ArgumentConflict,
                "--output json requires detached run (--detach)",
            ));
        }
    }
    Ok(())
}

pub fn parse_command(
    resource: &str,
    action: &str,
    arguments: &serde_json::Map<String, serde_json::Value>,
) -> Result<Command, String> {
    use serde_json::Value;

    let mut root = request_definition(Definition::Structured);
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
    let request = if fields().next().is_none() {
        serde_json::json!({ (resource): action })
    } else {
        serde_json::json!({ (resource): { (action): arguments } })
    };
    let mut command = serde_json::from_value(request).map_err(|error| error.to_string())?;
    if let Some(shorthand) = shorthand {
        create_args(&mut command)
            .expect("volume belongs to create or run")
            .mount
            .extend(shorthand);
    }
    validate_command(&command, results::Output::Default).map_err(|error| error.to_string())?;
    Ok(command)
}

fn machine_operand_help() -> String {
    format!("Specify a {MACHINE_REFERENCE}")
}

fn default_stop_time() -> u64 {
    10
}

fn default_network_mode() -> libclankerd::VirtualNetworkMode {
    libclankerd::VirtualNetworkMode::Shared
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Definition {
    Cli,
    Structured,
}

fn request_definition(definition: Definition) -> clap::Command {
    use clap::CommandFactory;
    Cli::command().mut_subcommands(|resource| {
        if resource.get_name() != "machine" {
            return resource;
        }
        resource.mut_subcommands(|mut action| {
            let (id, operand, requires_command, operand_help, tail_help) = match action.get_name() {
                "create" | "run" => (
                    "image",
                    "IMAGE",
                    false,
                    "Specify an OCI image reference".to_owned(),
                    "optionally followed by the guest command and arguments",
                ),
                "exec" => (
                    "machine",
                    "MACHINE",
                    true,
                    machine_operand_help(),
                    "followed by the guest command and arguments",
                ),
                _ => return action,
            };
            action = match definition {
                Definition::Structured => action
                    .arg(
                        clap::Arg::new(id)
                            .value_name(operand)
                            .index(1)
                            .required(true)
                            .help(operand_help),
                    )
                    .mut_arg("cmd", |arg| {
                        arg.index(2)
                            .required(requires_command)
                            .num_args(1..)
                            .trailing_var_arg(false)
                    }),
                Definition::Cli => action.mut_arg("cmd", |arg| {
                    arg.value_names([operand, "CMD"])
                        .help(format!("{operand_help}, {tail_help}."))
                }),
            };
            if requires_command {
                return action;
            }
            action.arg(
                clap::Arg::new("volume")
                    .value_name("VOLUME")
                    .short('v')
                    .long("volume")
                    .action(clap::ArgAction::Append)
                    .value_parser(parse::parse_mount)
                    .help("Bind a directory or attach a volume using shorthand."),
            )
        })
    })
}

fn definition(definition: Definition) -> clap::Command {
    let mut root = request_definition(definition);
    root = root.arg(
        clap::Arg::new("describe-contract")
            .long("describe-contract")
            .action(clap::ArgAction::SetTrue)
            .help("Print command metadata and result schemas as JSON")
            .exclusive(true),
    );
    root = decorate(root, 0, definition);
    let shortcuts: Vec<_> = shortcuts(&root)
        .map(|(name, resource, action)| {
            let mut shortcut = action.clone();
            if definition == Definition::Cli
                && let Some(about) = action.get_about()
            {
                if let Some(long_about) = action.get_long_about() {
                    shortcut = shortcut.before_long_help(long_about.clone());
                }
                shortcut = shortcut.before_help(about.clone()).help_template(
                    "{before-help}{usage-heading} {usage}\n\n{all-args}{after-help}",
                );
            }
            shortcut
                .about(format!("Shortcut for {resource} {}", action.get_name()))
                .name(name.to_owned())
        })
        .collect();
    let resource_count = root.get_subcommands().count();
    for (index, action) in shortcuts.into_iter().enumerate() {
        root = root.subcommand(action.display_order(resource_count + index));
    }
    root.after_help(concat!(
        "Put global options before the resource or shortcut. Action options can appear before or after operands unless the action accepts guest arguments.\n",
        "Create and run take IMAGE [COMMAND [ARG...]]. Exec takes MACHINE COMMAND [ARG...].\n",
        "Everything after IMAGE or exec MACHINE is passed literally to the guest.\n",
        "Use -- before operands to end option parsing. A -- among guest arguments is passed literally.\n",
        "On macOS, vmctl automatically locates clankerd-vmspawn and the packaged guest management environment unless you override their paths.\n",
        "CLI values override environment values, which override defaults.",
    ))
}

fn shortcuts(root: &clap::Command) -> impl Iterator<Item = (&str, &str, &clap::Command)> {
    root.get_subcommands()
        .filter(|r| matches!(r.get_name(), "machine" | "image"))
        .flat_map(|resource| {
            resource
                .get_subcommands()
                .filter(|a| a.get_name() != "help")
                .map(move |action| {
                    let resource = resource.get_name();
                    let name = match (resource, action.get_name()) {
                        ("machine", "ls") => "ps",
                        ("image", "ls") => "images",
                        ("image", "rm") => "rmi",
                        (_, name) => name,
                    };
                    (name, resource, action)
                })
        })
}

fn resolve_shortcut<'a>(root: &'a clap::Command, name: &str) -> Option<(&'a str, &'a str)> {
    shortcuts(root)
        .find(|(shortcut, _, _)| *shortcut == name)
        .map(|(_, resource, action)| (resource, action.get_name()))
}

fn decorate(mut command: clap::Command, depth: usize, definition: Definition) -> clap::Command {
    let name = command.get_name().to_owned();
    if depth == 2
        && let Some(kind) = result_kind(&name)
    {
        let policy = kind.policy(None);
        if !policy.formats.is_empty() {
            let help = match kind {
                ResultKind::Run => "Print JSON for detached runs only".into(),
                _ if policy.formats.contains(&policy.default_stdout) => {
                    format!("Output format (default: {})", policy.default_stdout)
                }
                _ => format!("Output format (default: one {})", policy.default_stdout),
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
            let create = matches!(name.as_str(), "create" | "run");
            let arg = match arg.get_id().as_str() {
                "network" if create => append_help(
                    arg,
                    "Defaults to the shared network unless a bridge interface is set",
                ),
                "pull" if create => append_help(
                    arg,
                    &format!(
                        "Defaults to {}",
                        libclankerd::HostConfig::default().pull_policy
                    ),
                ),
                "restart" if create => append_help(
                    arg,
                    &format!(
                        "Defaults to {}",
                        libclankerd::HostConfig::default().restart_policy
                    ),
                ),
                "cpus" if name == "update" => arg.help(CPU_HELP),
                "memory" if name == "update" => arg.help(MEMORY_HELP),
                _ => arg,
            };
            let arg = if definition == Definition::Cli {
                cli_argument_help(arg, &name)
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
        command = command.mut_subcommand(name, |c| {
            decorate(c, depth + 1, definition).display_order(order)
        });
    }
    command
}

fn append_help(arg: clap::Arg, detail: &str) -> clap::Arg {
    let summary = arg.get_help().expect("argument help").to_string();
    arg.help(format!("{}. {detail}", summary.trim_end_matches('.')))
}

fn cli_argument_help(arg: clap::Arg, action: &str) -> clap::Arg {
    match arg.get_id().as_str() {
        "subnet" => append_help(arg, &format!("Use an IPv4 CIDR ({SUBNET_CONSTRAINTS})")),
        "memory" | "size" => append_help(arg, SIZE_FORMAT),
        "interactive" if action == "run" => {
            append_help(arg, "Forward local stdin during foreground runs")
        }
        "restart" => {
            let mut detail = format!("Values are {}", RESTART_VALUES.join(", "));
            if action == "run" {
                detail.push_str(&format!(
                    ". Policies other than {FOREGROUND_RESTART} require --detach"
                ));
            }
            append_help(arg, &detail)
        }
        "mount" | "mount_add" => {
            let arg = append_help(arg, &format!("Use {MOUNT_SYNTAX}. Repeat for each mount"));
            let summary = arg.get_help().expect("mount help").to_string();
            arg.long_help(format!(
                "{summary}.\n\n{MOUNT_READONLY}. Bind semantics default to {BIND_DEFAULT}. {BIND_SIMPLIFIED}. {BIND_COMPLETE}."
            ))
        }
        "volume" => append_help(
            arg,
            &format!(
                "Use {VOLUME_SYNTAX}. Repeat for each mount. {VOLUME_READONLY}. {BIND_SHORTHAND}. Use --mount for complete semantics."
            ),
        ),
        "socket" | "socket_add" => append_help(arg, &format!("Use {SOCKET_SYNTAX}")),
        _ => arg,
    }
}

pub fn describe_contract() -> serde_json::Value {
    let mut command = definition(Definition::Structured);
    command.build();
    metadata(&command)
}

fn metadata(command: &clap::Command) -> serde_json::Value {
    use serde_json::json;
    fn node(
        root: &clap::Command,
        command: &clap::Command,
        parent: Option<&str>,
    ) -> serde_json::Value {
        let name = command.get_name();
        let canonical = match parent {
            Some(resource) if resource != root.get_name() => Some((resource, name)),
            Some(_) => resolve_shortcut(root, name),
            None => None,
        };
        let (resource, action) = canonical.unzip();
        let action = action.unwrap_or(name);
        let arguments: Vec<_> = command.get_arguments()
            .filter(|arg| arg.get_id() != "help")
            .map(|arg| {
                let field = arg.get_id().as_str();
                let defaults: Vec<_> = arg.get_default_values().iter().map(|v| v.to_string_lossy()).collect();
                let cardinality = arg.get_num_args().map(|range| {
                    let max = range.max_values();
                    json!({"min": range.min_values(), "max": (max != usize::MAX).then_some(max)})
                });
                json!({
                    "name": field, "long": arg.get_long(), "short": arg.get_short(),
                    "value_names": arg.get_value_names().map(|v| v.iter().map(|s| s.as_str()).collect::<Vec<_>>()),
                    "summary": arg.get_help().map(|s| s.to_string()), "group": arg.get_help_heading(),
                    "order": arg.get_display_order(), "operand": arg.is_positional(),
                    "required": arg.is_required_set(), "cardinality": cardinality,
                    "repetition": if matches!(arg.get_action(), clap::ArgAction::Append) { "accumulate" } else { "reject" },
                    "input": input_contract(arg),
                    "values": string_values(arg),
                    "condition": argument_condition(action, field),
                    "effective_default": effective_default(arg, resource, action, &defaults),
                    "hidden": arg.is_hide_set(), "defaults": defaults,
                    "environment": arg.get_env().map(|s| s.to_string_lossy()),
                    "conflicts": argument_conflicts(command, arg)
                })
            }).collect();
        let children: Vec<_> = command
            .get_subcommands()
            .filter(|child| child.get_name() != "help")
            .map(|child| node(root, child, Some(name)))
            .collect();
        json!({
            "name": name, "summary": command.get_about().map(|s| s.to_string()),
            "arguments": arguments, "commands": children,
            "result": result_contract(command, resource, action)
        })
    }

    fn result_schema<T: schemars::JsonSchema>() -> schemars::Schema {
        schemars::generate::SchemaSettings::default()
            .for_serialize()
            .into_generator()
            .root_schema_for::<T>()
    }

    json!({"version": 1, "command": node(command, command, None),
    "aliases": shortcuts(command).map(|(name, resource, action)| json!({
        "shortcut": name, "canonical": [resource, action.get_name()]
    })).collect::<Vec<_>>(),
    "grammar": {"global_options": "before resource or shortcut", "action_options": "before or after operands, except after create/run IMAGE or exec MACHINE", "guest_tail": "after create/run IMAGE or exec MACHINE; literal argv, including --", "end_of_options": "-- before operands ends management option parsing"},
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
    if action != "run" || !matches!(name, "output" | "restart") {
        return serde_json::Value::Null;
    }
    let mut condition = json!({"requires": {"detach": true}});
    if name == "restart" {
        condition["unless_value"] = json!(FOREGROUND_RESTART.to_string());
    }
    condition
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
        "ls" => ResultKind::List,
        "inspect" => ResultKind::Inspect,
        "pull" => ResultKind::OciImage,
        "logs" | "exec" => ResultKind::Stream,
        "run" => ResultKind::Run,
        "create" | "start" | "stop" | "kill" | "update" | "reimage" | "rm" => ResultKind::Mutation,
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
        return match arg.get_id().as_str() {
            "memory" => json!({"type":"size", "grammar":SIZE_FORMAT, "minimum":0}),
            "size" => {
                json!({"type":"size", "grammar":SIZE_FORMAT, "minimum":libclankerd::MIN_VOLUME_SIZE})
            }
            _ => json!({"type":"integer", "minimum":0}),
        };
    }
    if t == TypeId::of::<Mount>() {
        let (syntax, readonly) = if arg.get_id() == "volume" {
            (VOLUME_SYNTAX, VOLUME_READONLY)
        } else {
            (MOUNT_SYNTAX, MOUNT_READONLY)
        };
        return json!({
            "type": "mount", "syntax": syntax,
            "target": "absolute non-root guest path without dot components",
            "bind_source": "For bind mounts, use a host path. ~/ expands HOME. Relative paths resolve against the current directory",
            "readonly": readonly,
            "semantics": {
                "scope": "bind only", "values": ["simplified", "complete"], "default": BIND_DEFAULT,
                "simplified": BIND_SIMPLIFIED,
                "complete": BIND_COMPLETE,
                "shorthand": BIND_SHORTHAND
            },
            "shorthand_bind_prefixes": ["/", "./", "../", "~/"]
        });
    }
    if t == TypeId::of::<SocketBinding>() {
        return json!({"type":"socket_binding", "syntax":SOCKET_SYNTAX, "endpoints":"absolute non-root paths without . or .. components"});
    }
    if t == TypeId::of::<RestartPolicy>() {
        return json!({"type":"restart_policy", "values":RESTART_VALUES,"retry_count":"u32"});
    }
    if t == TypeId::of::<PullPolicy>() {
        return json!({"type":"pull_policy"});
    }
    if t == TypeId::of::<Ipv4Subnet>() {
        return json!({"type":"IPv4 CIDR", "constraints":SUBNET_CONSTRAINTS});
    }
    if t == TypeId::of::<libclankerd::VirtualNetworkMode>() {
        return json!({"type":"network_kind"});
    }
    if t == TypeId::of::<PathBuf>() {
        return json!({"type":"path"});
    }
    let reference = match arg.get_id().as_str() {
        "machine" | "machines" => Some(MACHINE_REFERENCE),
        "network" => Some("virtual network name, full ID, or unique ID prefix"),
        _ => None,
    };
    json!({"type": "string", "reference": reference})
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
    let columns: &[&str] = match (policy.formats.contains(&"table"), resource) {
        (true, Some("machine")) => results::MachineSummaryRecord::COLUMNS,
        (true, Some("image")) => results::OciImageRecord::COLUMNS,
        (true, Some("network")) => results::VirtualNetworkRecord::COLUMNS,
        (true, Some("volume")) => results::VolumeRecord::COLUMNS,
        _ => &[],
    };
    let batch = command
        .get_positionals()
        .next()
        .and_then(clap::Arg::get_num_args)
        .is_some_and(|count| count.max_values() > 1)
        .then_some("every independent supplied target attempted in input order; no rollback");
    let eligibility = match action {
        "update" | "reimage" => "stopped",
        "exec" => "running",
        _ => "library lifecycle rules",
    };
    json!({
        "kind": kind, "default_stdout": policy.default_stdout,
        "json_shape": policy.shape, "schema": policy.schema,
        "allowed_output": policy.formats, "table_columns": columns,
        "eligibility": eligibility, "batch": batch
    })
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
fn effective_default(
    arg: &clap::Arg,
    resource: Option<&str>,
    action: &str,
    defaults: &[std::borrow::Cow<'_, str>],
) -> serde_json::Value {
    use serde_json::json;
    let field = arg.get_id().as_str();
    if action == "update"
        && matches!(
            field,
            "network"
                | "bridge_interface"
                | "cpus"
                | "memory"
                | "restart"
                | "pull"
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
    if defaults.is_empty() {
        json!({"source":"absent"})
    } else {
        json!({"source":"parser", "values":defaults})
    }
}
