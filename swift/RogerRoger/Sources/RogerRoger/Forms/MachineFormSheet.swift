import AppKit
import ClankerdFFI

@MainActor
final class MachineFormSheet: NSObject, NSComboBoxDelegate, PresentedSheet {
    /// Called with the form's values once they are valid and the user confirms.
    var onConfirm: (MachineSettings) -> Void = { _ in }
    /// Called with what changed once an edit is valid and the user applies it.
    var onApply: (MachineUpdateArgs) -> Void = { _ in }
    var onClose: () -> Void = {}
    private let store: EngineStore
    private let form: FormView
    private let arguments: MachineFormArguments
    private let id: String
    /// The machine being edited; nil when the sheet creates one.
    private let machine: MachineSummaryRecord?
    private var baseline: UpdateBaseline?
    private let window = NSWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
    private let volumeHint = InfoLine("")
    private let commandProblemLabel = NSTextField.message(color: .systemRed)
    private var catalog: MachineCreateCatalog?
    private var commandProblem: String?
    private var isOpen = false
    private var isSubmitting = false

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

    init(store: EngineStore, spec: FormSpec, arguments: MachineFormArguments, editing machine: MachineSummaryRecord? = nil) {
        self.store = store
        self.arguments = arguments
        self.machine = machine
        id = spec.id
        form = FormView(spec: spec)
        super.init()
        volumeHint.isHidden = true
        form.attach(volumeHint, below: arguments.mount)
        if let machine {
            showFixedSettings(of: machine)
            window.initialFirstResponder = control(arguments.cpus, IntegerField.self).field
        } else {
            window.initialFirstResponder = control(arguments.name, NSTextField.self)
            control(arguments.image, NSComboBox.self).delegate = self
            control(arguments.cmd, ImageOverrideField.self).delegate = self
            showImageDefaults()
            commandProblemLabel.isHidden = true
            form.attach(commandProblemLabel, below: arguments.cmd)
        }
        window.contentView = form
        window.setContentSize(form.fittingSize)
        window.setAccessibilityIdentifier("sheet.\(spec.id)")

        form.isValid = { [weak self] in
            guard let self else { return false }
            return machine == nil ? catalog != nil && commandProblem == nil : catalog != nil && !isRunning && hasChanges
        }
        form.revalidate()
        form.onEdit = { [weak self] in self?.showVolumeHint() }
        form.onConfirm = { [weak self] in self?.confirm() }
        form.onCancel = { [weak self] in self?.close() }
    }

    func begin(on parent: NSWindow) {
        isOpen = true
        parent.beginSheet(window) { [weak self] _ in
            self?.isOpen = false
            self?.onClose()
        }
        Task { await loadCatalog() }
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
            if let machine {
                showUpdatableSettings(of: machine, catalog: loaded)
            } else {
                control(arguments.image, NSComboBox.self).addItems(withObjectValues: loaded.references)
                showImageDefaults()
            }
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
        if machine != nil {
            onApply(updateArgs)
        } else if let settings = makeSettings() {
            onConfirm(settings)
        }
    }

    func submit<T>(_ settings: MachineSettings, pullsImage: Bool, work: @escaping () async -> Result<T, Failure>, then: @escaping (T) -> Void) {
        run(pulling: pullsImage ? (settings.image, settings.pull) : nil, work: work, then: then)
    }

    /// Runs `work` with the form busy, behind the pull progress when it pulls `image` first. A failure stays on the
    /// form; a success closes it and calls `then`.
    func run<T>(pulling image: (reference: String, policy: PullPolicy)? = nil, work: @escaping () async -> Result<T, Failure>, then: @escaping (T) -> Void) {
        guard !isSubmitting else { return }
        isSubmitting = true
        form.isBusy = true
        form.showError(nil)
        let hideProgress: (@escaping () -> Void) -> Void =
            image.map { catalog?.willPull(image: $0.reference, policy: $0.policy) == true } == true
            ? ProgressSheet.present(
                on: window, id: "\(id).pull", title: "Pulling image…",
                note: "The image is pulled first. The pull cannot be cancelled.")
            : { $0() }
        Task { [weak self] in
            let result = await work()
            hideProgress {
                guard let sheet = self else { return }
                sheet.isSubmitting = false
                sheet.form.isBusy = false
                switch result {
                case .failure(let failure): sheet.form.showError(sheet.machine == nil ? failure.message : failure.plain)
                case .success(let value):
                    sheet.close()
                    then(value)
                }
            }
        }
    }

    private func isOn(_ argument: Argument) -> Bool {
        control(argument, NSButton.self).state == .on
    }

    /// Ends the sheet; `begin`'s completion handler releases it.
    func close() {
        window.sheetParent?.endSheet(window)
    }

    private var isRunning: Bool {
        machine?.state.status == "running"
    }

