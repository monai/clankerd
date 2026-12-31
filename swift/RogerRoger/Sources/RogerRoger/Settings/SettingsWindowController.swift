import AppKit

final class SettingsTabs: NSTabViewController {
    override func tabView(_ tabView: NSTabView, didSelect tabViewItem: NSTabViewItem?) {
        super.tabView(tabView, didSelect: tabViewItem)
        fitWindow()
    }

    override func viewWillAppear() {
        super.viewWillAppear()
        fitWindow()
    }

    private func fitWindow() {
        guard let window = view.window, tabViewItems.indices.contains(selectedTabViewItemIndex),
            let pane = tabViewItems[selectedTabViewItemIndex].viewController else { return }
        pane.view.layoutSubtreeIfNeeded()
        var frame = window.frameRect(forContentRect: NSRect(origin: .zero, size: pane.view.fittingSize))
        frame.origin = NSPoint(x: window.frame.minX, y: window.frame.maxY - frame.height)
        window.setFrame(frame, display: true, animate: window.isVisible)
    }
}

final class SettingsWindowController: NSWindowController {
    init(store: EngineStore) {
        let tabs = SettingsTabs()
        tabs.tabStyle = .toolbar
        let panes: [(String, String, String, NSViewController)] = [
            ("general", "General", "gearshape", GeneralPane(store: store)),
            ("registries", "Registries", "externaldrive.connected.to.line.below", RegistriesPane(store: store)),
            ("advanced", "Advanced", "slider.horizontal.3", AdvancedPane(store: store)),
            ("command_line", "Command Line", "terminal", CommandLinePane(store: store)),
            ("helper", "Network Helper", "point.3.connected.trianglepath.dotted", HelperPane(store: store)),
        ]
        for (id, title, symbol, pane) in panes {
            pane.title = title
            let item = NSTabViewItem(viewController: pane)
            item.identifier = "settings.\(id)"
            item.label = title
            item.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)
            tabs.addTabViewItem(item)
        }
        let window = NSWindow(contentViewController: tabs)
        window.styleMask = [.titled, .closable]
        window.title = "Settings"
        window.setAccessibilityIdentifier("settings")
        super.init(window: window)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func showWindow(_ sender: Any?) {
        if window?.isVisible != true { window?.center() }
        super.showWindow(sender)
    }
}

class SettingsPane: NSViewController {
    let store: EngineStore
    let grid = NSGridView()

    init(store: EngineStore) {
        self.store = store
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func loadView() {
        grid.rowSpacing = 10
        grid.columnSpacing = 8
        grid.translatesAutoresizingMaskIntoConstraints = false
        let root = NSView()
        root.addSubview(grid)
        NSLayoutConstraint.activate([
            grid.topAnchor.constraint(equalTo: root.topAnchor, constant: 20),
            grid.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -20),
            grid.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 20),
            grid.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -20),
            root.widthAnchor.constraint(equalToConstant: 580),
        ])
        view = root
        build()
    }

    override func viewWillAppear() {
        super.viewWillAppear()
        reload()
    }

    func build() {}

    func reload() {}

    func row(_ title: String, _ views: [NSView]) {
        let label = NSTextField(labelWithString: title)
        label.alignment = .right
        label.setContentCompressionResistancePriority(.required, for: .horizontal)
        let row = grid.addRow(with: [label] + views)
        row.cell(at: 0).xPlacement = .trailing
        row.rowAlignment = .firstBaseline
    }

    @discardableResult
    func note(_ field: NSTextField) -> NSGridRow {
        field.preferredMaxLayoutWidth = 400
        field.setContentCompressionResistancePriority(.required, for: .vertical)
        return grid.addRow(with: [NSGridCell.emptyContentView, field])
    }
}

final class GeneralPane: SettingsPane {
    private let popUp = NSPopUpButton()

