import AppKit

enum AlertBuilder {
    static func destructive(id: String, message: String, info: String, confirmTitle: String, accessory: NSView? = nil) -> NSAlert {
        let alert = NSAlert()
        alert.alertStyle = .critical
        alert.messageText = message
        alert.informativeText = info
        alert.accessoryView = accessory
        alert.window.setAccessibilityIdentifier("alert.\(id)")
        let cancel = alert.addButton(withTitle: "Cancel")
        cancel.keyEquivalent = "\r"
        cancel.setAccessibilityIdentifier("alert.\(id).cancel")
        let confirm = alert.addButton(withTitle: confirmTitle)
        confirm.keyEquivalent = ""
        confirm.hasDestructiveAction = true
        confirm.setAccessibilityIdentifier("alert.\(id).confirm")
        return alert
    }

    static func confirm(id: String, message: String, info: String, confirmTitle: String, cancelTitle: String) -> NSAlert {
        let alert = NSAlert()
        alert.messageText = message
        alert.informativeText = info
        alert.window.setAccessibilityIdentifier("alert.\(id)")
        alert.addButton(withTitle: confirmTitle).setAccessibilityIdentifier("alert.\(id).confirm")
        alert.addButton(withTitle: cancelTitle).setAccessibilityIdentifier("alert.\(id).cancel")
        return alert
    }

    static func notice(id: String, message: String, info: String) -> NSAlert {
        let alert = NSAlert()
        alert.messageText = message
        alert.informativeText = info
        alert.window.setAccessibilityIdentifier("alert.\(id)")
        alert.addButton(withTitle: "OK").setAccessibilityIdentifier("alert.\(id).confirm")
        return alert
    }

    static func prompt(id: String, message: String, field: NSView, confirmTitle: String) -> NSAlert {
        let alert = NSAlert()
        alert.messageText = message
        alert.accessoryView = field
        alert.window.setAccessibilityIdentifier("alert.\(id)")
        alert.addButton(withTitle: confirmTitle).setAccessibilityIdentifier("alert.\(id).confirm")
        alert.addButton(withTitle: "Cancel").setAccessibilityIdentifier("alert.\(id).cancel")
        return alert
    }

    static func notRunning(machine: String, startTitle: String) -> NSAlert {
        let alert = NSAlert()
        alert.messageText = "The command could not run."
        alert.informativeText = "“\(machine)” is not running. Start it, then try again."
        alert.window.setAccessibilityIdentifier("alert.not-running")
        alert.addButton(withTitle: startTitle).setAccessibilityIdentifier("alert.not-running.confirm")
        alert.addButton(withTitle: "Cancel").setAccessibilityIdentifier("alert.not-running.cancel")
        return alert
    }

    static func stopFirst(machine: String, stopTitle: String) -> NSAlert {
        let alert = NSAlert()
        alert.messageText = "Reimage needs a stopped machine."
        alert.informativeText = "“\(machine)” is running. Stop it, then reimage."
        alert.window.setAccessibilityIdentifier("alert.reimage-running")
        alert.addButton(withTitle: "Cancel").setAccessibilityIdentifier("alert.reimage-running.cancel")
        alert.addButton(withTitle: stopTitle).setAccessibilityIdentifier("alert.reimage-running.confirm")
        return alert
    }

    static func error(_ error: PlainError, headline: String? = nil, info: String? = nil, logsTitle: String? = nil) -> NSAlert {
        let alert = NSAlert()
        alert.messageText = headline ?? error.headline
        alert.informativeText = info ?? (error.detail.isEmpty ? error.text : "\(error.text)\n\n\(error.detail)")
        alert.window.setAccessibilityIdentifier("alert.error")
        alert.addButton(withTitle: "OK").setAccessibilityIdentifier("alert.error.confirm")
        if let logsTitle { alert.addButton(withTitle: logsTitle).setAccessibilityIdentifier("alert.error.logs") }
        return alert
    }
}

extension NSAlert {
    /// A sheet on the current window, or a modal alert when there is none.
    @MainActor
    func presentOnCurrentWindow() async -> NSApplication.ModalResponse {
        guard let window = NSApp.keyWindow ?? NSApp.mainWindow else { return runModal() }
        return await beginSheetModal(for: window)
    }
}
