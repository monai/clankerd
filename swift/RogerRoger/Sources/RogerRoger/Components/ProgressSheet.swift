import AppKit

enum ProgressSheet {
    /// Returns the dismissal: it ends the sheet and calls `then` once the sheet is gone.
    static func present(on parent: NSWindow, id: String, title: String, note: String) -> (_ then: @escaping () -> Void) -> Void {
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
        message.preferredMaxLayoutWidth = 320
        message.setAccessibilityIdentifier("sheet.\(id).note")
        let content = verticalStack([heading, indicator, message], spacing: 12)
        content.edgeInsets = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
        indicator.widthAnchor.constraint(equalToConstant: 320).isActive = true
        window.contentView = content
        window.setContentSize(content.fittingSize)
        var then: () -> Void = {}
        parent.beginSheet(window) { _ in then() }
        return { next in
            then = next
            parent.endSheet(window)
        }
    }
}
