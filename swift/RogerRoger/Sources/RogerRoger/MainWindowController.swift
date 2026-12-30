import AppKit
import ClankerdFFI

final class MainWindowController: NSWindowController, NSToolbarItemValidation, NSMenuItemValidation, NSWindowDelegate, EngineStoreObserver {
    private static let addIdentifier = "toolbar.add"
    private static let shell = "sh"
    private let store: EngineStore
    private let content: ContentViewController
    private let splitViewController = MainSplitViewController()
    private var toolbarFactory: ToolbarFactory?
    private var commandsBySelector: [Selector: MenuCommand] = [:]
    private var commandsByToolbarIdentifier: [String: MenuCommand] = [:]
    private let sidebar = SidebarViewController()
    private var pendingErrors: [PendingError] = []
    private let inspector: InspectorViewController
    private let inspectorItem: NSSplitViewItem
    private var inspectorObservation: NSKeyValueObservation?
    private var sheet: PresentedSheet?
    private var afterSheet: (() -> Void)?

    init(store: EngineStore) {
        self.store = store
        content = ContentViewController(store: store)
        inspector = InspectorViewController(store: store)
        inspectorItem = NSSplitViewItem(inspectorWithViewController: inspector)
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 960, height: 600),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        super.init(window: window)

        sidebar.onSelect = { [unowned self] page in
            content.show(page)
            window.title = page.title
        }
        let sidebarItem = NSSplitViewItem(sidebarWithViewController: sidebar)
        sidebarItem.minimumThickness = 180
        splitViewController.addSplitViewItem(sidebarItem)
        splitViewController.addSplitViewItem(NSSplitViewItem(contentListWithViewController: content))
        inspectorItem.minimumThickness = 260
        splitViewController.addSplitViewItem(inspectorItem)
        window.contentViewController = splitViewController
        window.setContentSize(NSSize(width: 960, height: 600))
        window.center()

