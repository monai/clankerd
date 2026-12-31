import ClankerdFFI
import Foundation

extension String {
    /// Replaces `{1}`, `{2}`, … with the values in order.
    func filling(_ values: String...) -> String {
        values.enumerated().reduce(self) { $0.replacingOccurrences(of: "{\($1.offset + 1)}", with: $1.element) }
    }
}

enum Format {
    static func bytes(_ count: some BinaryInteger) -> String {
        let mib = 1024.0 * 1024
        let value = Double(count)
        if value >= 1024 * mib { return String(format: "%g GiB", (value / (1024 * mib) * 10).rounded() / 10) }
        return String(format: "%g MiB", (value / mib * 10).rounded() / 10)
    }

    static func shortID(_ id: String) -> String {
        String(id.split(separator: ":").last!.prefix(12))
    }

    static func time(_ epochMillis: UInt64) -> String {
        Date(timeIntervalSince1970: Double(epochMillis) / 1000).formatted(date: .abbreviated, time: .standard)
    }

    static func workload(_ workload: WorkloadRecord) -> String {
        switch workload {
        case .running: "running"
        case .exited(let exitCode): "exited (\(exitCode))"
        }
    }

    static func mount(_ mount: MountRecord) -> String {
        switch mount {
        case .bind(let source, let target, let readOnly, _): "\(source) → \(target)" + (readOnly ? " (read-only)" : "")
        case .volume(let name, let target): "volume \(name) → \(target)"
        }
    }

    static func socket(_ socket: SocketRecord) -> String {
        "\(socket.hostPath) → \(socket.guestPath)"
    }

    static func subnet(_ subnet: SubnetRecord) -> String {
        "\(subnet.address)/\(subnet.prefixLen)"
    }

    static func subnets(_ subnets: [SubnetRecord]) -> String {
        subnets.isEmpty ? "automatic" : subnets.map(subnet).joined(separator: ", ")
    }

    static func networkMode(_ network: VirtualNetworkRecord) -> String {
        switch network.mode {
        case "host-only": Texts.networkModeHostOnly
        case "bridged": Texts.networkModeBridged.filling(network.bridgeInterface ?? "?")
        default: Texts.networkModeShared
        }
    }

    static func networkSubnets(_ subnets: [SubnetRecord], of network: VirtualNetworkRecord) -> String {
        network.mode == "bridged" ? Texts.emptyValue : Format.subnets(subnets)
    }

    static func statusWord(_ machine: MachineRecord) -> String {
        machine.summary.isRunning && machine.workload.isExited ? StatusWord.workloadExited : StatusWord.word(for: machine.summary.state)
    }

    static func names(_ names: [String]) -> String {
        names.isEmpty ? Texts.emptyValue : names.joined(separator: ", ")
    }

    static func route(_ route: RouteRecord) -> String {
        "\(route.destination)/\(route.prefixLen)" + (route.gateway.map { " via \($0)" } ?? "") + " on \(route.interface)"
    }
}
