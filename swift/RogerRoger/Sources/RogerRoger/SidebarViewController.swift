import AppKit

private final class SidebarItem: NSObject {
    let title: String
    let page: SidebarPage?
    let children: [SidebarItem]

    init(title: String, page: SidebarPage? = nil, children: [SidebarItem] = []) {
        self.title = title
        self.page = page
        self.children = children
    }
}

final class SidebarViewController: NSViewController, NSOutlineViewDataSource, NSOutlineViewDelegate {
    var onSelect: (SidebarPage) -> Void = { _ in }
    private let outline = NSOutlineView()
    private let sections = SidebarPage.sections.map { section in
        SidebarItem(title: section.title, children: section.pages.map { SidebarItem(title: $0.title, page: $0) })
    }

    override func loadView() {
        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("page"))
        outline.addTableColumn(column)
        outline.outlineTableColumn = column
        outline.headerView = nil
        outline.style = .sourceList
        outline.setAccessibilityIdentifier("sidebar")
        outline.dataSource = self
        outline.delegate = self
        let scroll = NSScrollView()
        scroll.documentView = outline
        scroll.hasVerticalScroller = true
        view = scroll
    }

    override func viewDidLoad() {
        outline.expandItem(nil, expandChildren: true)
        select(sections[0].children[0].page!)
    }

    func select(_ page: SidebarPage) {
        let item = sections.flatMap(\.children).first { $0.page == page }!
        outline.selectRowIndexes([outline.row(forItem: item)], byExtendingSelection: false)
    }

    func outlineView(_ outlineView: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int {
        (item as? SidebarItem)?.children.count ?? sections.count
    }

    func outlineView(_ outlineView: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
        (item as? SidebarItem)?.children[index] ?? sections[index]
    }

    func outlineView(_ outlineView: NSOutlineView, isItemExpandable item: Any) -> Bool {
        !(item as! SidebarItem).children.isEmpty
    }

    func outlineView(_ outlineView: NSOutlineView, isGroupItem item: Any) -> Bool {
        (item as! SidebarItem).page == nil
    }

    func outlineView(_ outlineView: NSOutlineView, shouldSelectItem item: Any) -> Bool {
        (item as! SidebarItem).page != nil
    }

    func outlineView(_ outlineView: NSOutlineView, viewFor tableColumn: NSTableColumn?, item: Any) -> NSView? {
        let item = item as! SidebarItem
        let label = NSTextField(labelWithString: item.title)
        let cell = NSTableCellView()
        cell.textField = label
        cell.addSubview(label)
        label.translatesAutoresizingMaskIntoConstraints = false
        var constraints = [label.centerYAnchor.constraint(equalTo: cell.centerYAnchor)]
        if let page = item.page {
            let icon = NSImageView(image: NSImage(systemSymbolName: page.symbol, accessibilityDescription: nil)!)
            icon.translatesAutoresizingMaskIntoConstraints = false
            cell.imageView = icon
            label.setAccessibilityIdentifier(page.accessibilityIdentifier)
            cell.addSubview(icon)
            constraints += [
                icon.leadingAnchor.constraint(equalTo: cell.leadingAnchor),
                icon.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
                label.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 6),
            ]
        } else {
            constraints.append(label.leadingAnchor.constraint(equalTo: cell.leadingAnchor))
        }
        NSLayoutConstraint.activate(constraints)
        return cell
    }

    func outlineViewSelectionDidChange(_ notification: Notification) {
        if let page = (outline.item(atRow: outline.selectedRow) as? SidebarItem)?.page {
            onSelect(page)
        }
    }
}
