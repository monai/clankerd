import AppKit

@MainActor
final class OutputView {
    let view: NSScrollView
    private let textView: NSTextView
    private var undecoded = Data()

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

    var text: String { textView.string }

    func append(_ data: Data) {
        undecoded += data
        let keep = Self.incompleteTail(of: undecoded)
        show(undecoded.dropLast(keep))
        undecoded = undecoded.suffix(keep)
    }

    /// Shows what an ended stream left undecoded.
    func finish() {
        show(undecoded)
        undecoded = Data()
    }

    func clear() {
        undecoded = Data()
        textView.string = ""
    }

    private func show(_ bytes: some Collection<UInt8>) {
        guard !bytes.isEmpty else { return }
        let follows = NSMaxY(view.documentVisibleRect) >= NSMaxY(textView.frame) - 1
        textView.textStorage?.append(NSAttributedString(string: String(decoding: bytes, as: UTF8.self), attributes: [
            .font: textView.font!, .foregroundColor: NSColor.textColor,
        ]))
        if follows { textView.scrollToEndOfDocument(nil) }
    }

    /// The length of a multibyte character cut off at the end, which the next chunk completes.
    private static func incompleteTail(of data: Data) -> Int {
        guard !data.isEmpty else { return 0 }
        for length in 1...min(3, data.count) {
            let byte = data[data.endIndex - length]
            if byte & 0xC0 == 0x80 { continue }
            let expected = byte >= 0xF0 ? 4 : byte >= 0xE0 ? 3 : byte >= 0xC0 ? 2 : 1
            return expected > length ? length : 0
        }
        return 0
    }
}
