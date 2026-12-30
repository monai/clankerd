import AppKit

struct InspectorRow {
    let id: String
    let label: String
    let value: String
    var copyable = false
}

struct InspectorSection {
    let id: String
    let title: String
    let rows: [InspectorRow]
}

final class InspectorView: NSStackView {
    init(idPrefix: String, copyTitle: String, sections: [InspectorSection]) {
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 12
        for section in sections {
            let grid = NSGridView(views: section.rows.map { row in
                let value = NSTextField(labelWithString: row.value)
                value.isSelectable = true
                value.setAccessibilityIdentifier("\(idPrefix).\(row.id)")
                var cell: [NSView] = [value]
                if row.copyable {
                    let copy = CopyButton(title: copyTitle, value: row.value)
                    copy.setAccessibilityIdentifier("\(idPrefix).\(row.id).copy")
                    cell.append(copy)
                }
                let label = NSTextField(labelWithString: row.label)
                label.textColor = .secondaryLabelColor
                return [label, horizontalStack(cell)]
            })
            grid.columnSpacing = 8
            grid.rowSpacing = 4
            grid.column(at: 0).xPlacement = .trailing

            let triangle = DisclosureButton(grid: grid)
            triangle.setAccessibilityLabel(section.title)
            triangle.setAccessibilityIdentifier("\(idPrefix).\(section.id)")
            // The title is a borderless button that clicks the triangle, so it toggles too.
            let title = NSButton(title: section.title, target: triangle, action: #selector(NSControl.performClick(_:)))
            title.isBordered = false
            title.font = .boldSystemFont(ofSize: NSFont.systemFontSize)
            title.setAccessibilityIdentifier("\(idPrefix).\(section.id).title")
            addArrangedSubview(verticalStack([horizontalStack([triangle, title]), grid], spacing: 6))
        }
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }
}

private final class DisclosureButton: NSButton {
    private let grid: NSGridView

    init(grid: NSGridView) {
        self.grid = grid
        super.init(frame: .zero)
        setButtonType(.pushOnPushOff)
        bezelStyle = .disclosure
        title = ""
        state = .on
        target = self
        action = #selector(toggle)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    @objc private func toggle() { grid.isHidden = state == .off }
}

final class CopyButton: NSButton {
    private let value: String

    init(title: String, value: String) {
        self.value = value
        super.init(frame: .zero)
        self.title = title
        bezelStyle = .accessoryBarAction
        controlSize = .small
        target = self
        action = #selector(copyValue)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    @objc private func copyValue() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(value, forType: .string)
    }
}

func horizontalStack(_ views: [NSView], spacing: CGFloat = 6) -> NSStackView {
    let stack = NSStackView(views: views)
    stack.orientation = .horizontal
    stack.alignment = .firstBaseline
    stack.spacing = spacing
    return stack
}
