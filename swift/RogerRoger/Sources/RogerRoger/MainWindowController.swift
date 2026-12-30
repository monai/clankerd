import AppKit

private let sidebarToggleItem = NSToolbarItem.Identifier("toolbar.sidebar")

final class MainWindowController: NSWindowController, NSToolbarDelegate {
    private let splitViewController = NSSplitViewController()

    init() {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 960, height: 600),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered, defer: false)
        window.title = Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as! String
        window.toolbarStyle = .unified
        super.init(window: window)

        let content = ContentViewController()
        let sidebar = SidebarViewController()
        sidebar.onSelect = { page in content.show(page) }
        let sidebarItem = NSSplitViewItem(sidebarWithViewController: sidebar)
        sidebarItem.minimumThickness = 180
        splitViewController.addSplitViewItem(sidebarItem)
        splitViewController.addSplitViewItem(NSSplitViewItem(contentListWithViewController: content))
        window.contentViewController = splitViewController
        window.setContentSize(NSSize(width: 960, height: 600))
        window.center()

        let toolbar = NSToolbar(identifier: "main")
        toolbar.delegate = self
        window.toolbar = toolbar
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [sidebarToggleItem]
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [sidebarToggleItem]
    }

    func toolbar(
        _ toolbar: NSToolbar, itemForItemIdentifier itemIdentifier: NSToolbarItem.Identifier,
        willBeInsertedIntoToolbar flag: Bool
    ) -> NSToolbarItem? {
        let item = NSToolbarItem(itemIdentifier: itemIdentifier)
        item.label = "Sidebar"
        item.toolTip = "Show or hide the sidebar"
        let button = NSButton(
            image: NSImage(systemSymbolName: "sidebar.leading", accessibilityDescription: "Sidebar")!,
            target: splitViewController, action: #selector(NSSplitViewController.toggleSidebar(_:)))
        button.bezelStyle = .texturedRounded
        button.setAccessibilityIdentifier(itemIdentifier.rawValue)
        item.view = button
        return item
    }
}
