import AppKit

/// A setting that cannot change once the machine exists: its value, disabled, with the reason beside it.
final class FixedValue: NSStackView {
    let field = NSTextField()
    let checkbox: NSButton

    init(label: String, isToggle: Bool) {
        checkbox = NSButton(checkboxWithTitle: label, target: nil, action: nil)
        super.init(frame: .zero)
        orientation = .horizontal
        alignment = .firstBaseline
        spacing = 10
        field.isEnabled = false
        field.lineBreakMode = .byTruncatingTail
        field.widthAnchor.constraint(equalToConstant: 300).isActive = true
        checkbox.isEnabled = false
        let note = NSTextField.message("Fixed when the machine was created.")
        note.preferredMaxLayoutWidth = 240
        for view in [isToggle ? checkbox : field, note] { addArrangedSubview(view) }
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    func identify(_ id: String) {
        field.setAccessibilityIdentifier(id)
        checkbox.setAccessibilityIdentifier(id)
    }

    var text: String {
        get { field.stringValue }
        set { field.stringValue = newValue }
    }
}
