import AppKit
import ClankerdFFI

private let columns: [(field: String, title: String, value: (MachineSummaryRecord) -> String)] = [
    ("name", "Name", { $0.name }),
    ("image", "Image", { $0.config.image }),
    ("status", "Status", { $0.state.status }),
]

final class MachinesViewController: NSViewController, NSTableViewDataSource, NSTableViewDelegate {
    private let table = NSTableView()
    private var machines: [MachineSummaryRecord] = []

    override func loadView() {
        for column in columns {
            let tableColumn = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(column.field))
            tableColumn.title = column.title
            tableColumn.headerCell.setAccessibilityIdentifier("table.machines.column.\(column.field)")
            table.addTableColumn(tableColumn)
        }
        table.dataSource = self
        table.delegate = self
        table.setAccessibilityIdentifier("table.machines")
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        view = scroll
    }

    override func viewDidLoad() {
        Task {
            do {
                machines = try await Task.detached {
                    let options = ClankerdEngineOptions(stateDir: nil, cacheDir: nil, runtimeDir: nil, insecureRegistries: nil)
                    return try engineOpen(options: options).machineLs(args: MachineLsArgs(all: true))
                }.value
                table.reloadData()
            } catch {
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
        machines.count
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let column = columns.first { $0.field == tableColumn!.identifier.rawValue }!
        let label = NSTextField(labelWithString: column.value(machines[row]))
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
