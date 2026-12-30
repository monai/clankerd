import AppKit

final class FormView: NSStackView {
    let confirmButton: NSButton
    let cancelButton = NSButton(title: "Cancel", target: nil, action: nil)
    var isComplete: () -> Bool = { true }
    var onConfirm: () -> Void = {}
    var onCancel: () -> Void = {}
    var isBusy = false {
        didSet {
            cancelButton.isEnabled = !isBusy
            revalidate()
        }
    }
    private let tabView = NSTabView()
    private let tabStrip = NSStackView()
    private var tabButtons: [NSButton] = []
    private let errorLabel = NSTextField.message(color: .systemRed)
    private var controls: [String: NSView] = [:]
    private var cells: [String: NSStackView] = [:]

    init(spec: FormSpec) {
        confirmButton = NSButton(title: spec.confirm, target: nil, action: nil)
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 12
        edgeInsets = NSEdgeInsets(top: 16, left: 20, bottom: 16, right: 20)

        let title = NSTextField(labelWithString: spec.title)
        title.font = .boldSystemFont(ofSize: NSFont.systemFontSize + 2)
        for tab in spec.tabs {
            let item = NSTabViewItem(identifier: tab)
            item.label = tab
            item.view = tabContent(spec.fields.filter { $0.tab == tab })
            tabView.addTabViewItem(item)
        }
        tabView.tabViewType = .noTabsNoBorder
        tabStrip.spacing = 4
        for (index, tab) in spec.tabs.enumerated() {
            let button = NSButton(title: tab, target: self, action: #selector(tabSelected))
            button.setButtonType(.pushOnPushOff)
            button.bezelStyle = .texturedRounded
            button.tag = index
            button.widthAnchor.constraint(equalToConstant: 90).isActive = true
            button.setAccessibilityIdentifier("sheet.\(spec.id).tab.\(tab.lowercased())")
            tabButtons.append(button)
            tabStrip.addArrangedSubview(button)
        }
        tabButtons[0].state = .on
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

        for view in [title, tabStrip, tabView, errorLabel, buttons] { addArrangedSubview(view) }
        title.setContentHuggingPriority(.required, for: .horizontal)
        setCustomSpacing(8, after: title)
        tabView.widthAnchor.constraint(equalToConstant: 680).isActive = true
        trailingAnchor.constraint(equalTo: tabView.trailingAnchor, constant: edgeInsets.right).isActive = true
        tabView.heightAnchor.constraint(equalToConstant: 440).isActive = true
        buttons.widthAnchor.constraint(equalTo: tabView.widthAnchor).isActive = true
        errorLabel.widthAnchor.constraint(equalTo: tabView.widthAnchor).isActive = true
        revalidate()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    func control<T: NSView>(_ argument: Argument, as type: T.Type) -> T {
        controls[argument.id] as! T
    }

    func attach(_ view: NSView, below argument: Argument) {
        cells[argument.id]!.addArrangedSubview(view)
    }

    func showError(_ text: String?) {
        errorLabel.stringValue = text ?? ""
        errorLabel.isHidden = text == nil
    }

    func revalidate() {
        let invalid = controls.values.contains { control in
            switch control {
            case let field as ByteSizeField: if case .invalid = field.state { true } else { false }
            case let field as IntegerField: field.state == .invalid
            default: false
            }
        }
        confirmButton.isEnabled = !isBusy && !invalid && isComplete()
    }

    private func tabContent(_ fields: [FormField]) -> NSView {
        let grid = NSGridView()
        grid.rowSpacing = 10
        grid.columnSpacing = 8
        for field in fields {
            let control = FormControls.make(field.component, label: field.argument.label)
            FormControls.identify(control, as: field.argument.id, label: field.argument.label)
            (control as? ByteSizeField)?.onChange = { [unowned self] _ in revalidate() }
            (control as? IntegerField)?.onChange = { [unowned self] _ in revalidate() }
            controls[field.argument.id] = control
            let cell = verticalStack([control], spacing: 6)
            cells[field.argument.id] = cell
            let isToggle = field.component == .toggle
            let label = NSTextField(labelWithString: isToggle ? "" : "\(field.argument.label):")
            grid.addRow(with: [label, cell])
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

    @objc private func tabSelected(_ sender: NSButton) {
        tabButtons.forEach { $0.state = $0 === sender ? .on : .off }
        tabView.selectTabViewItem(at: sender.tag)
    }
    @objc private func confirmClicked() { onConfirm() }
    @objc private func cancelClicked() { onCancel() }
}
