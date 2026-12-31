import AppKit

/// A sheet over one generated form that creates or pulls a resource.
@MainActor
final class ResourceFormSheet: SubmittingSheet {
    /// Called once the form is valid and the user confirms.
    var onConfirm: () -> Void = {}
    var onClose: () -> Void = {}
    let id: String
    let form: FormView
    private let sheetWindow = SheetWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
    var window: NSWindow { sheetWindow }

    var isSubmitting: Bool {
        get { form.isBusy }
        set { form.isBusy = newValue }
    }

    init(spec: FormSpec, contentSize: NSSize, focus: Argument) {
        id = spec.id
        form = FormView(spec: spec, contentSize: contentSize)
        window.contentView = form
        window.setContentSize(form.fittingSize)
        window.setAccessibilityIdentifier("sheet.\(spec.id)")
        sheetWindow.canDismiss = { [weak self] in self?.isSubmitting == false }
        window.initialFirstResponder = form.control(focus, as: NSTextField.self)
        form.onConfirm = { [weak self] in
            guard let self, !isSubmitting else { return }
            onConfirm()
        }
        form.onCancel = { [weak self] in self?.close() }
    }

    func begin(on parent: NSWindow) {
        parent.beginSheet(window) { [weak self] _ in self?.onClose() }
    }

    func close() {
        window.sheetParent?.endSheet(window)
    }

    func showFailure(_ text: String?) {
        form.showError(text)
    }

    func text(_ argument: Argument) -> String {
        form.control(argument, as: NSTextField.self).stringValue.trimmingCharacters(in: .whitespaces)
    }
}
