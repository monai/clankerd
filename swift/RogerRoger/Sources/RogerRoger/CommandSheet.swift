import AppKit
import ClankerdFFI

@MainActor
final class CommandSheet: PresentedSheet {
    struct Notes {
        let whileRunning: String
        let afterwards: String
    }

    var onClose: () -> Void = {}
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
    private let content: NSStackView
    private let rerun: (() async -> Result<CommandHandle, Failure>)?
    private let notes: Notes?
    private let output: OutputView?
    private let stdout: OutputView?
    private let stderr: OutputView?
    private let stdoutBox: NSView?
    private let stderrBox: NSView?
    private let stateLabel = NSTextField.message()
    private let exitCodeLabel: NSTextField
    private let exitCodeRow: NSStackView
    private let noteLabel = NSTextField.message()
    private let copyButton = NSButton(title: "Copy Output", target: nil, action: nil)
    private let runAgainButton = NSButton(title: "Run Again", target: nil, action: nil)
    private let stopButton: NSButton
    private let doneButton: NSButton
    private var streamChoice: NSSegmentedControl?
    private var handle: CommandHandle
    private var cancelling: Task<Void, Never>?
    private var forced = false
    private var streamEnded = false
    private var interrupting = false {
        didSet { render() }
    }
    private var interruptProblem: PlainError? {
        didSet { render() }
    }
    private var state = State.running {
        didSet { render() }
    }

