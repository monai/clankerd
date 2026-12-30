import AppKit
import ClankerdFFI

@MainActor
final class MachineFormSheet: NSObject, NSComboBoxDelegate, PresentedSheet {
    /// Called with the form's values once they are valid and the user confirms.
    var onConfirm: (MachineSettings) -> Void = { _ in }
    var onClose: () -> Void = {}
    private let store: EngineStore
    private let form: FormView
    private let arguments: MachineFormArguments
    private let id: String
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

    init(store: EngineStore, spec: FormSpec, arguments: MachineFormArguments) {
        self.store = store
        self.arguments = arguments
        id = spec.id
        form = FormView(spec: spec)
        super.init()
        window.contentView = form
        window.setContentSize(form.fittingSize)
        window.setAccessibilityIdentifier("sheet.\(spec.id)")
        window.initialFirstResponder = control(arguments.name, NSTextField.self)

        control(arguments.image, NSComboBox.self).delegate = self
        control(arguments.cmd, ImageOverrideField.self).delegate = self
        showImageDefaults()
        volumeHint.isHidden = true
        form.attach(volumeHint, below: arguments.mount)
        commandProblemLabel.isHidden = true
        form.attach(commandProblemLabel, below: arguments.cmd)

        form.isValid = { [weak self] in self.map { $0.catalog != nil && $0.commandProblem == nil } ?? false }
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
            control(arguments.image, NSComboBox.self).addItems(withObjectValues: loaded.references)
            control(arguments.network, NetworkPopUp.self).show(networks: loaded.networks)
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
        guard !isSubmitting, catalog != nil, let settings = makeSettings() else { return }
        onConfirm(settings)
    }

    /// Runs `work` with the form busy, behind the pull progress when the image is pulled first. A failure stays on the
    /// form; a success closes it and calls `then`.
    func submit<T>(_ settings: MachineSettings, pullsImage: Bool, work: @escaping () async -> Result<T, Failure>, then: @escaping (T) -> Void) {
        guard !isSubmitting else { return }
        isSubmitting = true
        form.isBusy = true
        form.showError(nil)
        let hideProgress: (@escaping () -> Void) -> Void =
            pullsImage && catalog?.willPull(image: settings.image, policy: settings.pull) == true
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
                case .failure(let failure): sheet.form.showError(failure.message)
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
