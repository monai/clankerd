import AppKit
import ClankerdFFI

/// Shows the inspect record of the selected machine; the window controller says which.
final class InspectorViewController: NSViewController {
    private let inspector = InspectorView(idPrefix: "inspector.machine", copyTitle: MenuCommands.Edit.copy.label)
    private let message = NSTextField.message()

    override func loadView() {
        message.preferredMaxLayoutWidth = 220
        message.setAccessibilityIdentifier("inspector.machine.empty")
        let content = verticalStack([message, inspector], spacing: 12)
        content.translatesAutoresizingMaskIntoConstraints = false
        let document = FlippedView()
        document.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(content)
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.documentView = document
        NSLayoutConstraint.activate([
            document.topAnchor.constraint(equalTo: scroll.contentView.topAnchor),
            document.leadingAnchor.constraint(equalTo: scroll.contentView.leadingAnchor),
            document.trailingAnchor.constraint(equalTo: scroll.contentView.trailingAnchor),
            content.topAnchor.constraint(equalTo: document.topAnchor, constant: 16),
            content.leadingAnchor.constraint(equalTo: document.leadingAnchor, constant: 16),
            content.trailingAnchor.constraint(lessThanOrEqualTo: document.trailingAnchor, constant: -16),
            content.bottomAnchor.constraint(equalTo: document.bottomAnchor, constant: -16),
        ])
        view = scroll
    }

    func display(_ records: [MachineRecord]) {
        _ = view
        guard records.count == 1, let record = records.first else {
            message.stringValue = records.isEmpty ? "No machine selected." : "\(records.count) machines selected."
            message.isHidden = false
            inspector.isHidden = true
            return
        }
        message.isHidden = true
        inspector.isHidden = false
        var sections = MachineInspector.sections(for: record)
        if let action = MachineDiagnosis.nextAction(for: record) {
            sections.insert(InspectorSection(id: "next", title: "Next step", rows: [InspectorRow(id: "next-action", label: "Next action", value: action)]), at: 0)
        }
        inspector.update(sections: sections)
    }
}
