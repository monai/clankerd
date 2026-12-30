import AppKit

struct BatchResult {
    let target: String
    let error: String?
}

final class BatchResultSheet: NSObject, NSTableViewDataSource, NSTableViewDelegate {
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
        for (column, title) in [("target", "Target"), ("result", "Result")] {
            let tableColumn = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(column))
            tableColumn.title = title
            table.addTableColumn(tableColumn)
        }
        table.dataSource = sheet
        table.delegate = sheet
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.borderType = .bezelBorder
        let done = NSButton(title: "Done", target: sheet, action: #selector(close))
        done.keyEquivalent = "\r"
        done.setAccessibilityIdentifier("sheet.\(id).done")

        let content = verticalStack([heading, scroll, done], spacing: 12)
        content.alignment = .trailing
        content.edgeInsets = NSEdgeInsets(top: 16, left: 16, bottom: 16, right: 16)
        scroll.widthAnchor.constraint(equalToConstant: 388).isActive = true
        scroll.heightAnchor.constraint(equalToConstant: 140).isActive = true
        heading.widthAnchor.constraint(equalTo: scroll.widthAnchor).isActive = true
        window.contentView = content
        window.setContentSize(content.fittingSize)
        sheet.window = window
        current = sheet
        parent.beginSheet(window)
    }

    nonisolated(unsafe) private static var current: BatchResultSheet?

    @objc private func close() {
        guard let window, let parent = window.sheetParent else { return }
        parent.endSheet(window)
        Self.current = nil
    }

    func numberOfRows(in tableView: NSTableView) -> Int { results.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let result = results[row]
        let text = tableColumn!.identifier.rawValue == "target" ? result.target : (result.error ?? "Succeeded")
        let label = NSTextField(labelWithString: text)
        label.setAccessibilityIdentifier("sheet.\(id).\(tableColumn!.identifier.rawValue).\(row)")
        if result.error != nil, tableColumn!.identifier.rawValue == "result" { label.textColor = .systemRed }
        return label
    }
}
