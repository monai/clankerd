import AppKit
import ClankerdFFI

/// Replaces a stopped machine's root disk with an image's, optionally pulling the image first.
@MainActor
final class ReimageSheet: NSObject, SubmittingSheet {
    var onClose: () -> Void = {}
    private let store: EngineStore
    private let machine: String
    let id = "machine.reimage"
    private let sheetWindow = SheetWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
    var window: NSWindow { sheetWindow }
    private let image = NSComboBox()
    private let pullFirst = NSButton(checkboxWithTitle: "Pull the newest version first", target: nil, action: nil)
    private let errorLabel = NSTextField.message(color: .systemRed)
    private let runningNote = NSTextField.message(color: .labelColor)
    private let cancelButton = NSButton(title: "Cancel", target: nil, action: nil)
    private let confirmButton = NSButton(title: "Reimage", target: nil, action: nil)
    private var isOpen = false
    var isSubmitting = false {
        didSet { updateButtons() }
    }

    init(store: EngineStore, machine: MachineSummaryRecord) {
        self.store = store
        self.machine = machine.name
        super.init()
        let title = NSTextField(labelWithString: "Reimage “\(machine.name)”")
        title.font = .boldSystemFont(ofSize: NSFont.systemFontSize + 2)

        image.stringValue = machine.config.image
        image.widthAnchor.constraint(equalToConstant: 320).isActive = true
        image.target = self
        image.action = #selector(imageEdited)
        image.delegate = self
        image.setAccessibilityIdentifier(Arguments.machineReimageImage.id)
        image.setAccessibilityLabel(Arguments.machineReimageImage.label)
        let imageRow = NSStackView(views: [NSTextField(labelWithString: "New image:"), image])
        imageRow.alignment = .firstBaseline

        pullFirst.setAccessibilityIdentifier("sheet.\(id).pull-first")
        let pullNote = NSTextField.message("For this reimage only; the saved pull policy does not change.")

        let kept = Self.section(
            "Kept",
            ["Volumes and their contents", "Folder mounts, socket bindings", "Your command, environment, user and other overrides", "CPUs, memory, network, name, ID"])
        let replaced = Self.section(
            "Replaced", ["The root disk: everything installed or written outside a volume or folder is lost. Image defaults are merged again."])
        kept.setAccessibilityIdentifier("sheet.\(id).kept")
        replaced.setAccessibilityIdentifier("sheet.\(id).replaced")

        runningNote.stringValue = "“\(machine.name)” is running. Stop it to reimage."
        runningNote.preferredMaxLayoutWidth = 420
        runningNote.isHidden = true
        runningNote.setAccessibilityIdentifier("sheet.\(id).note")
        errorLabel.preferredMaxLayoutWidth = 420
        errorLabel.isHidden = true
        errorLabel.setAccessibilityIdentifier("sheet.\(id).error")
        cancelButton.target = self
        cancelButton.action = #selector(cancelClicked)
        cancelButton.keyEquivalent = "\u{1b}"
        cancelButton.setAccessibilityIdentifier("sheet.\(id).cancel")
        confirmButton.target = self
        confirmButton.action = #selector(confirmClicked)
        confirmButton.hasDestructiveAction = true
        confirmButton.setAccessibilityIdentifier("sheet.\(id).confirm")
        let spacer = NSView()
        spacer.setContentHuggingPriority(NSLayoutConstraint.Priority(1), for: .horizontal)
        let buttons = NSStackView(views: [spacer, cancelButton, confirmButton])

        let content = verticalStack([title, runningNote, imageRow, pullFirst, pullNote, kept, replaced, errorLabel, buttons], spacing: 12)
        content.setCustomSpacing(2, after: pullFirst)
        content.edgeInsets = NSEdgeInsets(top: 16, left: 20, bottom: 16, right: 20)
        buttons.widthAnchor.constraint(equalToConstant: 440).isActive = true
        window.contentView = content
        window.setContentSize(content.fittingSize)
        window.setAccessibilityIdentifier("sheet.\(id)")
        sheetWindow.canDismiss = { [weak self] in self?.isSubmitting == false }
        window.initialFirstResponder = image
        updateButtons()
    }

    func begin(on parent: NSWindow) {
        isOpen = true
        parent.beginSheet(window) { [weak self] _ in
            guard let self else { return }
            isOpen = false
            store.removeObserver(self)
            onClose()
        }
        store.addObserver(self)
        updateButtons()
        Task { await loadReferences() }
    }

    func close() {
        window.sheetParent?.endSheet(window)
    }

    private static func section(_ heading: String, _ lines: [String]) -> NSStackView {
        let title = NSTextField(labelWithString: heading)
        title.font = .boldSystemFont(ofSize: NSFont.systemFontSize)
        let notes = lines.map { line -> NSTextField in
            let note = NSTextField.message(line, color: .labelColor)
            note.preferredMaxLayoutWidth = 440
            return note
        }
        return verticalStack([title] + notes, spacing: 2)
    }

    private var imageText: String {
        image.stringValue.trimmingCharacters(in: .whitespaces)
    }

    private func updateButtons() {
        let running = store.isRunning(machineNamed: machine)
        if runningNote.isHidden == running {
            runningNote.isHidden = !running
            window.contentView.map { window.setContentSize($0.fittingSize) }
        }
        cancelButton.isEnabled = !isSubmitting
        confirmButton.isEnabled = !isSubmitting && !running && !imageText.isEmpty
    }

    func showFailure(_ text: String?) {
        errorLabel.stringValue = text ?? ""
        errorLabel.isHidden = text == nil
    }

    private func loadReferences() async {
        do {
            let images = try await store.perform { try $0.imageLs(args: ImageLsArgs(noTrunc: false)) }
            guard isOpen else { return }
            image.addItems(withObjectValues: images.flatMap(\.references).sorted())
        } catch {
            if isOpen { showFailure(store.describe(error)) }
        }
    }

    @objc private func imageEdited() { updateButtons() }
    @objc private func cancelClicked() { close() }

    @objc private func confirmClicked() {
        guard !imageText.isEmpty else { return }
        let reference = imageText
        let pulls = pullFirst.state == .on
        let machine = machine
        runWork(
            progress: pulls ? ("Pulling \(reference)…", "No progress or cancel. Then the root disk of “\(machine)” is replaced.") : nil,
            work: { [store] in await store.reimage(machine: machine, image: reference, pull: pulls) }, then: {})
    }
}

extension ReimageSheet: EngineStoreObserver {
    func storeDidChange(_ store: EngineStore) { updateButtons() }
}

extension ReimageSheet: NSComboBoxDelegate {
    func controlTextDidChange(_ notification: Notification) { updateButtons() }
    func comboBoxSelectionDidChange(_ notification: Notification) {
        image.stringValue = image.objectValueOfSelectedItem as? String ?? image.stringValue
        updateButtons()
    }
}
