import AppKit

final class IntegerField: NSStackView, NSTextFieldDelegate {
    enum State: Equatable {
        case empty
        case valid(UInt64)
        case invalid

        var value: UInt64? {
            if case .valid(let value) = self { value } else { nil }
        }
    }

    let field = NSTextField()
    let label = NSTextField.message()
    var onChange: ((State) -> Void)?
    private(set) var state = State.empty

    init(text: String = "") {
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 4
        field.delegate = self
        field.wantsLayer = true
        field.layer?.cornerRadius = 5
        field.widthAnchor.constraint(equalToConstant: 120).isActive = true
        field.stringValue = text
        addArrangedSubview(field)
        addArrangedSubview(label)
        update()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    func setText(_ text: String) {
        field.stringValue = text
        update()
    }

    func controlTextDidChange(_ notification: Notification) {
        update()
    }

    private func update() {
        if field.stringValue.isEmpty {
            state = .empty
        } else if let value = UInt64(field.stringValue) {
            state = .valid(value)
        } else {
            state = .invalid
        }
        let invalid = state == .invalid
        label.stringValue = invalid ? "Enter a whole number." : ""
        label.textColor = .systemRed
        label.isHidden = !invalid
        field.layer?.borderWidth = invalid ? 1 : 0
        field.layer?.borderColor = NSColor.systemRed.cgColor
        onChange?(state)
    }
}
