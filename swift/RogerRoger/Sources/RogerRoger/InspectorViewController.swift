import AppKit
import ClankerdFFI

final class InspectorViewController: NSViewController {
    private let store: EngineStore
    private var generation = 0
    private let inspector = InspectorView(idPrefix: "inspector.machine", copyTitle: MenuCommands.Edit.copy.label)
    private let message = NSTextField.message()

    init(store: EngineStore) {
        self.store = store
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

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

    func display(_ machines: [MachineSummaryRecord]) {
        _ = view
        generation += 1
        guard let machine = machines.first, machines.count == 1 else {
            show(message: machines.isEmpty ? "No machine selected." : "\(machines.count) machines selected.")
            return
        }
        if let record = store.inspected[machine.name] {
            show(record)
            return
        }
        let current = generation
        Task {
            do {
                let record = try await store.inspect(machine.name)
                guard current == generation else { return }
                if let record { show(record) } else { show(message: "No machine selected.") }
            } catch {
                guard current == generation else { return }
                let plain = PlainError(error)
                show(message: "\(plain.headline). \(plain.text)")
            }
        }
    }

    private func show(message text: String) {
        message.stringValue = text
        message.isHidden = false
        inspector.isHidden = true
    }

    private func show(_ record: MachineRecord) {
        message.isHidden = true
        inspector.isHidden = false
        inspector.update(sections: [MachineDiagnosis.section(for: record)].compactMap { $0 } + MachineInspector.sections(for: record))
    }
}
