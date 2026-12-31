import Foundation

/// One `do shell script … with administrator privileges` prompt, shared by the network helper and the command line tools.
enum AdminPrompt {
    /// `osascript` runs off the main thread, since NSAppleScript is main-thread only. It exits with -128 when the user cancels the prompt.
    /// Returns false when the user cancelled.
    static func run(_ command: String) async throws -> Bool {
        try await Task.detached {
            let process = Process()
            process.executableURL = URL(filePath: "/usr/bin/osascript")
            process.arguments = ["-e", "on run argv", "-e", "do shell script (item 1 of argv) with administrator privileges", "-e", "end run", command]
            let errors = Pipe()
            process.standardError = errors
            process.standardOutput = FileHandle.nullDevice
            try process.run()
            let message = String(decoding: errors.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            process.waitUntilExit()
            if process.terminationStatus == 0 { return true }
            if message.hasSuffix("(-128)") { return false }
            throw Failure(message: message)
        }.value
    }

    /// Same quoting as AppleScript's `quoted form of`: safe for an apostrophe in a path.
    static func quoted(_ word: String) -> String {
        "'" + word.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
