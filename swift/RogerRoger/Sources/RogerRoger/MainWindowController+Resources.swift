import AppKit
import ClankerdFFI

/// The Networks, Volumes and Images pages: their add sheets and their deletes.
extension MainWindowController {
    var canDeleteSelection: Bool {
        switch store.page {
        case .volumes, .networks, .images: !content.selectedKeys.isEmpty
        default: false
        }
    }

    @objc func newVolume(_ sender: Any?) {
        let sheet = ResourceFormSheet(spec: Forms.volumeCreate, contentSize: NSSize(width: 460, height: 90), focus: Arguments.volumeCreateName)
        sheet.onConfirm = { [unowned self, unowned sheet] in
            let name = sheet.text(Arguments.volumeCreateName)
            let size = sheet.form.control(Arguments.volumeCreateSize, as: ByteSizeField.self).state.value
            let args = VolumeCreateArgs(size: size, name: name)
            sheet.runWork(work: { await self.store.operate { try $0.volumeCreate(args: args) } }) { [weak self] in self?.reveal(name, on: .volumes) }
        }
        present(sheet)
    }

    @objc func newNetwork(_ sender: Any?) {
        let sheet = ResourceFormSheet(spec: Forms.networkCreate, contentSize: NSSize(width: 460, height: 200), focus: Arguments.networkCreateName)
        let form = sheet.form
        let mode = form.control(Arguments.networkCreateMode, as: NetworkModePopUp.self)
        let interface = form.control(Arguments.networkCreateBridgeInterface, as: BridgeInterfacePopUp.self)
        let subnets = form.control(Arguments.networkCreateSubnet, as: SubnetFields.self)
        let showModeFields = {
            let bridged = mode.mode == .bridged
            form.setHidden(Arguments.networkCreateBridgeInterface, !bridged)
            form.setHidden(Arguments.networkCreateSubnet, bridged)
        }
        form.isValid = { mode.mode != .bridged || interface.interface != nil }
        form.onEdit = showModeFields
        showModeFields()
        sheet.onConfirm = { [unowned self, unowned sheet] in
            let name = sheet.text(Arguments.networkCreateName)
            let bridged = mode.mode == .bridged
            let args = NetworkCreateArgs(
                name: name, mode: mode.mode, bridgeInterface: bridged ? interface.interface : nil, subnet: bridged ? [] : subnets.subnets)
            sheet.runWork(work: { await self.store.operate { try $0.networkCreate(args: args) } }) { [weak self] in self?.reveal(name, on: .networks) }
        }
        present(sheet)
    }

    @objc func pullImage(_ sender: Any?) {
        let sheet = ResourceFormSheet(spec: Forms.imagePull, contentSize: NSSize(width: 460, height: 50), focus: Arguments.imagePullImage)
        sheet.onConfirm = { [unowned self, unowned sheet] in
            let reference = sheet.text(Arguments.imagePullImage)
            sheet.runWork(
                progress: ("Pulling \(reference)…", "No progress or cancel. If another process is pulling, this waits for it to finish first."),
                work: { await self.store.pullImage(reference) }
            ) { [weak self] pulled in
                self?.reveal(pulled.id, on: .images)
            }
        }
        present(sheet)
    }

    @objc func deleteSelection(_ sender: Any?) {
        guard canDeleteSelection, window?.attachedSheet == nil else { return }
        let keys = content.selectedKeys
        switch store.page {
        case .volumes:
            let many = keys.count > 1
            confirm(
                AlertBuilder.destructive(
                    id: "delete-volume", message: many ? "Delete \(keys.count) volumes?" : "Delete the volume “\(keys[0])”?",
                    info: "All data on \(many ? "them is" : "it is") permanently deleted. You can’t undo this.",
                    confirmTitle: MenuCommands.Edit.delete.label)
            ) { [self] in remove(headline: { "“\($0)” cannot be deleted." }) { try $0.volumeRm(args: VolumeRmArgs(names: keys)) } }
        case .networks:
            let many = keys.count > 1
            confirm(
                AlertBuilder.destructive(
                    id: "delete-network", message: many ? "Delete \(keys.count) networks?" : "Delete the network “\(keys[0])”?",
                    info: "You can’t undo this.", confirmTitle: MenuCommands.Edit.delete.label)
            ) { [self] in remove(headline: { "“\($0)” cannot be deleted." }) { try $0.networkRm(args: NetworkRmArgs(names: keys)) } }
        case .images: removeImages(content.selectedRows)
        default: break
        }
    }

