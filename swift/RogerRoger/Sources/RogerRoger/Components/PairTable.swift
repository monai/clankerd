import AppKit

class PairTable: NSStackView, NSTableViewDataSource, NSTableViewDelegate, NSTextFieldDelegate {
    private let table = NSTableView()
    private let errorLabel = NSTextField.message(color: .systemRed)
    private let bar = AddRemoveBar(width: 420)
    private(set) var rows: [(String, String)] = []

    init(columns: [(title: String, placeholder: String)], rows: [(String, String)] = []) {
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 4
        for (index, column) in columns.enumerated() {
            let tableColumn = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(String(index)))
            tableColumn.title = column.title
            tableColumn.headerToolTip = column.placeholder
            table.addTableColumn(tableColumn)
        }
        table.dataSource = self
        table.delegate = self
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.borderType = .bezelBorder
        scroll.widthAnchor.constraint(equalToConstant: 420).isActive = true
        scroll.heightAnchor.constraint(equalToConstant: 110).isActive = true
        bar.onAdd = { [unowned self] in add() }
        bar.onRemove = { [unowned self] in remove() }
        bar.canRemove = false
        for view in [scroll, bar, errorLabel] { addArrangedSubview(view) }
        setCustomSpacing(0, after: scroll)
        self.rows = rows
        placeholders = columns.map(\.placeholder)
        table.reloadData()
        refresh()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    private var placeholders: [String] = []

    func errorText() -> String? { nil }

    func numberOfRows(in tableView: NSTableView) -> Int { rows.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let column = Int(tableColumn!.identifier.rawValue)!
        let field = NSTextField(string: column == 0 ? rows[row].0 : rows[row].1)
        field.isBordered = false
        field.drawsBackground = false
        field.placeholderString = placeholders[column]
        field.delegate = self
        return field
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        bar.canRemove = table.selectedRow >= 0
    }

    func controlTextDidChange(_ notification: Notification) {
        let field = notification.object as! NSTextField
        let row = table.row(for: field)
        let column = table.column(for: field)
        guard rows.indices.contains(row), column >= 0 else { return }
        if column == 0 { rows[row].0 = field.stringValue } else { rows[row].1 = field.stringValue }
        refresh()
    }

    private func add() {
        rows.append(("", ""))
        table.reloadData()
        table.selectRowIndexes([rows.count - 1], byExtendingSelection: false)
        window?.makeFirstResponder(table.view(atColumn: 0, row: rows.count - 1, makeIfNecessary: true))
        refresh()
    }

    private func remove() {
        guard rows.indices.contains(table.selectedRow) else { return }
        rows.remove(at: table.selectedRow)
        table.reloadData()
        bar.canRemove = false
        refresh()
    }

    private func refresh() {
        let text = errorText()
        errorLabel.stringValue = text ?? ""
        errorLabel.isHidden = text == nil
    }
}

final class KeyValueTable: PairTable {
    init(rows: [(String, String)] = []) {
        super.init(columns: [("Key", "NAME"), ("Value", "value")], rows: rows)
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    override func errorText() -> String? {
        var seen = Set<String>()
        let duplicate = rows.map(\.0).filter { !$0.isEmpty }.first { !seen.insert($0).inserted }
        return duplicate.map { "Duplicate key \"\($0)\"." }
    }
}

final class SocketBindingList: PairTable {
    init(rows: [(String, String)] = []) {
        super.init(columns: [("Host socket", "/host/path.sock"), ("Machine path", "/path/in/machine.sock")], rows: rows)
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }
}
