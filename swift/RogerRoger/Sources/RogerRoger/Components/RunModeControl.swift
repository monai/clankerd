import AppKit

final class RunModeControl: NSStackView {
    private let buttons: [NSButton]

    init(choices: [String]) {
        precondition(choices.count == RunMode.allCases.count, "one choice for each run mode")
        buttons = choices.map { NSButton(radioButtonWithTitle: $0, target: nil, action: nil) }
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 6
        for button in buttons {
            button.target = self
            button.action = #selector(chosen)
            addArrangedSubview(button)
        }
        buttons[0].state = .on
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    var mode: RunMode {
        RunMode.allCases[buttons.firstIndex { $0.state == .on } ?? 0]
    }

    func identify(_ id: String) {
        exposeAsGroup(id)
        for (mode, button) in zip(RunMode.allCases, buttons) { button.setAccessibilityIdentifier("\(id).\(mode)") }
    }

    @objc private func chosen(_ sender: NSButton) {
        for button in buttons { button.state = button === sender ? .on : .off }
    }
}
