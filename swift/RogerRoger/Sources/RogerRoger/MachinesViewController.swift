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
            let machines = try await Task.detached {
                let options = ClankerdEngineOptions(stateDir: nil, cacheDir: nil, runtimeDir: nil, insecureRegistries: nil)
                return try engineOpen(options: options).machineLs(args: MachineLsArgs(all: true))
            }.value
            self.machines = machines
            table.reloadData()
        }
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
