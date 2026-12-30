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

    private func update() {
        if field.stringValue.isEmpty {
            state = .empty
            label.stringValue = ""
            label.textColor = .secondaryLabelColor
        } else {
            do {
                let bytes = try ByteSize.parse(field.stringValue)
                state = .valid(bytes)
                label.stringValue = ByteSize.describe(bytes)
                label.textColor = .secondaryLabelColor
            } catch {
                state = .invalid("\(error)")
                label.stringValue = "\(error)"
                label.textColor = .systemRed
            }
        }
        onChange?(state)
    }
}
