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
    private var catalog: MachineCreateCatalog?
    private var imageText = ""
    private var isOpen = false
    private var isCreating = false

    private func control<T: NSView>(_ argument: Argument, _ type: T.Type) -> T {
        form.control(argument, as: type)
    }

    init(store: EngineStore) {
        self.store = store
        super.init()
        window.contentView = form
        window.setContentSize(form.fittingSize)
        window.setAccessibilityIdentifier("sheet.\(Forms.machineCreate.id)")
        window.initialFirstResponder = control(Arguments.machineCreateName, NSTextField.self)

        let image = control(Arguments.machineCreateImage, NSComboBox.self)
        image.delegate = self
        let pull = control(Arguments.machineCreatePull, NSPopUpButton.self)
        pull.addItems(withTitles: ["Missing", "Always", "Never"])
        showNetworks([])
        showImageDefaults()
        volumeHint.isHidden = true
        form.attach(volumeHint, below: Arguments.machineCreateMount)
        control(Arguments.machineCreateMount, MountList.self).onChange = { [unowned self] in showVolumeHint() }

        form.isComplete = { [unowned self] in !imageText.isEmpty }
        form.revalidate()
        form.onConfirm = { [unowned self] in create() }
        form.onCancel = { [unowned self] in close() }
    }

    func begin(on parent: NSWindow) {
        isOpen = true
        parent.beginSheet(window)
        Task { await loadCatalog() }
    }

    func controlTextDidChange(_ notification: Notification) {
        imageChanged(control(Arguments.machineCreateImage, NSComboBox.self).stringValue)
    }

    func comboBoxSelectionDidChange(_ notification: Notification) {
        imageChanged(control(Arguments.machineCreateImage, NSComboBox.self).objectValueOfSelectedItem as? String ?? "")
    }

    private func imageChanged(_ text: String) {
        imageText = text.trimmingCharacters(in: .whitespaces)
        showImageDefaults()
        form.revalidate()
    }

    private func loadCatalog() async {
        do {
            let loaded = try await store.perform { try MachineCreateCatalog.load($0) }
            guard isOpen else { return }
            catalog = loaded
            control(Arguments.machineCreateImage, NSComboBox.self).addItems(withObjectValues: loaded.references)
            showNetworks(loaded.networks)
            showImageDefaults()
            showVolumeHint()
        } catch {
            if isOpen { form.showError(store.describe(error)) }
        }
    }

    private func showNetworks(_ names: [String]) {
        let popUp = control(Arguments.machineCreateNetwork, NSPopUpButton.self)
        popUp.removeAllItems()
        popUp.addItem(withTitle: "Default")
        for name in names where name != "default" {
            popUp.addItem(withTitle: name)
            popUp.lastItem?.representedObject = name
        }
        popUp.addItem(withTitle: "None")
        popUp.lastItem?.representedObject = "none"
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
        guard !isCreating else { return }
        isCreating = true
        form.isBusy = true
        form.showError(nil)
        let args = makeArgs()
        let hideProgress =
            catalog?.image(named: args.image) == nil
            ? ProgressSheet.present(
                on: window, id: "\(Forms.machineCreate.id).pull", title: "Pulling image…",
                note: "The image is pulled before the machine is created. The pull cannot be cancelled.")
            : {}
        Task {
            let result = await store.createMachine(args)
            hideProgress()
            isCreating = false
            form.isBusy = false
            switch result {
            case .failure(let failure): form.showError(failure.message)
            case .success(let name):
                close()
                onCreated(name)
            }
        }
    }

    private func close() {
        isOpen = false
        window.sheetParent?.endSheet(window)
        onClose()
    }

    private func makeArgs() -> MachineCreateArgs {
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
        let pulls: [PullPolicy] = [.missing, .always, .never]
        let mounts = control(Arguments.machineCreateMount, MountList.self).mounts.map { mount in
            var spec = "type=\(mount.kind),source=\(mount.source),target=\(mount.target)"
            if mount.readOnly { spec += ",readonly" }
            return spec
        }
        return MachineCreateArgs(
            name: text(Arguments.machineCreateName),
            env: control(Arguments.machineCreateEnv, KeyValueTable.self).rows.filter { !$0.0.isEmpty }.map { "\($0.0)=\($0.1)" },
            user: text(Arguments.machineCreateUser), workdir: text(Arguments.machineCreateWorkdir), entrypoint: entry,
            interactive: toggle(Arguments.machineCreateInteractive), tty: toggle(Arguments.machineCreateTty),
            stopSignal: text(Arguments.machineCreateStopSignal),
            network: control(Arguments.machineCreateNetwork, NSPopUpButton.self).selectedItem?.representedObject as? String,
            cpus: control(Arguments.machineCreateCpus, IntegerField.self).state.value.map { UInt32(clamping: $0) },
            memory: memory, pull: pulls[control(Arguments.machineCreatePull, NSPopUpButton.self).indexOfSelectedItem],
            mount: mounts, volume: [],
            socket: control(Arguments.machineCreateSocket, SocketBindingList.self).rows.map { "host=\($0.0),guest=\($0.1)" },
            image: imageText, cmd: ShellWords.split(text(Arguments.machineCreateCmd) ?? ""))
    }
}
