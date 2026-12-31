import AppKit

final class ByteSizeField: NSStackView, NSTextFieldDelegate, TextEntry {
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
    var onChange: ((State) -> Void)?
    private(set) var state = State.empty
    /// A size below `bytes` still counts, but the engine raises it; `note` says so under the size.
    var floor: (bytes: UInt64, note: String)? {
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
        field.placeholderString = "8G"
        field.delegate = self
        field.wantsLayer = true
        field.layer?.cornerRadius = 5
        field.widthAnchor.constraint(equalToConstant: 160).isActive = true
        field.stringValue = text
        addArrangedSubview(field)
        addArrangedSubview(label)
        update()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    func controlTextDidChange(_ notification: Notification) {
        update()
    }

    func update() {
        if field.stringValue.isEmpty {
            state = emptyMessage.map(State.invalid) ?? .empty
            label.stringValue = emptyMessage ?? ""
            label.textColor = .systemRed
            setError(emptyMessage != nil)
        } else {
            do {
                let bytes = try ByteSize.parse(field.stringValue)
                state = .valid(bytes)
                label.stringValue = ByteSize.describe(bytes)
                if let floor, bytes < floor.bytes { label.stringValue += "\n" + floor.note }
                label.textColor = .secondaryLabelColor
                setError(false)
            } catch {
                state = .invalid("\(error)")
                label.stringValue = "\(error)"
                label.textColor = .systemRed
                setError(true)
            }
        }
        label.isHidden = label.stringValue.isEmpty
        onChange?(state)
    }

    private func setError(_ isError: Bool) {
        field.layer?.borderWidth = isError ? 1 : 0
        field.layer?.borderColor = NSColor.systemRed.cgColor
    }
}
