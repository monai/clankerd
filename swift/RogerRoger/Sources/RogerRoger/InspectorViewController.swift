import AppKit
import ClankerdFFI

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

extension SidebarPage {
    func column(_ derived: DerivedColumn) -> PageColumn {
        guard let column = columns.first(where: { $0.derived == derived }) else { preconditionFailure("\(self) has no \(derived) column") }
        return column
    }
}

final class InspectorViewController: NSViewController {
    private let store: EngineStore
    private var generation = 0
    private var shown: (kind: InspectorKind, key: String)?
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
        if let cached = cachedSections(of: kind, key) {
            show(cached, of: kind)
            shown = (kind, key)
            return
        }
        guard kind == .machine else {
            show(message: "No \(kind) selected.", of: kind)
            return
        }
        if shown?.kind != kind || shown?.key != key { hideDetails() }
        let current = generation
        Task {
            do {
                let found = try await store.inspect(key)
                guard current == generation else { return }
                if let found {
                    show(machineSections(found), of: kind)
                    shown = (kind, key)
                } else {
                    show(message: "No \(kind) selected.", of: kind)
                }
            } catch {
                guard current == generation else { return }
                let plain = PlainError(error)
                show(message: "\(plain.headline). \(plain.text)", of: kind)
            }
        }
    }

    private func cachedSections(of kind: InspectorKind, _ key: String) -> [InspectorSection]? {
        switch kind {
        case .machine: store.inspected[key].map(machineSections)
        case .network:
            store.network(named: key).map {
                NetworkInspector.sections(for: $0) + [Self.usage(of: .networks, derived: .members, machines: store.machineNames(using: $0))]
            }
        case .volume:
            store.volume(named: key).map {
                VolumeInspector.sections(for: $0) + [Self.usage(of: .volumes, derived: .users, machines: store.machineNames(using: $0))]
            }
        case .image: store.image(withID: key).map(ImageInspector.sections(for:))
        }
    }

    private func machineSections(_ record: MachineRecord) -> [InspectorSection] {
        [MachineDiagnosis.section(for: record)].compactMap { $0 } + MachineInspector.sections(for: record)
    }

    private static func usage(of page: SidebarPage, derived: DerivedColumn, machines: [String]) -> InspectorSection {
        InspectorSection(
            id: "usage", title: page.column(derived).title,
            rows: InspectorRow.rows(id: "member", label: "", values: machines, indexed: true, empty: "No machines"))
    }

    private func hideDetails() {
        message.isHidden = true
        views.values.forEach { $0.isHidden = true }
    }

    private func show(message text: String, of kind: InspectorKind?) {
        shown = nil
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
