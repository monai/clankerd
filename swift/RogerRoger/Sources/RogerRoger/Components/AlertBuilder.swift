import AppKit

enum AlertBuilder {
    static func destructive(id: String, message: String, info: String, confirmTitle: String) -> NSAlert {
        let alert = NSAlert()
        alert.alertStyle = .critical
        alert.messageText = message
        alert.informativeText = info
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

    static func error(message: String) -> NSAlert {
        let alert = NSAlert()
        alert.messageText = message
        alert.window.setAccessibilityIdentifier("alert.error")
        alert.addButton(withTitle: "OK").setAccessibilityIdentifier("alert.error.confirm")
        return alert
    }
}
