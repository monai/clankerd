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
        attempt { try presentTemplateEditor(of: nil, replacing: nil) }
    }

    @objc func editTemplate(_ sender: Any?) {
        guard let name = selectedTemplateName else { return }
        attempt { try presentTemplateEditor(of: try store.templates.template(named: name), replacing: name) }
    }

    /// The editor on `template`; saving replaces the stored template named `name`, or adds one when there is none.
    private func presentTemplateEditor(of template: MachineTemplate?, replacing name: String?) throws {
        let form = try MachineFormSheet.editing(template: template, store: store)
        form.onSave = { [unowned self, unowned form] saved in
            form.run(work: { await self.store.changeTemplates { try $0.save(saved, replacing: name); return saved.name } }) {
                [weak self] name in self?.reveal(name, on: .templates)
            }
        }
        present(form)
    }

    @objc func renameTemplate(_ sender: Any?) {
        guard let name = selectedTemplateName else { return }
        promptForName(id: "rename-template", message: MenuCommands.Edit.rename.label, text: name, confirmTitle: MenuCommands.Edit.rename.label) { [self] newName in
            changeTemplates { try $0.rename(name, to: newName); return newName }
        }
    }

    @objc func duplicateTemplate(_ sender: Any?) {
        guard let name = selectedTemplateName else { return }
        changeTemplates { try $0.duplicate(name) }
    }

    func deleteTemplates(named names: [String]) {
        let many = names.count > 1
        let alert = AlertBuilder.destructive(
            id: "delete-template", message: many ? "Delete \(names.count) templates?" : "Delete the template “\(names[0])”?",
            info: "Machines created from \(many ? "them" : "it") are not affected.", confirmTitle: MenuCommands.Edit.delete.label)
        alert.beginSheetModal(for: window!) { [self] response in
            guard response == .alertSecondButtonReturn else { return }
            Task {
                if case .failure(let failure) = await store.changeTemplates({ store in try names.forEach(store.remove(named:)) }) { showError(failure) }
            }
        }
    }

    @objc func saveAsTemplate(_ sender: Any?) {
        guard let machine = eligibleMachines(MenuCommands.Machine.saveAsTemplate).first else { return }
        saveTemplate(ofMachineNamed: machine.name)
    }

    @objc func newTemplateFromMachine(_ sender: NSMenuItem) {
        saveTemplate(ofMachineNamed: sender.representedObject as! String)
    }

    private func saveTemplate(ofMachineNamed machine: String) {
        Task {
            do {
                let template = try await store.template(savingMachineNamed: machine, as: "")
                switch await SaveTemplateAlert.present(template, machine: machine, on: window!) {
                case .save(let named)?: finish(await store.changeTemplates { try $0.save(named); return named.name })
                case .edit(let named)?: attempt { try presentTemplateEditor(of: named, replacing: nil) }
                case nil: break
                }
            } catch {
                showError(error)
            }
        }
    }

    @objc func newFromTemplate(_ sender: NSMenuItem) {
        createMachine(fromTemplateNamed: sender.representedObject as! String)
    }

    @objc func createFromTemplate(_ sender: Any?) {
        guard let name = selectedTemplateName else { return }
        createMachine(fromTemplateNamed: name)
    }

    private func createMachine(fromTemplateNamed templateName: String) {
        attempt {
            let template = try store.templates.template(named: templateName)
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
        }
    }

    private func attempt(_ body: () throws -> Void) {
        do { try body() } catch { showError(error) }
    }

    private func showError(_ error: Error) {
        showError(PendingError(error: PlainError(error)))
    }

    private func changeTemplates(_ change: @escaping (TemplateStore) throws -> String) {
        Task { finish(await store.changeTemplates(change)) }
    }

    private func finish(_ result: Result<String, Failure>) {
        switch result {
        case .success(let name): reveal(name, on: .templates)
        case .failure(let failure): showError(failure)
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
