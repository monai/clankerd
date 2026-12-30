import AppKit
import ClankerdFFI

/// A command's live output, its exit code and Stop. It follows one `CommandHandle` from `open` to the end.
@MainActor
final class CommandSheet: PresentedSheet {
    struct Notes {
        let whileRunning: String
        let afterwards: String
    }

    var onClose: () -> Void = {}
    /// The command did not start: the sheet closes and reports why.
    var onFailure: (PlainError) -> Void = { _ in }
    private enum State {
        case starting, running, interrupted, stopping
        case finished(Int32)
        case cancelled(exitCode: Int32?)
        case failed(PlainError)

        var isDone: Bool {
            switch self {
            case .finished, .cancelled, .failed: true
            default: false
            }
        }
    }

    private let window = SheetWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
    private let open: () async throws -> CommandHandle
    private let notes: Notes?
    private let output: OutputView?
    private let stdout: OutputView?
    private let stderr: OutputView?
    private let stateLabel = NSTextField.message()
    private let exitCodeLabel: NSTextField
    private let exitCodeRow: NSStackView
    private let noteLabel = NSTextField.message()
    private let stopButton: NSButton
    private let doneButton: NSButton
    private var handle: CommandHandle?
    private var cancelling: Task<Void, Never>?
    private var state = State.starting {
        didSet { render() }
    }

    init(id: String, heading: String, combined: Bool, notes: Notes?, open: @escaping () async throws -> CommandHandle) {
        self.open = open
        self.notes = notes
        let size = combined ? NSSize(width: 640, height: 300) : NSSize(width: 640, height: 140)
        output = combined ? OutputView(id: "\(id).output", size: size) : nil
        stdout = combined ? nil : OutputView(id: "\(id).stdout", size: size)
        stderr = combined ? nil : OutputView(id: "\(id).stderr", size: size)
        stopButton = NSButton(title: MenuCommands.Machine.stop.label, target: nil, action: nil)
        doneButton = NSButton(title: "Done", target: nil, action: nil)
        exitCodeLabel = NSTextField(labelWithString: "")
        exitCodeRow = horizontalStack([NSTextField(labelWithString: "Exit code:"), exitCodeLabel])

        window.setAccessibilityIdentifier("sheet.\(id)")
        window.canDismiss = { [weak self] in self?.state.isDone ?? true }
        let title = NSTextField(labelWithString: heading)
        title.font = .boldSystemFont(ofSize: NSFont.systemFontSize + 2)
        stateLabel.setAccessibilityIdentifier("\(id).state")
        exitCodeLabel.setAccessibilityIdentifier("\(id).exit-code")
        noteLabel.setAccessibilityIdentifier("\(id).note")
        stopButton.setAccessibilityIdentifier("sheet.\(id).stop")
        doneButton.setAccessibilityIdentifier("sheet.\(id).done")
        doneButton.keyEquivalent = "\r"
        stopButton.target = self
        stopButton.action = #selector(stop)
        doneButton.target = self
        doneButton.action = #selector(close)

        let streams: [NSView] =
            if let output { [output.view] } else { [Self.captioned("stdout", stdout!), Self.captioned("stderr", stderr!)] }
        let footer = NSStackView(views: [NSView(), stopButton, doneButton])
        let content = verticalStack([title, stateLabel] + streams + [exitCodeRow, noteLabel, footer], spacing: 12)
        content.edgeInsets = NSEdgeInsets(top: 16, left: 16, bottom: 16, right: 16)
        footer.widthAnchor.constraint(equalToConstant: size.width).isActive = true
        window.contentView = content
        window.setContentSize(content.fittingSize)
        render()
    }

    func begin(on parent: NSWindow) {
        parent.beginSheet(window) { [weak self] _ in self?.onClose() }
        Task { [weak self] in
            guard let self else { return }
            do {
                let opened = try await open()
                handle = opened
                state = .running
                await follow(opened)
            } catch {
                close()
                onFailure(PlainError(error))
            }
        }
    }

    private static func captioned(_ caption: String, _ output: OutputView) -> NSView {
        verticalStack([NSTextField(labelWithString: caption), output.view], spacing: 4)
    }

    private func follow(_ handle: CommandHandle) async {
        var exitCode: Int32?
        do {
            for try await chunk in handle.chunks {
                switch chunk {
                case .stdout(let data): (output ?? stdout)?.append(data)
                case .stderr(let data): (output ?? stderr)?.append(data)
                case .exit(let code): exitCode = code
                }
            }
        } catch {
            state = .failed(PlainError(error))
            return
        }
        await cancelling?.value
        if cancelling != nil {
            state = .cancelled(exitCode: handle.interrupt == nil ? nil : Self.interruptedExitCode)
        } else if let exitCode {
            state = .finished(exitCode)
        } else {
            state = .failed(PlainError(kind: "", detail: "The command ended without an exit code."))
        }
    }

    /// What a shell reports for a process the second Ctrl-C ended: 128 plus SIGINT.
    private static let interruptedExitCode: Int32 = 130

    @objc private func stop() {
        guard let handle else { return }
        if case .running = state, let interrupt = handle.interrupt {
            state = .interrupted
            Task { [weak self] in
                do { try await Task.detached { try interrupt() }.value } catch { self?.onFailure(PlainError(error)) }
            }
        } else {
            state = .stopping
            cancelling = Task { await Task.detached { handle.cancel() }.value }
        }
    }

    @objc func close() {
        window.sheetParent?.endSheet(window)
    }

    private func render() {
        let isDone = state.isDone
        stateLabel.stringValue =
            switch state {
            case .starting: StatusWord.starting
            case .running: "Running."
            case .interrupted: "SIGINT sent. Waiting for the command."
            case .stopping: StatusWord.stopping
            case .finished: "Finished."
            case .cancelled: "Cancelled."
            case .failed(let error): "\(error.headline). \(error.text)"
            }
        exitCodeRow.isHidden = true
        switch state {
        case .finished(let code): showExitCode(code)
        case .cancelled(let code?): showExitCode(code)
        default: break
        }
        noteLabel.stringValue = notes.map { isDone ? $0.afterwards : $0.whileRunning } ?? ""
        noteLabel.isHidden = notes == nil
        stopButton.title = if case .interrupted = state { "Force \(MenuCommands.Machine.stop.label)" } else { MenuCommands.Machine.stop.label }
        switch state {
        case .running, .interrupted: stopButton.isEnabled = true
        default: stopButton.isEnabled = false
        }
        doneButton.isEnabled = isDone
        stopButton.isHidden = isDone
    }

    private func showExitCode(_ code: Int32) {
        exitCodeLabel.stringValue = String(code)
        exitCodeRow.isHidden = false
    }
}
