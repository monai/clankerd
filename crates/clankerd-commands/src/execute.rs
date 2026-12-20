use crate::results::*;
use crate::{
    Command, CreateArgs, ImageCommand, MachineCommand, VirtualNetworkCommand, VolumeCommand,
};
use libclankerd::{Engine, Error, HostConfig, MachineConfig, MachineHandle};
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

pub enum CommandResult {
    Operations(Vec<Operation>),
    Machines(Vec<MachineSummaryRecord>),
    MachineInspect(Vec<MachineRecord>, Vec<Diagnostic>),
    Image(ImageRecord),
    Images(Vec<ImageRecord>, bool),
    Networks(Vec<VirtualNetworkRecord>),
    NetworkInspect(Vec<VirtualNetworkRecord>, Vec<Diagnostic>),
    Volumes(Vec<VolumeRecord>),
    VolumeInspect(Vec<VolumeRecord>, Vec<Diagnostic>),
    Logs(Vec<u8>),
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
            Self::Image(record) => json(record),
            Self::Images(records, _) => json(records),
            Self::Networks(records) | Self::NetworkInspect(records, _) => json(records),
            Self::Volumes(records) | Self::VolumeInspect(records, _) => json(records),
            Self::Logs(bytes) => json(bytes),
        }
    }

    pub fn diagnostics(&self) -> Vec<&Diagnostic> {
        match self {
            Self::Operations(records) => records
                .iter()
                .filter_map(|record| record.error.as_ref())
                .collect(),
            Self::MachineInspect(_, diagnostics)
            | Self::NetworkInspect(_, diagnostics)
            | Self::VolumeInspect(_, diagnostics) => diagnostics.iter().collect(),
            _ => Vec::new(),
        }
    }

    pub fn exit_code(&self) -> u8 {
        u8::from(!self.diagnostics().is_empty())
    }
}

fn operation(target: &str, result: Result<String, Error>) -> Operation {
    let (id, error) = match result {
        Ok(id) => (Some(id), None),
        Err(error) => (None, Some(Diagnostic::operation(Some(target), &error))),
    };
    Operation {
        target: target.to_owned(),
        success: error.is_none(),
        id,
        error,
    }
}

fn batch(names: &[String], mut apply: impl FnMut(&str) -> Result<String, Error>) -> CommandResult {
    CommandResult::Operations(
        names
            .iter()
            .map(|target| operation(target, apply(target)))
            .collect(),
    )
}

fn inspect<T>(
    names: &[String],
    mut read: impl FnMut(&str) -> Result<T, Error>,
    result: impl FnOnce(Vec<T>, Vec<Diagnostic>) -> CommandResult,
) -> CommandResult {
    let mut records = Vec::new();
    let mut diagnostics = Vec::new();
    for name in names {
        match read(name) {
            Ok(record) => records.push(record),
            Err(error) => diagnostics.push(Diagnostic::operation(Some(name), &error)),
        }
    }
    result(records, diagnostics)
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
    a.host.apply(engine, &mut host)?;
    engine.create(a.name.as_deref(), config, host)
}

pub fn execute(engine: &Engine, command: Command) -> Result<CommandResult, Error> {
    match command {
        Command::Machine(command) => machine(engine, *command),
        Command::Image(ImageCommand::Pull { image }) => {
            Ok(CommandResult::Image(engine.pull(&image)?.into()))
        }
        Command::Image(ImageCommand::Ls { no_trunc }) => Ok(CommandResult::Images(
            engine.images()?.into_iter().map(Into::into).collect(),
            no_trunc,
        )),
        Command::Image(ImageCommand::Rm { force, images }) => {
            Ok(batch(&images, |target| engine.remove_image(target, force)))
        }
        Command::Volume(command) => volume(engine, command),
        Command::Network(command) => network(engine, command),
    }
}

fn machine(engine: &Engine, command: MachineCommand) -> Result<CommandResult, Error> {
    match command {
        MachineCommand::Run(args) if args.detach => {
            let target = args
                .create
                .name
                .clone()
                .unwrap_or_else(|| args.create.image.clone());
            let result = create(engine, args.create).and_then(|machine| {
                machine.start()?;
                Ok(machine.id().to_owned())
            });
            Ok(CommandResult::Operations(vec![operation(&target, result)]))
        }
        MachineCommand::Run(_) | MachineCommand::Exec(_) => Err(Error::invalid_parameter(
            "command requires a streaming caller",
        )),
        MachineCommand::Create(args) => {
            let target = args.name.clone().unwrap_or_else(|| args.image.clone());
            let result = create(engine, args).map(|machine| machine.id().to_owned());
            Ok(CommandResult::Operations(vec![operation(&target, result)]))
        }
        MachineCommand::Start { machines } => Ok(batch(&machines, |n| {
            engine.get(n)?.start()?;
            Ok(n.to_owned())
        })),
        MachineCommand::Update(args) => Ok(batch(&args.machines, |name| {
            let machine = engine.get(name)?;
            let info = machine.inspect()?;
            let mut host = info.host_config;
            args.apply(engine, &mut host)?;
            machine.update(&info.config, host)?;
            Ok(name.to_owned())
        })),
        MachineCommand::Reimage { machine, image } => Ok(batch(&[machine], |n| {
            engine.get(n)?.change_image(&image)?;
            Ok(n.to_owned())
        })),
        MachineCommand::Stop { time, machines } => Ok(batch(&machines, |n| {
            engine.get(n)?.stop(Duration::from_secs(time))?;
            Ok(n.to_owned())
        })),
        MachineCommand::Kill { machines } => Ok(batch(&machines, |n| {
            engine.get(n)?.kill(libc::SIGKILL)?;
            Ok(n.to_owned())
        })),
        MachineCommand::Ls { all } => Ok(CommandResult::Machines(
            engine.list(all)?.into_iter().map(Into::into).collect(),
        )),
        MachineCommand::Inspect { machines } => Ok(inspect(
            &machines,
            |n| engine.get(n)?.inspect().map(MachineRecord::from),
            CommandResult::MachineInspect,
        )),
        MachineCommand::Logs { machine } => Ok(CommandResult::Logs(engine.get(&machine)?.logs()?)),
        MachineCommand::Rm { force, machines } => Ok(batch(&machines, |n| {
            engine.get(n)?.remove(force)?;
            Ok(n.to_owned())
        })),
    }
}

fn network(engine: &Engine, cmd: VirtualNetworkCommand) -> Result<CommandResult, Error> {
    match cmd {
        VirtualNetworkCommand::Ls => Ok(CommandResult::Networks(
            engine
                .virtual_networks()?
                .into_iter()
                .map(Into::into)
                .collect(),
        )),
        VirtualNetworkCommand::Create { name, mode, subnet } => Ok(batch(&[name], |n| {
            engine
                .create_virtual_network(n, mode, subnet.clone())
                .map(|n| n.name)
        })),
        VirtualNetworkCommand::Inspect { names } => Ok(inspect(
            &names,
            |n| {
                engine
                    .inspect_virtual_network(n)
                    .map(VirtualNetworkRecord::from)
            },
            CommandResult::NetworkInspect,
        )),
        VirtualNetworkCommand::Rm { names } => Ok(batch(&names, |n| {
            engine.remove_virtual_network(n)?;
            Ok(n.to_owned())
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
