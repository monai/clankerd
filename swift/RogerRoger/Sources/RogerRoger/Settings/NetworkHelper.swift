import AppKit
import ClankerdFFI

enum HelperState {
    case notInstalled, notRunning, mismatch, ready
}

extension HelperStatusRecord {
    var state: HelperState {
        if !installed { return .notInstalled }
        if !running { return .notRunning }
        return matches ? .ready : .mismatch
    }
}

/// The bundled channel's program and helper names, from the Info.plist.
enum Channel {
    private static let info = Bundle.main.object(forInfoDictionaryKey: "ClankerdChannel") as! [String: Any]

    static var cliProgram: URL {
        Bundle.main.bundleURL.appending(path: "Contents/Helpers").appending(path: info["cli_program"] as! String)
    }

    static var helperLabel: String { info["helper_label"] as! String }
}

/// Installs, restarts and removes the channel's network helper through one admin prompt each.
enum NetworkHelper {
    enum Action {
        case install, reinstall, uninstall, restart

        var failureHeadline: String {
            switch self {
            case .install, .reinstall: "The network helper was not installed."
            case .uninstall: "The network helper was not removed."
            case .restart: "The network helper was not restarted."
            }
        }

        var confirmResponse: NSApplication.ModalResponse {
            self == .install ? .alertFirstButtonReturn : .alertSecondButtonReturn
        }

        var alert: NSAlert {
            switch self {
            case .install:
                AlertBuilder.confirm(
                    id: "helper-install", message: "Install the network helper?",
                    info: "It runs as a root service and connects machines to virtual networks. macOS asks for an administrator password. Machine operations never do.",
                    confirmTitle: "Install…", cancelTitle: "Not Now")
            case .reinstall: warning("helper-reinstall", "Reinstall the network helper?", "Reinstall")
            case .uninstall: warning("helper-uninstall", "Uninstall the network helper?", "Uninstall")
            case .restart: warning("helper-restart", "Restart the network helper?", "Restart")
            }
        }

        private func warning(_ id: String, _ message: String, _ confirmTitle: String) -> NSAlert {
            AlertBuilder.destructive(id: id, message: message, info: "Running machines lose networking until each is stopped and started.", confirmTitle: confirmTitle)
        }
    }

    static func title(of state: HelperState?) -> String {
        switch state {
        case nil: "Checking…"
        case .notInstalled: "Not installed"
        case .notRunning: "Installed, not running"
        case .mismatch: "Installed and running, version mismatch"
        case .ready: "Installed and running"
        }
    }

    /// Install when the helper is missing, otherwise reinstall.
    @MainActor
    static func installOrReinstall(store: EngineStore) async {
        let missing = store.helper.map { $0.state == .notInstalled } ?? true
        await perform(missing ? .install : .reinstall, store: store)
    }

    /// Confirms, runs the admin prompt and refreshes. A failure shows on the window that is current then.
    @MainActor
    static func perform(_ action: Action, store: EngineStore) async {
        guard !store.isHelperBusy else { return }
        store.setHelperBusy(true)
        defer { store.setHelperBusy(false) }
        guard await present(action.alert) == action.confirmResponse else { return }
        do {
            if try await runWithAdministratorPrivileges(command(for: action)) { _ = await store.refresh() }
        } catch {
            _ = await present(AlertBuilder.error(PlainError(error), headline: action.failureHeadline))
        }
    }

    @MainActor
    private static func present(_ alert: NSAlert) async -> NSApplication.ModalResponse {
        guard let window = NSApp.keyWindow ?? NSApp.mainWindow else { return alert.runModal() }
        return await alert.beginSheetModal(for: window)
    }

    private static func command(for action: Action) -> String {
        let program = quoted(Channel.cliProgram.path)
        switch action {
        case .install, .reinstall: return "\(program) helper install"
        case .uninstall: return "\(program) helper uninstall"
        case .restart: return "/bin/launchctl kickstart -k \(quoted("system/" + Channel.helperLabel))"
        }
    }

    /// `osascript` runs off the main thread, since NSAppleScript is main-thread only. It exits with -128 when the user cancels the prompt.
    private static func runWithAdministratorPrivileges(_ command: String) async throws -> Bool {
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

    private static func quoted(_ word: String) -> String {
        "'" + word.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
