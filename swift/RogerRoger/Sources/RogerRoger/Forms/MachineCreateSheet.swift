import AppKit
import ClankerdFFI

@MainActor
final class MachineCreateSheet: NSObject, NSComboBoxDelegate {
    var onCreated: (String) -> Void = { _ in }
    var onClose: () -> Void = {}
    private let store: EngineStore
    private let form = FormView(spec: Forms.machineCreate)
    private let window = NSWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
    private let volumeHint = InfoLine("")
    private let commandProblemLabel = NSTextField.message(color: .systemRed)
    private var catalog: MachineCreateCatalog?
    private var commandProblem: String?
    private var isOpen = false
    private var isCreating = false

    private func control<T: NSView>(_ argument: Argument, _ type: T.Type) -> T {
        form.control(argument, as: type)
    }

    /// The image reference as typed or chosen.
    private var imageText: String {
        control(Arguments.machineCreateImage, NSComboBox.self).stringValue.trimmingCharacters(in: .whitespaces)
    }

    private var pullPolicy: PullPolicy {
        control(Arguments.machineCreatePull, PullPolicyPopUp.self).policy
    }

    init(store: EngineStore) {
        self.store = store
        super.init()
        window.contentView = form
        window.setContentSize(form.fittingSize)
        window.setAccessibilityIdentifier("sheet.\(Forms.machineCreate.id)")
        window.initialFirstResponder = control(Arguments.machineCreateName, NSTextField.self)

        control(Arguments.machineCreateImage, NSComboBox.self).delegate = self
        control(Arguments.machineCreateCmd, ImageOverrideField.self).delegate = self
        showImageDefaults()
        volumeHint.isHidden = true
        form.attach(volumeHint, below: Arguments.machineCreateMount)
        commandProblemLabel.isHidden = true
        form.attach(commandProblemLabel, below: Arguments.machineCreateCmd)

        form.isValid = { [weak self] in self.map { $0.catalog != nil && $0.commandProblem == nil } ?? false }
        form.revalidate()
        form.onEdit = { [weak self] in self?.showVolumeHint() }
        form.onConfirm = { [weak self] in self?.create() }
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
        control(Arguments.machineCreateImage, NSComboBox.self).stringValue = reference
        imageChanged()
    }

    func controlTextDidChange(_ notification: Notification) {
        if notification.object as? NSView === control(Arguments.machineCreateCmd, ImageOverrideField.self) {
            commandChanged()
        } else {
            imageChanged()
        }
    }

    func comboBoxSelectionDidChange(_ notification: Notification) {
        let combo = control(Arguments.machineCreateImage, NSComboBox.self)
        setImage(combo.objectValueOfSelectedItem as? String ?? combo.stringValue)
    }

    private func imageChanged() {
        showImageDefaults()
        form.revalidate()
    }

    private func commandChanged() {
        do {
            _ = try ShellWords.split(control(Arguments.machineCreateCmd, ImageOverrideField.self).stringValue)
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
            control(Arguments.machineCreateImage, NSComboBox.self).addItems(withObjectValues: loaded.references)
            control(Arguments.machineCreateNetwork, NetworkPopUp.self).show(networks: loaded.networks)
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
        control(Arguments.machineCreateEntrypoint, EntrypointField.self).imageValue = entry
        control(Arguments.machineCreateCmd, ImageOverrideField.self).imageValue = value(defaults?.cmd.joined(separator: " "))
        control(Arguments.machineCreateUser, ImageOverrideField.self).imageValue = value(defaults?.user)
        control(Arguments.machineCreateWorkdir, ImageOverrideField.self).imageValue = value(defaults?.workdir)
        control(Arguments.machineCreateStopSignal, ImageOverrideField.self).imageValue = value(defaults?.stopSignal)
    }

    private func showVolumeHint() {
        let missing = catalog?.missingVolumes(in: control(Arguments.machineCreateMount, MountList.self).mounts) ?? []
        volumeHint.isHidden = missing.isEmpty
        let size = Format.bytes(Constants.defaultVolumeSize)
        let names = missing.joined(separator: ", ")
        let creation = missing.count == 1 ? "does not exist yet: it is created with \(size)." : "do not exist yet: each is created with \(size)."
        volumeHint.label.stringValue = "\(names) \(creation) For another size, create the volume first."
    }

    private func create() {
        guard !isCreating, let catalog, let args = makeArgs() else { return }
        isCreating = true
        form.isBusy = true
        form.showError(nil)
        let hideProgress: (@escaping () -> Void) -> Void =
            catalog.willPull(image: args.image, policy: pullPolicy)
            ? ProgressSheet.present(
                on: window, id: "\(Forms.machineCreate.id).pull", title: "Pulling image…",
                note: "The image is pulled before the machine is created. The pull cannot be cancelled.")
            : { $0() }
        let store = store
        Task { [weak self] in
            let result = await store.createMachine(args)
            hideProgress {
                guard let sheet = self else { return }
                sheet.isCreating = false
                sheet.form.isBusy = false
                switch result {
                case .failure(let failure): sheet.form.showError(failure.message)
                case .success(let name):
                    sheet.close()
                    sheet.onCreated(name)
                }
            }
        }
    }

    /// Ends the sheet; `begin`'s completion handler releases it.
    private func close() {
        window.sheetParent?.endSheet(window)
    }

    private func makeArgs() -> MachineCreateArgs? {
        let text = { (argument: Argument) -> String? in
            let value = self.control(argument, NSTextField.self).stringValue.trimmingCharacters(in: .whitespaces)
            return value.isEmpty ? nil : value
        }
        let toggle = { (argument: Argument) in self.control(argument, NSButton.self).state == .on }
        let entry: String? =
            switch control(Arguments.machineCreateEntrypoint, EntrypointField.self).choice {
            case .imageDefault: nil
            case .custom(let command): command
            case .none: ""
            }
        let memory: UInt64? =
            if case .valid(let bytes) = control(Arguments.machineCreateMemory, ByteSizeField.self).state { bytes } else { nil }
        guard let cmd = try? ShellWords.split(text(Arguments.machineCreateCmd) ?? "") else { return nil }
        return MachineCreateArgs(
            name: text(Arguments.machineCreateName),
            env: control(Arguments.machineCreateEnv, KeyValueTable.self).specs,
            user: text(Arguments.machineCreateUser), workdir: text(Arguments.machineCreateWorkdir), entrypoint: entry,
            interactive: toggle(Arguments.machineCreateInteractive), tty: toggle(Arguments.machineCreateTty),
            stopSignal: text(Arguments.machineCreateStopSignal),
            network: control(Arguments.machineCreateNetwork, NetworkPopUp.self).selectedNetwork,
            cpus: control(Arguments.machineCreateCpus, IntegerField.self).state.value.map { UInt32(clamping: $0) },
            memory: memory, pull: pullPolicy,
            mount: control(Arguments.machineCreateMount, MountList.self).mounts.map(\.spec), volume: [],
            socket: control(Arguments.machineCreateSocket, SocketBindingList.self).specs,
            image: imageText, cmd: cmd)
    }
}
