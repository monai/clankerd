import AppKit
import ClankerdFFI

extension MainWindowController {
    /// Makes File ▸ New from Template list the templates.
    func installTemplateMenus() {
        let file = NSApp.mainMenu?.items.first { $0.accessibilityIdentifier() == "menu.file" }?.submenu
        let item = file?.items.first { $0.accessibilityIdentifier() == MenuCommands.File.newFromTemplate.accessibilityIdentifier }
        templateMenus.list(.templates, in: item!.submenu!)
    }

    var selectedTemplateName: String? {
        store.page == .templates && content.selectedKeys.count == 1 ? content.selectedKeys[0] : nil
    }

    @objc func newTemplate(_ sender: Any?) {
        presentTemplateEditor(for: nil)
    }

    @objc func editTemplate(_ sender: Any?) {
        guard let name = selectedTemplateName else { return }
        presentTemplateEditor(for: name)
    }

    private func presentTemplateEditor(for name: String?) {
        do {
            let template = try name.flatMap { try store.templates.template(named: $0) }
            let form = try MachineFormSheet.editing(template: template, store: store)
            form.onSave = { [unowned self, unowned form] saved in
                form.run(work: { await self.store.saveTemplate(saved, replacing: name) }) { [weak self] name in self?.reveal(name, on: .templates) }
            }
            present(form)
        } catch {
            showError(PendingError(error: PlainError(error)))
        }
    }

    @objc func renameTemplate(_ sender: Any?) {
        guard let name = selectedTemplateName else { return }
        promptForName(id: "rename-template", message: MenuCommands.Edit.rename.label, text: name, confirmTitle: MenuCommands.Edit.rename.label) { [self] newName in
            Task {
                let result = await store.saveTemplate(try store.templates.template(named: name)!.named(newName), replacing: name)
                finishTemplateChange(result)
            }
        }
    }

    @objc func duplicateTemplate(_ sender: Any?) {
        guard let name = selectedTemplateName else { return }
        Task {
            do {
                if let copy = try store.templates.duplicate(name) {
                    await store.refreshInBackground()
                    reveal(copy, on: .templates)
                }
            } catch {
                showError(PendingError(error: PlainError(error)))
            }
        }
    }

    func deleteTemplates(named names: [String]) {
        let many = names.count > 1
        let alert = AlertBuilder.destructive(
            id: "delete-template", message: many ? "Delete \(names.count) templates?" : "Delete the template “\(names[0])”?",
            info: "Machines created from \(many ? "them" : "it") are not affected.", confirmTitle: MenuCommands.Edit.delete.label)
        alert.beginSheetModal(for: window!) { [self] response in
            guard response == .alertSecondButtonReturn else { return }
            Task {
                do {
                    for name in names { try store.templates.remove(named: name) }
                    await store.refreshInBackground()
                } catch {
                    showError(PendingError(error: PlainError(error)))
                }
            }
        }
    }

    @objc func saveAsTemplate(_ sender: Any?) {
        guard let machine = eligibleMachines(MenuCommands.Machine.saveAsTemplate).first else { return }
        saveTemplate(of: machine)
    }

    @objc func newTemplateFromMachine(_ sender: NSMenuItem) {
        guard let machine = store.machines(named: [sender.representedObject as! String]).first else { return }
        saveTemplate(of: machine)
    }

    private func saveTemplate(of machine: MachineSummaryRecord) {
        let title = MenuCommands.Machine.saveAsTemplate.label
        promptForName(id: "save-template", message: title, text: "", confirmTitle: "Save") { [self] name in
            Task {
                do {
                    finishTemplateChange(await store.saveTemplate(try await store.template(saving: machine, as: name)))
                } catch {
                    showError(PendingError(error: PlainError(error)))
                }
            }
        }
    }

    @objc func newFromTemplate(_ sender: NSMenuItem) {
        do {
            guard let template = try store.templates.template(named: sender.representedObject as! String) else { return }
            let taken = Set(store.machines.map(\.name))
            var name = template.pattern
            var problem: String?
            do { name = try NamePattern.next(template.pattern, taken: taken) } catch let taken as NamePattern.Taken { problem = taken.message }
            let form = try MachineFormSheet.creating(from: template, name: name, nameProblem: problem, store: store)
            form.onConfirm = { [unowned self, unowned form] settings in
                let creations = form.creations
                let start = form.startsAfterCreating
                form.submit(
                    settings, pullsImage: true, work: { await self.store.createMachine(settings.createArgs, after: creations, start: start) }
                ) { [weak self] started in self?.revealStarted(started) }
            }
            present(form)
        } catch {
            showError(PendingError(error: PlainError(error)))
        }
    }

    private func finishTemplateChange(_ result: Result<String, Failure>) {
        switch result {
        case .success(let name): reveal(name, on: .templates)
        case .failure(let failure): showError(PendingError(error: PlainError(kind: failure.kind, detail: failure.message)))
        }
    }

    private func promptForName(id: String, message: String, text: String, confirmTitle: String, then: @escaping (String) -> Void) {
        let input = NSTextField(string: text)
        input.placeholderString = "Template name"
        input.frame.size = NSSize(width: 260, height: 24)
        input.setAccessibilityIdentifier("template.name")
        input.setAccessibilityLabel("Template name")
        let alert = AlertBuilder.prompt(id: id, message: message, field: input, confirmTitle: confirmTitle)
        let confirm = alert.buttons[0]
        let observer = NotificationCenter.default.addObserver(forName: NSControl.textDidChangeNotification, object: input, queue: .main) { _ in
            MainActor.assumeIsolated { confirm.isEnabled = !input.stringValue.trimmingCharacters(in: .whitespaces).isEmpty }
        }
        confirm.isEnabled = !text.isEmpty
        alert.window.initialFirstResponder = input
        alert.beginSheetModal(for: window!) { response in
            NotificationCenter.default.removeObserver(observer)
            if response == .alertFirstButtonReturn { then(input.stringValue.trimmingCharacters(in: .whitespaces)) }
        }
    }
}

extension MachineTemplate {
    func named(_ name: String) -> MachineTemplate {
        var copy = self
        copy.name = name
        return copy
    }
}
