import AppKit
import ClankerdFFI

final class MainWindowController: NSWindowController, NSToolbarItemValidation, NSMenuItemValidation, NSWindowDelegate, EngineStoreObserver {
    private static let addIdentifier = "toolbar.add"
    private static let shell = "sh"
    let store: EngineStore
    let content: ContentViewController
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
            toolbarFactory?.addLabel = addCommand(for: page).command.label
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
        presentNextError()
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
        let remove = button(machine.remove, "trash", #selector(removeMachine))
        commandsBySelector = [
            #selector(startMachine): machine.start, #selector(stopMachine): machine.stop,
            #selector(stopMachineWithTimeout): machine.stopWithTimeout, #selector(killMachine): machine.kill,
            #selector(showLogs): machine.showLogs, #selector(openShell): machine.shell,
            #selector(runCommandInMachine): machine.runCommand, #selector(editMachine): machine.edit,
            #selector(reimageMachine): machine.reimage, #selector(removeMachine): machine.remove,
        ]
        commandsByToolbarIdentifier = Dictionary(
            uniqueKeysWithValues: [machine.start, machine.stop, machine.shell, machine.kill, machine.remove].map { ($0.toolbarIdentifier, $0) })
        let factory = ToolbarFactory(
            groupLabel: "Machine", center: [start, stop, shell], extras: [kill, remove], centerOnly: [remove.id],
            add: ToolbarAdd(
                id: Self.addIdentifier, label: MenuCommands.File.newMachine.label,
                primary: { [unowned self] in if let action = addCommand(for: store.page).action { _ = perform(action, with: nil) } }, menu: nil),
            validator: self)
        factory.install(on: window, identifier: "main", title: SidebarPage.machines.title, subtitle: "")
        toolbarFactory = factory
    }

    private func eligibleMachines(_ command: MenuCommand) -> [MachineSummaryRecord] {
        command.eligible(from: content.selectedMachines, pending: store.pending, workloadExited: store.workloadExited)
    }

    private func eligibleNames(_ command: MenuCommand) -> [String] {
        eligibleMachines(command).map(\.name)
    }

