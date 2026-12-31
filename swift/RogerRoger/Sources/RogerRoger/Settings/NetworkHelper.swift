import AppKit
import ClankerdFFI

/// Installs, restarts and removes the channel's network helper through one admin prompt each.
enum NetworkHelper {
    enum Action {
        case install, uninstall, restart

        var failureHeadline: String {
            switch self {
            case .install: "The network helper was not installed."
            case .uninstall: "The network helper was not removed."
            case .restart: "The network helper was not restarted."
            }
        }
    }

    private static let cancelledNumber = -128

    static func status(_ record: HelperStatusRecord?) -> String {
        guard let record else { return "Checking…" }
        if !record.installed { return "Not installed" }
        if !record.running { return "Installed, not running" }
        return record.matches ? "Installed and running" : "Installed and running, version mismatch"
    }

    static func isReady(_ record: HelperStatusRecord) -> Bool {
        record.installed && record.running && record.matches
    }

    /// Returns false when the user cancelled the prompt.
    static func run(_ action: Action) async throws -> Bool {
        let command = try command(for: action)
        return try await Task.detached { try runWithAdministratorPrivileges(command) }.value
    }

    /// Runs `action`, refreshes the store and reports a failure as an alert on `window`.
    @MainActor
    static func perform(_ action: Action, store: EngineStore, window: NSWindow?) async {
        do {
            if try await run(action) { _ = await store.refresh() }
        } catch {
            guard let window else { return }
            _ = await AlertBuilder.error(PlainError(error), headline: action.failureHeadline).beginSheetModal(for: window)
        }
    }

    private static func command(for action: Action) throws -> String {
        let channel = Bundle.main.object(forInfoDictionaryKey: "ClankerdChannel") as! [String: Any]
        let program = Bundle.main.bundleURL.appending(path: "Contents/Helpers").appending(path: channel["cli_program"] as! String).path
        switch action {
        case .install: return "\(quoted(program)) helper install"
        case .uninstall: return "\(quoted(program)) helper uninstall"
        case .restart: return "/bin/launchctl kickstart -k system/\(channel["helper_label"] as! String)"
        }
    }

    private static func runWithAdministratorPrivileges(_ command: String) throws -> Bool {
        let escaped = command.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
        var info: NSDictionary?
        NSAppleScript(source: "do shell script \"\(escaped)\" with administrator privileges")!.executeAndReturnError(&info)
        guard let info else { return true }
        if info[NSAppleScript.errorNumber] as? Int == cancelledNumber { return false }
        throw Failure(message: info[NSAppleScript.errorMessage] as? String ?? "The administrator command failed.")
    }

    private static func quoted(_ word: String) -> String {
        "'" + word.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
