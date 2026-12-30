import AppKit

extension NSTextField {
    static func message(_ text: String = "", color: NSColor = .secondaryLabelColor) -> NSTextField {
        let label = NSTextField(wrappingLabelWithString: text)
        label.font = .preferredFont(forTextStyle: .callout)
        label.textColor = color
        label.preferredMaxLayoutWidth = 420
        return label
    }
}

extension NSView {
    func exposeAsGroup(_ identifier: String) {
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier(identifier)
    }
}

extension NSButton {
    static func symbol(_ name: String, label: String, target: AnyObject?, action: Selector) -> NSButton {
        let button = NSButton(image: NSImage(systemSymbolName: name, accessibilityDescription: label)!, target: target, action: action)
        button.setAccessibilityLabel(label)
        button.bezelStyle = .smallSquare
        return button
    }
}

func verticalStack(_ views: [NSView], spacing: CGFloat = 6) -> NSStackView {
    let stack = NSStackView(views: views)
    stack.orientation = .vertical
    stack.alignment = .leading
    stack.spacing = spacing
    return stack
}