    private func addCommand(for page: SidebarPage) -> (command: MenuCommand, action: Selector?) {
        switch page {
        case .machines, .running: (MenuCommands.File.newMachine, #selector(newMachine))
        case .volumes: (MenuCommands.File.newVolume, #selector(newVolume))
        case .networks: (MenuCommands.File.newNetwork, #selector(newNetwork))
        case .images: (MenuCommands.File.pullImage, #selector(pullImage))
        case .templates: (MenuCommands.File.newTemplate, nil)
        }
    }

    /// No command runs under a sheet.
    func validateToolbarItem(_ item: NSToolbarItem) -> Bool {
        guard window?.attachedSheet == nil else { return false }
        if item.itemIdentifier.rawValue == Self.addIdentifier { return addCommand(for: store.page).action != nil }
        if item.itemIdentifier.rawValue == MenuCommands.Machine.remove.toolbarIdentifier, store.isRemoving { return false }
        return commandsByToolbarIdentifier[item.itemIdentifier.rawValue].map { !eligibleNames($0).isEmpty } ?? true
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        guard window?.attachedSheet == nil else { return false }
        if item.action == #selector(deleteSelection) { return canDeleteSelection }
        if item.action == #selector(removeMachine), store.isRemoving { return false }
        return item.action.flatMap { commandsBySelector[$0] }.map { !eligibleNames($0).isEmpty } ?? true
    }

    @discardableResult
    func present(_ next: PresentedSheet) -> Bool {
        guard let window, window.attachedSheet == nil else { return false }
        next.onClose = { [weak self, unowned next] in
            if self?.sheet === next { self?.sheet = nil }
        }
        sheet = next
        next.begin(on: window)
        return true
    }

    func reveal(_ key: String, on page: SidebarPage) {
        sidebar.select(page)
        content.reveal(key: key, on: page)
    }

    @objc func newMachine(_ sender: Any?) {
        let form = MachineFormSheet(store: store, spec: Forms.machineCreate, arguments: .create)
        form.onConfirm = { [unowned self, unowned form] settings in
            form.submit(settings, pullsImage: true, work: { await self.store.createMachine(settings.createArgs) }) { [weak self] name in
                self?.reveal(name, on: .machines)
            }
        }
        present(form)
    }

    @objc func editMachine(_ sender: Any?) {
        guard let machine = eligibleMachines(MenuCommands.Machine.edit).first else { return }
        Task {
            do {
                let catalog = try await store.perform { try MachineCreateCatalog.load($0) }
                let form = try MachineFormSheet.editing(machine: machine, catalog: catalog, store: store)
                form.onApply = { [unowned self, unowned form] args in
                    form.run(work: { await self.store.operate { try $0.machineUpdate(args: args) } }) { _ in }
                }
                form.onStop = { [unowned self] in self.stop(MenuCommands.Machine.stop, timeout: nil, on: [machine.name]) }
                form.onReimage = { [unowned self, unowned form] in
                    form.close()
                    Task { self.reimage(machineNamed: machine.name) }
                }
                present(form)
            } catch {
                showError(PendingError(error: PlainError(error)))
            }
        }
    }

    @objc func reimageMachine(_ sender: Any?) {
        guard let machine = eligibleMachines(MenuCommands.Machine.reimage).first else { return }
        reimage(machineNamed: machine.name)
    }

    private func reimage(machineNamed name: String) {
        guard let machine = store.machines(named: [name]).first else { return }
        guard !machine.isRunning else {
            guard let window else { return }
            let alert = AlertBuilder.stopFirst(machine: name, stopTitle: "\(MenuCommands.Machine.stop.label) Machine")
            alert.beginSheetModal(for: window) { [weak self] response in
                if response == .alertSecondButtonReturn { self?.stop(MenuCommands.Machine.stop, timeout: nil, on: [name]) }
            }
            return
        }
        present(ReimageSheet(store: store, machine: machine))
    }

    @objc func runCommand(_ sender: Any?) {
        let form = MachineFormSheet(store: store, spec: Forms.machineRun, arguments: .run)
        form.onConfirm = { [unowned self, unowned form] settings in
            switch settings.runMode {
            case .detached:
                form.submit(settings, pullsImage: true, work: { await self.store.runDetached(settings.createArgs) }) { [weak self] started in
                    self?.reveal(started.name, on: .machines)
                    if let problem = started.startFailure {
                        var failed = PendingError(error: problem)
                        failed.headline = "“\(started.name)” was created but did not start."
                        failed.logsOf = started.name
                        self?.showError(failed)
                    }
                }
            case .terminal:
                let words = Commands.machineRun + settings.commandLine(using: .run)
                form.submit(settings, pullsImage: false, work: { await Terminal.run(words, subject: settings.image) }) { _ in }
            case .foreground:
                form.submit(settings, pullsImage: true, work: { await self.store.runForeground(settings.runArgs) }) { [weak self] handle in
                    self?.presentRun(of: settings, handle)
                }
            }
        }
        present(form)
    }

    private func presentRun(of settings: MachineSettings, _ handle: CommandHandle) {
        let heading = "\(Forms.machineRun.title): \(([settings.image] + settings.cmd).joined(separator: " "))"
        let notes = CommandSheet.Notes(
            whileRunning: "The machine is removed when the command ends; volumes are kept.",
            afterwards: "The machine was removed after the run.")
        presentCommand(CommandSheet(id: Forms.machineRun.id, heading: heading, combined: true, notes: notes, handle: handle), handle)
    }

    @objc func runCommandInMachine(_ sender: Any?) {
        guard let name = eligibleNames(MenuCommands.Machine.runCommand).first else { return }
        let form = MachineExecSheet(machine: name)
        form.onConfirm = { [unowned self, unowned form] args in
            form.submit(work: { await self.store.exec(args) }) { [weak self] result in
                guard let self else { return }
                switch result {
                case .success(let handle):
                    form.close()
                    let sheet = CommandSheet(
                        id: Forms.machineExec.id, heading: "\(Forms.machineExec.title) “\(name)”", combined: false, notes: nil, handle: handle
                    ) { [store] in await store.exec(args) }
                    presentCommand(sheet, handle)
                case .failure(let failure) where failure.kind == ErrorKind.conflict.rawValue:
                    form.close()
                    var failed = PendingError(error: PlainError(kind: failure.kind, detail: failure.message))
                    failed.startOf = name
                    showError(failed)
                case .failure(let failure):
                    form.showError(failure.message)
                }
            }
        }
        present(form)
    }

    private func presentCommand(_ sheet: CommandSheet, _ handle: CommandHandle) {
        if !present(sheet) { handle.cancel() }
    }

    @objc func openShell(_ sender: Any?) {
        guard let name = eligibleNames(MenuCommands.Machine.shell).first else { return }
        Task {
            if case .failure(let failure) = await Terminal.run(Commands.machineExec + ["-it", name, Self.shell], subject: name) {
                showError(PendingError(error: PlainError(kind: "", detail: failure.message)))
            }
        }
    }

    @objc func startMachine(_ sender: Any?) {
        start(eligibleNames(MenuCommands.Machine.start))
    }

    private func start(_ names: [String]) {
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

    private func stop(_ command: MenuCommand, timeout: UInt64?, on names: [String]? = nil) {
        let names = names ?? eligibleNames(command)
        Task {
            let outcomes = await store.run(StatusWord.stopping, on: names) { try $0.machineStop(args: MachineStopArgs(time: timeout, machines: names)) }
            report(outcomes, title: "Stopped \(outcomes.count - outcomes.failures.count) of \(outcomes.count) machines", failuresOnly: true)
        }
    }

    @objc func removeMachine(_ sender: Any?) {
        let machines = eligibleMachines(MenuCommands.Machine.remove)
        guard !machines.isEmpty, window?.attachedSheet == nil, !store.isRemoving else { return }
        let names = machines.map(\.name)
        let running = machines.filter(\.isRunning).map(\.name)
        let force = NSButton(checkboxWithTitle: "\(Arguments.machineRmForce.label): stop running machines first", target: nil, action: nil)
        force.setAccessibilityIdentifier("alert.remove-machine.force")
        var info = "\(names.count == 1 ? "Its root disk is" : "Their root disks are") deleted. Named volumes and host folders are kept."
        if names.count > 1 { info = "\(names.joined(separator: ", ")). \(info)" }
        if !running.isEmpty { info += " \(running.joined(separator: ", ")) \(running.count == 1 ? "is" : "are") running." }
        let alert = AlertBuilder.destructive(
            id: "remove-machine", message: names.count == 1 ? "Remove “\(names[0])”?" : "Remove \(names.count) machines?",
            info: info, confirmTitle: MenuCommands.Machine.remove.label, accessory: running.isEmpty ? nil : force)
        alert.beginSheetModal(for: window!) { [self] response in
            guard response == .alertSecondButtonReturn else { return }
            let forced = force.state == .on
            Task {
                let outcomes = await store.removeMachines(names, force: forced)
                report(outcomes, title: "Removed \(outcomes.count - outcomes.failures.count) of \(outcomes.count) machines", failuresOnly: false, removing: true)
            }
        }
    }

    /// A batch of several targets gets the result sheet; one target's failure is an alert.
    private func report(_ outcomes: [Outcome], title: String, failuresOnly: Bool, removing: Bool = false) {
        guard let window else { return }
        let failures = outcomes.failures
        if outcomes.count > 1, outcomes.allSatisfy({ $0.target != nil }), !(failuresOnly && failures.isEmpty) {
            let results = outcomes.map { BatchResult(target: $0.target!, error: $0.error.map { Self.resultText($0, removing: removing) }) }
            BatchResultSheet.present(on: window, id: "batch-result", title: title, results: results)
            return
        }
        for problem in failures {
            var failed = PendingError(error: problem.error)
            if removing, let target = problem.target {
                failed.headline = "“\(target)” cannot be removed."
                if problem.error.kind == .conflict { failed.info = Self.runningText }
            }
            showError(failed)
        }
    }

    private static let runningText = "Not stopped: it is running. Stop it, or remove with Force."

    private static func resultText(_ error: PlainError, removing: Bool) -> String {
        removing && error.kind == .conflict ? runningText : "\(error.headline). \(error.text)"
    }

    private func perform(_ word: String?, on names: [String], startFailed: Bool = false, _ call: @escaping @Sendable (ClankerdEngine) throws -> [ClankerdFFI.Operation]) {
        Task {
            for problem in await store.run(word, on: names, call).failures {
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
        inspector.display(store.page, keys: content.inspectedKeys)
    }

    func showError(_ error: PendingError) {
        pendingErrors.append(error)
        presentNextError()
    }

    private func presentNextError() {
        guard let window, window.attachedSheet == nil, !pendingErrors.isEmpty else { return }
        let failed = pendingErrors.removeFirst()
        if let name = failed.startOf {
            let alert = AlertBuilder.notRunning(machine: name, startTitle: "\(MenuCommands.Machine.start.label) Machine")
            alert.beginSheetModal(for: window) { [weak self] response in
                if response == .alertFirstButtonReturn { self?.start([name]) }
            }
            return
        }
        let alert = AlertBuilder.error(failed.error, headline: failed.headline, info: failed.info, logsTitle: failed.logsOf == nil ? nil : MenuCommands.Machine.showLogs.label)
        alert.beginSheetModal(for: window) { [weak self] response in
            // The alert's sheet is still attached while this runs.
            if response == .alertSecondButtonReturn, let name = failed.logsOf { Task { self?.presentLogs(of: name) } }
        }
    }
}

struct PendingError {
    let error: PlainError
    var headline: String?
    var info: String?
    var logsOf: String?
    var startOf: String?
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
