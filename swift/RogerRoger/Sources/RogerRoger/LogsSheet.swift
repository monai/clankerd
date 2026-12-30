import AppKit
import ClankerdFFI

@MainActor
final class LogsSheet {
    var onClose: () -> Void = {}
    private let window = LogsWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
    private let console: ConsoleView

    init(store: EngineStore, machine: String) {
        let id = "sheet.machine.logs"
        console = ConsoleView(
            id: "\(id).console", reloadTitle: MenuCommands.View.reload.label, saveTitle: "Save…", fileName: "\(machine).log",
            size: NSSize(width: 640, height: 360)
        ) {
            try await store.perform { try $0.machineLogs(args: MachineLogsArgs(machine: machine)).collect().stdout }
        }
        window.setAccessibilityIdentifier(id)
        let heading = NSTextField(labelWithString: "Logs — \(machine)")
        heading.font = .boldSystemFont(ofSize: NSFont.systemFontSize + 2)
        let done = NSButton(title: "Done", target: self, action: #selector(close))
        done.keyEquivalent = "\r"
        done.setAccessibilityIdentifier("\(id).done")
        let footer = NSStackView(views: [NSView(), done])
        let content = verticalStack([heading, console, footer], spacing: 12)
        content.edgeInsets = NSEdgeInsets(top: 16, left: 16, bottom: 16, right: 16)
        footer.widthAnchor.constraint(equalTo: console.widthAnchor).isActive = true
        window.contentView = content
        window.setContentSize(content.fittingSize)
        console.onError = { [weak self] error in
            guard let self else { return }
            AlertBuilder.error(PlainError(error)).beginSheetModal(for: self.window)
        }
    }

    func begin(on parent: NSWindow) {
        parent.beginSheet(window) { [weak self] _ in self?.onClose() }
    }

    @objc private func close() {
        window.sheetParent?.endSheet(window)
    }
}

private final class LogsWindow: NSWindow {
    override func cancelOperation(_ sender: Any?) {
        sheetParent?.endSheet(self)
    }
}
