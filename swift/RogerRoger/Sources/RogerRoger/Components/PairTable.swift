import AppKit

class PairTable: NSStackView, NSTableViewDataSource, NSTableViewDelegate, NSTextFieldDelegate {
    private let table = NSTableView()
    private let errorLabel = NSTextField.message(color: .systemRed)
    private let bar = AddRemoveBar(width: 420)
    private(set) var rows: [(String, String)] = []
    var onChange: (() -> Void)?
    /// Read-only when off: rows can't be edited, added or removed.
    var isEnabled = true {
        didSet {
            bar.isEnabled = isEnabled
            table.reloadData()
            bar.canRemove = false
        }
    }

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
        bar.onAdd = { [weak self] in self?.add() }
        bar.onRemove = { [weak self] in self?.remove() }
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

    /// Replaces the rows with an existing machine's.
    func load(_ rows: [(String, String)]) {
        self.rows = rows
        table.reloadData()
        refresh()
    }

    var isValid: Bool { errorText() == nil }

    func numberOfRows(in tableView: NSTableView) -> Int { rows.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let column = Int(tableColumn!.identifier.rawValue)!
        let field = NSTextField(string: column == 0 ? rows[row].0 : rows[row].1)
        field.isBordered = false
        field.drawsBackground = false
        field.placeholderString = placeholders[column]
        field.delegate = self
        field.isEnabled = isEnabled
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
        onChange?()
    }
}

final class KeyValueTable: PairTable {
    init(rows: [(String, String)] = []) {
        super.init(columns: [("Key", "NAME"), ("Value", "value")], rows: rows)
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    /// The `KEY=value` strings, skipping blank rows.
    var specs: [String] {
        rows.filter { !$0.0.isEmpty || !$0.1.isEmpty }.map { "\($0.0)=\($0.1)" }
    }

    override func errorText() -> String? {
        if rows.contains(where: { $0.0.isEmpty && !$0.1.isEmpty }) { return "Each variable needs a name." }
        if rows.contains(where: { $0.0.contains("=") }) { return "A name can't contain =." }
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

    /// The `machine create --socket` values.
    var specs: [String] {
        rows.map { "host=\($0.0),guest=\($0.1)" }
    }

    /// The value separates its fields with commas and has no quoting.
    override func errorText() -> String? {
        if rows.contains(where: { $0.0.isEmpty || $0.1.isEmpty }) { return "Each socket needs a host path and a path in the machine." }
        if rows.contains(where: { $0.0.contains(",") || $0.1.contains(",") }) { return "A comma in a socket path isn't supported." }
        return nil
    }
}
