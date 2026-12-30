import AppKit

final class ConsoleView: NSStackView {
    private let textView: NSTextView
    private let load: () -> String

    init(id: String, reloadTitle: String, load: @escaping () -> String) {
        self.load = load
        let scroll = NSTextView.scrollableTextView()
        textView = scroll.documentView as! NSTextView
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .trailing
        spacing = 6
        textView.isEditable = false
        textView.font = .monospacedSystemFont(ofSize: NSFont.smallSystemFontSize, weight: .regular)
        textView.setAccessibilityIdentifier(id)
        scroll.borderType = .bezelBorder
        scroll.widthAnchor.constraint(equalToConstant: 420).isActive = true
        scroll.heightAnchor.constraint(equalToConstant: 100).isActive = true
        let reload = NSButton(title: reloadTitle, target: self, action: #selector(reloadText))
        reload.setAccessibilityIdentifier("\(id).reload")
        addArrangedSubview(scroll)
        addArrangedSubview(reload)
        reloadText()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    @objc private func reloadText() { textView.string = load() }
}
