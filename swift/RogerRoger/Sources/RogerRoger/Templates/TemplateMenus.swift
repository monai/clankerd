import AppKit

/// The submenus that list the templates (to create a machine from) or the machines (to save as a template), filled when they open.
@MainActor
final class TemplateMenus: NSObject, NSMenuDelegate {
    enum Listing {
        case templates, machines
    }

    private let store: EngineStore
    private var listings: [ObjectIdentifier: Listing] = [:]

    init(store: EngineStore) {
        self.store = store
    }

    /// Fills `menu` each time it opens.
    func list(_ listing: Listing, in menu: NSMenu) {
        listings[ObjectIdentifier(menu)] = listing
        menu.delegate = self
    }

    /// The "+" menu of a page: other ways to add what the page's "+" adds.
    func addMenu(for page: SidebarPage) -> NSMenu? {
        let entry: (title: String, id: String, listing: Listing)
        switch page {
        case .machines, .running: entry = (MenuCommands.File.newFromTemplate.label, "toolbar.add.new_from_template", .templates)
        case .templates: entry = ("New Template from Machine", "toolbar.add.new_template_from_machine", .machines)
        default: return nil
        }
        let item = NSMenuItem(title: entry.title, action: nil, keyEquivalent: "")
        item.submenu = NSMenu(title: entry.title)
        item.setAccessibilityIdentifier(entry.id)
        list(entry.listing, in: item.submenu!)
        let menu = NSMenu()
        menu.addItem(item)
        return menu
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        guard let listing = listings[ObjectIdentifier(menu)] else { return }
        menu.removeAllItems()
        let names: [String]
        switch listing {
        case .templates: names = ((try? store.templates.all()) ?? []).map(\.name)
        case .machines: names = store.machines.map(\.name)
        }
        for name in names {
            let item = NSMenuItem(
                title: name, action: listing == .templates ? #selector(MainWindowController.newFromTemplate) : #selector(MainWindowController.newTemplateFromMachine),
                keyEquivalent: "")
            item.representedObject = name
            item.setAccessibilityIdentifier("\(menu.supermenu == nil ? "menu" : "menu.item").\(name)")
            menu.addItem(item)
        }
        if names.isEmpty {
            let empty = NSMenuItem(title: listing == .templates ? "No Templates" : "No Machines", action: nil, keyEquivalent: "")
            empty.isEnabled = false
            menu.addItem(empty)
        }
    }
}
