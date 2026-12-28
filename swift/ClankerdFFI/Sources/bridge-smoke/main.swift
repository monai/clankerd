import ClankerdFFI
import Foundation

// Each generated function opens the engine itself with default options,
// honouring the same `CLANKERD_*` environment variables as the CLI (such
// as `CLANKERD_STATE_DIR`). Print one virtual network name per line, then
// one count per resource, for comparison with `vmctl` JSON.
do {
    for record in try networkLs(args: NetworkLsArgs()) {
        print(record.name)
    }
    let machines = try machineLs(args: MachineLsArgs(all: true))
    print("machines: \(machines.count)")
    print("images: \(try imageLs(args: ImageLsArgs(noTrunc: false)).count)")
    print("volumes: \(try volumeLs(args: VolumeLsArgs()).count)")
    if let first = machines.first {
        let inspected = try machineInspect(args: MachineInspectArgs(machines: [first.name]))
        print("machine-inspect: \(inspected.count)")
    } else {
        // Still exercise machineInspect: an unknown name must be NotFound.
        do {
            _ = try machineInspect(args: MachineInspectArgs(machines: ["no-such-machine"]))
            print("machine-inspect: 0")
        } catch let error as ClankerdError where error == .NotFound(message: "not found: no such machine: no-such-machine") {
            print("machine-inspect: 0")
        }
    }
} catch {
    FileHandle.standardError.write(Data("bridge-smoke: \(error)\n".utf8))
    exit(1)
}