    init(
        id: String, heading: String, combined: Bool, notes: Notes?, handle: CommandHandle,
        rerun: (() async -> Result<CommandHandle, Failure>)? = nil
    ) {
        self.handle = handle
        self.rerun = rerun
        self.notes = notes
        let size = combined ? NSSize(width: 640, height: 300) : NSSize(width: 640, height: 140)
        output = combined ? OutputView(id: "\(id).output", size: size) : nil
        stdout = combined ? nil : OutputView(id: "\(id).stdout", size: size)
        stderr = combined ? nil : OutputView(id: "\(id).stderr", size: size)
        stdoutBox = stdout.map { Self.captioned("stdout", $0) }
        stderrBox = stderr.map { Self.captioned("stderr", $0) }
        stopButton = NSButton(title: MenuCommands.Machine.stop.label, target: nil, action: nil)
        doneButton = NSButton(title: "Done", target: nil, action: nil)
        exitCodeLabel = NSTextField(labelWithString: "")
        exitCodeRow = horizontalStack([NSTextField(labelWithString: "Exit code:"), exitCodeLabel])

        window.setAccessibilityIdentifier("sheet.\(id)")
        let title = NSTextField(labelWithString: heading)
        title.font = .boldSystemFont(ofSize: NSFont.systemFontSize + 2)
        title.lineBreakMode = .byTruncatingMiddle
        title.widthAnchor.constraint(lessThanOrEqualToConstant: size.width).isActive = true
        stateLabel.setAccessibilityIdentifier("\(id).state")
        exitCodeLabel.setAccessibilityIdentifier("\(id).exit-code")
        noteLabel.setAccessibilityIdentifier("\(id).note")
        stopButton.setAccessibilityIdentifier("sheet.\(id).stop")
        doneButton.setAccessibilityIdentifier("sheet.\(id).done")
        copyButton.setAccessibilityIdentifier("sheet.\(id).copy")
        runAgainButton.setAccessibilityIdentifier("sheet.\(id).run-again")
        doneButton.keyEquivalent = "\r"

        var views: [NSView] = [title, stateLabel]
        if let output {
            views.append(output.view)
        } else {
            let choice = NSSegmentedControl(labels: ["All", "stdout", "stderr"], trackingMode: .selectOne, target: nil, action: nil)
            choice.selectedSegment = 0
            choice.setAccessibilityIdentifier("sheet.\(id).streams")
            views += [choice, stdoutBox!, stderrBox!]
            streamChoice = choice
        }
        let footer = NSStackView(views: [NSView(), copyButton, runAgainButton, stopButton, doneButton])
        content = verticalStack(views + [exitCodeRow, noteLabel, footer], spacing: 12)
        content.edgeInsets = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
        content.widthAnchor.constraint(equalToConstant: size.width + 40).isActive = true
        footer.widthAnchor.constraint(equalToConstant: size.width).isActive = true
        window.contentView = content

        window.canDismiss = { [weak self] in self?.state.isDone ?? true }
        for (button, action) in [
            (stopButton, #selector(stop)), (doneButton, #selector(close)), (copyButton, #selector(copyOutput)),
            (runAgainButton, #selector(runAgain)),
        ] {
            button.target = self
            button.action = action
        }
        streamChoice?.target = self
        streamChoice?.action = #selector(streamsChanged)
        render()
    }

    func begin(on parent: NSWindow) {
        parent.beginSheet(window) { [weak self] _ in self?.onClose() }
        Task { [weak self] in
            guard let self else { return }
            await follow(handle)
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
            endStream()
            state = .failed(PlainError(error))
            return
        }
        endStream()
        await cancelling?.value
        if cancelling != nil {
            state = .cancelled(exitCode: exitCode ?? (forced ? Self.forcedExitCode : nil))
        } else if let exitCode {
            state = .finished(exitCode)
        } else {
            state = .failed(PlainError(kind: "", detail: "The command ended without an exit code."))
        }
    }

    private func endStream() {
        streamEnded = true
        for view in [output, stdout, stderr] { view?.finish() }
    }

    /// 128 plus SIGINT: the status of a forced stop, as the design gives it.
    private static let forcedExitCode: Int32 = 130

    @objc private func stop() {
        if case .running = state, let interrupt = handle.interrupt {
            interrupting = true
            Task { [weak self] in
                let failure: (any Error)? = await Task.detached { () -> (any Error)? in
                    do { try interrupt() } catch { return error }
                    return nil
                }.value
                guard let self else { return }
                interrupting = false
                if let failure {
                    if !streamEnded { interruptProblem = PlainError(failure) }
                } else if !streamEnded, case .running = state {
                    interruptProblem = nil
                    state = .interrupted
                }
            }
        } else {
            if case .interrupted = state { forced = true }
            state = .stopping
            let cancel = handle.cancel
            cancelling = Task { await Task.detached { cancel() }.value }
        }
    }

    @objc private func runAgain() {
        guard let rerun else { return }
        for view in [output, stdout, stderr] { view?.clear() }
        cancelling = nil
        forced = false
        streamEnded = false
        interruptProblem = nil
        state = .starting
        Task { [weak self] in
            switch await rerun() {
            case .success(let opened):
                guard let self else { return }
                handle = opened
                state = .running
                await follow(opened)
            case .failure(let failure):
                self?.state = .failed(PlainError(kind: failure.kind, detail: failure.message))
            }
        }
    }

    @objc private func copyOutput() {
        guard let output else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(output.text, forType: .string)
    }

    @objc private func streamsChanged() {
        stdoutBox?.isHidden = streamChoice?.selectedSegment == 2
        stderrBox?.isHidden = streamChoice?.selectedSegment == 1
        fit()
    }

    @objc func close() {
        window.sheetParent?.endSheet(window)
    }

    private func render() {
        let isDone = state.isDone
        stateLabel.stringValue =
            switch state {
            case .starting: StatusWord.starting
            case .running:
                interruptProblem.map { "SIGINT could not be sent. \($0.text) \($0.detail)" } ?? "Running."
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
        case .running: stopButton.isEnabled = !interrupting
        case .interrupted: stopButton.isEnabled = true
        default: stopButton.isEnabled = false
        }
        doneButton.isEnabled = isDone
        stopButton.isHidden = isDone
        copyButton.isHidden = !isDone || output == nil
        runAgainButton.isHidden = !isDone || rerun == nil
        fit()
    }

    private func fit() {
        window.setContentSize(content.fittingSize)
    }

    private func showExitCode(_ code: Int32) {
        exitCodeLabel.stringValue = String(code)
        exitCodeRow.isHidden = false
    }
}