        installToolbar(on: window)
        content.onSelectionChange = { [unowned self] in
            window.toolbar?.validateVisibleItems()
            renderInspector()
        }
        window.delegate = self
        inspectorObservation = inspectorItem.observe(\.isCollapsed) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.renderInspector() }
        }
        store.addObserver(self)
    }

    func storeDidChange(_ store: EngineStore) {
        content.render()
        switch store.page {
        case .machines, .running: window?.subtitle = "\(store.runningCount) running"
        default: window?.subtitle = ""
        }
    }

    func store(_ store: EngineStore, didFailInBackground error: PlainError) {
        showError(PendingError(error: error))
    }

    func windowWillClose(_ notification: Notification) {
        store.removeObserver(self)
    }

    func windowDidEndSheet(_ notification: Notification) {
        if let next = afterSheet {
            afterSheet = nil
            next()
        } else {
            presentNextError()
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private func installToolbar(on window: NSWindow) {
        let machine = MenuCommands.Machine.self
        let button = { (command: MenuCommand, symbol: String, action: Selector?) -> ToolbarButton in
            ToolbarButton(id: command.toolbarIdentifier, label: command.label, symbol: symbol) { [unowned self] in
                if let action { perform(action, with: nil) }
            }
        }
        let start = button(machine.start, "play.fill", #selector(startMachine))
        let stop = button(machine.stop, "stop.fill", #selector(stopMachine))
        let shell = button(machine.shell, "terminal", #selector(openShell))
        let kill = button(machine.kill, "xmark.octagon", #selector(killMachine))
        commandsBySelector = [
            #selector(startMachine): machine.start, #selector(stopMachine): machine.stop,
            #selector(stopMachineWithTimeout): machine.stopWithTimeout, #selector(killMachine): machine.kill,
            #selector(showLogs): machine.showLogs, #selector(openShell): machine.shell,
            #selector(runCommandInMachine): machine.runCommand,
        ]
        commandsByToolbarIdentifier = Dictionary(
            uniqueKeysWithValues: [machine.start, machine.stop, machine.shell, machine.kill].map { ($0.toolbarIdentifier, $0) })
        let factory = ToolbarFactory(
            groupLabel: "Machine", center: [start, stop, shell], extras: [kill],
            add: ToolbarAdd(
                id: Self.addIdentifier, label: MenuCommands.File.newMachine.label,
                primary: { [unowned self] in if let action = addAction(for: store.page) { _ = perform(action, with: nil) } }, menu: nil),
            validator: self)
        factory.install(on: window, identifier: "main", title: SidebarPage.machines.title, subtitle: "")
        toolbarFactory = factory
    }

    private func eligibleNames(_ command: MenuCommand) -> [String] {
        command.eligible(from: content.selectedMachines, pending: store.pending, workloadExited: store.workloadExited).map(\.name)
    }

    /// The action of the toolbar's "+" on `page`; pages without an add action leave it disabled.
    private func addAction(for page: SidebarPage) -> Selector? {
        switch page {
        case .machines, .running: #selector(newMachine)
        default: nil
        }
    }

    /// No command runs under a sheet.
    func validateToolbarItem(_ item: NSToolbarItem) -> Bool {
        guard window?.attachedSheet == nil else { return false }
        if item.itemIdentifier.rawValue == Self.addIdentifier { return addAction(for: store.page) != nil }
        return commandsByToolbarIdentifier[item.itemIdentifier.rawValue].map { !eligibleNames($0).isEmpty } ?? true
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        guard window?.attachedSheet == nil else { return false }
        return item.action.flatMap { commandsBySelector[$0] }.map { !eligibleNames($0).isEmpty } ?? true
    }

    /// Shows `next` unless a sheet is attached, and keeps it until it closes.
    private func present(_ next: PresentedSheet) {
        guard let window, window.attachedSheet == nil else { return }
        next.onClose = { [weak self, unowned next] in
            if self?.sheet === next { self?.sheet = nil }
        }
        sheet = next
        next.begin(on: window)
    }

    private func reveal(machine name: String) {
        sidebar.select(.machines)
        content.reveal(key: name, on: .machines)
    }

    @objc func newMachine(_ sender: Any?) {
        let form = MachineFormSheet(store: store, spec: Forms.machineCreate, arguments: .create)
        form.onConfirm = { [unowned self, unowned form] settings in
            form.submit(settings, pullsImage: true, work: { await self.store.createMachine(settings.createArgs) }) { [weak self] name in
                self?.reveal(machine: name)
            }
        }
        present(form)
    }

    @objc func runCommand(_ sender: Any?) {
        let form = MachineFormSheet(store: store, spec: Forms.machineRun, arguments: .run)
        form.onConfirm = { [unowned self, unowned form] settings in
            if form.isOn(Arguments.machineRunDetach) {
                form.submit(settings, pullsImage: true, work: { await self.store.runDetached(settings.runArgs(detach: true)) }) { [weak self] name in
                    self?.reveal(machine: name)
                }
            } else if settings.interactive || settings.tty {
                let words = Commands.machineRun + settings.commandLine(using: .run)
                form.submit(settings, pullsImage: false, work: { await self.openInTerminal(words) }) { _ in }
            } else {
                runForeground(settings, after: form)
            }
        }
        present(form)
    }

    private func runForeground(_ settings: MachineSettings, after form: MachineFormSheet) {
        let heading = "\(Forms.machineRun.title): \(([settings.image] + settings.cmd).joined(separator: " "))"
        let notes = CommandSheet.Notes(
            whileRunning: "The machine is removed when the command ends; volumes are kept.",
            afterwards: "The machine was removed after the run.")
        let sheet = CommandSheet(id: Forms.machineRun.id, heading: heading, combined: true, notes: notes) { [store] in
            try await store.runForeground(settings.runArgs(detach: false))
        }
        presentAfter(form, sheet)
    }

    @objc func runCommandInMachine(_ sender: Any?) {
        guard let name = eligibleNames(MenuCommands.Machine.runCommand).first else { return }
        let form = MachineExecSheet(machine: name)
        form.onConfirm = { [unowned self, unowned form] args in
            let sheet = CommandSheet(id: Forms.machineExec.id, heading: "\(Forms.machineExec.title) “\(name)”", combined: false, notes: nil) { [store] in
                try await store.exec(args)
            }
            presentAfter(form, sheet)
        }
        present(form)
    }

    /// Closes `form`, then shows the command's sheet in its place.
    private func presentAfter(_ form: PresentedSheet, _ command: CommandSheet) {
        command.onFailure = { [weak self] error in
            var failed = PendingError(error: error)
            failed.headline = "The command could not run."
            self?.showError(failed)
        }
        afterSheet = { [weak self] in self?.present(command) }
        form.close()
    }

    @objc func openShell(_ sender: Any?) {
        guard let name = eligibleNames(MenuCommands.Machine.shell).first else { return }
        Task {
            if case .failure(let failure) = await openInTerminal(Commands.machineExec + ["-it", name, Self.shell]) {
                showError(PendingError(error: PlainError(kind: "", detail: failure.message)))
            }
        }
    }

    private func openInTerminal(_ words: [String]) async -> Result<Void, Failure> {
        do {
            try await Terminal.run(words)
            return .success(())
        } catch {
            return .failure(Failure(message: store.describe(error)))
        }
    }

    @objc func startMachine(_ sender: Any?) {
        let names = eligibleNames(MenuCommands.Machine.start)
        perform(StatusWord.starting, on: names, startFailed: true) { try $0.machineStart(args: MachineStartArgs(machines: names)) }
    }

    @objc func stopMachine(_ sender: Any?) {
        stop(MenuCommands.Machine.stop, timeout: nil)
    }

    @objc func stopMachineWithTimeout(_ sender: Any?) {
        let input = IntegerField(text: "10")
        input.field.setAccessibilityIdentifier(Arguments.machineStopTime.id)
        input.field.setAccessibilityLabel(Arguments.machineStopTime.label)
        input.frame.size = NSSize(width: 260, height: 44)
        let alert = AlertBuilder.prompt(id: "stop-timeout", message: Arguments.machineStopTime.label, field: input, confirmTitle: MenuCommands.Machine.stop.label)
        let confirm = alert.buttons[0]
        input.onChange = { confirm.isEnabled = $0.value != nil }
        confirm.isEnabled = true
        alert.window.initialFirstResponder = input.field
        alert.beginSheetModal(for: window!) { [unowned self] response in
            if response == .alertFirstButtonReturn, let seconds = input.state.value {
                stop(MenuCommands.Machine.stopWithTimeout, timeout: seconds)
            }
        }
    }

    @objc func killMachine(_ sender: Any?) {
        let names = eligibleNames(MenuCommands.Machine.kill)
        perform(nil, on: names) { try $0.machineKill(args: MachineKillArgs(machines: names)) }
    }

    @objc func showLogs(_ sender: Any?) {
        guard let name = eligibleNames(MenuCommands.Machine.showLogs).first else { return }
        presentLogs(of: name)
    }

    private func presentLogs(of name: String) {
        present(LogsSheet(store: store, machine: name))
    }

    @objc func reload(_ sender: Any?) {
        Task {
            if let failure = await store.refresh() { showError(PendingError(error: failure)) }
        }
    }

    private func stop(_ command: MenuCommand, timeout: UInt64?) {
        let names = eligibleNames(command)
        perform(StatusWord.stopping, on: names) { try $0.machineStop(args: MachineStopArgs(time: timeout, machines: names)) }
    }

    private func perform(_ word: String?, on names: [String], startFailed: Bool = false, _ call: @escaping @Sendable (ClankerdEngine) throws -> [ClankerdFFI.Operation]) {
        Task {
            for problem in await store.run(word, on: names, call) {
                var failed = PendingError(error: problem.error)
                if startFailed, let name = problem.target {
                    failed.headline = "“\(name)” did not start."
                    failed.logsOf = name
                }
                showError(failed)
            }
        }
    }

    private func renderInspector() {
        guard !inspectorItem.isCollapsed else { return }
        inspector.display(content.selectedMachines)
    }

    private func showError(_ error: PendingError) {
        pendingErrors.append(error)
        presentNextError()
    }

    private func presentNextError() {
        guard let window, window.attachedSheet == nil, !pendingErrors.isEmpty else { return }
        let failed = pendingErrors.removeFirst()
        let alert = AlertBuilder.error(failed.error, headline: failed.headline, logsTitle: failed.logsOf == nil ? nil : MenuCommands.Machine.showLogs.label)
        alert.beginSheetModal(for: window) { [weak self] response in
            // The alert's sheet is still attached while this runs.
            if response == .alertSecondButtonReturn, let name = failed.logsOf { Task { self?.presentLogs(of: name) } }
        }
    }
}

private struct PendingError {
    let error: PlainError
    var headline: String?
    var logsOf: String?
}

/// AppKit leaves the toggle's menu title alone, so it says what the toggle will do.
private final class MainSplitViewController: NSSplitViewController {
    override func validateUserInterfaceItem(_ item: any NSValidatedUserInterfaceItem) -> Bool {
        if item.action == #selector(toggleInspector(_:)), let menuItem = item as? NSMenuItem {
            let command = MenuCommands.View.showInspector
            let isShown = splitViewItems.contains { $0.behavior == .inspector && !$0.isCollapsed }
            menuItem.title = isShown ? command.activeLabel! : command.label
        }
        return super.validateUserInterfaceItem(item)
    }
}