    override func build() {
        for seconds in AppSettings.refreshChoices {
            let item = NSMenuItem(title: seconds == 1 ? "1 second" : "\(Int(seconds)) seconds", action: nil, keyEquivalent: "")
            item.representedObject = seconds
            popUp.menu?.addItem(item)
        }
        popUp.target = self
        popUp.action = #selector(changed)
        popUp.setAccessibilityIdentifier("settings.general.refresh_interval")
        popUp.setAccessibilityLabel("Refresh every")
        row("Refresh every:", [popUp])
        note(NSTextField.message("Machine changes made by the CLI or an agent show up within this time. View ▸ Reload refreshes now."))
        let restore = NSButton(title: "Restore Defaults", target: self, action: #selector(restoreDefaults))
        restore.setAccessibilityIdentifier("settings.general.restore")
        row("", [restore])
        note(NSTextField.message("Restores every setting, including registries and folders."))
        reload()
    }

    override func reload() {
        popUp.select(popUp.item(representing: AppSettings.refreshInterval))
    }

    @objc private func changed() {
        AppSettings.refreshInterval = popUp.selectedItem?.representedObject as! TimeInterval
        store.scheduleRefreshes()
    }

    @objc private func restoreDefaults() {
        AppSettings.restoreDefaults()
        store.scheduleRefreshes()
        store.reopenEngine()
        reload()
    }
}

final class RegistryList: PairTable {
    init(hosts: [String]) {
        super.init(columns: [("Host:Port", "localhost:5001")], rows: hosts.map { ($0, "") })
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    var hosts: [String] {
        rows.map { $0.0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }

    override func errorText() -> String? {
        let invalid = hosts.first { !Self.isHostAndPort($0) }
        return invalid.map { "“\($0)” is not a host or host:port." }
    }

    private static let pattern = try! NSRegularExpression(pattern: "^[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?(:([0-9]{1,5}))?$")

    private static func isHostAndPort(_ text: String) -> Bool {
        let range = NSRange(text.startIndex..., in: text)
        guard let match = pattern.firstMatch(in: text, range: range) else { return false }
        guard let portRange = Range(match.range(at: 3), in: text) else { return true }
        return (1...65535).contains(Int(text[portRange])!)
    }
}

final class RegistriesPane: SettingsPane {
    private var reopen: Task<Void, Never>?
    private let list = RegistryList(hosts: AppSettings.insecureRegistries)

    override func build() {
        list.exposeAsGroup("settings.registries.list")
        list.onChange = { [weak self, weak list] in
            guard let self, let list, list.isValid, list.hosts != AppSettings.insecureRegistries else { return }
            AppSettings.insecureRegistries = list.hosts
            reopen?.cancel()
            reopen = Task {
                try? await Task.sleep(for: .seconds(1))
                if !Task.isCancelled { self.store.reopenEngine() }
            }
        }
        row("Plain HTTP:", [list])
        note(NSTextField.message("Pulls from these registries use HTTP instead of HTTPS."))
    }

    override func reload() {
        list.load(AppSettings.insecureRegistries.map { ($0, "") })
    }
}

final class AdvancedPane: SettingsPane, NSTextFieldDelegate {
    private struct Folder {
        let id: String
        let title: String
        let get: () -> String?
        let set: (String?) -> Void
        let field = NSTextField()
    }

    private let folders = [
        Folder(id: "state_dir", title: "State folder:", get: { AppSettings.stateDir }, set: { AppSettings.stateDir = $0 }),
        Folder(id: "cache_dir", title: "Cache folder:", get: { AppSettings.cacheDir }, set: { AppSettings.cacheDir = $0 }),
        Folder(id: "runtime_dir", title: "Runtime folder:", get: { AppSettings.runtimeDir }, set: { AppSettings.runtimeDir = $0 }),
    ]
    private let errorLabel = NSTextField.message(color: .systemRed)
    private var errorRow: NSGridRow?

    override func build() {
        for (index, folder) in folders.enumerated() {
            folder.field.placeholderString = "Default"
            folder.field.delegate = self
            folder.field.tag = index
            folder.field.setAccessibilityIdentifier("settings.advanced.\(folder.id)")
            folder.field.widthAnchor.constraint(equalToConstant: 260).isActive = true
            let choose = NSButton(title: "Choose…", target: self, action: #selector(choose))
            choose.tag = index
            choose.setAccessibilityIdentifier("settings.advanced.\(folder.id).choose")
            row(folder.title, [folder.field, choose])
        }
        errorLabel.setAccessibilityIdentifier("settings.advanced.error")
        errorRow = note(errorLabel)
        note(NSTextField.message("An empty field uses the default. These apply to this app only; the command line tools keep their own. Keep the runtime path short: it holds Unix sockets."))
        reload()
    }

    override func reload() {
        for folder in folders { folder.field.stringValue = folder.get() ?? "" }
        show(error: nil)
    }

    func controlTextDidEndEditing(_ notification: Notification) {
        guard let field = notification.object as? NSTextField else { return }
        apply(folders[field.tag], field.stringValue)
    }

    private func show(error: String?) {
        errorLabel.stringValue = error ?? ""
        errorRow?.isHidden = error == nil
    }

    private func apply(_ folder: Folder, _ text: String) {
        do {
            let value = try AppSettings.folder(from: text)
            show(error: nil)
            guard value != folder.get() else { return }
            folder.set(value)
            folder.field.stringValue = value ?? ""
            store.reopenEngine()
        } catch {
            show(error: "\(folder.title) \(store.describe(error))")
        }
    }

    @objc private func choose(_ sender: NSButton) {
        let folder = folders[sender.tag]
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let url = panel.url else { return }
        folder.field.stringValue = url.path
        apply(folder, url.path)
    }
}

final class HelperPane: SettingsPane, EngineStoreObserver {
    private let status = NSTextField(labelWithString: "")
    private let installed = NSTextField(labelWithString: "")
    private let appVersion = NSTextField(labelWithString: "")
    private let explanation = NSTextField.message()
    private let reinstall = NSButton(title: "Reinstall", target: nil, action: nil)
    private let restart = NSButton(title: "Restart…", target: nil, action: nil)
    private let uninstall = NSButton(title: "Uninstall…", target: nil, action: nil)

    override func build() {
        for (field, id) in [(status, "helper.status"), (installed, "helper.installed_version"), (appVersion, "helper.app_version")] {
            field.setAccessibilityIdentifier(id)
        }
        for (button, id, action) in [(reinstall, "helper.reinstall", #selector(reinstallClicked)), (restart, "helper.restart", #selector(restartClicked)), (uninstall, "helper.uninstall", #selector(uninstallClicked))] {
            button.target = self
            button.action = action
            button.setAccessibilityIdentifier(id)
        }
        explanation.setAccessibilityIdentifier("helper.explanation")
        row("Status:", [status])
        row("Installed version:", [installed])
        row("App version:", [appVersion])
        row("", [NSStackView(views: [reinstall, restart, uninstall])])
        note(explanation)
        reload()
    }

    override func viewWillAppear() {
        super.viewWillAppear()
        store.addObserver(self)
        Task { _ = await store.refresh() }
    }

    override func viewDidDisappear() {
        super.viewDidDisappear()
        store.removeObserver(self)
    }

    func storeDidChange(_ store: EngineStore) {
        reload()
    }

    override func reload() {
        let record = store.helper
        let state = record?.state
        let idle = !store.isHelperBusy
        status.stringValue = store.helperFailure == nil ? NetworkHelper.title(of: state) : "Unavailable"
        installed.stringValue = record?.installedVersion ?? "—"
        appVersion.stringValue = record?.version ?? "—"
        reinstall.title = state == .notInstalled ? "Install…" : "Reinstall…"
        reinstall.isEnabled = state != nil && idle
        restart.isEnabled = state != nil && state != .notInstalled && idle
        uninstall.isEnabled = restart.isEnabled
        switch (state, record) {
        case (.notInstalled, _):
            explanation.stringValue = "The helper connects machines to virtual networks. Without it, machines with a network cannot start."
        case (.mismatch, let record?):
            explanation.stringValue = "The installed helper (\(record.installedVersion ?? "unknown version")) is not this app's version (\(record.version)). Reinstall to update it."
        case (.notRunning, _):
            explanation.stringValue = "The helper is installed but not running. Restart it, or reinstall."
        case (.ready, _):
            explanation.stringValue = "Restarting, reinstalling or removing the helper cuts the networking of running machines until each is stopped and started."
        default:
            explanation.stringValue = store.helperFailure?.text ?? ""
        }
    }

    private func perform(_ action: NetworkHelper.Action) {
        Task { await NetworkHelper.perform(action, store: store) }
    }

    @objc private func reinstallClicked() {
        perform(store.helper?.state == .notInstalled ? .install : .reinstall)
    }

    @objc private func uninstallClicked() {
        perform(.uninstall)
    }

    @objc private func restartClicked() {
        perform(.restart)
    }
}

final class CommandLinePane: SettingsPane {
    override func build() {
        let path = NSTextField(wrappingLabelWithString: Channel.mcpProgram.path)
        path.isSelectable = true
        path.preferredMaxLayoutWidth = 400
        path.setAccessibilityIdentifier("settings.command_line.mcp_path")
        row("MCP server:", [path])
        let snippet = NSTextField(wrappingLabelWithString: CommandLineTools.mcpSnippet)
        snippet.isSelectable = true
        snippet.font = .monospacedSystemFont(ofSize: NSFont.smallSystemFontSize, weight: .regular)
        snippet.preferredMaxLayoutWidth = 400
        snippet.setAccessibilityIdentifier("settings.command_line.mcp_snippet")
        row("Config:", [snippet])
        let copy = NSButton(title: "Copy Config", target: self, action: #selector(copySnippet))
        copy.setAccessibilityIdentifier("settings.command_line.copy_snippet")
        row("", [copy])
        note(NSTextField.message("Add this to an agent's MCP settings. Install Command Line Tools… in the app menu links the programs into /usr/local/bin."))
    }

    @objc private func copySnippet() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(CommandLineTools.mcpSnippet, forType: .string)
    }
}
