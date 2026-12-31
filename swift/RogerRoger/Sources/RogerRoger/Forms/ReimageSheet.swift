import AppKit
import ClankerdFFI

/// Replaces a stopped machine's root disk with an image's, optionally pulling the image first.
@MainActor
final class ReimageSheet: NSObject, PresentedSheet {
    var onClose: () -> Void = {}
    private let store: EngineStore
    private let machine: String
    private let id = "machine.reimage"
    private let window = SheetWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
    private let image = NSComboBox()
    private let pullFirst = NSButton(checkboxWithTitle: "Pull the newest version first", target: nil, action: nil)
    private let errorLabel = NSTextField.message(color: .systemRed)
    private let cancelButton = NSButton(title: "Cancel", target: nil, action: nil)
    private let confirmButton = NSButton(title: "Reimage", target: nil, action: nil)
    private var isOpen = false
    private var isSubmitting = false {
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

        errorLabel.preferredMaxLayoutWidth = 420
        errorLabel.isHidden = true
        errorLabel.setAccessibilityIdentifier("sheet.\(id).error")
        cancelButton.target = self
        cancelButton.action = #selector(cancelClicked)
        cancelButton.keyEquivalent = "\u{1b}"
        cancelButton.setAccessibilityIdentifier("sheet.\(id).cancel")
        // Destructive, so Return does nothing.
        confirmButton.target = self
        confirmButton.action = #selector(confirmClicked)
        confirmButton.hasDestructiveAction = true
        confirmButton.setAccessibilityIdentifier("sheet.\(id).confirm")
        let spacer = NSView()
        spacer.setContentHuggingPriority(NSLayoutConstraint.Priority(1), for: .horizontal)
        let buttons = NSStackView(views: [spacer, cancelButton, confirmButton])

        let content = verticalStack([title, imageRow, pullFirst, pullNote, kept, replaced, errorLabel, buttons], spacing: 12)
        content.setCustomSpacing(2, after: pullFirst)
        content.edgeInsets = NSEdgeInsets(top: 16, left: 20, bottom: 16, right: 20)
        buttons.widthAnchor.constraint(equalToConstant: 440).isActive = true
        window.contentView = content
        window.setContentSize(content.fittingSize)
        window.setAccessibilityIdentifier("sheet.\(id)")
        window.canDismiss = { [weak self] in self?.isSubmitting == false }
        window.initialFirstResponder = image
        updateButtons()
    }

    func begin(on parent: NSWindow) {
        isOpen = true
        parent.beginSheet(window) { [weak self] _ in
            self?.isOpen = false
            self?.onClose()
        }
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
        cancelButton.isEnabled = !isSubmitting
        confirmButton.isEnabled = !isSubmitting && !imageText.isEmpty
    }

    private func loadReferences() async {
        let images = try? await store.perform { try $0.imageLs(args: ImageLsArgs(noTrunc: false)) }
        guard isOpen, let images else { return }
        image.addItems(withObjectValues: images.flatMap(\.references).sorted())
    }

    @objc private func imageEdited() { updateButtons() }
    @objc private func cancelClicked() { close() }

    @objc private func confirmClicked() {
        guard !isSubmitting, !imageText.isEmpty else { return }
        let reference = imageText
        let pulls = pullFirst.state == .on
        let machine = machine
        isSubmitting = true
        errorLabel.isHidden = true
        let hideProgress: (@escaping () -> Void) -> Void =
            pulls
            ? ProgressSheet.present(
                on: window, id: "\(id).pull", title: "Pulling \(reference)…",
                note: "No progress or cancel. Then the root disk of “\(machine)” is replaced.")
            : { $0() }
        Task { [weak self, store] in
            var result = pulls ? await store.pullImage(reference) : .success(())
            if case .success = result {
                result = await store.operate { try $0.machineReimage(args: MachineReimageArgs(machine: machine, image: reference)) }
            }
            hideProgress {
                guard let sheet = self else { return }
                sheet.isSubmitting = false
                switch result {
                case .failure(let failure):
                    sheet.errorLabel.stringValue = failure.plain
                    sheet.errorLabel.isHidden = false
                case .success: sheet.close()
                }
            }
        }
    }
}

extension ReimageSheet: NSComboBoxDelegate {
    func controlTextDidChange(_ notification: Notification) { updateButtons() }
    func comboBoxSelectionDidChange(_ notification: Notification) {
        image.stringValue = image.objectValueOfSelectedItem as? String ?? image.stringValue
        updateButtons()
    }
}
