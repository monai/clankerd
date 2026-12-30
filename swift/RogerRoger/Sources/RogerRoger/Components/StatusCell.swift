import AppKit

enum StatusTone {
    case running, stopped, pending, failed

    var color: NSColor {
        switch self {
        case .running: .systemGreen
        case .stopped: .systemGray
        case .pending: .systemOrange
        case .failed: .systemRed
        }
    }
}

final class StatusCell: NSStackView {
    init(word: String, tone: StatusTone, id: String? = nil) {
        super.init(frame: .zero)
        orientation = .horizontal
        alignment = .centerY
        spacing = 4
        let dot = NSImageView(image: NSImage(systemSymbolName: "circle.fill", accessibilityDescription: nil)!)
        dot.contentTintColor = tone.color
        dot.symbolConfiguration = .init(pointSize: 7, weight: .regular)
        let label = NSTextField(labelWithString: word)
        if let id { label.setAccessibilityIdentifier(id) }
        addArrangedSubview(dot)
        addArrangedSubview(label)
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }
}
