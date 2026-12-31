import AppKit
import ClankerdFFI

/// The first-launch notices at the foot of the window: the network helper and Homebrew's libkrun.
final class SetupNotices: NSStackView {
    private static let libkrunPath = "/opt/homebrew/opt/libkrun"
    private static let libkrunCommand = "brew install libkrun libkrunfw"

    var onInstallHelper: () -> Void = {}
    private let helperStatus = NSTextField.message()
    private let helperButton = NSButton(title: "Install Network Helper", target: nil, action: nil)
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
        update(helper: nil)
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    func update(helper: HelperStatusRecord?) {
        libkrunRow.isHidden = FileManager.default.fileExists(atPath: Self.libkrunPath)
        helperRow.isHidden = helper.map(NetworkHelper.isReady) ?? true
        guard let helper else { return }
        if !helper.installed {
            helperStatus.stringValue = "Network helper not installed. It connects machines to virtual networks, so machines with a network cannot start without it."
            helperButton.title = "Install Network Helper"
        } else {
            helperStatus.stringValue = "Network helper \(NetworkHelper.status(helper).lowercased()). Reinstall it to match this app."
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
