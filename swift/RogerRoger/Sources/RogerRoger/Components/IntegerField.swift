import AppKit

/// A text field whose state follows its text.
@MainActor
protocol TextEntry: NSView {
    var field: NSTextField { get }
    func update()
}

extension TextEntry {
    func setText(_ text: String) {
        field.stringValue = text
        update()
    }
}

final class IntegerField: NSStackView, NSTextFieldDelegate, TextEntry {
    enum State: Equatable {
        case empty
        case valid(UInt64)
        case invalid(String)

        var value: UInt64? {
            if case .valid(let value) = self { value } else { nil }
        }
    }

    let field = NSTextField()
    let label = NSTextField.message()
    private let stepper = NSStepper()
    var onChange: ((State) -> Void)?
    private(set) var state = State.empty
    var maximum = UInt64.max {
        didSet { update() }
    }
    /// When set, an empty field is invalid, with this message.
    var emptyMessage: String? {
        didSet { update() }
    }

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
        stepper.minValue = 0
        stepper.valueWraps = false
        stepper.target = self
        stepper.action = #selector(stepped)
        let row = NSStackView(views: [field, stepper])
        row.spacing = 6
        addArrangedSubview(row)
        addArrangedSubview(label)
        update()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    @objc private func stepped() {
        setText(String(stepper.integerValue))
    }

    func controlTextDidChange(_ notification: Notification) {
        update()
    }

    func update() {
        if field.stringValue.isEmpty {
            state = emptyMessage.map(State.invalid) ?? .empty
        } else if let value = UInt64(field.stringValue), value <= maximum {
            state = .valid(value)
        } else {
            state = .invalid(maximum == .max ? "Enter a whole number." : "Enter a whole number up to \(maximum).")
        }
        var message = ""
        if case .invalid(let text) = state { message = text }
        let invalid = !message.isEmpty
        label.stringValue = message
        label.textColor = .systemRed
        label.isHidden = !invalid
        field.layer?.borderWidth = invalid ? 1 : 0
        field.layer?.borderColor = NSColor.systemRed.cgColor
        stepper.maxValue = Double(min(maximum, UInt64(Int32.max)))
        stepper.integerValue = Int(state.value ?? field.placeholderString.flatMap { UInt64($0) } ?? 0)
        onChange?(state)
    }
}
