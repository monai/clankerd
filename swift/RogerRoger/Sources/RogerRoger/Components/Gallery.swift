import AppKit
import ClankerdFFI

final class GalleryWindowController: NSWindowController, NSToolbarItemValidation {
    private let lastAction = NSTextField(labelWithString: "")
    private let selection = NSButton(checkboxWithTitle: "Selection", target: nil, action: nil)
    private let addHasMenu = NSButton(checkboxWithTitle: "Add menu", target: nil, action: nil)
    private let addMenu = NSMenu()
    private var toolbarFactory: ToolbarFactory?
    private var hideProgress: ((@escaping () -> Void) -> Void)?

    init() {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1100, height: 760),
            styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.setAccessibilityIdentifier("gallery")
        super.init(window: window)
        lastAction.setAccessibilityIdentifier("gallery.last-action")
        selection.setAccessibilityIdentifier("gallery.selection")
        selection.target = self
        selection.action = #selector(selectionChanged)
        addHasMenu.setAccessibilityIdentifier("gallery.add-menu")
        addHasMenu.state = .on
        addHasMenu.target = self
        addHasMenu.action = #selector(addMenuChanged)

        let sections = verticalStack([], spacing: 24)
        let create = NSButton(title: "Create", target: nil, action: nil)
        create.bezelStyle = .push
        create.keyEquivalent = "\r"
        create.isEnabled = true
        let typed = ByteSizeField()
        typed.onChange = { state in
            if case .invalid = state { create.isEnabled = false } else { create.isEnabled = true }
        }
        let image = "/bin/sh"
        let entry = "/docker-entrypoint.sh"
        let mounts = [
            Mount(kind: .volume, source: "data", target: "/data"),
            Mount(kind: .bind, source: "/Users/me/work", target: "/work", readOnly: true),
        ]
        let sockets = [("/var/run/docker.sock", "/var/run/docker.sock")]
        let secondary = NSMenuItem(title: "Secondary", action: #selector(secondaryAction), keyEquivalent: "")
        secondary.target = self
        addMenu.addItem(secondary)
        let statusWords: [(word: String, tone: StatusTone)] = [
            (StatusWord.word(for: .sample("running")), .running),
            (StatusWord.workloadExited, .running),
            (StatusWord.word(for: .sample("exited", 0)), .stopped),
            (StatusWord.word(for: .sample("exited", 137)), .stopped),
            (StatusWord.word(for: .sample("created")), .stopped),
            (StatusWord.word(for: .sample("dead")), .failed),
            (StatusWord.starting, .pending),
            (StatusWord.stopping, .pending),
        ]
        let content: [(id: String, title: String, states: [(String, NSView)])] = [
            ("byte-size-field", "Byte-size field", [
                ("Empty (type to try; Create follows validity)", verticalStack([typed, create], spacing: 8)),
                ("Valid", ByteSizeField(text: "8G")),
                ("Invalid", ByteSizeField(text: "8x")),
            ]),
            ("entrypoint-field", "Entrypoint", [
                ("Editable, Image default", EntrypointField(imageValue: entry)),
                ("Editable, Custom", EntrypointField(imageValue: entry, choice: .custom("/init"))),
                ("Editable, None", EntrypointField(imageValue: entry, choice: .none)),
                ("Read-only, Image default", EntrypointField(imageValue: entry, isReadOnly: true)),
                ("Read-only, Custom", EntrypointField(imageValue: entry, choice: .custom("/init"), isReadOnly: true)),
                ("Read-only, None", EntrypointField(imageValue: entry, choice: .none, isReadOnly: true)),
            ]),
            ("image-override", "Image override", [
                ("Empty", ImageOverrideField(imageValue: image)),
                ("Filled", ImageOverrideField(imageValue: image, text: "/bin/bash")),
            ]),
            ("key-value-table", "Key–value table", [
                ("Empty", KeyValueTable()),
                ("Filled", KeyValueTable(rows: [("PATH", "/usr/bin"), ("LANG", "C.UTF-8")])),
                ("Duplicate key", KeyValueTable(rows: [("PATH", "/usr/bin"), ("PATH", "/bin")])),
            ]),
            ("mount-list", "Mount list", [
                ("Empty", MountList()),
                ("Filled", MountList(mounts: mounts)),
            ]),
            ("socket-binding-list", "Socket bindings", [
                ("Empty", SocketBindingList()),
                ("Filled", SocketBindingList(rows: sockets)),
            ]),
            ("subnet-fields", "Subnets", [
                ("Automatic", SubnetFields()),
                ("Valid IPv4 and IPv6", SubnetFields(ipv4: "192.168.1.0/24", ipv6: "fd42:1::/64")),
                ("Invalid IPv4 and IPv6", SubnetFields(ipv4: "192.168.1.0/33", ipv6: "fd42:1::/129")),
            ]),
            ("toolbar", "Toolbar", [
                ("Sample selection and last action", verticalStack([selection, lastAction], spacing: 4)),
                ("Add menu on or off (the indicator follows)", addHasMenu),
            ]),
            ("status-cell", "Status cell", statusWords.map { ($0.word, StatusCell(word: $0.word, tone: $0.tone))}),
            ("table-empty-state", "Table empty state", [
                ("Empty", TableEmptyState(id: "gallery.table-empty-state.table", table: sampleTable(), title: "No Machines", message: "Create a machine from an OCI image.")
                    .sized(width: 420, height: 120)),
            ]),
            ("alert", "Alert", [("Destructive", button("Show Alert", "gallery.alert.show", #selector(showAlert)))]),
            ("batch-result", "Batch result sheet", [("Three targets", button("Show Sheet", "gallery.batch-result.show", #selector(showBatch)))]),
            ("console", "Console view", [("Sample text", ConsoleView(id: "gallery.console.text", reloadTitle: MenuCommands.View.reload.label, saveTitle: "Save…", fileName: "console.log", load: { [weak self] in Data((self?.consoleText() ?? "").utf8) }))]),
            ("progress", "Blocking progress sheet", [("Indeterminate, no Cancel", button("Show Sheet", "gallery.progress.show", #selector(showProgress)))]),
            ("info-line", "Info line", [
                ("Info", InfoLine("\"team\" doesn't exist. It will be created as Shared, automatic subnet.")),
            ]),
        ]
        for (id, title, states) in content {
            let heading = NSTextField(labelWithString: title)
            heading.font = .boldSystemFont(ofSize: NSFont.systemFontSize)
            let section = verticalStack([heading], spacing: 8)
            for (caption, view) in states {
                let label = NSTextField(labelWithString: caption)
                label.font = .preferredFont(forTextStyle: .caption1)
                label.textColor = .tertiaryLabelColor
                section.addArrangedSubview(verticalStack([label, view], spacing: 2))
            }
            section.exposeAsGroup("gallery.\(id)")
            sections.addArrangedSubview(section)
        }
        sections.edgeInsets = NSEdgeInsets(top: 16, left: 16, bottom: 16, right: 16)

        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        let document = FlippedView()
        document.translatesAutoresizingMaskIntoConstraints = false
        sections.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(sections)
        NSLayoutConstraint.activate([
            document.widthAnchor.constraint(equalToConstant: 640),
            sections.topAnchor.constraint(equalTo: document.topAnchor),
            sections.leadingAnchor.constraint(equalTo: document.leadingAnchor),
            sections.trailingAnchor.constraint(equalTo: document.trailingAnchor),
            sections.bottomAnchor.constraint(equalTo: document.bottomAnchor),
        ])
        scroll.documentView = document

        let split = NSSplitViewController()
        let sidebarItem = NSSplitViewItem(sidebarWithViewController: viewController(NSTextField.message("Sidebar"), pinnedToTop: true))
        let inspectorItem = NSSplitViewItem(inspectorWithViewController: viewController(inspectorSamples(), pinnedToTop: true))
        inspectorItem.minimumThickness = 220
        split.addSplitViewItem(sidebarItem)
        split.addSplitViewItem(NSSplitViewItem(viewController: viewController(scroll)))
        split.addSplitViewItem(inspectorItem)
        window.contentViewController = split
        window.isExcludedFromWindowsMenu = true
        window.setContentSize(NSSize(width: 1100, height: 760))
        window.center()

        let machine = MenuCommands.Machine.self
        let factory = ToolbarFactory(
            groupLabel: SidebarPage.machines.title,
            center: [
                ToolbarButton(id: "toolbar.machine.start", label: machine.start.label, symbol: "play.fill", action: {}),
                ToolbarButton(id: "toolbar.machine.stop", label: machine.stop.label, symbol: "stop.fill", action: {}),
                ToolbarButton(id: "toolbar.machine.shell", label: machine.shell.label, symbol: "terminal", action: {}),
            ],
            extras: [ToolbarButton(id: "toolbar.machine.remove", label: machine.remove.label, symbol: "trash", action: {})],
            add: ToolbarAdd(id: "toolbar.add", label: "Add", primary: { [weak self] in self?.lastAction.stringValue = "primary" }, menu: addMenu),
            validator: self)
        toolbarFactory = factory
        factory.install(
            on: window, identifier: "gallery", title: SidebarPage.machines.title,
            subtitle: "3 \(SidebarPage.running.title.lowercased())")
        window.setFrame(NSRect(x: 0, y: 0, width: 1100, height: 820), display: false)
        window.center()
    }

    func validateToolbarItem(_ item: NSToolbarItem) -> Bool {
        selection.state == .on
    }

    @objc private func addMenuChanged() { toolbarFactory?.addMenu = addHasMenu.state == .on ? addMenu : nil }

    @objc private func selectionChanged() { window?.toolbar?.validateVisibleItems() }

    @objc private func secondaryAction() { lastAction.stringValue = "secondary" }

    @objc private func showAlert() {
        let alert = AlertBuilder.destructive(id: "sample", message: "Delete sample?", info: "This cannot be undone.", confirmTitle: MenuCommands.Edit.delete.label)
        alert.beginSheetModal(for: window!) { [weak self] response in
            if response == .alertSecondButtonReturn { self?.lastAction.stringValue = "confirmed" }
        }
    }

    @objc private func showBatch() {
        BatchResultSheet.present(on: window!, id: "batch-result", title: "Stop 3 machines", results: [
            BatchResult(target: "alpha", result: "Stopped", error: ""),
            BatchResult(target: "beta", result: "Stopped", error: ""),
            BatchResult(target: "gamma", result: "Failed", error: "machine is not running"),
        ])
    }

    @objc private func showProgress() {
        guard hideProgress == nil else { return }
        hideProgress = ProgressSheet.present(on: window!, id: "progress", title: "Pulling image", note: "The pull cannot be cancelled.")
        DispatchQueue.main.asyncAfter(deadline: .now() + 15) { [weak self] in
            self?.hideProgress?({})
            self?.hideProgress = nil
        }
    }

    private var consoleRuns = 0

    private func consoleText() -> String {
        consoleRuns += 1
        return consoleRuns == 1
            ? "[    0.000000] Booting Linux\nguestd: ready\nworkload started"
            : "[    0.000000] Booting Linux\nguestd: ready\nworkload started\nlistening on :8080\nrequest 200 GET /"
    }

    private func button(_ title: String, _ id: String, _ action: Selector) -> NSButton {
        let button = NSButton(title: title, target: self, action: action)
        button.setAccessibilityIdentifier(id)
        return button
    }

    private func sampleTable() -> NSTableView {
        let table = NSTableView()
        for sample in SidebarPage.machines.columns.prefix(3) {
            let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(sample.id))
            column.title = sample.title
            column.headerCell.setAccessibilityIdentifier("gallery.table-empty-state.table.column.\(sample.id)")
            table.addTableColumn(column)
        }
        return table
    }

    private func inspectorSamples() -> NSView {
        let columns = SidebarPage.machines.columns  // name, image, status, cpus, memory, network
        let (name, cpus, memory) = (columns[0], columns[3], columns[4])
        let view = InspectorView(idPrefix: "inspector.sample", copyTitle: MenuCommands.Edit.copy.label, sections: [
            InspectorSection(id: "general", title: "General", rows: [
                InspectorRow(id: name.id, label: name.title, value: "dev"),
                InspectorRow(id: "address", label: "Address", value: "192.168.64.5", copyable: true),
            ]),
            InspectorSection(id: "resources", title: "Resources", rows: [
                InspectorRow(id: cpus.id, label: cpus.title, value: "2"),
                InspectorRow(id: memory.id, label: memory.title, value: "2 GiB"),
            ]),
        ])
        view.edgeInsets = NSEdgeInsets(top: 16, left: 16, bottom: 16, right: 16)
        view.exposeAsGroup("gallery.inspector")
        return view
    }

    private func viewController(_ view: NSView, pinnedToTop: Bool = false) -> NSViewController {
        let controller = NSViewController()
        if pinnedToTop {
            let container = NSView()
            view.translatesAutoresizingMaskIntoConstraints = false
            container.addSubview(view)
            NSLayoutConstraint.activate([
                view.topAnchor.constraint(equalTo: container.topAnchor),
                view.leadingAnchor.constraint(equalTo: container.leadingAnchor),
                view.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            ])
            controller.view = container
        } else {
            controller.view = view
        }
        return controller
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}

private extension NSView {
    func sized(width: CGFloat, height: CGFloat) -> Self {
        widthAnchor.constraint(equalToConstant: width).isActive = true
        heightAnchor.constraint(equalToConstant: height).isActive = true
        return self
    }
}

private extension StateRecord {
    static func sample(_ status: String, _ exitCode: Int32 = 0) -> StateRecord {
        StateRecord(status: status, exitCode: exitCode, error: "", pid: nil, startedAt: nil, finishedAt: nil)
    }
}
