import AppKit

final class TableEmptyState: NSView {
    let table: NSTableView
    private let overlay: NSStackView

    var isEmpty = true {
        didSet { overlay.isHidden = !isEmpty }
    }

    init(id: String, table: NSTableView, title: String, message: String) {
        self.table = table
        table.setAccessibilityIdentifier(id)
        let heading = NSTextField(labelWithString: title)
        heading.font = .preferredFont(forTextStyle: .title2)
        heading.textColor = .secondaryLabelColor
        overlay = verticalStack([heading, NSTextField.message(message)], spacing: 4)
        overlay.alignment = .centerX
        super.init(frame: .zero)
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.borderType = .bezelBorder
        for view in [scroll, overlay] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: topAnchor),
            scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            overlay.centerXAnchor.constraint(equalTo: centerXAnchor),
            overlay.centerYAnchor.constraint(equalTo: centerYAnchor, constant: 12),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}
