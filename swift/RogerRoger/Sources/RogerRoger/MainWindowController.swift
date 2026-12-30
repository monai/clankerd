import AppKit
import ClankerdFFI

final class MainWindowController: NSWindowController, NSToolbarItemValidation, NSMenuItemValidation {
    private let store: EngineStore
    private let content: ContentViewController
    private let splitViewController = NSSplitViewController()
    private var toolbarFactory: ToolbarFactory?
    private var commandsBySelector: [Selector: MenuCommand] = [:]
    private var commandsByToolbarIdentifier: [String: MenuCommand] = [:]

    init(store: EngineStore) {
        self.store = store
        content = ContentViewController(store: store)
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 960, height: 600),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        super.init(window: window)

        let sidebar = SidebarViewController()
        sidebar.onSelect = { [unowned self] page in
            content.show(page)
            window.title = page.title
        }
        let sidebarItem = NSSplitViewItem(sidebarWithViewController: sidebar)
        sidebarItem.minimumThickness = 180
        splitViewController.addSplitViewItem(sidebarItem)
        splitViewController.addSplitViewItem(NSSplitViewItem(contentListWithViewController: content))
        window.contentViewController = splitViewController
        window.setContentSize(NSSize(width: 960, height: 600))
        window.center()

        installToolbar(on: window)
        content.onSelectionChange = { window.toolbar?.validateVisibleItems() }
        store.onChange = { [unowned self] in
            content.render()
            switch store.page {
            case .machines, .running: window.subtitle = "\(store.machines.filter { $0.state.status == "running" }.count) running"
            default: window.subtitle = ""
            }
        }
        store.onError = { [unowned self] message in showError(message) }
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
        let shell = button(machine.openShell, "terminal", nil)
        let kill = button(machine.kill, "xmark.octagon", #selector(killMachine))
        commandsBySelector = [
            #selector(startMachine): machine.start, #selector(stopMachine): machine.stop,
            #selector(stopMachineWithTimeout): machine.stopWithTimeout, #selector(killMachine): machine.kill,
        ]
        commandsByToolbarIdentifier = Dictionary(
            uniqueKeysWithValues: [machine.start, machine.stop, machine.openShell, machine.kill].map { ($0.toolbarIdentifier, $0) })
        let factory = ToolbarFactory(
            groupLabel: "Machine", center: [start, stop, shell], extras: [kill],
            add: ToolbarAdd(id: "toolbar.add", label: MenuCommands.File.newMachine.label, primary: {}, menu: nil),
            validator: self)
        factory.install(on: window, identifier: "main", title: SidebarPage.machines.title, subtitle: "")
        toolbarFactory = factory
    }

    private func eligibleNames(_ command: MenuCommand) -> [String] {
        command.eligible(from: content.selectedMachines).map(\.name)
    }

    func validateToolbarItem(_ item: NSToolbarItem) -> Bool {
        commandsByToolbarIdentifier[item.itemIdentifier.rawValue].map { !eligibleNames($0).isEmpty } ?? true
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        item.action.flatMap { commandsBySelector[$0] }.map { !eligibleNames($0).isEmpty } ?? true
    }

    @objc func startMachine(_ sender: Any?) {
        let names = eligibleNames(MenuCommands.Machine.start)
        store.run(StatusWord.starting, on: names) { try $0.machineStart(args: MachineStartArgs(machines: names)) }
    }

    @objc func stopMachine(_ sender: Any?) {
        stop(MenuCommands.Machine.stop, timeout: nil)
    }

    @objc func stopMachineWithTimeout(_ sender: Any?) {
        let field = NSTextField(string: "10")
        field.formatter = {
            let formatter = NumberFormatter()
            formatter.allowsFloats = false
            formatter.minimum = 0
            return formatter
        }()
        field.frame.size = NSSize(width: 120, height: 22)
        field.setAccessibilityIdentifier(Arguments.machineStopTime.id)
        field.setAccessibilityLabel(Arguments.machineStopTime.label)
        let alert = NSAlert()
        alert.messageText = Arguments.machineStopTime.label
        alert.accessoryView = field
        alert.window.setAccessibilityIdentifier("alert.stop-timeout")
        alert.addButton(withTitle: MenuCommands.Machine.stop.label).setAccessibilityIdentifier("alert.stop-timeout.confirm")
        alert.addButton(withTitle: "Cancel").setAccessibilityIdentifier("alert.stop-timeout.cancel")
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window!) { [unowned self] response in
            if response == .alertFirstButtonReturn {
                stop(MenuCommands.Machine.stopWithTimeout, timeout: UInt64(field.integerValue))
            }
        }
    }

    @objc func killMachine(_ sender: Any?) {
        let names = eligibleNames(MenuCommands.Machine.kill)
        store.run(nil, on: names) { try $0.machineKill(args: MachineKillArgs(machines: names)) }
    }

    @objc func reload(_ sender: Any?) {
        Task { await store.refresh() }
    }

    private func stop(_ command: MenuCommand, timeout: UInt64?) {
        let names = eligibleNames(command)
        store.run(StatusWord.stopping, on: names) { try $0.machineStop(args: MachineStopArgs(time: timeout, machines: names)) }
    }

    private func showError(_ message: String) {
        guard let window, window.attachedSheet == nil else { return }
        AlertBuilder.error(message: message).beginSheetModal(for: window)
    }
}
