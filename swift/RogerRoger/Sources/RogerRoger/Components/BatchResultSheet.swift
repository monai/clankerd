import AppKit

struct BatchResult {
    let target: String
    let result: String
    let error: String
    var failed: Bool { !error.isEmpty }
}

@MainActor
final class BatchResultSheet: NSObject, NSTableViewDataSource, NSTableViewDelegate {
    private static let columns: [(id: String, title: String, width: CGFloat)] = [("target", "Target", 110), ("result", "Result", 80), ("error", "Error", 370)]
    private static let tableWidth = columns.reduce(0) { $0 + $1.width }
    private let results: [BatchResult]
    private let id: String
    private var window: NSWindow?

    private init(id: String, results: [BatchResult]) {
        self.id = id
        self.results = results
    }

    static func present(on parent: NSWindow, id: String, title: String, results: [BatchResult]) {
        let sheet = BatchResultSheet(id: id, results: results)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 420, height: 240), styleMask: [.titled], backing: .buffered, defer: false)
        window.setAccessibilityIdentifier("sheet.\(id)")
        let heading = NSTextField(labelWithString: title)
        heading.font = .boldSystemFont(ofSize: NSFont.systemFontSize + 2)

        let table = NSTableView()
        for column in Self.columns {
            let tableColumn = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(column.id))
            tableColumn.title = column.title
            tableColumn.width = column.width
            table.addTableColumn(tableColumn)
        }
        table.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
        table.setAccessibilityIdentifier("sheet.\(id).table")
        table.dataSource = sheet
        table.delegate = sheet
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.borderType = .bezelBorder
        let copy = NSButton(title: MenuCommands.Edit.copy.label, target: sheet, action: #selector(copyRows))
        copy.setAccessibilityIdentifier("sheet.\(id).copy")
        let done = NSButton(title: "Done", target: sheet, action: #selector(close))
        done.keyEquivalent = "\r"
        done.setAccessibilityIdentifier("sheet.\(id).done")
        let buttons = NSStackView(views: [NSView(), copy, done])
        buttons.spacing = 12

        let content = verticalStack([heading, scroll, buttons], spacing: 12)
        content.edgeInsets = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
        scroll.widthAnchor.constraint(equalToConstant: Self.tableWidth).isActive = true
        scroll.heightAnchor.constraint(equalToConstant: 140).isActive = true
        heading.widthAnchor.constraint(equalTo: scroll.widthAnchor).isActive = true
        buttons.widthAnchor.constraint(equalTo: scroll.widthAnchor).isActive = true
        window.contentView = content
        window.setContentSize(content.fittingSize)
        sheet.window = window
        // The completion handler keeps the sheet alive until it ends; AppKit holds targets and delegates weakly.
        parent.beginSheet(window) { _ in withExtendedLifetime(sheet) {} }
    }

    @objc private func copyRows() {
        let rows = [["Target", "Result", "Error"]] + results.map { [$0.target, $0.result, $0.error] }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(rows.map { $0.joined(separator: "\t") }.joined(separator: "\n"), forType: .string)
    }

    @objc private func close() {
        guard let window else { return }
        window.sheetParent?.endSheet(window)
    }

    func numberOfRows(in tableView: NSTableView) -> Int { results.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let result = results[row]
        let column = tableColumn!.identifier.rawValue
        let text =
            switch column {
            case "target": result.target
            case "result": result.result
            default: result.error
            }
        let label = NSTextField(labelWithString: text)
        label.setAccessibilityIdentifier("sheet.\(id).\(column).\(row)")
        if result.failed, column != "target" { label.textColor = .systemRed }
        return label
    }
}
