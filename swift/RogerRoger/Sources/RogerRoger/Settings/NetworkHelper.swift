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

    static var cliProgram: URL { helper(info["cli_program"] as! String) }

    static var mcpProgram: URL { helper(info["mcp_program"] as! String) }

    private static func helper(_ name: String) -> URL {
        Bundle.main.bundleURL.appending(path: "Contents/Helpers").appending(path: name)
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
        guard await action.alert.presentOnCurrentWindow() == action.confirmResponse else { return }
        do {
            if try await AdminPrompt.run(command(for: action)) { _ = await store.refresh() }
        } catch {
            _ = await AlertBuilder.error(PlainError(error), headline: action.failureHeadline).presentOnCurrentWindow()
        }
    }

    private static func command(for action: Action) -> String {
        let program = AdminPrompt.quoted(Channel.cliProgram.path)
        switch action {
        case .install, .reinstall: return "\(program) helper install"
        case .uninstall: return "\(program) helper uninstall"
        case .restart: return "/bin/launchctl kickstart -k \(AdminPrompt.quoted("system/" + Channel.helperLabel))"
        }
    }
}
