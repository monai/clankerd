import ClankerdFFI
import Foundation

struct TemplateNetwork: Codable, Equatable {
    var mode = "shared"
    var bridgeInterface: String?
    var subnets: [String] = []

    func createArgs(named name: String) -> NetworkCreateArgs {
        NetworkCreateArgs(name: name, mode: NetworkMode(contractValue: mode), bridgeInterface: bridgeInterface, subnet: subnets)
    }

    /// What the info line says the network will be created as.
    var description: String {
        let word = mode.prefix(1).uppercased() + mode.dropFirst()
        if mode == "bridged" { return "\(word) on \(bridgeInterface ?? "an interface")" }
        return "\(word), " + (subnets.isEmpty ? "automatic subnet" : "subnet \(subnets.joined(separator: ", "))")
    }

    fileprivate var plan: String {
        mode == "bridged" ? "bridged on \(bridgeInterface ?? "an interface")" : "\(mode), \(subnets.isEmpty ? "automatic" : subnets.joined(separator: ", "))"
    }
}

struct TemplateMount: Codable, Equatable {
    var kind: String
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
        var number = 1
        while taken.contains(pattern.replacingOccurrences(of: token, with: String(number))) { number += 1 }
        return pattern.replacingOccurrences(of: token, with: String(number))
    }
}

/// What Create does before the machine: make the template's network and volumes that do not exist yet.
enum PlannedCreation: Equatable {
    case network(name: String, settings: TemplateNetwork)
    case volume(name: String, size: UInt64)

    var summary: String {
        switch self {
        case .network(let name, let settings): "create network \(name) (\(settings.plan))"
        case .volume(let name, let size): "create volume \(name) \(Format.bytes(size))"
        }
    }

    /// Names, in order, that must be created: the network first, then each volume once.
    static func missing(network: String?, settings: TemplateNetwork, mounts: [Mount], networks: [String], volumes: [String]) -> [PlannedCreation] {
        var steps: [PlannedCreation] = []
        if let network, network != NetworkPopUp.none, !networks.contains(network) { steps.append(.network(name: network, settings: settings)) }
        var seen = Set<String>(volumes)
        for mount in mounts where mount.kind == .volume && !mount.source.isEmpty && seen.insert(mount.source).inserted {
            steps.append(.volume(name: mount.source, size: mount.size ?? Constants.defaultVolumeSize))
        }
        return steps
    }
}

extension Mount {
    /// The size typed for a volume, or nil when it is empty or not a size.
    var size: UInt64? { try? ByteSize.parse(sizeText) }

    init(_ mount: TemplateMount) {
        self.init(kind: Kind(rawValue: mount.kind)!, source: mount.source, target: mount.target, readOnly: mount.readOnly, keepsOwnership: mount.keepsOwnership)
        sizeText = mount.size.map(ByteSize.text) ?? ""
    }
}

extension TemplateMount {
    init(_ mount: Mount) {
        self.init(
            kind: mount.kind.rawValue, source: mount.source, target: mount.target, readOnly: mount.readOnly,
            keepsOwnership: mount.keepsOwnership, size: mount.kind == .volume ? mount.size : nil)
    }
}

extension MachineTemplate {
    /// A template of `machine`'s create settings, with its network's settings and its volumes' sizes.
    init(saving machine: MachineSummaryRecord, as name: String, network: VirtualNetworkRecord?, volumes: [VolumeRecord]) throws {
        let host = machine.hostConfig
        let config = machine.config
        guard let pull = PullPolicy(contractValue: host.pullPolicy) else {
            throw Failure(message: "“\(machine.name)” has an unknown pull policy, “\(host.pullPolicy)”.")
        }
        let text = { (value: String) in value.isEmpty ? nil : value }
        let defaultNetwork = Forms.machineCreate.defaultValue(of: Arguments.machineCreateNetwork)
        self.init(
            name: name, pattern: "\(machine.name)-\(NamePattern.token)", startAfterCreating: false, image: config.image, cmd: config.cmd,
            entrypoint: config.entrypoint.isEmpty ? "" : ShellWords.join(config.entrypoint), env: config.env, user: text(config.user),
            workdir: text(config.workingDir), tty: config.tty, interactive: config.openStdin, stopSignal: text(config.stopSignal),
            cpus: host.cpus, memory: host.memory, pull: pull.contractValue,
            network: host.virtualNetwork == nil ? NetworkPopUp.none : network.map { $0.name == defaultNetwork ? nil : $0.name } ?? nil,
            networkSettings: network.map {
                TemplateNetwork(
                    mode: $0.mode, bridgeInterface: $0.bridgeInterface,
                    subnets: ($0.ipv4.subnets + $0.ipv6.subnets).map { "\($0.address)/\($0.prefixLen)" })
            } ?? TemplateNetwork(),
            mounts: host.mounts.map { record in
                var mount = TemplateMount(Mount(record))
                if mount.kind == Mount.Kind.volume.rawValue { mount.size = volumes.first { $0.name == mount.source }?.diskSize }
                return mount
            },
            sockets: host.socketBindings.map { SocketBinding(host: $0.hostPath, guest: $0.guestPath) })
    }
}
