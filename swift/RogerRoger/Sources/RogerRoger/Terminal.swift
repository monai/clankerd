import AppKit

/// Runs the bundled command line tool in Terminal.app, through a command file Terminal opens: no automation permission.
enum Terminal {
    private static let forwardedEnvironment = [
        "CLANKERD_STATE_DIR", "CLANKERD_CACHE_DIR", "CLANKERD_RUNTIME_DIR", "CLANKERD_INSECURE_REGISTRIES",
        "CLANKERD_INTERNAL_HYPERVISOR_GUESTD",
    ]

    /// `subject` names the machine or image in the window title, which must not carry the command's values.
    static func run(_ arguments: [String], subject: String) async -> Result<Void, Failure> {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).command")
        do {
            let program = programURL()
            let title = "\(program.lastPathComponent) \(subject)"
            let script = script(for: [program.path] + arguments, title: title, environment: ProcessInfo.processInfo.environment)
            try script.write(to: file, atomically: true, encoding: .utf8)
            try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: file.path)
            let terminal = URL(filePath: "/System/Applications/Utilities/Terminal.app")
            _ = try await NSWorkspace.shared.open([file], withApplicationAt: terminal, configuration: NSWorkspace.OpenConfiguration())
            return .success(())
        } catch {
            try? FileManager.default.removeItem(at: file)
            return .failure(Failure(message: error.localizedDescription))
        }
    }

    private static func programURL() -> URL {
        let channel = Bundle.main.object(forInfoDictionaryKey: "ClankerdChannel") as! [String: Any]
        return Bundle.main.bundleURL.appending(path: "Contents/Helpers").appending(path: channel["cli_program"] as! String)
    }

    private static func script(for words: [String], title: String, environment: [String: String]) -> String {
        var lines = ["#!/bin/sh", "rm -f -- \"$0\""]
        for name in forwardedEnvironment {
            if let value = environment[name] { lines.append("export \(name)=\(quoted(value))") }
        }
        lines.append("printf '\\033]0;%s\\007' \(quoted(title))")
        lines.append("exec \(words.map(quoted).joined(separator: " "))")
        return lines.joined(separator: "\n") + "\n"
    }

    private static func quoted(_ word: String) -> String {
        "'" + word.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
