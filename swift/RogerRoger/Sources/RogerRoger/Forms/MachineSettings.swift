import ClankerdFFI

enum RunMode: CaseIterable {
    case foreground, detached, terminal
}

struct MachineFormArguments {
    let detach: Argument?
    let name, image, cmd, cpus, memory, env, user, workdir, mount, network, entrypoint, stopSignal, tty, interactive, pull, socket: Argument

    static let create = MachineFormArguments(
        detach: nil, name: Arguments.machineCreateName, image: Arguments.machineCreateImage, cmd: Arguments.machineCreateCmd,
        cpus: Arguments.machineCreateCpus, memory: Arguments.machineCreateMemory, env: Arguments.machineCreateEnv,
        user: Arguments.machineCreateUser, workdir: Arguments.machineCreateWorkdir, mount: Arguments.machineCreateMount,
        network: Arguments.machineCreateNetwork, entrypoint: Arguments.machineCreateEntrypoint,
        stopSignal: Arguments.machineCreateStopSignal, tty: Arguments.machineCreateTty,
        interactive: Arguments.machineCreateInteractive, pull: Arguments.machineCreatePull, socket: Arguments.machineCreateSocket)

    /// Fixed settings keep their creation arguments; the updatable ones take the update's.
    static let update = MachineFormArguments(
        detach: nil, name: Arguments.machineCreateName, image: Arguments.machineCreateImage, cmd: Arguments.machineCreateCmd,
        cpus: Arguments.machineUpdateCpus, memory: Arguments.machineUpdateMemory, env: Arguments.machineCreateEnv,
        user: Arguments.machineCreateUser, workdir: Arguments.machineCreateWorkdir, mount: Arguments.machineUpdateMountAdd,
        network: Arguments.machineUpdateNetwork, entrypoint: Arguments.machineCreateEntrypoint,
        stopSignal: Arguments.machineCreateStopSignal, tty: Arguments.machineCreateTty,
        interactive: Arguments.machineCreateInteractive, pull: Arguments.machineUpdatePull, socket: Arguments.machineUpdateSocketAdd)

    static let run = MachineFormArguments(
        detach: Arguments.machineRunDetach, name: Arguments.machineRunName, image: Arguments.machineRunImage, cmd: Arguments.machineRunCmd,
        cpus: Arguments.machineRunCpus, memory: Arguments.machineRunMemory, env: Arguments.machineRunEnv,
        user: Arguments.machineRunUser, workdir: Arguments.machineRunWorkdir, mount: Arguments.machineRunMount,
        network: Arguments.machineRunNetwork, entrypoint: Arguments.machineRunEntrypoint,
        stopSignal: Arguments.machineRunStopSignal, tty: Arguments.machineRunTty,
        interactive: Arguments.machineRunInteractive, pull: Arguments.machineRunPull, socket: Arguments.machineRunSocket)
}

extension FormSpec {
    func defaultValue(of argument: Argument) -> String? {
        fields.first { $0.argument.id == argument.id }?.defaultValue
    }
}

struct MachineSettings {
    var detach = false
    var name: String?
    var env: [String]
    var user: String?
    var workdir: String?
    var entrypoint: String?
    var interactive: Bool
    var tty: Bool
    var stopSignal: String?
    var network: String?
    var cpus: UInt32?
    var memory: UInt64?
    var pull: PullPolicy
    var mount: [String]
    var socket: [String]
    var image: String
    var cmd: [String]

    var createArgs: MachineCreateArgs {
        MachineCreateArgs(
            name: name, env: env, user: user, workdir: workdir, entrypoint: entrypoint, interactive: interactive, tty: tty,
            stopSignal: stopSignal, network: network, cpus: cpus, memory: memory, pull: pull, mount: mount, volume: [],
            socket: socket, image: image, cmd: cmd)
    }

    var runMode: RunMode {
        if detach { .detached } else if interactive || tty { .terminal } else { .foreground }
    }

    var runArgs: MachineRunArgs {
        MachineRunArgs(
            detach: detach, name: name, env: env, user: user, workdir: workdir, entrypoint: entrypoint,
            interactive: interactive, tty: tty, stopSignal: stopSignal, network: network, cpus: cpus, memory: memory,
            pull: pull, mount: mount, volume: [], socket: socket, image: image, cmd: cmd)
    }
}

extension MachineSettings {
    func commandLine(using form: MachineFormArguments) -> [String] {
        var words: [String] = []
        let option = { (argument: Argument, value: String?) in
            if let value { words += [argument.flag!, value] }
        }
        let flag = { (argument: Argument, isOn: Bool) in
            if isOn { words.append(argument.flag!) }
        }
        option(form.name, name)
        env.forEach { option(form.env, $0) }
        option(form.user, user)
        option(form.workdir, workdir)
        option(form.entrypoint, entrypoint)
        flag(form.interactive, interactive)
        flag(form.tty, tty)
        option(form.stopSignal, stopSignal)
        option(form.network, network)
        option(form.cpus, cpus.map(String.init))
        option(form.memory, memory.map(String.init))
        let policy: String =
            switch pull {
            case .missing: "missing"
            case .always: "always"
            case .never: "never"
            }
        option(form.pull, policy)
        mount.forEach { option(form.mount, $0) }
        socket.forEach { option(form.socket, $0) }
        return words + [image] + cmd
    }
}
