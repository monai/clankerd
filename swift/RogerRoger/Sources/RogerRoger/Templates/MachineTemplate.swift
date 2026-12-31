import ClankerdFFI
import Foundation

struct TemplateNetwork: Codable, Equatable {
    var mode = NetworkMode.shared
    var bridgeInterface: String?
    var subnets: [String] = []

    func createArgs(named name: String) -> NetworkCreateArgs {
        NetworkCreateArgs(name: name, mode: mode, bridgeInterface: bridgeInterface, subnet: subnets)
    }

    var description: String {
        if mode == .bridged { return bridgeInterface.map { Texts.templateNetworkBridged.filling($0) } ?? Texts.templateNetworkBridgedUnnamed }
        let name = mode.contractValue.prefix(1).uppercased() + mode.contractValue.dropFirst()
        return subnets.isEmpty ? Texts.templateNetworkAutomatic.filling(name) : Texts.templateNetworkSubnets.filling(name, subnets.joined(separator: ", "))
    }
}

extension TemplateNetwork {
    enum CodingKeys: String, CodingKey { case mode, bridgeInterface, subnets }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        let text = try values.decode(String.self, forKey: .mode)
        guard let mode = NetworkMode(contractValue: text) else {
            throw DecodingError.dataCorruptedError(forKey: .mode, in: values, debugDescription: "unknown network mode “\(text)”")
        }
        self.init(
            mode: mode, bridgeInterface: try values.decodeIfPresent(String.self, forKey: .bridgeInterface),
            subnets: try values.decode([String].self, forKey: .subnets))
    }

    func encode(to encoder: Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        try values.encode(mode.contractValue, forKey: .mode)
        try values.encodeIfPresent(bridgeInterface, forKey: .bridgeInterface)
        try values.encode(subnets, forKey: .subnets)
    }
}

struct TemplateMount: Codable, Equatable {
    var kind: Mount.Kind
    var source: String
    var target: String
    var readOnly: Bool
    var keepsOwnership: Bool
    /// A volume's size, used only when the volume does not exist.
    var size: UInt64?
}

struct MachineTemplate: Codable, Equatable {
    var name: String
    var pattern: String
    var startAfterCreating: Bool
    var image: String
    var cmd: [String]
    var entrypoint: String?
    var env: [String]
    var user: String?
    var workdir: String?
    var tty: Bool
    var interactive: Bool
    var stopSignal: String?
    var cpus: UInt32?
    var memory: UInt64?
    var pull: String
    /// `nil` for the default network, `NetworkPopUp.none`, or a network's name.
    var network: String?
    var networkSettings: TemplateNetwork
    var mounts: [TemplateMount]
    var sockets: [SocketBinding]

    func named(_ name: String) -> MachineTemplate {
        var copy = self
        copy.name = name
        return copy
    }
}

enum NamePattern {
    static let token = "{n}"

    struct Taken: Error {
        let name: String
        var message: String { "A machine named “\(name)” already exists. Change the name pattern, or the name here." }
    }

    /// The pattern with `{n}` the lowest number that makes a free name; a pattern without `{n}` is the name itself.
    static func next(_ pattern: String, taken: Set<String>) throws -> String {
        guard pattern.contains(token) else {
            if taken.contains(pattern) { throw Taken(name: pattern) }
            return pattern
        }
        return lowestFree(in: taken) { pattern.replacingOccurrences(of: token, with: String($0)) }
    }

    /// The first of `name(1)`, `name(2)`, … that is not taken.
    static func lowestFree(in taken: Set<String>, _ name: (Int) -> String) -> String {
        var number = 1
        while taken.contains(name(number)) { number += 1 }
        return name(number)
    }
}

enum PlannedCreation: Equatable {
    case network(name: String, settings: TemplateNetwork)
    case volume(name: String, size: UInt64)

    var label: String {
        switch self {
        case .network(let name, _): "network “\(name)”"
        case .volume(let name, _): "volume “\(name)”"
        }
    }

