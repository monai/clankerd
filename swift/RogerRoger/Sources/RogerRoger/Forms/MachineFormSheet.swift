import AppKit
import ClankerdFFI

@MainActor
final class MachineFormSheet: NSObject, NSComboBoxDelegate, SubmittingSheet {
    /// Called with the form's values once they are valid and the user confirms.
    var onConfirm: (MachineSettings) -> Void = { _ in }
    var onApply: (MachineUpdateArgs) -> Void = { _ in }
    var onStop: () -> Void = {}
    var onReimage: () -> Void = {}
    var onClose: () -> Void = {}
    let id: String
    let window = NSWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
    private enum Mode {
        case create
        case update(machine: String, baseline: UpdatableSettings)
    }

    private let store: EngineStore
    private let form: FormView
    private let arguments: MachineFormArguments
    private let mode: Mode
    private let volumeHint = InfoLine("")
    private let commandProblemLabel = NSTextField.message(color: .systemRed)
    private let banner = NSStackView()
    private let reimageButton = NSButton(title: MenuCommands.Machine.reimage.label, target: nil, action: nil)
    private var catalog: MachineCreateCatalog?
    private var commandProblem: String?
    private var isOpen = false
    private var shownRunning = false

    var isSubmitting: Bool {
        get { form.isBusy }
        set { form.isBusy = newValue }
    }

    private func control<T: NSView>(_ argument: Argument, _ type: T.Type) -> T {
        form.control(argument, as: type)
    }

    /// The image reference as typed or chosen.
    private var imageText: String {
        control(arguments.image, NSComboBox.self).stringValue.trimmingCharacters(in: .whitespaces)
    }

    private var pullPolicy: PullPolicy {
        control(arguments.pull, PullPolicyPopUp.self).policy
    }

    private var isRunning: Bool {
        if case .update(let machine, _) = mode { store.isRunning(machineNamed: machine) } else { false }
    }

    /// The sheet that edits `machine`, which the catalog's networks and volumes serve.
    static func editing(machine: MachineSummaryRecord, catalog: MachineCreateCatalog, store: EngineStore) throws -> MachineFormSheet {
        let baseline = try UpdatableSettings(of: machine, networks: catalog.networks)
        let sheet = MachineFormSheet(
            store: store, spec: Forms.machineUpdate, arguments: .update, mode: .update(machine: machine.name, baseline: baseline), catalog: catalog)
        sheet.showFixedSettings(of: machine)
        try sheet.showUpdatableSettings(baseline, catalog: catalog)
        return sheet
    }

    convenience init(store: EngineStore, spec: FormSpec, arguments: MachineFormArguments) {
        self.init(store: store, spec: spec, arguments: arguments, mode: .create, catalog: nil)
    }

    private init(store: EngineStore, spec: FormSpec, arguments: MachineFormArguments, mode: Mode, catalog: MachineCreateCatalog?) {
        self.store = store
        self.arguments = arguments
        self.mode = mode
        self.catalog = catalog
        id = spec.id
        form = FormView(spec: spec)
        super.init()
        volumeHint.isHidden = true
        form.attach(volumeHint, below: arguments.mount)
        switch mode {
        case .create:
            window.initialFirstResponder = control(arguments.name, NSTextField.self)
            control(arguments.image, NSComboBox.self).delegate = self
            control(arguments.cmd, ImageOverrideField.self).delegate = self
            showImageDefaults()
            commandProblemLabel.isHidden = true
            form.attach(commandProblemLabel, below: arguments.cmd)
        case .update(let machine, _):
            window.initialFirstResponder = control(arguments.cpus, IntegerField.self).field
            setUpBanner(machine)
        }
        control(arguments.cpus, IntegerField.self).maximum = UInt64(UInt32.max)
        window.contentView = form
        window.setContentSize(form.fittingSize)
        window.setAccessibilityIdentifier("sheet.\(spec.id)")

        form.isValid = { [weak self] in
            guard let self else { return false }
            return switch self.mode {
            case .create: self.catalog != nil && self.commandProblem == nil
            case .update(let machine, let baseline): !self.isRunning && MachineUpdate(machine: machine, baseline: baseline, current: self.currentSettings).hasChanges
            }
        }
        form.revalidate()
        form.onEdit = { [weak self] in self?.showVolumeHint() }
        form.onConfirm = { [weak self] in self?.confirm() }
        form.onCancel = { [weak self] in self?.close() }
    }

    func begin(on parent: NSWindow) {
        isOpen = true
        parent.beginSheet(window) { [weak self] _ in
            guard let self else { return }
            isOpen = false
            store.removeObserver(self)
            onClose()
        }
        switch mode {
        case .create: Task { await loadCatalog() }
        case .update:
            store.addObserver(self)
            showRunning()
            showVolumeHint()
        }
    }

    /// Sets the image, as a template does when it fills the form.
    func setImage(_ reference: String) {
        control(arguments.image, NSComboBox.self).stringValue = reference
        imageChanged()
    }

    func controlTextDidChange(_ notification: Notification) {
        if notification.object as? NSView === control(arguments.cmd, ImageOverrideField.self) {
            commandChanged()
        } else {
            imageChanged()
        }
    }

