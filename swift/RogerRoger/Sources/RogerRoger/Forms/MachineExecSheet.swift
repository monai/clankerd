import AppKit
import ClankerdFFI

@MainActor
final class MachineExecSheet: PresentedSheet {
    var onConfirm: (MachineExecArgs) -> Void = { _ in }
    var onClose: () -> Void = {}
    private let machine: String
    private let form = FormView(spec: Forms.machineExec)
    private let window = SheetWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)

    init(machine: String) {
        self.machine = machine
        window.contentView = form
        window.setContentSize(form.fittingSize)
        window.setAccessibilityIdentifier("sheet.\(Forms.machineExec.id)")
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

    private func confirm() {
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
