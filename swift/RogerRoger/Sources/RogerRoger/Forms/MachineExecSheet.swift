import AppKit
import ClankerdFFI

@MainActor
final class MachineExecSheet: PresentedSheet {
    var onConfirm: (MachineExecArgs) -> Void = { _ in }
    var onClose: () -> Void = {}
    private let machine: String
    private let form = FormView(spec: Forms.machineExec)
    private let window = SheetWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
    private var isSubmitting = false

    init(machine: String) {
        self.machine = machine
        window.contentView = form
        window.setContentSize(form.fittingSize)
        window.setAccessibilityIdentifier("sheet.\(Forms.machineExec.id)")
        window.canDismiss = { [weak self] in self?.isSubmitting == false }
        window.initialFirstResponder = form.control(Arguments.machineExecCmd, as: NSTextField.self)
        form.onConfirm = { [weak self] in self?.confirm() }
        form.onCancel = { [weak self] in self?.close() }
    }

    func begin(on parent: NSWindow) {
        parent.beginSheet(window) { [weak self] _ in self?.onClose() }
    }

    func close() {
        window.sheetParent?.endSheet(window)
    }

    func submit(work: @escaping () async -> Result<CommandHandle, Failure>, then: @escaping (Result<CommandHandle, Failure>) -> Void) {
        guard !isSubmitting else { return }
        isSubmitting = true
        form.isBusy = true
        form.showError(nil)
        Task { [weak self] in
            let result = await work()
            self?.isSubmitting = false
            self?.form.isBusy = false
            then(result)
        }
    }

    func showError(_ text: String) {
        form.showError(text)
    }

    private func confirm() {
        guard !isSubmitting else { return }
        let text = { (argument: Argument) -> String? in
            let value = self.form.control(argument, as: NSTextField.self).stringValue.trimmingCharacters(in: .whitespaces)
            return value.isEmpty ? nil : value
        }
        let cmd: [String]
        do {
            cmd = try ShellWords.split(text(Arguments.machineExecCmd) ?? "")
        } catch {
            form.showError((error as? ShellWords.Problem)?.message ?? "\(error)")
            return
        }
        form.showError(nil)
        onConfirm(
            MachineExecArgs(
                interactive: false, tty: false, user: text(Arguments.machineExecUser), workdir: text(Arguments.machineExecWorkdir),
                env: form.control(Arguments.machineExecEnv, as: KeyValueTable.self).specs, machine: machine, cmd: cmd))
    }
}
