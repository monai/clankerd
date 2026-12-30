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

extension InspectorRow {
    /// One row per non-empty value; a row's id gets the value's index when `indexed`, and only the first shows the label.
    static func rows(id: String, label: String, values: [String], indexed: Bool = false, copyable: Bool = false, empty: String? = nil) -> [InspectorRow] {
        let shown = values.filter { !$0.isEmpty }
        if shown.isEmpty { return empty.map { [InspectorRow(id: id, label: label, value: $0)] } ?? [] }
        return shown.enumerated().map { index, value in
            InspectorRow(id: indexed ? "\(id).\(index)" : id, label: index == 0 ? label : "", value: value, copyable: copyable)
        }
    }
}

/// `update` keeps each section's disclosure state and each unchanged value's text selection.
final class InspectorView: NSStackView {
    private let idPrefix: String
    private let copyTitle: String
    private var sectionViews: [String: InspectorSectionView] = [:]

    init(idPrefix: String, copyTitle: String, sections: [InspectorSection] = []) {
        self.idPrefix = idPrefix
        self.copyTitle = copyTitle
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 12
        update(sections: sections)
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    func update(sections: [InspectorSection]) {
        let views = sections.map { section in
            let view = sectionViews[section.id] ?? InspectorSectionView(idPrefix: idPrefix, copyTitle: copyTitle, id: section.id)
            view.update(section)
            return view
        }
        sectionViews = Dictionary(uniqueKeysWithValues: zip(sections.map(\.id), views))
        if !arrangedSubviews.elementsEqual(views, by: ===) {
            arrangedSubviews.forEach { $0.removeFromSuperview() }
            views.forEach(addArrangedSubview)
        }
    }
}

private final class InspectorRowViews {
    let label = NSTextField(labelWithString: "")
    let value = NSTextField(wrappingLabelWithString: "")
    let copy: CopyButton?
    let content: NSView

    init(idPrefix: String, copyTitle: String, row: InspectorRow) {
        label.textColor = .secondaryLabelColor
        value.isSelectable = true
        value.preferredMaxLayoutWidth = 120
        value.setAccessibilityIdentifier("\(idPrefix).\(row.id)")
        var cell: [NSView] = [value]
        if row.copyable {
            let button = CopyButton(title: copyTitle)
            button.setAccessibilityIdentifier("\(idPrefix).\(row.id).copy")
            cell.append(button)
            copy = button
        } else {
            copy = nil
        }
        content = horizontalStack(cell)
    }

    func update(_ row: InspectorRow) {
        if label.stringValue != row.label { label.stringValue = row.label }
        if value.stringValue != row.value {
            value.stringValue = row.value
            value.invalidateIntrinsicContentSize()
        }
        copy?.value = row.value
    }
}

private final class InspectorSectionView: NSStackView {
    private let idPrefix: String
    private let copyTitle: String
    private let triangle: DisclosureButton
    private let title = NSButton()
    private let grid = NSGridView()
    private var rowViews: [String: InspectorRowViews] = [:]
    private var rowIDs: [String] = []

    init(idPrefix: String, copyTitle: String, id: String) {
        self.idPrefix = idPrefix
        self.copyTitle = copyTitle
        triangle = DisclosureButton(grid: grid)
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 6
        grid.columnSpacing = 8
        grid.rowSpacing = 4
        triangle.setAccessibilityIdentifier("\(idPrefix).\(id)")
        // The title is a borderless button that clicks the triangle, so it toggles too.
        title.target = triangle
        title.action = #selector(NSControl.performClick(_:))
        title.isBordered = false
        title.font = .boldSystemFont(ofSize: NSFont.systemFontSize)
        title.setAccessibilityIdentifier("\(idPrefix).\(id).title")
        addArrangedSubview(horizontalStack([triangle, title]))
        addArrangedSubview(grid)
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    func update(_ section: InspectorSection) {
        title.title = section.title
        triangle.setAccessibilityLabel(section.title)
        let ids = section.rows.map { "\($0.id)|\($0.copyable)" }
        if ids != rowIDs {
            for _ in 0..<grid.numberOfRows { grid.removeRow(at: 0) }
            let old = rowViews
            old.values.forEach {
                $0.label.removeFromSuperview()
                $0.content.removeFromSuperview()
            }
            rowViews = Dictionary(
                uniqueKeysWithValues: zip(ids, section.rows).map { key, row in
                    (key, old[key] ?? InspectorRowViews(idPrefix: idPrefix, copyTitle: copyTitle, row: row))
                })
            for key in ids {
                let views = rowViews[key]!
                grid.addRow(with: [views.label, views.content])
                grid.cell(for: views.label)?.xPlacement = .trailing
            }
            rowIDs = ids
        }
        for (key, row) in zip(ids, section.rows) { rowViews[key]!.update(row) }
    }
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
    var value = ""

    init(title: String, value: String = "") {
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
