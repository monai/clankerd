import ClankerdFFI
import Foundation

// clankerd-ffi-smoke: exercises the `clankerd-ffi` Swift package the way the tickets ask.
// No subcommand: the original resource counts (tickets 13/14).
// Subcommands: events, events-cancel, exec, exec-stdin, exec-cancel, logs, refresh,
// helper-status, open.

func fail(_ error: Error) -> Never {
    FileHandle.standardError.write(Data("clankerd-ffi-smoke: \(error)\n".utf8))
    exit(1)
}

func printMachines(_ machines: [MachineSummaryRecord]) {
    for machine in machines {
        print(machine.name)
    }
}

func timestamp(_ timeMs: UInt64) -> String {
    ISO8601DateFormatter().string(from: Date(timeIntervalSince1970: TimeInterval(timeMs) / 1000))
}

func printChunk(_ chunk: OutputChunk) {
    switch chunk {
    case .stdout(let bytes):
        FileHandle.standardOutput.write(Data(bytes))
    case .stderr(let bytes):
        FileHandle.standardError.write(Data(bytes))
    case .exit(let code):
        print("exit \(code)")
    }
}

func defaultOptions() -> ClankerdEngineOptions {
    ClankerdEngineOptions(
        stateDir: nil, cacheDir: nil, runtimeDir: nil,
        insecureRegistries: nil, internalHypervisorGuestd: nil,
        internalHypervisorVmspawn: nil, internalHypervisorGuestManagementEnvironment: nil
    )
}

let args = Array(CommandLine.arguments.dropFirst())
do {
    switch args.first {
    case nil:
        let engine = try engineOpen(options: defaultOptions())
        for record in try engine.networkLs(args: NetworkLsArgs()) {
            print(record.name)
        }
        let machines = try engine.machineLs(args: MachineLsArgs(all: true))
        print("machines: \(machines.count)")
        print("images: \(try engine.imageLs(args: ImageLsArgs(noTrunc: false)).count)")
        print("volumes: \(try engine.volumeLs(args: VolumeLsArgs()).count)")
        if let first = machines.first {
            let inspected = try engine.machineInspect(args: MachineInspectArgs(machines: [first.name]))
            print("machine-inspect: \(inspected.records.count)")
        } else {
            do {
                _ = try engine.machineInspect(args: MachineInspectArgs(machines: ["no-such-machine"]))
                print("machine-inspect: 0")
            } catch let error as ClankerdError
                where error == .NotFound(message: "not found: no such machine: no-such-machine") {
                print("machine-inspect: 0")
            }
        }

    case "events":
        let engine = try engineOpen(options: defaultOptions())
        let events = try engine.events()
        for try await event in events.stream() {
            let line = if let code = event.exitCode {
                "\(timestamp(event.timeMs)) \(event.action) \(event.machineName) exit \(code)\n"
            } else {
                "\(timestamp(event.timeMs)) \(event.action) \(event.machineName)\n"
            }
            FileHandle.standardOutput.write(Data(line.utf8))
        }

    case "events-cancel":
        let engine = try engineOpen(options: defaultOptions())
        let events = try engine.events()
        let task = Task {
            do {
                for try await event in events.stream() {
                    print("\(event.action) \(event.machineName)")
                }
            } catch { fail(error) }
        }
        try await Task.sleep(for: .seconds(1))
        task.cancel()
        _ = await task.value
        print("cancelled")

    case "exec", "exec-cancel":
        guard args.count >= 3 else { fail(ClankerdError.InvalidParameter(message: "usage: clankerd-ffi-smoke exec <machine> <cmd...>")) }
        let engine = try engineOpen(options: defaultOptions())
        let stream = try engine.machineExec(args: MachineExecArgs(
            interactive: false, tty: false, user: nil, workdir: nil,
            env: [], machine: args[1], cmd: Array(args.dropFirst(2))))
        if args.first == "exec-cancel" {
            let task = Task {
                do {
                    for try await chunk in stream.chunks() { printChunk(chunk) }
                } catch { fail(error) }
            }
            try await Task.sleep(for: .seconds(1))
            task.cancel()
            _ = await task.value
            print("cancelled")
        } else {
            for try await chunk in stream.chunks() {
                printChunk(chunk)
            }
        }

    case "exec-stdin":
        guard args.count >= 3 else { fail(ClankerdError.InvalidParameter(message: "usage: clankerd-ffi-smoke exec-stdin <machine> <cmd...>")) }
        let engine = try engineOpen(options: defaultOptions())
        let stream = try engine.machineExec(args: MachineExecArgs(
            interactive: true, tty: false, user: nil, workdir: nil,
            env: [], machine: args[1], cmd: Array(args.dropFirst(2))))
        guard let stdin = stream.stdinWriter() else {
            fail(ClankerdError.InvalidParameter(message: "exec-stdin: no stdin writer"))
        }
        try stdin.write(data: Data("hello\n".utf8))
        stdin.close()
        for try await chunk in stream.chunks() {
            printChunk(chunk)
        }

    case "logs":
        guard args.count == 2 else { fail(ClankerdError.InvalidParameter(message: "usage: clankerd-ffi-smoke logs <machine>")) }
        let engine = try engineOpen(options: defaultOptions())
        let stream = try engine.machineLogs(args: MachineLogsArgs(machine: args[1]))
        for try await chunk in stream.chunks() {
            FileHandle.standardOutput.write(Data(chunk))
        }

    case "refresh":
        let engine = try engineOpen(options: defaultOptions())
        printMachines(try engine.machineLs(args: MachineLsArgs(all: true)))
        _ = readLine()
        try engine.refresh()
        printMachines(try engine.machineLs(args: MachineLsArgs(all: true)))

    case "helper-status":
        let engine = try engineOpen(options: defaultOptions())
        let status = try engine.helperStatus(args: HelperStatusArgs())
        var fields: [String: Any] = [
            "installed": status.installed,
            "running": status.running,
            "version": status.version,
            "matches": status.matches,
        ]
        if let installedVersion = status.installedVersion {
            fields["installed_version"] = installedVersion
        } else {
            fields["installed_version"] = NSNull()
        }
        let data = try JSONSerialization.data(withJSONObject: fields, options: [.sortedKeys, .prettyPrinted])
        print(String(data: data, encoding: .utf8)!)

    case "open":
        var options = defaultOptions()
        var rest = Array(args.dropFirst())
        while let index = rest.firstIndex(of: "--state-dir") {
            guard index + 1 < rest.count else {
                fail(ClankerdError.InvalidParameter(message: "open: --state-dir needs a value"))
            }
            options.stateDir = rest[index + 1]
            rest.removeSubrange(index...index + 1)
        }
        guard rest.isEmpty else {
            fail(ClankerdError.InvalidParameter(message: "usage: clankerd-ffi-smoke open [--state-dir <dir>]"))
        }
        let engine = try engineOpen(options: options)
        printMachines(try engine.machineLs(args: MachineLsArgs(all: true)))

    default:
        fail(ClankerdError.InvalidParameter(message: "unknown subcommand: \(args[0])"))
    }
} catch {
    fail(error)
}