    func comboBoxSelectionDidChange(_ notification: Notification) {
        let combo = control(arguments.image, NSComboBox.self)
        setImage(combo.objectValueOfSelectedItem as? String ?? combo.stringValue)
    }

    private func imageChanged() {
        showImageDefaults()
        form.revalidate()
    }

    private func commandChanged() {
        do {
            _ = try ShellWords.split(control(arguments.cmd, ImageOverrideField.self).stringValue)
            commandProblem = nil
        } catch {
            commandProblem = (error as? ShellWords.Problem)?.message ?? "\(error)"
        }
        commandProblemLabel.stringValue = commandProblem ?? ""
        commandProblemLabel.isHidden = commandProblem == nil
        form.revalidate()
    }

    private func loadCatalog() async {
        do {
            let loaded = try await store.perform { try MachineCreateCatalog.load($0) }
            guard isOpen else { return }
            catalog = loaded
            control(arguments.network, NetworkPopUp.self).show(networks: loaded.networks.map(\.name))
            control(arguments.image, NSComboBox.self).addItems(withObjectValues: loaded.references)
            showImageDefaults()
            showVolumeHint()
            form.revalidate()
        } catch {
            if isOpen { form.showError(store.describe(error)) }
        }
    }

    private func showImageDefaults() {
        let defaults = catalog?.defaults(ofImageNamed: imageText)
        let value = { (text: String?) in text.flatMap { $0.isEmpty ? nil : $0 } ?? "image default" }
        let entry = defaults.map { $0.entrypoint.isEmpty ? "none" : $0.entrypoint.joined(separator: " ") }
        control(arguments.entrypoint, EntrypointField.self).imageValue = entry
        control(arguments.cmd, ImageOverrideField.self).imageValue = value(defaults?.cmd.joined(separator: " "))
        control(arguments.user, ImageOverrideField.self).imageValue = value(defaults?.user)
        control(arguments.workdir, ImageOverrideField.self).imageValue = value(defaults?.workdir)
        control(arguments.stopSignal, ImageOverrideField.self).imageValue = value(defaults?.stopSignal)
    }

    private func showVolumeHint() {
        let missing = catalog?.missingVolumes(in: control(arguments.mount, MountList.self).mounts) ?? []
        volumeHint.isHidden = missing.isEmpty
        let size = Format.bytes(Constants.defaultVolumeSize)
        let names = missing.joined(separator: ", ")
        let creation = missing.count == 1 ? "does not exist yet: it is created with \(size)." : "do not exist yet: each is created with \(size)."
        volumeHint.label.stringValue = "\(names) \(creation) For another size, create the volume first."
    }

    private func confirm() {
        guard !isSubmitting, catalog != nil else { return }
        switch mode {
        case .create:
            if let settings = makeSettings() { onConfirm(settings) }
        case .update(let machine, let baseline):
            onApply(MachineUpdate(machine: machine, baseline: baseline, current: currentSettings).args)
        }
    }

    func submit<T>(_ settings: MachineSettings, pullsImage: Bool, work: @escaping () async -> Result<T, Failure>, then: @escaping (T) -> Void) {
        run(pulling: pullsImage ? (settings.image, settings.pull) : nil, work: work, then: then)
    }

    /// Runs `work` with the form busy, behind the pull progress when it pulls `image` first.
    func run<T>(pulling image: (reference: String, policy: PullPolicy)? = nil, work: @escaping () async -> Result<T, Failure>, then: @escaping (T) -> Void) {
        let pulls = image.map { catalog?.willPull(image: $0.reference, policy: $0.policy) == true } == true
        runWork(
            progress: pulls ? ("Pulling image…", "The image is pulled first. The pull cannot be cancelled.") : nil, work: work, then: then)
    }

    func showFailure(_ text: String?) {
        form.showError(text)
    }

    private func isOn(_ argument: Argument) -> Bool {
        control(argument, NSButton.self).state == .on
    }

    /// Ends the sheet; `begin`'s completion handler releases it.
    func close() {
        window.sheetParent?.endSheet(window)
    }

    private var currentSettings: UpdatableSettings {
        UpdatableSettings(
            cpus: cpuCount, memory: control(arguments.memory, ByteSizeField.self).state.value, pull: pullPolicy,
            network: control(arguments.network, NetworkPopUp.self).selectedName,
            mounts: control(arguments.mount, MountList.self).mounts,
            sockets: control(arguments.socket, SocketBindingList.self).rows.map { SocketBinding(host: $0.0, guest: $0.1) })
    }

    /// The CPUs field's count; its maximum keeps it within `UInt32`.
    private var cpuCount: UInt32? {
        control(arguments.cpus, IntegerField.self).state.value.map { UInt32($0) }
    }

