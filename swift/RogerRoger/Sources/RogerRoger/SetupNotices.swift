import AppKit
import ClankerdFFI

final class SetupNotices: NSStackView {
    private static let libkrunCommand = "brew install libkrun libkrunfw"

    var onInstallHelper: () -> Void = {}
    private let helperStatus = NSTextField.message()
    private let helperButton = NSButton(title: "", target: nil, action: nil)
    private let libkrunStatus = NSTextField.message()
    private let helperRow: NSStackView
    private let libkrunRow: NSStackView

    init() {
        let copy = NSButton(title: "Copy Command", target: nil, action: nil)
        helperRow = NSStackView(views: [Self.icon(), helperStatus, helperButton])
        libkrunRow = NSStackView(views: [Self.icon(), libkrunStatus, copy])
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .width
        spacing = 0
        for row in [helperRow, libkrunRow] {
            row.alignment = .firstBaseline
            row.edgeInsets = NSEdgeInsets(top: 8, left: 12, bottom: 8, right: 12)
            addArrangedSubview(row)
        }
        helperStatus.setAccessibilityIdentifier("helper.status")
        helperButton.setAccessibilityIdentifier("helper.install")
        helperButton.target = self
        helperButton.action = #selector(installHelper)
        libkrunStatus.setAccessibilityIdentifier("libkrun.status")
        libkrunStatus.stringValue = "libkrun is missing, so machines cannot start. Install it with Homebrew: \(Self.libkrunCommand)"
        copy.setAccessibilityIdentifier("libkrun.copy")
        copy.target = self
        copy.action = #selector(copyCommand)
        update(store: nil)
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    func update(store: EngineStore?) {
        libkrunRow.isHidden = !(store?.libkrunMissing ?? false)
        helperButton.isEnabled = !(store?.isHelperBusy ?? false)
        helperButton.isHidden = false
        helperRow.isHidden = false
        if let failure = store?.helperFailure {
            helperStatus.stringValue = "The network helper's status is unavailable: \(failure.text)"
            helperButton.isHidden = true
            return
        }
        guard let record = store?.helper else {
            helperRow.isHidden = true
            return
        }
        switch record.state {
        case .ready:
            helperRow.isHidden = true
        case .notInstalled:
            helperStatus.stringValue = "Network helper not installed. It connects machines to virtual networks, so machines with a network cannot start without it."
            helperButton.title = "Install Network Helper"
        case .notRunning:
            helperStatus.stringValue = "Network helper installed but not running, so machines with a network cannot start. Restart it in Settings ▸ Network Helper."
            helperButton.isHidden = true
        case .mismatch:
            helperStatus.stringValue = "Network helper \(record.installedVersion ?? "unknown version") is not this app's version (\(record.version)). Reinstall it to match this app."
            helperButton.title = "Reinstall Network Helper"
        }
    }

    private static func icon() -> NSImageView {
        let icon = NSImageView(image: NSImage(systemSymbolName: "exclamationmark.triangle", accessibilityDescription: "Notice")!)
        icon.contentTintColor = .systemOrange
        return icon
    }

    @objc private func installHelper() {
        onInstallHelper()
    }

    @objc private func copyCommand() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(Self.libkrunCommand, forType: .string)
    }
}
