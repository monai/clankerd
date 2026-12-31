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

/// The joined +/− bar under a table; a disabled filler segment stretches it to the table's width.
final class AddRemoveBar: NSSegmentedControl {
    var onAdd: (() -> Void)?
    var onRemove: (() -> Void)?
    /// Shown under the + segment instead of calling `onAdd`.
    var addMenu: NSMenu?

    init(width: CGFloat) {
        super.init(frame: .zero)
        segmentCount = 3
        trackingMode = .momentary
        segmentStyle = .smallSquare
        for (index, (symbol, label)) in [("plus", "Add Row"), ("minus", "Remove Row")].enumerated() {
            setImage(NSImage(systemSymbolName: symbol, accessibilityDescription: label), forSegment: index)
            setToolTip(label, forSegment: index)
            setWidth(28, forSegment: index)
        }
        setWidth(width - 64, forSegment: 2)
        setEnabled(false, forSegment: 2)
        target = self
        action = #selector(clicked)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    var canRemove: Bool {
        get { isEnabled(forSegment: 1) }
        set { setEnabled(newValue, forSegment: 1) }
    }

    @objc private func clicked() {
        if selectedSegment == 1 { onRemove?(); return }
        if let addMenu {
            addMenu.popUp(positioning: nil, at: NSPoint(x: 0, y: bounds.height), in: self)
        } else {
            onAdd?()
        }
    }
}

/// A text field that leaves Finder file drags to the enclosing drop target.
final class DropPassthroughField: NSTextField {
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        unregisterDraggedTypes()
    }

    override func becomeFirstResponder() -> Bool {
        let accepted = super.becomeFirstResponder()
        currentEditor()?.unregisterDraggedTypes()
        return accepted
    }
}

func verticalStack(_ views: [NSView], spacing: CGFloat = 6) -> NSStackView {
    let stack = NSStackView(views: views)
    stack.orientation = .vertical
    stack.alignment = .leading
    stack.spacing = spacing
    return stack
}

final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

extension NSPopUpButton {
    func item<T: Equatable>(representing value: T) -> NSMenuItem? {
        itemArray.first { $0.representedObject as? T == value }
    }

    func select<T: Equatable>(representing value: T) throws {
        guard let item = item(representing: value) else { throw Failure(message: "“\(value)” is not one of the choices.") }
        select(item)
    }
}
