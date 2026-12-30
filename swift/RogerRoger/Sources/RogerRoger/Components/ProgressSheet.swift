import AppKit

enum ProgressSheet {
    static func present(on parent: NSWindow, id: String, title: String, note: String) -> () -> Void {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 360, height: 120), styleMask: [.titled], backing: .buffered, defer: false)
        window.setAccessibilityIdentifier("sheet.\(id)")
        let heading = NSTextField(labelWithString: title)
        heading.font = .boldSystemFont(ofSize: NSFont.systemFontSize + 2)
        let indicator = NSProgressIndicator()
        indicator.style = .bar
        indicator.isIndeterminate = true
        indicator.setAccessibilityIdentifier("sheet.\(id).progress")
        indicator.startAnimation(nil)
        let message = NSTextField.message(note)
        message.setAccessibilityIdentifier("sheet.\(id).note")
        let content = verticalStack([heading, indicator, message], spacing: 12)
        content.edgeInsets = NSEdgeInsets(top: 16, left: 16, bottom: 16, right: 16)
        indicator.widthAnchor.constraint(equalToConstant: 328).isActive = true
        window.contentView = content
        parent.beginSheet(window)
        return { parent.endSheet(window) }
    }
}
