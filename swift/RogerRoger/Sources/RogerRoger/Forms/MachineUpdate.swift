import ClankerdFFI

struct SocketBinding: Codable, Equatable {
    let host: String
    let guest: String

    var spec: String { "host=\(host),guest=\(guest)" }
}

struct UpdatableSettings: Equatable {
    var cpus: UInt32?
    var memory: UInt64?
    var pull: PullPolicy
    /// A network's name, `NetworkPopUp.none`, or the ID of a network that has no name.
    var network: String
    var mounts: [Mount]
    var sockets: [SocketBinding]

    init(cpus: UInt32?, memory: UInt64?, pull: PullPolicy, network: String, mounts: [Mount], sockets: [SocketBinding]) {
        (self.cpus, self.memory, self.pull, self.network, self.mounts, self.sockets) = (cpus, memory, pull, network, mounts, sockets)
    }

    init(of machine: MachineSummaryRecord, networks: [VirtualNetworkRecord]) throws {
        let host = machine.hostConfig
        guard let pull = PullPolicy(contractValue: host.pullPolicy) else {
            throw Failure(message: "“\(machine.name)” has an unknown pull policy, “\(host.pullPolicy)”.")
        }
        self.init(
            cpus: host.cpus, memory: host.memory, pull: pull,
            network: host.virtualNetwork.map { id in networks.first { $0.id == id }?.name ?? id } ?? NetworkPopUp.none,
            mounts: host.mounts.map(Mount.init),
            sockets: host.socketBindings.map { SocketBinding(host: $0.hostPath, guest: $0.guestPath) })
    }
}

struct MachineUpdate {
    let machine: String
    let baseline: UpdatableSettings
    let current: UpdatableSettings

    var hasChanges: Bool { current != baseline }

    var args: MachineUpdateArgs {
        MachineUpdateArgs(
            network: current.network == baseline.network ? nil : current.network,
            cpus: current.cpus == baseline.cpus ? nil : current.cpus,
            memory: current.memory == baseline.memory ? nil : current.memory,
            pull: current.pull == baseline.pull ? nil : current.pull,
            mountAdd: current.mounts.filter { !baseline.mounts.contains($0) }.map(\.spec),
            mountRemove: baseline.mounts.filter { !current.mounts.contains($0) }.map(\.target),
            socketAdd: current.sockets.filter { !baseline.sockets.contains($0) }.map(\.spec),
            socketRemove: baseline.sockets.filter { !current.sockets.contains($0) }.map(\.guest),
            machines: [machine])
    }
}
