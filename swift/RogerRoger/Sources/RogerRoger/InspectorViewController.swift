import AppKit
import ClankerdFFI

/// What the inspector shows details of; the case name is the id and message word.
enum InspectorKind: CaseIterable {
    case machine, network, volume, image
}

extension SidebarPage {
    var inspectorKind: InspectorKind? {
        switch self {
        case .machines, .running: .machine
        case .networks: .network
        case .volumes: .volume
        case .images: .image
        case .templates: nil
        }
    }
}

final class InspectorViewController: NSViewController {
    private let store: EngineStore
    private var generation = 0
    private let message = NSTextField.message()
    private let views = Dictionary(
        uniqueKeysWithValues: InspectorKind.allCases.map { ($0, InspectorView(idPrefix: "inspector.\($0)", copyTitle: MenuCommands.Edit.copy.label)) })

    init(store: EngineStore) {
        self.store = store
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func loadView() {
        message.preferredMaxLayoutWidth = 220
        let content = verticalStack([message] + InspectorKind.allCases.map { views[$0]! }, spacing: 12)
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

    /// Shows the details of the rows with `keys` on `page`.
    func display(_ page: SidebarPage, keys: [String]) {
        _ = view
        generation += 1
        guard let kind = page.inspectorKind else {
            show(message: "Nothing selected.", of: nil)
            return
        }
        guard let key = keys.first, keys.count == 1 else {
            show(message: keys.isEmpty ? "No \(kind) selected." : "\(keys.count) \(kind)s selected.", of: kind)
            return
        }
        if kind == .machine, let record = store.inspected[key] {
            show(machineSections(record), of: kind)
            return
        }
        let current = generation
        Task {
            do {
                let found = try await sections(of: kind, key)
                guard current == generation else { return }
                if let found { show(found, of: kind) } else { show(message: "No \(kind) selected.", of: kind) }
            } catch {
                guard current == generation else { return }
                let plain = PlainError(error)
                show(message: "\(plain.headline). \(plain.text)", of: kind)
            }
        }
    }

    /// `nil` when the row's record is gone.
    private func sections(of kind: InspectorKind, _ key: String) async throws -> [InspectorSection]? {
        switch kind {
        case .machine: try await store.inspect(key).map(machineSections)
        case .network:
            try await store.network(named: key).map { record in
                NetworkInspector.sections(for: record) + [
                    Self.usage(of: SidebarPage.networks, column: "members", machines: store.machines.filter { $0.hostConfig.virtualNetwork == record.id })
                ]
            }
        case .volume:
            try await store.volume(named: key).map { record in
                VolumeInspector.sections(for: record) + [
                    Self.usage(of: SidebarPage.volumes, column: "users", machines: store.machines.filter { $0.uses(volume: record.name) })
                ]
            }
        case .image: try await store.image(withID: key).map(ImageInspector.sections(for:))
        }
    }

    private func machineSections(_ record: MachineRecord) -> [InspectorSection] {
        [MachineDiagnosis.section(for: record)].compactMap { $0 } + MachineInspector.sections(for: record)
    }

    /// The machines that belong to the resource, under the page column that counts them.
    private static func usage(of page: SidebarPage, column: String, machines: [MachineSummaryRecord]) -> InspectorSection {
        let title = page.columns.first { $0.id == column }!.title
        return InspectorSection(id: "usage", title: title, rows: InspectorRow.rows(id: "member", label: "", values: machines.map(\.name), indexed: true, empty: "No machines"))
    }

    private func show(message text: String, of kind: InspectorKind?) {
        message.stringValue = text
        message.setAccessibilityIdentifier("inspector.\(kind.map { "\($0)" } ?? "none").empty")
        message.isHidden = false
        views.values.forEach { $0.isHidden = true }
    }

    private func show(_ sections: [InspectorSection], of kind: InspectorKind) {
        message.isHidden = true
        for (other, view) in views { view.isHidden = other != kind }
        views[kind]!.update(sections: sections)
    }
}
