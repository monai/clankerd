import Foundation

/// One `do shell script … with administrator privileges` prompt, shared by the network helper and the command line tools.
enum AdminPrompt {
    /// Runs in this process, so the system prompt names the app (an `osascript` child would be named instead). NSAppleScript is main-thread
    /// only and the call returns when the prompt is answered. Returns false when the user cancelled (error -128).
    @MainActor
    static func run(_ command: String) async throws -> Bool {
        let literal = command.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
        var info: NSDictionary?
        NSAppleScript(source: "do shell script \"\(literal)\" with administrator privileges")!.executeAndReturnError(&info)
        guard let info else { return true }
        if info[NSAppleScript.errorNumber] as? Int == -128 { return false }
        throw Failure(message: info[NSAppleScript.errorMessage] as! String)
    }

    /// Same quoting as AppleScript's `quoted form of`: safe for an apostrophe in a path.
    static func quoted(_ word: String) -> String {
        "'" + word.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
