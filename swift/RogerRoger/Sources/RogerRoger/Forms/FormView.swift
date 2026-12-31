import AppKit

final class FormView: NSStackView {
    let confirmButton: NSButton
    let cancelButton = NSButton(title: "Cancel", target: nil, action: nil)
    /// A rule of the form beyond its inputs'.
    var isValid: () -> Bool = { true }
    var onEdit: () -> Void = {}
    var onConfirm: () -> Void = {}
    var onCancel: () -> Void = {}
    var isBusy = false {
        didSet {
            cancelButton.isEnabled = !isBusy
            revalidate()
        }
    }
    /// Off, the inputs show their values but can't be changed. Fixed values stay disabled either way.
    var isEditable = true {
        didSet { controls.values.forEach(setEnabled) }
    }
    private let spec: FormSpec
    private let titleLabel = NSTextField(labelWithString: "")
    private let errorLabel = NSTextField.message(color: .systemRed)
    private var controls: [String: NSView] = [:]
    private var cells: [String: NSStackView] = [:]
    private var rows: [String: NSGridRow] = [:]

    init(spec: FormSpec, contentSize: NSSize = NSSize(width: 680, height: 440)) {
        self.spec = spec
        confirmButton = NSButton(title: spec.confirm, target: nil, action: nil)
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 12
        edgeInsets = NSEdgeInsets(top: 16, left: 20, bottom: 16, right: 20)

        let title = titleLabel
        title.stringValue = spec.title
        title.font = .boldSystemFont(ofSize: NSFont.systemFontSize + 2)
        let tabs = TabbedView(
            tabs: spec.tabs.map { tab in
                TabSpec(
                    title: tab, identifier: "sheet.\(spec.id).tab.\(tab.lowercased())",
                    content: tabContent(spec.fields.filter { $0.tab == tab }))
            }, contentSize: contentSize)
        errorLabel.preferredMaxLayoutWidth = 640
        errorLabel.isHidden = true
        errorLabel.setAccessibilityIdentifier("sheet.\(spec.id).error")

        cancelButton.keyEquivalent = "\u{1b}"
        cancelButton.target = self
        cancelButton.action = #selector(cancelClicked)
        cancelButton.setAccessibilityIdentifier("sheet.\(spec.id).cancel")
        confirmButton.keyEquivalent = "\r"
        confirmButton.target = self
        confirmButton.action = #selector(confirmClicked)
        confirmButton.setAccessibilityIdentifier("sheet.\(spec.id).confirm")
        let spacer = NSView()
        spacer.setContentHuggingPriority(NSLayoutConstraint.Priority(1), for: .horizontal)
        let buttons = NSStackView(views: [spacer, cancelButton, confirmButton])

        for view in [title, tabs, errorLabel, buttons] { addArrangedSubview(view) }
        title.setContentHuggingPriority(.required, for: .horizontal)
        setCustomSpacing(8, after: title)
        trailingAnchor.constraint(equalTo: tabs.trailingAnchor, constant: edgeInsets.right).isActive = true
        buttons.widthAnchor.constraint(equalTo: tabs.widthAnchor).isActive = true
        errorLabel.widthAnchor.constraint(equalTo: tabs.widthAnchor).isActive = true
        revalidate()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    func control<T: NSView>(_ argument: Argument, as type: T.Type) -> T {
        controls[argument.id] as! T
    }

    /// A hidden field takes no part in the form's validity.
    func setHidden(_ argument: Argument, _ hidden: Bool) {
        rows[argument.id]!.isHidden = hidden
        revalidate()
    }

    /// Adds a labelled row to `argument`'s tab, above or below its row.
    func addRow(_ control: NSView, label: String, id: String, above: Bool, argument: Argument) {
        let anchor = rows[argument.id]!
        let grid = anchor.gridView!
        let text = NSTextField(labelWithString: label.isEmpty ? "" : "\(label):")
        rows[id] = grid.insertRow(at: grid.index(of: anchor) + (above ? 0 : 1), with: [text, control])
    }

    func attach(_ view: NSView, below argument: Argument) {
        cells[argument.id]!.addArrangedSubview(view)
    }

    var titleText: String { titleLabel.stringValue }

    func setTitle(_ text: String) {
        titleLabel.stringValue = text
    }

    func insertNote(_ view: NSView) {
        insertArrangedSubview(view, at: 1)
    }

    func showError(_ text: String?) {
        errorLabel.stringValue = text ?? ""
        errorLabel.isHidden = text == nil
    }

    func revalidate() {
        let shown = controls.filter { rows[$0.key]?.isHidden != true }
        let inputsValid = shown.values.allSatisfy { ($0 as? FormInput)?.isValid ?? true }
        let required = spec.fields.filter { $0.isRequired && rows[$0.argument.id]?.isHidden != true }.allSatisfy { field in
            guard let text = controls[field.argument.id] as? NSTextField else { return true }
            return !text.stringValue.trimmingCharacters(in: .whitespaces).isEmpty
        }
        confirmButton.isEnabled = !isBusy && inputsValid && required && isValid()
    }

    private func setEnabled(_ control: NSView) {
        switch control {
        case is FixedValue: break
        case let field as TextEntry: field.field.isEnabled = isEditable
        case let list as MountList: list.isEnabled = isEditable
        case let table as PairTable: table.isEnabled = isEditable
        case let control as NSControl: control.isEnabled = isEditable
        default: break
        }
    }

    private func edited() {
        revalidate()
        onEdit()
    }

    private func tabContent(_ fields: [FormField]) -> NSView {
        let grid = NSGridView()
        grid.rowSpacing = 10
        grid.columnSpacing = 8
        for field in fields {
            let control = FormControls.make(field)
            FormControls.identify(control, as: field.argument.id, label: field.argument.label)
            watch(control)
            controls[field.argument.id] = control
            let cell = verticalStack([control], spacing: 6)
            cells[field.argument.id] = cell
            let isToggle = field.component == .toggle
            let label = NSTextField(labelWithString: isToggle ? "" : "\(field.argument.label):")
            rows[field.argument.id] = grid.addRow(with: [label, cell])
        }
        grid.column(at: 0).xPlacement = .trailing
        grid.rowAlignment = .firstBaseline
        let content = NSView()
        grid.translatesAutoresizingMaskIntoConstraints = false
        content.addSubview(grid)
        NSLayoutConstraint.activate([
            grid.topAnchor.constraint(equalTo: content.topAnchor, constant: 12),
            grid.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 12),
        ])
        return content
    }

    private func watch(_ control: NSView) {
        switch control {
        case let field as ByteSizeField: field.onChange = { [weak self] _ in self?.edited() }
        case let field as IntegerField: field.onChange = { [weak self] _ in self?.edited() }
        case let list as MountList: list.onChange = { [weak self] in self?.edited() }
        case let table as PairTable: table.onChange = { [weak self] in self?.edited() }
        case let field as EntrypointField: field.onChange = { [weak self] in self?.edited() }
        case let fields as SubnetFields: fields.onChange = { [weak self] in self?.edited() }
        case let popUp as NSPopUpButton:
            popUp.target = self
            popUp.action = #selector(textEdited)
        case let field as NSTextField:
            NotificationCenter.default.addObserver(self, selector: #selector(textEdited), name: NSControl.textDidChangeNotification, object: field)
        default: break
        }
    }

    @objc private func textEdited() { edited() }
    @objc private func confirmClicked() { onConfirm() }
    @objc private func cancelClicked() { onCancel() }
}
