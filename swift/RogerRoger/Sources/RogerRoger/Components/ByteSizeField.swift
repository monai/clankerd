import AppKit

final class ByteSizeField: NSStackView, NSTextFieldDelegate {
    enum State: Equatable {
        case empty
        case valid(UInt64)
        case invalid(String)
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
            label.stringValue = ""
            label.textColor = .secondaryLabelColor
            setError(false)
        } else {
            do {
                let bytes = try ByteSize.parse(field.stringValue)
                state = .valid(bytes)
                label.stringValue = ByteSize.describe(bytes)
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
