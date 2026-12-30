import AppKit
import ClankerdFFI

/// A right-click selects the row under it, so the context menu acts on it.
private final class RowTable: NSTableView {
    override func menu(for event: NSEvent) -> NSMenu? {
        let row = row(at: convert(event.locationInWindow, from: nil))
        if row >= 0, !isRowSelected(row) { selectRowIndexes([row], byExtendingSelection: false) }
        return super.menu(for: event)
    }
}

final class PageViewController: NSViewController, NSTableViewDataSource, NSTableViewDelegate {
    let page: SidebarPage
    var onSelectionChange: () -> Void = {}
    private let store: EngineStore
    private let table = RowTable()
    private var rows: [PageRow] = []
    /// The row to select once it appears; dropped after the next render or when the user selects.
    private var revealKey: String?
    private var isRendering = false

    init(page: SidebarPage, store: EngineStore) {
        self.page = page
        self.store = store
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func loadView() {
        for column in page.columns {
            let tableColumn = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(column.id))
            tableColumn.title = column.title
            if column.isStatus { tableColumn.width = 190 }
            tableColumn.headerCell.setAccessibilityIdentifier("table.\(page.rawValue).column.\(column.id)")
            table.addTableColumn(tableColumn)
        }
        table.allowsMultipleSelection = true
        table.dataSource = self
        table.delegate = self
        table.menu = GeneratedMenus.contextMenu(for: page, appName: AppDelegate.appName)
        table.setAccessibilityIdentifier("table.\(page.rawValue)")
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        view = scroll
    }

    var selectedKeys: [String] {
        table.selectedRowIndexes.map { rows[$0].key }
    }

    func render() {
        isRendering = true
        defer { isRendering = false }
        let selected = Set(selectedKeys)
        rows = store.rows
        table.reloadData()
        table.selectRowIndexes(IndexSet(rows.indices.filter { selected.contains(rows[$0].key) }), byExtendingSelection: false)
        revealPending()
        revealKey = nil
        onSelectionChange()
    }

    func reveal(key: String) {
        revealKey = key
        revealPending()
    }

    private func revealPending() {
        guard let key = revealKey, let row = rows.firstIndex(where: { $0.key == key }) else { return }
        revealKey = nil
        table.selectRowIndexes([row], byExtendingSelection: false)
        table.scrollRowToVisible(row)
    }

    func numberOfRows(in tableView: NSTableView) -> Int {
        rows.count
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let id = tableColumn!.identifier.rawValue
        let column = page.columns.first { $0.id == id }!
        let content: NSView
        if column.isStatus {
            let status = store.status(ofMachineNamed: rows[row].key)
            content = StatusCell(word: status?.word ?? rows[row].cells[id]!, tone: status?.tone ?? .stopped)
        } else {
            content = NSTextField(labelWithString: rows[row].cells[id]!)
        }
        let cell = NSTableCellView()
        cell.addSubview(content)
        content.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            content.leadingAnchor.constraint(equalTo: cell.leadingAnchor, constant: 2),
            content.trailingAnchor.constraint(lessThanOrEqualTo: cell.trailingAnchor, constant: -2),
            content.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
        ])
        return cell
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        guard !isRendering else { return }
        revealKey = nil
        onSelectionChange()
    }
}
