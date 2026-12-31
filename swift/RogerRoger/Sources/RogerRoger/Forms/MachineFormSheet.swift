import AppKit
import ClankerdFFI

@MainActor
final class MachineFormSheet: NSObject, NSComboBoxDelegate, SubmittingSheet {
    /// Called with the form's values once they are valid and the user confirms.
    var onConfirm: (MachineSettings) -> Void = { _ in }
    var onApply: (MachineUpdateArgs) -> Void = { _ in }
    var onSave: (MachineTemplate) -> Void = { _ in }
    var onStop: () -> Void = {}
    var onReimage: () -> Void = {}
    var onClose: () -> Void = {}
    let id: String
    let window = NSWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
    private enum Mode {
        case create
        case update(machine: String, baseline: UpdatableSettings)
        /// Edits a template, or makes a new one when `replacing` is nil.
        case template(replacing: String?)

        var isTemplate: Bool { if case .template = self { true } else { false } }
    }

    private let store: EngineStore
    private let form: FormView
    private let arguments: MachineFormArguments
    private let mode: Mode
    private let volumeHint = InfoLine("")
    private let networkHint = InfoLine("")
    private let volumeWarning = NSTextField.message(color: .systemOrange)
    private let nameWarning = NSTextField.message(color: .systemOrange)
    private let source: MachineTemplate?
    private let templateName = NSTextField()
    private let pattern = NSTextField()
    private let startBox = NSButton(checkboxWithTitle: "Start after creating", target: nil, action: nil)
    private var networkFields: TemplateNetworkFields?
    /// The network the filled-in template names, which may not exist yet.
    private var savedNetwork: String?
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
            store: store, spec: Forms.machineUpdate, arguments: .update, mode: .update(machine: machine.name, baseline: baseline), catalog: catalog, source: nil)
        sheet.showFixedSettings(of: machine)
        try sheet.showUpdatableSettings(baseline, catalog: catalog)
        return sheet
    }

    /// The New Machine sheet filled from `template`, named `name`; a `nameProblem` shows on the sheet.
    static func creating(from template: MachineTemplate, name: String, nameProblem: String?, store: EngineStore) throws -> MachineFormSheet {
        let sheet = MachineFormSheet(
            store: store, spec: Forms.machineCreate, arguments: .create, mode: .create, catalog: nil, source: template, contentSize: templateSize)
        try sheet.fill(template)
        sheet.control(sheet.arguments.name, NSTextField.self).stringValue = name
        sheet.startBox.state = template.startAfterCreating ? .on : .off
        sheet.showFailure(nameProblem)
        let note = NSTextField.message("From template “\(template.name)”. Change anything, then \(Forms.machineCreate.confirm).", color: .labelColor)
        note.setAccessibilityIdentifier("sheet.\(sheet.id).note")
        sheet.form.insertNote(note)
        return sheet
    }

    /// The template editor: the New Machine sheet with a template name, a name pattern and the network's settings.
    static func editing(template: MachineTemplate?, store: EngineStore) throws -> MachineFormSheet {
        let create = Forms.machineCreate
        let spec = FormSpec(
            id: "template.edit", title: template.map { "Edit Template “\($0.name)”" } ?? "New Template", confirm: "Save", tabs: create.tabs,
            fields: create.fields)
        let sheet = MachineFormSheet(
            store: store, spec: spec, arguments: .create, mode: .template(replacing: template?.name), catalog: nil, source: nil,
            contentSize: templateSize)
        if let template {
            try sheet.fill(template)
            sheet.templateName.stringValue = template.name
            sheet.pattern.stringValue = template.pattern
            sheet.startBox.state = template.startAfterCreating ? .on : .off
            sheet.networkFields?.settings = template.networkSettings
        }
        sheet.form.revalidate()
        return sheet
    }

    private static let templateSize = NSSize(width: 680, height: 500)

    convenience init(store: EngineStore, spec: FormSpec, arguments: MachineFormArguments) {
        self.init(store: store, spec: spec, arguments: arguments, mode: .create, catalog: nil, source: nil)
    }

    private init(
        store: EngineStore, spec: FormSpec, arguments: MachineFormArguments, mode: Mode, catalog: MachineCreateCatalog?, source: MachineTemplate?,
        contentSize: NSSize = NSSize(width: 680, height: 440)
    ) {
        self.store = store
        self.arguments = arguments
        self.mode = mode
        self.catalog = catalog
        self.source = source
        id = spec.id
        form = FormView(spec: spec, contentSize: contentSize)
        super.init()
        volumeHint.isHidden = true
        networkHint.isHidden = true
        volumeWarning.isHidden = true
        nameWarning.isHidden = true
        control(arguments.memory, ByteSizeField.self).floor = (Constants.minMemory, Texts.memoryRaised.replacingOccurrences(of: "{size}", with: Format.bytes(Constants.minMemory)))
        form.attach(volumeHint, below: arguments.mount)
        form.attach(volumeWarning, below: arguments.mount)
        form.attach(networkHint, below: arguments.network)
        switch mode {
        case .create, .template:
            window.initialFirstResponder = control(arguments.name, NSTextField.self)
            form.attach(nameWarning, below: arguments.name)
            control(arguments.image, NSComboBox.self).delegate = self
            control(arguments.cmd, ImageOverrideField.self).delegate = self
            showImageDefaults()
            commandProblemLabel.isHidden = true
            form.attach(commandProblemLabel, below: arguments.cmd)
            if arguments.detach == nil { setUpStartBox() }
            if source != nil || mode.isTemplate { setUpTemplateControls() }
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
            case .template:
                self.catalog != nil && self.commandProblem == nil && !self.templateText.isEmpty && !self.patternText.isEmpty
                    && (!self.createsNetwork || self.networkFields!.isValid)
            case .update(let machine, let baseline): !self.isRunning && MachineUpdate(machine: machine, baseline: baseline, current: self.currentSettings).hasChanges
            }
        }
        form.revalidate()
        form.onEdit = { [weak self] in self?.showHints() }
        form.onConfirm = { [weak self] in self?.confirm() }
        form.onCancel = { [weak self] in self?.close() }
    }

    private var templateText: String { templateName.stringValue.trimmingCharacters(in: .whitespaces) }
    private var patternText: String { pattern.stringValue.trimmingCharacters(in: .whitespaces) }

    private func setUpStartBox() {
        startBox.setAccessibilityIdentifier(mode.isTemplate ? "template.edit.start" : "machine.create.start")
        form.addRow(startBox, label: "", id: startBox.accessibilityIdentifier(), above: false, argument: arguments.workdir)
    }

    private func setUpTemplateControls() {
        guard mode.isTemplate else { return }
        for (field, label, id) in [(templateName, "Template name", "template.edit.name"), (pattern, "Name pattern", "template.edit.pattern")] {
            field.widthAnchor.constraint(equalToConstant: 240).isActive = true
            field.delegate = self
            field.setAccessibilityIdentifier(id)
            field.setAccessibilityLabel(label)
            form.addRow(field, label: label, id: id, above: true, argument: arguments.name)
        }
        pattern.placeholderString = "sandbox-\(NamePattern.token)"
        form.setHidden(arguments.name, true)
        window.initialFirstResponder = templateName
        control(arguments.mount, MountList.self).showsSize = true
        let modes = Forms.networkCreate.fields.first { $0.argument.id == Arguments.networkCreateMode.id }!.choices
        let fields = TemplateNetworkFields(modeChoices: modes)
        fields.onChange = { [weak self] in self?.networkEdited() }
        form.attach(fields, below: arguments.network)
        networkFields = fields
    }

    /// Whether the editor's network is one that doesn't exist yet, so its settings matter.
    private var createsNetwork: Bool {
        guard let catalog, let name = control(arguments.network, NetworkPopUp.self).selectedNetwork else { return false }
        return name != NetworkPopUp.none && !catalog.networks.contains { $0.name == name }
    }

    private func networkEdited() {
        guard let catalog, let fields = networkFields else { return }
        let name = fields.newName.stringValue.trimmingCharacters(in: .whitespaces)
        let network = control(arguments.network, NetworkPopUp.self)
        network.show(networks: catalog.networks.map(\.name), new: name.isEmpty ? nil : name)
        do {
            if !name.isEmpty { try network.select(named: name) }
        } catch {
            form.showError(store.describe(error))
        }
        form.revalidate()
    }

    private func fill(_ template: MachineTemplate) throws {
        setImage(template.image)
        control(arguments.cmd, ImageOverrideField.self).stringValue = ShellWords.join(template.cmd)
        commandChanged()
        control(arguments.entrypoint, EntrypointField.self).choice =
            switch template.entrypoint {
            case nil: .imageDefault
            case "": EntrypointChoice.none
            case let command?: .custom(command)
            }
        control(arguments.cpus, IntegerField.self).setText(template.cpus.map(String.init) ?? "")
        control(arguments.memory, ByteSizeField.self).setText(template.memory.map(ByteSize.text) ?? "")
        control(arguments.env, KeyValueTable.self).load(
            template.env.map { entry in
                let parts = entry.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
                return (String(parts[0]), parts.count > 1 ? String(parts[1]) : "")
            })
        control(arguments.user, NSTextField.self).stringValue = template.user ?? ""
        control(arguments.workdir, NSTextField.self).stringValue = template.workdir ?? ""
        control(arguments.stopSignal, NSTextField.self).stringValue = template.stopSignal ?? ""
        control(arguments.tty, NSButton.self).state = template.tty ? .on : .off
        control(arguments.interactive, NSButton.self).state = template.interactive ? .on : .off
        guard let policy = PullPolicy(contractValue: template.pull) else {
            throw Failure(message: "The template “\(template.name)” has an unknown pull policy, “\(template.pull)”.")
        }
        try control(arguments.pull, PullPolicyPopUp.self).select(policy)
        control(arguments.mount, MountList.self).load(template.mounts.map(Mount.init))
        control(arguments.socket, SocketBindingList.self).load(template.sockets.map { ($0.host, $0.guest) })
        savedNetwork = template.network
    }

    private func makeTemplate() -> MachineTemplate? {
        guard let settings = makeSettings(), let fields = networkFields else { return nil }
        return MachineTemplate(
            name: templateText, pattern: patternText, startAfterCreating: startsAfterCreating, image: settings.image, cmd: settings.cmd,
            entrypoint: settings.entrypoint, env: settings.env, user: settings.user, workdir: settings.workdir, tty: settings.tty,
            interactive: settings.interactive, stopSignal: settings.stopSignal, cpus: settings.cpus, memory: settings.memory,
            pull: settings.pull.contractValue, network: settings.network, networkSettings: fields.isValid ? fields.settings : TemplateNetwork(), mounts: mounts.map(TemplateMount.init),
            sockets: control(arguments.socket, SocketBindingList.self).rows.map { SocketBinding(host: $0.0, guest: $0.1) })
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
        case .create, .template: Task { await loadCatalog() }
        case .update:
            store.addObserver(self)
            showRunning()
            showHints()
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
            let isFirstLoad = catalog == nil
            catalog = loaded
            let network = control(arguments.network, NetworkPopUp.self)
            let names = loaded.networks.map(\.name)
            if isFirstLoad, let name = savedNetwork, name != NetworkPopUp.none, !names.contains(name) { networkFields?.newName.stringValue = name }
            network.show(networks: names, new: savedNetwork)
            if isFirstLoad, let name = savedNetwork { try network.select(named: name) }
            if case .update = mode {} else {
                let images = control(arguments.image, NSComboBox.self)
                images.removeAllItems()
                images.addItems(withObjectValues: loaded.references)
                showImageDefaults()
            }
            showHints()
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

    private var mounts: [Mount] {
        control(arguments.mount, MountList.self).mounts
    }

    var creations: [PlannedCreation] {
        guard let catalog, let source else { return [] }
        return PlannedCreation.missing(
            network: control(arguments.network, NetworkPopUp.self).selectedNetwork, settings: source.networkSettings, mounts: mounts,
            networks: catalog.networks.map(\.name), volumes: catalog.volumes)
    }

    var startsAfterCreating: Bool { startBox.state == .on }

    private func showHints() {
        showVolumeHint()
        showNameWarning()
        networkFields?.isHidden = control(arguments.network, NetworkPopUp.self).selectedNetwork == NetworkPopUp.none
        guard source != nil, case .create = mode else { return }
        let network = creations.compactMap { if case .network(let name, let settings) = $0 { (name, settings) } else { nil } }.first
        networkHint.isHidden = network == nil
        if let network { networkHint.label.stringValue = "\"\(network.0)\" doesn't exist. It will be created as \(network.1.description)." }
        let busy = Set(mounts.filter { $0.kind == .volume }.map(\.source)).sorted().compactMap { volume -> String? in
            let users = store.machines.filter { $0.isRunning && $0.uses(volume: volume) }.map(\.name)
            return users.isEmpty ? nil : "⚠ \"\(volume)\" is in use by \(users.joined(separator: ", ")) (running). Only one machine can run with a volume."
        }
        volumeWarning.isHidden = busy.isEmpty
        volumeWarning.stringValue = busy.joined(separator: "\n")
    }

    /// The overlay's wording for a name another machine already has, shown while the user types.
    private func showNameWarning() {
        guard case .create = mode, let live = DiagnosticTexts.all.first(where: { $0.argument.id == arguments.name.id })?.live else { return }
        let name = control(arguments.name, NSTextField.self).stringValue.trimmingCharacters(in: .whitespaces)
        let taken = store.machines.contains { $0.name == name }
        nameWarning.isHidden = !taken
        nameWarning.stringValue = live.replacingOccurrences(of: "{value}", with: name)
    }

    private func showVolumeHint() {
        if mode.isTemplate { return }
        if source != nil {
            let lines = creations.compactMap { step -> String? in
                if case .volume(let name, let size) = step { "\"\(name)\" doesn't exist. It will be created with \(Format.bytes(size))." } else { nil }
            }
            volumeHint.isHidden = lines.isEmpty
            volumeHint.label.stringValue = lines.joined(separator: "\n")
            return
        }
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
        case .template:
            if let template = makeTemplate() { onSave(template) }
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
            progress: pulls ? ("Pulling image…", "The image is pulled first. The pull cannot be cancelled.") : nil,
            work: { [weak self] in
                let result = await work()
                if case .failure = result { await self?.loadCatalog() }
                return result
            }, then: then)
    }

    func showFailure(_ text: String?) {
        form.showError(text)
    }

    /// Words a failure with the overlay's text for the input it names, and selects that mount row; any other failure reads in plain words.
    func show(_ failure: Failure) {
        for rule in DiagnosticTexts.all where rule.kind == failure.kind {
            guard let value = values(of: rule.argument).first(where: { !$0.isEmpty && failure.message.contains($0) }) else { continue }
            showFailure(rule.text.replacingOccurrences(of: "{value}", with: value))
            if rule.argument.id == arguments.mount.id { control(arguments.mount, MountList.self).selectBind(of: value) }
            return
        }
        showFailure(failure.plain)
    }

    /// What the form holds for `argument`, as the engine's messages quote it; nothing for another form's argument.
    private func values(of argument: Argument) -> [String] {
        if case .update = mode { return [] }
        switch argument.id {
        case arguments.name.id: return [control(arguments.name, NSTextField.self).stringValue.trimmingCharacters(in: .whitespaces)]
        case arguments.mount.id: return mounts.filter { $0.kind == .bind }.map(\.source)
        default: return []
        }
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
