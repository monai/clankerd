import AppKit

final class ImageOverrideField: NSTextField {
    var imageValue: String {
        get { placeholderString ?? "" }
        set { placeholderString = newValue }
    }

    init(imageValue: String, text: String = "") {
        super.init(frame: .zero)
        self.imageValue = imageValue
        stringValue = text
        widthAnchor.constraint(equalToConstant: 240).isActive = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}

enum EntrypointChoice: Equatable {
    case imageDefault
    case custom(String)
    case none
}

final class EntrypointField: NSStackView, NSTextFieldDelegate {
    private let popUp = NSPopUpButton()
    private let customField = NSTextField()
    private let noneLabel = NSTextField.message("The command runs directly, without an entrypoint.")
    private let resolvedLabel = NSTextField(labelWithString: "")
    var imageValue: String? {
        didSet { update() }
    }
    let isReadOnly: Bool

    var choice: EntrypointChoice {
        didSet {
            update()
            onChange?()
        }
    }
    var onChange: (() -> Void)?

    /// A custom entrypoint needs a command.
    var isValid: Bool {
        if case .custom(let command) = choice { return !command.trimmingCharacters(in: .whitespaces).isEmpty }
        return true
    }

    init(imageValue: String?, choice: EntrypointChoice = .imageDefault, isReadOnly: Bool = false) {
        self.imageValue = imageValue
        self.choice = choice
        self.isReadOnly = isReadOnly
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 4
        popUp.addItems(withTitles: ["", "Custom", "None"])
        popUp.target = self
        popUp.action = #selector(popUpChanged)
        customField.placeholderString = "Entrypoint"
        customField.delegate = self
        customField.widthAnchor.constraint(equalToConstant: 240).isActive = true
        for view in [popUp, customField, noneLabel, resolvedLabel] { addArrangedSubview(view) }
        update()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    @objc private func popUpChanged() {
        switch popUp.indexOfSelectedItem {
        case 0: choice = .imageDefault
        case 1: choice = .custom(customField.stringValue)
        default: choice = .none
        }
    }

    func controlTextDidChange(_ notification: Notification) {
        choice = .custom(customField.stringValue)
    }

    func identify(_ id: String) {
        popUp.setAccessibilityIdentifier(id)
        customField.setAccessibilityIdentifier("\(id).custom")
    }

    private func update() {
        let imageDefault = imageValue.map { "Image default (\($0))" } ?? "Image default"
        popUp.item(at: 0)?.title = imageDefault
        switch choice {
        case .imageDefault:
            popUp.selectItem(at: 0)
            resolvedLabel.stringValue = imageDefault
        case .custom(let text):
            popUp.selectItem(at: 1)
            if customField.stringValue != text { customField.stringValue = text }
            resolvedLabel.stringValue = "Custom: \(text)"
        case .none:
            popUp.selectItem(at: 2)
            resolvedLabel.stringValue = "None (the command runs directly)"
        }
        popUp.isHidden = isReadOnly
        customField.isHidden = isReadOnly || choice == .imageDefault || choice == .none
        noneLabel.isHidden = isReadOnly || choice != .none
        resolvedLabel.isHidden = !isReadOnly
    }
}
