import AppKit

/// Runs the bundled command line tool in Terminal.app, through a command file Terminal opens: no automation permission.
enum Terminal {
    /// The settings the app was launched with, which the tool reads from the environment too.
    private static let forwardedEnvironment = [
        "CLANKERD_STATE_DIR", "CLANKERD_CACHE_DIR", "CLANKERD_RUNTIME_DIR", "CLANKERD_INSECURE_REGISTRIES",
        "CLANKERD_INTERNAL_HYPERVISOR_GUESTD",
    ]

    static func run(_ arguments: [String]) async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).command")
        try script(for: arguments, environment: ProcessInfo.processInfo.environment).write(to: file, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: file.path)
        let terminal = URL(filePath: "/System/Applications/Utilities/Terminal.app")
        _ = try await NSWorkspace.shared.open([file], withApplicationAt: terminal, configuration: NSWorkspace.OpenConfiguration())
    }

    private static func script(for arguments: [String], environment: [String: String]) -> String {
        let channel = Bundle.main.object(forInfoDictionaryKey: "ClankerdChannel") as! [String: Any]
        let program = Bundle.main.bundleURL.appending(path: "Contents/Helpers").appending(path: channel["cli_program"] as! String)
        let command = ([program.path] + arguments).map(quoted).joined(separator: " ")
        var lines = ["#!/bin/sh", "rm -f -- \"$0\""]
        for name in forwardedEnvironment {
            if let value = environment[name] { lines.append("export \(name)=\(quoted(value))") }
        }
        lines.append("printf '\\033]0;%s\\007' \(quoted(command))")
        lines.append("exec \(command)")
        return lines.joined(separator: "\n") + "\n"
    }

    private static func quoted(_ word: String) -> String {
        "'" + word.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
