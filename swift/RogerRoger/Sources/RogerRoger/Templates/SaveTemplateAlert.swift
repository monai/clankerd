import AppKit

/// Machine ▸ Save as Template…: the template's name, its name pattern and what is copied; Edit All Settings… opens the full editor instead.
@MainActor
enum SaveTemplateAlert {
    enum Outcome {
        case save(MachineTemplate)
        case edit(MachineTemplate)
    }

    /// Asks about `template`, a copy of `machine`'s settings; nil when cancelled.
    static func present(_ template: MachineTemplate, machine: String, on window: NSWindow) async -> Outcome? {
        let name = NSTextField(string: "")
        let pattern = NSTextField(string: template.pattern)
        let start = NSButton(checkboxWithTitle: Texts.templateStart, target: nil, action: nil)
        start.setAccessibilityIdentifier("template.start")
        let fields = [(Texts.templateNameLabel, "template.name", name), (Texts.templatePatternLabel, "template.pattern", pattern)]
        let rows = fields.map { label, id, field in
            field.widthAnchor.constraint(equalToConstant: 240).isActive = true
            field.setAccessibilityIdentifier(id)
            field.setAccessibilityLabel(label)
            return NSStackView(views: [NSTextField(labelWithString: "\(label):"), field])
        }
        let copied = NSTextField.message(Texts.templateCopied.filling(template.copiedSummary, machine), color: .labelColor)
        let accessory = verticalStack(rows + [start, copied], spacing: 8)
        accessory.frame.size = NSSize(width: 420, height: 150)

        let alert = AlertBuilder.prompt(id: "save-template", message: MenuCommands.Machine.saveAsTemplate.label, field: accessory, confirmTitle: Texts.templateSave)
        alert.addButton(withTitle: Texts.templateEditAll).setAccessibilityIdentifier("alert.save-template.edit")
        let save = alert.buttons[0]
        save.isEnabled = false
        let observer = NotificationCenter.default.addObserver(forName: NSControl.textDidChangeNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated {
                save.isEnabled = ![name, pattern].contains { $0.stringValue.trimmingCharacters(in: .whitespaces).isEmpty }
            }
        }
        defer { NotificationCenter.default.removeObserver(observer) }
        alert.window.initialFirstResponder = name
        let response = await alert.beginSheetModal(for: window)

        var result = template.named(name.stringValue.trimmingCharacters(in: .whitespaces))
        result.pattern = pattern.stringValue.trimmingCharacters(in: .whitespaces)
        result.startAfterCreating = start.state == .on
        switch response {
        case .alertFirstButtonReturn: return .save(result)
        case .alertThirdButtonReturn: return .edit(result)
        default: return nil
        }
    }
}

extension MachineTemplate {
    /// What a template keeps of its machine's storage and network, in a line.
    var copiedSummary: String {
        let volumes = mounts.filter { $0.kind == .volume }.map { "\($0.source) (\(Format.bytes($0.size ?? Constants.defaultVolumeSize)))" }
        let folders = mounts.filter { $0.kind == .bind }.count
        let storage = volumes + (folders == 0 ? [] : [folders == 1 ? Texts.templateFoldersOne : Texts.templateFoldersMany.filling("\(folders)")])
        let name = self.network ?? Forms.machineCreate.defaultValue(of: Arguments.machineCreateNetwork)!
        let network = self.network == NetworkPopUp.none ? Texts.templateNoNetwork : Texts.templateNetworkNamed.filling(name, networkSettings.description)
        return storage.isEmpty ? network : Texts.templateStorageAndNetwork.filling(storage.joined(separator: ", "), network)
    }
}