    private func setUpBanner(_ machine: String) {
        let label = NSTextField.message("“\(machine)” is running. Stop it to edit.", color: .labelColor)
        label.setAccessibilityIdentifier("sheet.\(id).note")
        let stop = NSButton(title: MenuCommands.Machine.stop.label, target: self, action: #selector(stopClicked))
        stop.setAccessibilityIdentifier("sheet.\(id).stop")
        banner.addArrangedSubview(label)
        banner.addArrangedSubview(stop)
        banner.alignment = .firstBaseline
        banner.spacing = 10
        form.insertNote(banner)
        reimageButton.target = self
        reimageButton.action = #selector(reimageClicked)
        reimageButton.setAccessibilityIdentifier("sheet.\(id).reimage")
    }

    @objc private func stopClicked() { onStop() }
    @objc private func reimageClicked() { onReimage() }

    /// Follows the machine's current status: a running machine can't be edited.
    private func showRunning() {
        let running = isRunning
        form.isEditable = !running
        banner.isHidden = !running
        reimageButton.isEnabled = !running
        shownRunning = running
        window.setContentSize(form.fittingSize)
        form.revalidate()
    }

    /// Shows the settings fixed at creation as they are now, resolved.
    private func showFixedSettings(of machine: MachineSummaryRecord) {
        let config = machine.config
        let show = { (argument: Argument, text: String) in self.control(argument, FixedValue.self).text = text }
        form.setTitle("\(form.titleText) “\(machine.name)”")
        show(arguments.name, machine.name)
        show(arguments.image, config.image)
        show(arguments.cmd, config.cmd.joined(separator: " "))
        show(arguments.env, config.env.joined(separator: ", "))
        show(arguments.user, config.user)
        show(arguments.workdir, config.workingDir)
        show(arguments.entrypoint, config.entrypoint.isEmpty ? "none" : config.entrypoint.joined(separator: " "))
        show(arguments.stopSignal, config.stopSignal)
        control(arguments.tty, FixedValue.self).checkbox.state = config.tty ? .on : .off
        control(arguments.interactive, FixedValue.self).checkbox.state = config.openStdin ? .on : .off
        control(arguments.image, FixedValue.self).replaceNote(with: reimageButton)
    }

    private func showUpdatableSettings(_ settings: UpdatableSettings, catalog: MachineCreateCatalog) throws {
        let cpus = control(arguments.cpus, IntegerField.self)
        let memory = control(arguments.memory, ByteSizeField.self)
        let create = MachineFormArguments.create
        cpus.field.placeholderString = Forms.machineCreate.defaultValue(of: create.cpus)
        memory.field.placeholderString = FormControls.bytesPlaceholder(Forms.machineCreate.defaultValue(of: create.memory))
        cpus.setText(settings.cpus.map(String.init) ?? "")
        memory.setText(settings.memory.map(ByteSize.text) ?? "")
        if settings.cpus != nil { cpus.emptyMessage = "CPUs can't be cleared. Enter a count." }
        if settings.memory != nil { memory.emptyMessage = "Memory can't be cleared. Enter a size." }
        let known = catalog.networks.map(\.name)
        let network = control(arguments.network, NetworkPopUp.self)
        network.show(networks: known, unresolved: known.contains(settings.network) || settings.network == NetworkPopUp.none ? nil : settings.network)
        try network.select(named: settings.network)
        try control(arguments.pull, PullPolicyPopUp.self).select(settings.pull)
        control(arguments.mount, MountList.self).load(settings.mounts)
        control(arguments.socket, SocketBindingList.self).load(settings.sockets.map { ($0.host, $0.guest) })
        form.attach(NSTextField.message("CPUs above 255 are capped by clankerd."), below: arguments.cpus)
        form.attach(NSTextField.message("clankerd does not publish ports. Reach a running machine at its own address."), below: arguments.network)
    }

    private func makeSettings() -> MachineSettings? {
        let text = { (argument: Argument) -> String? in
            let value = self.control(argument, NSTextField.self).stringValue.trimmingCharacters(in: .whitespaces)
            return value.isEmpty ? nil : value
        }
        let entry: String? =
            switch control(arguments.entrypoint, EntrypointField.self).choice {
            case .imageDefault: nil
            case .custom(let command): command
            case .none: ""
            }
        guard let cmd = try? ShellWords.split(text(arguments.cmd) ?? "") else { return nil }
        let mode = arguments.detach.map { control($0, RunModeControl.self).mode }
        return MachineSettings(
            detach: mode == .detached,
            name: text(arguments.name),
            env: control(arguments.env, KeyValueTable.self).specs,
            user: text(arguments.user), workdir: text(arguments.workdir), entrypoint: entry,
            interactive: mode.map { $0 == .terminal } ?? isOn(arguments.interactive),
            tty: mode.map { $0 == .terminal } ?? isOn(arguments.tty),
            stopSignal: text(arguments.stopSignal),
            network: control(arguments.network, NetworkPopUp.self).selectedNetwork,
            cpus: cpuCount,
            memory: control(arguments.memory, ByteSizeField.self).state.value, pull: pullPolicy,
            mount: control(arguments.mount, MountList.self).mounts.map(\.spec),
            socket: control(arguments.socket, SocketBindingList.self).specs,
            image: imageText, cmd: cmd)
    }
}

extension MachineFormSheet: EngineStoreObserver {
    func storeDidChange(_ store: EngineStore) {
        if isOpen, isRunning != shownRunning { showRunning() }
    }
}
