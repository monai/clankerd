import ClankerdFFI
import Foundation

// `networkLs` opens the engine itself with default options, honouring
// the same `CLANKERD_*` environment variables as the CLI (such as
// `CLANKERD_STATE_DIR`). Print one virtual network name per line.
do {
    for record in try networkLs(args: NetworkLsArgs()) {
        print(record.name)
    }
} catch {
    FileHandle.standardError.write(Data("bridge-smoke: \(error)\n".utf8))
    exit(1)
}