    /// What Apply sends: only the settings that differ from the machine's.
    private var updateArgs: MachineUpdateArgs {
        guard let machine, let baseline else { return MachineUpdateArgs(network: nil, cpus: nil, memory: nil, pull: nil, mountAdd: [], mountRemove: [], socketAdd: [], socketRemove: [], machines: []) }
        let changed = { (now: UInt64?, was: UInt64?) in now != was ? now : nil }
        let cpus = control(arguments.cpus, IntegerField.self).state.value
        let memory: UInt64? = if case .valid(let bytes) = control(arguments.memory, ByteSizeField.self).state { bytes } else { nil }
        let network = control(arguments.network, NetworkPopUp.self).selectedName
        let pull = pullPolicy
        let mounts = control(arguments.mount, MountList.self).mounts
        let sockets = control(arguments.socket, SocketBindingList.self).rows.map { SocketBinding(host: $0.0, guest: $0.1) }
        return MachineUpdateArgs(
            network: network == baseline.network ? nil : network,
            cpus: changed(cpus, baseline.cpus).map { UInt32(clamping: $0) },
            memory: changed(memory, baseline.memory),
            pull: pull == baseline.pull ? nil : pull,
            mountAdd: mounts.filter { !baseline.mounts.contains($0) }.map(\.spec),
            mountRemove: baseline.mounts.filter { !mounts.contains($0) }.map(\.target),
            socketAdd: sockets.filter { !baseline.sockets.contains($0) }.map(\.spec),
            socketRemove: baseline.sockets.filter { !sockets.contains($0) }.map(\.guest),
            machines: [machine.name])
    }

    private var hasChanges: Bool {
        let args = updateArgs
        return args.network != nil || args.cpus != nil || args.memory != nil || args.pull != nil
            || !(args.mountAdd + args.mountRemove + args.socketAdd + args.socketRemove).isEmpty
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
        if isRunning {
            let note = NSTextField.message("“\(machine.name)” is running. Stop it to edit.", color: .labelColor)
            note.setAccessibilityIdentifier("sheet.\(id).note")
            form.insertNote(note)
        }
    }

    /// Fills the updatable settings from the machine and remembers them to find what the user changes.
    private func showUpdatableSettings(of machine: MachineSummaryRecord, catalog: MachineCreateCatalog) {
        let host = machine.hostConfig
        let network = host.virtualNetwork.map { catalog.networkName(id: $0) ?? $0 } ?? NetworkPopUp.none
        let mounts = host.mounts.map(Mount.init)
        let sockets = host.socketBindings.map { SocketBinding(host: $0.hostPath, guest: $0.guestPath) }
        baseline = UpdateBaseline(
            cpus: host.cpus.map(UInt64.init), memory: host.memory, pull: PullPolicy(contractValue: host.pullPolicy) ?? .missing,
            network: network, mounts: mounts, sockets: sockets)
        control(arguments.cpus, IntegerField.self).setText(host.cpus.map(String.init) ?? "")
        control(arguments.memory, ByteSizeField.self).setText(host.memory.map(ByteSize.text) ?? "")
        control(arguments.network, NetworkPopUp.self).select(named: network)
        control(arguments.pull, PullPolicyPopUp.self).select(baseline!.pull)
        control(arguments.mount, MountList.self).load(mounts)
        control(arguments.socket, SocketBindingList.self).load(sockets.map { ($0.host, $0.guest) })
        if isRunning {
            control(arguments.cpus, IntegerField.self).field.isEnabled = false
            control(arguments.memory, ByteSizeField.self).field.isEnabled = false
            control(arguments.network, NetworkPopUp.self).isEnabled = false
            control(arguments.pull, PullPolicyPopUp.self).isEnabled = false
            control(arguments.mount, MountList.self).isEnabled = false
            control(arguments.socket, SocketBindingList.self).isEnabled = false
        }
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
        let memory: UInt64? =
            if case .valid(let bytes) = control(arguments.memory, ByteSizeField.self).state { bytes } else { nil }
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
            cpus: control(arguments.cpus, IntegerField.self).state.value.map { UInt32(clamping: $0) },
            memory: memory, pull: pullPolicy,
            mount: control(arguments.mount, MountList.self).mounts.map(\.spec),
            socket: control(arguments.socket, SocketBindingList.self).specs,
            image: imageText, cmd: cmd)
    }
}

private struct SocketBinding: Equatable {
    let host: String
    let guest: String

    var spec: String { "host=\(host),guest=\(guest)" }
}

/// The updatable settings as the machine has them, to tell what the user changed.
private struct UpdateBaseline {
    let cpus: UInt64?
    let memory: UInt64?
    let pull: PullPolicy
    let network: String
    let mounts: [Mount]
    let sockets: [SocketBinding]
}
