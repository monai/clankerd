import AppKit

final class InfoLine: NSStackView {
    let label: NSTextField

    init(_ text: String) {
        label = NSTextField.message(text)
        super.init(frame: .zero)
        orientation = .horizontal
        alignment = .firstBaseline
        let icon = NSImageView(image: NSImage(systemSymbolName: "info.circle", accessibilityDescription: "Information")!)
        icon.contentTintColor = .secondaryLabelColor
        addArrangedSubview(icon)
        addArrangedSubview(label)
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }
}
