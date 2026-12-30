import AppKit

/// A read-only text view that follows appended output.
@MainActor
final class OutputView {
    let view: NSScrollView
    private let textView: NSTextView

    init(id: String, size: NSSize) {
        view = NSTextView.scrollableTextView()
        textView = view.documentView as! NSTextView
        view.borderType = .bezelBorder
        textView.isEditable = false
        textView.font = .monospacedSystemFont(ofSize: NSFont.smallSystemFontSize, weight: .regular)
        textView.setAccessibilityIdentifier(id)
        view.widthAnchor.constraint(equalToConstant: size.width).isActive = true
        view.heightAnchor.constraint(equalToConstant: size.height).isActive = true
    }

    func append(_ data: Data) {
        let follows = NSMaxY(view.documentVisibleRect) >= NSMaxY(textView.frame) - 1
        textView.textStorage?.append(NSAttributedString(string: String(decoding: data, as: UTF8.self), attributes: [
            .font: textView.font!, .foregroundColor: NSColor.textColor,
        ]))
        if follows { textView.scrollToEndOfDocument(nil) }
    }
}