    private func confirm(_ alert: NSAlert, then: @escaping () -> Void) {
        alert.beginSheetModal(for: window!) { response in
            if response == .alertSecondButtonReturn { then() }
        }
    }

    private func remove(headline: @escaping (String) -> String, _ call: @escaping @Sendable (ClankerdEngine) throws -> [ClankerdFFI.Operation]) {
        Task {
            for problem in await store.run(nil, on: [], call) {
                var failed = PendingError(error: problem.error)
                failed.headline = problem.target.map(headline)
                showError(failed)
            }
        }
    }

    /// A reference goes alone unless every reference of its image is selected: then the image goes by its ID.
    private func removeImages(_ selected: [PageRow]) {
        let all = content.rows
        var arguments: [String] = []
        var imageIDs: [String] = []
        for id in Set(selected.map(\.group)).sorted() {
            let chosen = selected.filter { $0.group == id }.map(\.key)
            if chosen.count == all.filter({ $0.group == id }).count {
                arguments.append(id)
                imageIDs.append(id)
            } else {
                arguments += chosen
            }
        }
        let partial = arguments.count > imageIDs.count
        let label = { (argument: String) -> String in
            let references = all.filter { $0.group == argument }.map(\.key)
            if references.isEmpty { return argument }
            return references.count == 1 ? references[0] : Format.shortID(argument)
        }
        let confirmation = AlertBuilder.destructive(
            id: "remove-image", message: arguments.count == 1 ? "Remove “\(label(arguments[0]))”?" : "Remove \(arguments.count) images or references?",
            info: partial
                ? "Only a reference is removed where an image stays under another reference. Existing machines are not affected."
                : "Existing machines are not affected.",
            confirmTitle: "Remove Image")
        confirm(confirmation) { [self] in
            performImageRemoval(arguments, force: false, imageIDs: imageIDs, references: { id in all.filter { $0.group == id }.count })
        }
    }

    private func performImageRemoval(_ arguments: [String], force: Bool, imageIDs: [String], references: @escaping (String) -> Int) {
        Task {
            do {
                let operations = try await store.perform { try $0.imageRm(args: ImageRmArgs(force: force, images: arguments)) }
                await store.refreshInBackground()
                var refused: [String] = []
                for operation in operations {
                    guard let error = operation.error else { continue }
                    if !force, error.kind == "Conflict", let target = operation.target, imageIDs.contains(target) {
                        refused.append(target)
                    } else {
                        var failed = PendingError(error: PlainError(kind: error.kind, detail: error.message))
                        failed.headline = operation.target.map { "“\($0)” cannot be removed." }
                        showError(failed)
                    }
                }
                if !refused.isEmpty { askForce(refused, references: references) }
            } catch {
                showError(PendingError(error: PlainError(error)))
            }
        }
    }

    private func askForce(_ ids: [String], references: @escaping (String) -> Int) {
        let alert = AlertBuilder.destructive(
            id: "force-remove-image", message: ids.count == 1 ? "The image has several references." : "\(ids.count) images have several references.",
            info: ids.map { "\(Format.shortID($0)) is tagged \(references($0)) times." }.joined(separator: " ")
                + " Force removes \(ids.count == 1 ? "the image" : "each image") with all its references.",
            confirmTitle: "Force Remove")
        confirm(alert) { [self] in
            performImageRemoval(ids, force: true, imageIDs: ids, references: references)
        }
    }
}
