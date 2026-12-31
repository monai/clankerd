import AppKit
import ClankerdFFI

extension MainWindowController {
    var canDeleteSelection: Bool {
        switch store.page {
        case .volumes, .networks, .images: !content.selectedKeys.isEmpty && !store.isRemoving
        case .machines, .running: !eligibleNames(MenuCommands.Machine.remove).isEmpty
        case .templates: !content.selectedKeys.isEmpty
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
        let sheet = ResourceFormSheet(spec: Forms.networkCreate, contentSize: NSSize(width: 460, height: 260), focus: Arguments.networkCreateName)
        let form = sheet.form
        let mode = form.control(Arguments.networkCreateMode, as: NetworkModePopUp.self)
        let interface = form.control(Arguments.networkCreateBridgeInterface, as: BridgeInterfacePopUp.self)
        let subnets = form.control(Arguments.networkCreateSubnet, as: SubnetFields.self)
        sheet.hint("Up to 128 characters; 'none' is reserved.", below: Arguments.networkCreateName)
        sheet.hint("Required. The interface must be active when a machine starts.", below: Arguments.networkCreateBridgeInterface)
        let warning = sheet.hint(
            "clankerd accepts this, but a host-only network with an IPv6 subnet always fails when a machine starts. Clear the IPv6 subnet or choose Shared.",
            below: Arguments.networkCreateSubnet, color: .systemOrange)
        let showModeFields = {
            let bridged = mode.mode == .bridged
            form.setHidden(Arguments.networkCreateBridgeInterface, !bridged)
            form.setHidden(Arguments.networkCreateSubnet, bridged)
            warning.isHidden = !(mode.mode == .hostOnly && !subnets.ipv6.stringValue.isEmpty)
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
        let sheet = ResourceFormSheet(spec: Forms.imagePull, contentSize: NSSize(width: 460, height: 70), focus: Arguments.imagePullImage)
        sheet.hint("linux/arm64, anonymous registries. Always contacts the registry.", below: Arguments.imagePullImage)
        sheet.onConfirm = { [unowned self, unowned sheet] in
            let reference = sheet.text(Arguments.imagePullImage)
            sheet.runWork(
                progress: ("Pulling \(reference)…", "No progress or cancel. The window stays modal until the registry answers and the base disk is built."),
                work: { await self.store.pullImage(reference) }
            ) { [weak self] pulled in
                self?.reveal(pulled.reference(typedAs: reference) ?? reference, on: .images)
            }
        }
        present(sheet)
    }

    @objc func deleteSelection(_ sender: Any?) {
        guard window?.attachedSheet == nil else { return }
        guard canDeleteSelection else { return }
        switch store.page {
        case .machines, .running: removeMachine(sender)
        case .volumes: delete(.volume, named: content.selectedKeys)
        case .networks: delete(.network, named: content.selectedKeys)
        case .images: removeImages(ImageRemoval(selecting: content.selectedRows, among: store.rows))
        case .templates: deleteTemplates(named: content.selectedKeys)
        default: break
        }
    }

    private func confirm(_ alert: NSAlert, then: @escaping () -> Void) {
        alert.beginSheetModal(for: window!) { response in
            if response == .alertSecondButtonReturn { then() }
        }
    }

    private func delete(_ resource: DeletableResource, named names: [String]) {
        let many = names.count > 1
        let alert = AlertBuilder.destructive(
            id: "delete-\(resource.noun)", message: many ? "Delete \(names.count) \(resource.noun)s?" : "Delete the \(resource.noun) “\(names[0])”?",
            info: resource.confirmationInfo(many: many, unused: resource == .network && names.allSatisfy { machineNames(using: resource, named: $0).isEmpty }),
            confirmTitle: MenuCommands.Edit.delete.label)
        confirm(alert) { [self] in
            Task {
                for problem in await store.remove(resource, names: names) { showDeleteFailure(problem, of: resource) }
            }
        }
    }

    private func machineNames(using resource: DeletableResource, named name: String) -> [String] {
        switch resource {
        case .volume: store.volume(named: name).map(store.machineNames(using:)) ?? []
        case .network: store.network(named: name).map(store.machineNames(using:)) ?? []
        }
    }

    private func showDeleteFailure(_ problem: Problem, of resource: DeletableResource) {
        var failed = PendingError(error: problem.error)
        failed.headline = problem.target.map { "“\($0)” cannot be deleted." }
        if problem.error.kind == .conflict, let target = problem.target {
            let machines = machineNames(using: resource, named: target)
            if !machines.isEmpty { failed.info = resource.inUseInfo(by: machines) }
        }
        showError(failed)
    }

    private func removeImages(_ removal: ImageRemoval) {
        guard !removal.isRefusedWithoutForce else {
            removeImages(removal, force: false)
            return
        }
        let single = removal.arguments.count == 1
        let alert = AlertBuilder.destructive(
            id: "remove-image", message: single ? Texts.imageRemoveOne.filling(removal.label(of: removal.arguments[0])) : Texts.imageRemoveMany.filling("\(removal.arguments.count)"),
            info: removalInfo(removal), confirmTitle: MenuCommands.Machine.remove.label)
        confirm(alert) { [self] in removeImages(removal, force: false) }
    }

    private func removalInfo(_ removal: ImageRemoval) -> String {
        let users = store.machineNames(usingImages: removal.affectedImageIDs)
        let many = removal.arguments.count > 1
        let names = users.joined(separator: ", ")
        let machines = switch (users.count, many) {
        case (0, _): Texts.imageRemovalMachinesNone
        case (1, false): Texts.imageRemovalMachineOneIt.filling(names)
        case (1, true): Texts.imageRemovalMachineOneThem.filling(names)
        case (_, false): Texts.imageRemovalMachinesIt.filling(names)
        case (_, true): Texts.imageRemovalMachinesThem.filling(names)
        }
        if removal.arguments.count == 1, removal.imageIDs.isEmpty { return Texts.imageRemovalReferenceOnly.filling(machines) }
        return removal.isPartial ? Texts.imageRemovalSomeReferences.filling(machines) : machines
    }

    private func removeImages(_ removal: ImageRemoval, force: Bool) {
        Task {
            do {
                let outcome = try await store.remove(removal, force: force)
                for problem in outcome.failures {
                    var failed = PendingError(error: problem.error)
                    failed.headline = problem.target.map { "“\($0)” cannot be removed." }
                    showError(failed)
                }
                if !outcome.refused.isEmpty { askForce(outcome.refused, in: removal) }
            } catch {
                showError(PendingError(error: PlainError(error)))
            }
        }
    }

    private func askForce(_ ids: [String], in removal: ImageRemoval) {
        let alert = AlertBuilder.destructive(
            id: "force-remove-image", message: ids.count == 1 ? Texts.imageForceOne : Texts.imageForceMany.filling("\(ids.count)"),
            info: ids.map { id in
                let count = removal.referenceCount(of: id)
                return (count == 2 ? Texts.imageTaggedTwice : Texts.imageTaggedMany)
                    .replacingOccurrences(of: "{id}", with: Format.shortID(id)).replacingOccurrences(of: "{count}", with: "\(count)")
            }.joined(separator: " "),
            confirmTitle: Texts.imageForceConfirm)
        confirm(alert) { [self] in removeImages(removal.forcing(ids), force: true) }
    }
}
