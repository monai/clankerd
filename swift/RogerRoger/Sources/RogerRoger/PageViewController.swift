import AppKit
import ClankerdFFI

final class PageViewController: NSViewController, NSTableViewDataSource, NSTableViewDelegate {
    private let page: SidebarPage
    private let table = NSTableView()
    private var rows: [[String: String]] = []
    private var reloadTask: Task<Void, Never>?

    init(page: SidebarPage) {
        self.page = page
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func loadView() {
        for column in page.columns {
            let tableColumn = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(column.id))
            tableColumn.title = column.title
            tableColumn.headerCell.setAccessibilityIdentifier("table.\(page.rawValue).column.\(column.id)")
            table.addTableColumn(tableColumn)
        }
        table.dataSource = self
        table.delegate = self
        table.menu = GeneratedMenus.contextMenu(for: page, appName: AppDelegate.appName)
        table.setAccessibilityIdentifier("table.\(page.rawValue)")
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        view = scroll
    }

    func reload() {
        let page = page
        reloadTask?.cancel()
        reloadTask = Task {
            do {
                let loaded = try await Task.detached {
                    let options = ClankerdEngineOptions(stateDir: nil, cacheDir: nil, runtimeDir: nil, insecureRegistries: nil)
                    return try page.rows(engine: engineOpen(options: options))
                }.value
                if Task.isCancelled { return }
                rows = loaded
                table.reloadData()
            } catch {
                if Task.isCancelled { return }
                showAlert(message: (error as? ClankerdError)?.message ?? error.localizedDescription)
            }
        }
    }

    private func showAlert(message: String) {
        let alert = NSAlert()
        alert.messageText = message
        alert.window.setAccessibilityIdentifier("alert.error")
        alert.addButton(withTitle: "OK").setAccessibilityIdentifier("alert.error.confirm")
        alert.runModal()
    }

    func numberOfRows(in tableView: NSTableView) -> Int {
        rows.count
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let label = NSTextField(labelWithString: rows[row][tableColumn!.identifier.rawValue]!)
        let cell = NSTableCellView()
        cell.textField = label
        cell.addSubview(label)
        label.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: cell.leadingAnchor, constant: 2),
            label.trailingAnchor.constraint(equalTo: cell.trailingAnchor, constant: -2),
            label.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
        ])
        return cell
    }
}

private extension ClankerdError {
    var message: String {
        switch self {
        case .NotFound(let message), .Conflict(let message), .InvalidParameter(let message),
            .Unavailable(let message), .System(let message):
            message
        }
    }
}