    static func missing(network: String?, settings: TemplateNetwork, mounts: [Mount], networks: [String], volumes: [String]) -> [PlannedCreation] {
        var steps: [PlannedCreation] = []
        if let network, network != NetworkPopUp.none, !networks.contains(network) { steps.append(.network(name: network, settings: settings)) }
        var seen = Set<String>(volumes)
        for mount in mounts where mount.kind == .volume && !mount.source.isEmpty && seen.insert(mount.source).inserted {
            steps.append(.volume(name: mount.source, size: mount.size ?? Constants.defaultVolumeSize))
        }
        return steps
    }

    /// The failure of the step after `made`, naming what already exists.
    static func failure(_ failure: Failure, creating what: String, after made: [PlannedCreation]) -> Failure {
        guard !made.isEmpty else { return failure }
        return Failure(message: "Created \(made.map(\.label).joined(separator: ", ")); creating \(what) failed: \(failure.message)", kind: failure.kind)
    }
}

extension Mount {
    /// The size typed for a volume, or nil when it is empty or not a size.
    var size: UInt64? { try? ByteSize.parse(sizeText) }

    init(_ mount: TemplateMount) {
        self.init(kind: mount.kind, source: mount.source, target: mount.target, readOnly: mount.readOnly, keepsOwnership: mount.keepsOwnership)
        sizeText = mount.size.map(ByteSize.text) ?? ""
    }
}

extension TemplateMount {
    init(_ mount: Mount) {
        self.init(
            kind: mount.kind, source: mount.source, target: mount.target, readOnly: mount.readOnly, keepsOwnership: mount.keepsOwnership,
            size: mount.kind == .volume ? mount.size : nil)
    }
}

extension MachineTemplate {
    /// A template of `machine`'s create settings: its network's settings, its volumes' sizes, and only what differs from `image`'s defaults.
    init(saving machine: MachineSummaryRecord, as name: String, network: VirtualNetworkRecord?, volumes: [VolumeRecord], image: ImageDefaults) throws {
        let host = machine.hostConfig
        let config = machine.config
        guard let pull = PullPolicy(contractValue: host.pullPolicy) else {
            throw Failure(message: "“\(machine.name)” has an unknown pull policy, “\(host.pullPolicy)”.")
        }
        var networkName: String?
        var networkSettings = TemplateNetwork()
        if host.virtualNetwork == nil {
            networkName = NetworkPopUp.none
        } else {
            guard let network else { throw Failure(message: "The network of “\(machine.name)” has no record, so its settings can't be saved.") }
            networkName = network.name == Forms.machineCreate.defaultValue(of: Arguments.machineCreateNetwork) ? nil : network.name
            guard let mode = NetworkMode(contractValue: network.mode) else {
                throw Failure(message: "The network “\(network.name)” has an unknown mode, “\(network.mode)”.")
            }
            networkSettings = TemplateNetwork(
                mode: mode, bridgeInterface: network.bridgeInterface,
                subnets: (network.ipv4.subnets + network.ipv6.subnets).map { "\($0.address)/\($0.prefixLen)" })
        }
        let mounts = try host.mounts.map { record in
            var mount = TemplateMount(Mount(record))
            if mount.kind == .volume {
                guard let volume = volumes.first(where: { $0.name == mount.source }) else {
                    throw Failure(message: "The volume “\(mount.source)” of “\(machine.name)” has no record, so its size can't be saved.")
                }
                mount.size = volume.diskSize
            }
            return mount
        }
        let override = { (value: String, imageValue: String) in value == imageValue ? nil : value }
        let entrypointChanged = config.entrypoint != image.entrypoint
        self.init(
            name: name, pattern: "\(machine.name)-\(NamePattern.token)", startAfterCreating: false, image: config.image,
            cmd: !entrypointChanged && config.cmd == image.cmd ? [] : config.cmd,
            entrypoint: !entrypointChanged ? nil : config.entrypoint.isEmpty ? "" : ShellWords.join(config.entrypoint),
            env: config.env.filter { !image.env.contains($0) }, user: override(config.user, image.user),
            workdir: override(config.workingDir, image.workdir.isEmpty ? "/" : image.workdir), tty: config.tty, interactive: config.openStdin,
            stopSignal: override(config.stopSignal, image.stopSignal), cpus: host.cpus, memory: host.memory, pull: pull.contractValue,
            network: networkName, networkSettings: networkSettings, mounts: mounts,
            sockets: host.socketBindings.map { SocketBinding(host: $0.hostPath, guest: $0.guestPath) })
    }
}
