import AppKit
import ClankerdFFI

/// A right-click selects the row under it, so the context menu acts on it.
private final class RowTable: NSTableView {
    override func menu(for event: NSEvent) -> NSMenu? {
        let row = row(at: convert(event.locationInWindow, from: nil))
        if row >= 0, !isRowSelected(row) { selectRowIndexes([row], byExtendingSelection: false) }
        return super.menu(for: event)
    }

    override func keyDown(with event: NSEvent) {
        let isDelete = event.keyCode == Self.deleteKey || event.keyCode == Self.forwardDeleteKey
        if !(isDelete && NSApp.sendAction(#selector(MainWindowController.deleteSelection), to: nil, from: self)) { super.keyDown(with: event) }
    }

    private static let deleteKey: UInt16 = 51
    private static let forwardDeleteKey: UInt16 = 117
}

private final class PageTableColumn: NSTableColumn {
    let column: PageColumn

    init(_ column: PageColumn) {
        self.column = column
        super.init(identifier: NSUserInterfaceItemIdentifier(column.id))
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }
}

final class PageViewController: NSViewController, NSTableViewDataSource, NSTableViewDelegate {
    let page: SidebarPage
    var onSelectionChange: () -> Void = {}
    private let store: EngineStore
    private let table = RowTable()
    private var rows: [PageRow] = []
    private let waiting = NSTextField.message("Waiting for another image operation to finish (an agent or the CLI may be pulling)…")
    /// The key of the row to select once it appears; dropped when found, when the user selects or once the page has loaded.
    private var revealKey: String?
    private var isRendering = false
    private let emptyTitle = NSTextField(labelWithString: "")
    private let emptyMessage = NSTextField.message()
    private lazy var emptyState = verticalStack([emptyTitle, emptyMessage], spacing: 4)

    init(page: SidebarPage, store: EngineStore) {
        self.page = page
        self.store = store
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func loadView() {
        table.columnAutoresizingStyle = .firstColumnOnlyAutoresizingStyle
        for column in page.columns {
            let tableColumn = PageTableColumn(column)
            tableColumn.title = column.title
            tableColumn.minWidth = 50
            if let width = column.width {
                tableColumn.width = width
                tableColumn.resizingMask = .userResizingMask
            }
            tableColumn.headerCell.setAccessibilityIdentifier("table.\(page.rawValue).column.\(column.id)")
            table.addTableColumn(tableColumn)
        }
        table.allowsMultipleSelection = true
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.doubleAction = #selector(rowDoubleClicked)
        table.menu = GeneratedMenus.contextMenu(for: page, appName: AppDelegate.appName)
        table.setAccessibilityIdentifier("table.\(page.rawValue)")
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        let content = NSView()
        content.addSubview(scroll)
        content.addSubview(waiting)
        content.addSubview(emptyState)
        for subview in [scroll, waiting, emptyState] { subview.translatesAutoresizingMaskIntoConstraints = false }
        emptyTitle.font = .preferredFont(forTextStyle: .title2)
        emptyTitle.textColor = .secondaryLabelColor
        (emptyTitle.stringValue, emptyMessage.stringValue) = page.emptyText
        emptyTitle.setAccessibilityIdentifier("table.\(page.rawValue).empty.title")
        emptyMessage.setAccessibilityIdentifier("table.\(page.rawValue).empty")
        emptyMessage.alignment = .center
        emptyState.alignment = .centerX
        emptyState.isHidden = true
        waiting.isHidden = true
        waiting.alignment = .center
        waiting.setAccessibilityIdentifier("table.\(page.rawValue).waiting")
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: content.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: content.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            waiting.centerXAnchor.constraint(equalTo: content.centerXAnchor),
            waiting.centerYAnchor.constraint(equalTo: content.centerYAnchor),
            waiting.widthAnchor.constraint(lessThanOrEqualToConstant: 420),
            emptyState.centerXAnchor.constraint(equalTo: content.centerXAnchor),
            emptyState.centerYAnchor.constraint(equalTo: content.centerYAnchor),
        ])
        view = content
    }

    override func viewDidLayout() {
        super.viewDidLayout()
        table.sizeToFit()
    }

    var selectedKeys: [String] {
        selectedRows.map(\.key)
    }

    var selectedRows: [PageRow] {
        table.selectedRowIndexes.map { rows[$0] }
    }

    func render() {
        isRendering = true
        defer { isRendering = false }
        let selected = Set(selectedKeys)
        rows = store.rows
        waiting.isHidden = !(rows.isEmpty && store.isLoadingSlowly)
        emptyState.isHidden = !(rows.isEmpty && store.isLoaded)
        table.reloadData()
        table.selectRowIndexes(IndexSet(rows.indices.filter { selected.contains(rows[$0].key) }), byExtendingSelection: false)
        revealPending()
        if store.isLoaded { revealKey = nil }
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
        let column = (tableColumn as! PageTableColumn).column
        let text = rows[row].cells[column.id]!
        let content: NSView
        if column.derived == .statusWord {
            let status = store.status(ofMachineNamed: rows[row].key)
            content = StatusCell(word: status?.word ?? text, tone: status?.tone ?? .stopped)
        } else {
            content = NSTextField(labelWithString: text)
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

    @objc private func rowDoubleClicked() {
        guard page == .templates, table.clickedRow >= 0 else { return }
        NSApp.sendAction(#selector(MainWindowController.createFromTemplate), to: nil, from: self)
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        guard !isRendering else { return }
        revealKey = nil
        onSelectionChange()
    }
}

private extension SidebarPage {
    var emptyText: (title: String, message: String) {
        switch self {
        case .machines: ("No Machines", "Create a Linux machine from an OCI image with + in the toolbar or File ▸ New Machine… (⌘N).")
        case .running: ("No Running Machines", "Start a machine and it appears here.")
        case .templates: ("No Templates", "Save a machine as a template, or create one with + in the toolbar.")
        case .volumes: ("No Volumes", "Create one with + in the toolbar. A volume named in a machine's mounts is created when it is needed.")
        case .networks: ("No Virtual Networks", "The first machine that uses a network creates the default one by itself.")
        case .images: ("No Images", "Pull one with + in the toolbar, or create a machine: its image is pulled for you.")
        }
    }
}
