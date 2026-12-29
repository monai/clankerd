use crate::results::*;
use crate::{
    Command, CreateArgs, HelperCommand, HostArgs, MachineCommand, OciImageCommand, UpdateArgs,
    VirtualNetworkCommand, VolumeCommand,
};
use libclankerd::{Engine, Error, ErrorKind, HostConfig, MachineConfig, MachineHandle};
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

pub enum CommandResult {
    Operations(Vec<Operation>),
    Machines(Vec<MachineSummaryRecord>),
    MachineInspect(Vec<MachineRecord>, Vec<Diagnostic>),
    OciImage(OciImageRecord),
    OciImages(Vec<OciImageRecord>, bool),
    VirtualNetworks(Vec<VirtualNetworkRecord>),
    VirtualNetworkInspect(Vec<VirtualNetworkRecord>, Vec<Diagnostic>),
    Volumes(Vec<VolumeRecord>),
    VolumeInspect(Vec<VolumeRecord>, Vec<Diagnostic>),
    Logs(Vec<u8>),
    HelperStatus(HelperStatusRecord),
}

impl CommandResult {
    pub fn json(&self) -> Value {
        fn json(value: impl Serialize) -> Value {
            serde_json::to_value(value).expect("serialize command result")
        }
        match self {
            Self::Operations(records) => json(records),
            Self::Machines(records) => json(records),
            Self::MachineInspect(records, _) => json(records),
            Self::OciImage(record) => json(record),
            Self::OciImages(records, _) => json(records),
            Self::VirtualNetworks(records) | Self::VirtualNetworkInspect(records, _) => {
                json(records)
            }
            Self::Volumes(records) | Self::VolumeInspect(records, _) => json(records),
            Self::Logs(bytes) => json(bytes),
            Self::HelperStatus(record) => json(record),
        }
    }

    pub fn diagnostics(&self) -> Vec<&Diagnostic> {
        match self {
            Self::Operations(records) => records
                .iter()
                .filter_map(|record| record.error.as_ref())
                .collect(),
            Self::MachineInspect(_, diagnostics)
            | Self::VirtualNetworkInspect(_, diagnostics)
            | Self::VolumeInspect(_, diagnostics) => diagnostics.iter().collect(),
            _ => Vec::new(),
        }
    }

    pub fn exit_code(&self) -> u8 {
        u8::from(!self.diagnostics().is_empty())
    }
}

fn operation(target: Option<&str>, result: Result<String, Error>) -> Operation {
    let (id, error) = match result {
        Ok(id) => (Some(id), None),
        Err(error) => (None, Some(Diagnostic::operation(target, &error))),
    };
    Operation {
        target: target.map(str::to_owned),
        success: error.is_none(),
        id,
        error,
    }
}

fn batch(
    references: &[String],
    mut apply: impl FnMut(&str) -> Result<String, Error>,
) -> CommandResult {
    CommandResult::Operations(
        references
            .iter()
            .map(|reference| operation(Some(reference), apply(reference)))
            .collect(),
    )
}

fn machine_batch(
    engine: &Engine,
    references: &[String],
    mut apply: impl FnMut(&MachineHandle) -> Result<(), Error>,
) -> CommandResult {
    batch(references, |reference| {
        let machine = engine.get(reference)?;
        apply(&machine)?;
        Ok(machine.id().to_owned())
    })
}

fn inspect<T>(
    references: &[String],
    mut read: impl FnMut(&str) -> Result<T, Error>,
    result: impl FnOnce(Vec<T>, Vec<Diagnostic>) -> CommandResult,
) -> CommandResult {
    let mut records = Vec::new();
    let mut diagnostics = Vec::new();
    for reference in references {
        match read(reference) {
            Ok(record) => records.push(record),
            Err(error) => diagnostics.push(Diagnostic::operation(Some(reference), &error)),
        }
    }
    result(records, diagnostics)
}

impl HostArgs {
    fn apply(&self, host: &mut HostConfig) -> Result<(), Error> {
        if let Some(reference) = &self.virtual_network_reference {
            host.network = if reference == "none" {
                libclankerd::NetworkSelection::None
            } else {
                libclankerd::NetworkSelection::Reference(reference.clone())
            };
        }
        if let Some(value) = self.cpus {
            host.cpus = Some(value);
        }
        if let Some(value) = self.memory {
            host.memory = Some(value);
        }
        if let Some(value) = self.pull {
            host.pull_policy = value;
        }
        Ok(())
    }
}

impl UpdateArgs {
    fn apply(&self, host: &mut HostConfig) -> Result<(), Error> {
        self.host.apply(host)?;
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

pub fn create(engine: &Engine, a: CreateArgs) -> Result<MachineHandle, Error> {
    let config = MachineConfig {
        image: a.image,
        entrypoint: a.entrypoint.into_iter().collect(),
        cmd: a.cmd,
        env: a.env,
        user: a.user.unwrap_or_default(),
        working_dir: a.workdir.unwrap_or_default(),
        tty: a.tty,
        open_stdin: a.interactive,
        stop_signal: a.stop_signal.unwrap_or_default(),
    };
    let mut host = HostConfig {
        mounts: a.mount,
        socket_bindings: a.socket,
        ..Default::default()
    };
    a.host.apply(&mut host)?;
    engine.create(a.name.as_deref(), config, host)
}

pub fn run_detached(engine: &Engine, args: CreateArgs) -> Result<String, Error> {
    let machine = create(engine, args)?;
    machine.start()?;
    Ok(machine.id().to_owned())
}

/// Ends a foreground run: stops its machine and removes it.
pub fn finish_foreground(machine: &MachineHandle) -> Result<(), Error> {
    let _ = machine.stop(Duration::from_secs(10));
    remove_foreground(machine, false)
}

/// Removes a foreground run's machine, by force when a plain removal fails.
/// A machine that is already gone counts as removed.
pub fn remove_foreground(machine: &MachineHandle, force: bool) -> Result<(), Error> {
    let removal = machine.remove(force).or_else(|error| {
        if force || error.kind() == ErrorKind::NotFound {
            Err(error)
        } else {
            machine.remove(true)
        }
    });
    match removal {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub fn execute(
    engine: impl FnOnce() -> Result<Engine, Error>,
    command: Command,
) -> Result<CommandResult, Error> {
    match command {
        Command::Machine(command) => machine(&engine()?, *command),
        Command::Image(OciImageCommand::Pull { reference }) => {
            Ok(CommandResult::OciImage(engine()?.pull(&reference)?.into()))
        }
        Command::Image(OciImageCommand::Ls { no_trunc }) => Ok(CommandResult::OciImages(
            engine()?.images()?.into_iter().map(Into::into).collect(),
            no_trunc,
        )),
        Command::Image(OciImageCommand::Rm { force, references }) => {
            let engine = engine()?;
            Ok(batch(&references, |reference| {
                engine.remove_image(reference, force)
            }))
        }
        Command::Volume(command) => volume(&engine()?, command),
        Command::Network(command) => virtual_network(&engine()?, command),
        Command::Helper(command) => helper(command),
    }
}

fn machine(engine: &Engine, command: MachineCommand) -> Result<CommandResult, Error> {
    match command {
        MachineCommand::Run(args) if args.detach => {
            let target = args.create.name.clone();
            let result = run_detached(engine, args.create);
            Ok(CommandResult::Operations(vec![operation(
                target.as_deref(),
                result,
            )]))
        }
        MachineCommand::Run(_) | MachineCommand::Exec(_) => Err(Error::invalid_parameter(
            "command requires a streaming caller",
        )),
        MachineCommand::Create(args) => {
            let target = args.name.clone();
            let result = create(engine, args).map(|machine| machine.id().to_owned());
            Ok(CommandResult::Operations(vec![operation(
                target.as_deref(),
                result,
            )]))
        }
        MachineCommand::Start { machines } => {
            Ok(machine_batch(engine, &machines, MachineHandle::start))
        }
        MachineCommand::Update(args) => Ok(machine_batch(engine, &args.machines, |machine| {
            let info = machine.inspect()?;
            let mut host = info.host_config;
            args.apply(&mut host)?;
            machine.update(&info.config, host)
        })),
        MachineCommand::Reimage { machine, image } => {
            Ok(machine_batch(engine, &[machine], |machine| {
                machine.change_image(&image)
            }))
        }
        MachineCommand::Stop { time, machines } => {
            Ok(machine_batch(engine, &machines, |machine| {
                machine.stop(Duration::from_secs(time))
            }))
        }
        MachineCommand::Kill { machines } => Ok(machine_batch(engine, &machines, |machine| {
            machine.kill(libc::SIGKILL)
        })),
        MachineCommand::Ls { all } => Ok(CommandResult::Machines(
            engine.list(all)?.into_iter().map(Into::into).collect(),
        )),
        MachineCommand::Inspect { machines } => Ok(inspect(
            &machines,
            |reference| engine.get(reference)?.inspect().map(MachineRecord::from),
            CommandResult::MachineInspect,
        )),
        MachineCommand::Logs { machine } => Ok(CommandResult::Logs(engine.get(&machine)?.logs()?)),
        MachineCommand::Rm { force, machines } => Ok(machine_batch(engine, &machines, |machine| {
            machine.remove(force)
        })),
    }
}

fn virtual_network(engine: &Engine, cmd: VirtualNetworkCommand) -> Result<CommandResult, Error> {
    match cmd {
        VirtualNetworkCommand::Ls => Ok(CommandResult::VirtualNetworks(
            engine
                .virtual_networks()?
                .into_iter()
                .map(Into::into)
                .collect(),
        )),
        VirtualNetworkCommand::Create {
            name,
            mode,
            bridge_interface,
            subnet,
        } => Ok(batch(&[name], |name| {
            engine
                .create_virtual_network(name, mode, subnet.clone(), bridge_interface.clone())
                .map(|virtual_network| virtual_network.id)
        })),
        VirtualNetworkCommand::Inspect { references } => Ok(inspect(
            &references,
            |reference| {
                engine
                    .inspect_virtual_network(reference)
                    .map(VirtualNetworkRecord::from)
            },
            CommandResult::VirtualNetworkInspect,
        )),
        VirtualNetworkCommand::Rm { references } => Ok(batch(&references, |reference| {
            engine.remove_virtual_network(reference)
        })),
    }
}

fn volume(engine: &Engine, cmd: VolumeCommand) -> Result<CommandResult, Error> {
    match cmd {
        VolumeCommand::Ls => Ok(CommandResult::Volumes(
            engine.volumes()?.into_iter().map(Into::into).collect(),
        )),
        VolumeCommand::Create { size, name } => Ok(batch(&[name], |n| {
            engine.create_volume(n, size).map(|v| v.name)
        })),
        VolumeCommand::Inspect { names } => Ok(inspect(
            &names,
            |n| engine.volume(n).map(VolumeRecord::from),
            CommandResult::VolumeInspect,
        )),
        VolumeCommand::Rm { names } => Ok(batch(&names, |n| {
            engine.remove_volume(n)?;
            Ok(n.to_owned())
        })),
    }
}

fn helper(cmd: HelperCommand) -> Result<CommandResult, Error> {
    let label = || libclankerd::channel::HELPER_LABEL.to_owned();
    match cmd {
        HelperCommand::Install => Ok(CommandResult::Operations(vec![operation(
            None,
            crate::helper::install().map(|()| label()),
        )])),
        HelperCommand::Uninstall => Ok(CommandResult::Operations(vec![operation(
            None,
            crate::helper::uninstall().map(|()| label()),
        )])),
        HelperCommand::Status => Ok(CommandResult::HelperStatus(crate::helper::status()?)),
    }
}
