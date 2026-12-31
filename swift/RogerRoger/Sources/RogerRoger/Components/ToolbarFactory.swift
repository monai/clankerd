import AppKit

struct ToolbarButton {
    let id: String
    let label: String
    let symbol: String
    let action: () -> Void
}

struct ToolbarAdd {
    let id: String
    let label: String
    let primary: () -> Void
    let menu: NSMenu?
}

/// A symbol-only item. `validate()` asks the validator, so a group's sub-items are enabled one by one.
final class ToolbarItem: NSToolbarItem {
    weak var validator: NSToolbarItemValidation?
    private let handler: () -> Void

    init(_ spec: ToolbarButton, validator: NSToolbarItemValidation?) {
        handler = spec.action
        self.validator = validator
        super.init(itemIdentifier: NSToolbarItem.Identifier(spec.id))
        image = NSImage(systemSymbolName: spec.symbol, accessibilityDescription: spec.label)
        label = spec.label
        paletteLabel = spec.label
        toolTip = spec.label
        target = self
        action = #selector(fire)
        // The group draws this view's image and keeps the item in its capsule; the view carries the accessibility id.
        let button = NSButton(image: image!, target: self, action: #selector(fire))
        button.bezelStyle = .toolbar
        button.setAccessibilityIdentifier(spec.id)
        button.setAccessibilityLabel(spec.label)
        view = button
    }

    override func validate() {
        isEnabled = validator?.validateToolbarItem(self) ?? true
        (view as? NSControl)?.isEnabled = isEnabled
    }

    @objc private func fire() { handler() }
}

/// The "+" item: the validator decides whether it is enabled.
final class AddToolbarItem: NSMenuToolbarItem {
    weak var validator: NSToolbarItemValidation?

    override func validate() {
        isEnabled = validator?.validateToolbarItem(self) ?? true
    }
}

final class ToolbarGroupItem: NSToolbarItemGroup {
    init(identifier: NSToolbarItem.Identifier, label: String, items: [ToolbarItem]) {
        super.init(itemIdentifier: identifier)
        subitems = items
        selectionMode = .momentary
        controlRepresentation = .expanded
        self.label = label
        paletteLabel = label
    }

    override func validate() {
        subitems.forEach { $0.validate() }
    }
}

final class ToolbarFactory: NSObject, NSToolbarDelegate {
    private static let centerGroup = NSToolbarItem.Identifier("toolbar.center")
    private static let search = NSToolbarItem.Identifier("toolbar.search")
    private static let sidebar = "toolbar.sidebar"
    private static let inspector = "toolbar.inspector"

    private let center: [ToolbarButton]
    private let extras: [ToolbarButton]
    private let addSpec: ToolbarAdd
    private let groupLabel: String
    private weak var validator: NSToolbarItemValidation?
    private weak var addItem: NSMenuToolbarItem?
    private weak var addControl: NSView?
    private weak var window: NSWindow?

    init(groupLabel: String, center: [ToolbarButton], extras: [ToolbarButton], add: ToolbarAdd, validator: NSToolbarItemValidation) {
        self.groupLabel = groupLabel
        self.center = center
        self.extras = extras
        addSpec = add
        addLabel = add.label
        addMenu = add.menu
        self.validator = validator
    }

    /// Installs the toolbar and sets the window's title and subtitle, shown after the sidebar separator.
    func install(on window: NSWindow, identifier: String, title: String, subtitle: String) {
        self.window = window
        window.toolbarStyle = .unified
        window.title = title
        window.subtitle = subtitle
        let toolbar = NSToolbar(identifier: identifier)
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        toolbar.allowsUserCustomization = true
        toolbar.autosavesConfiguration = false
        window.toolbar = toolbar
    }

    var addLabel: String {
        didSet {
            guard let addItem else { return }
            addItem.label = addLabel
            addItem.paletteLabel = addLabel
            addItem.toolTip = addLabel
            addItem.image = Self.plus(described: addLabel)
            addControl?.setAccessibilityLabel(addLabel)
        }
    }

    /// The "+" menu; `nil` hides the menu indicator.
    var addMenu: NSMenu? {
        didSet {
            guard let addItem else { return }
            configure(addItem, menu: addMenu)
            // Toggling the indicator replaces the control that carries the id.
            DispatchQueue.main.async { [weak self] in self?.identifyAdd() }
        }
    }

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [.toggleSidebar, .sidebarTrackingSeparator, Self.centerGroup, .flexibleSpace, NSToolbarItem.Identifier(addSpec.id), Self.search, .inspectorTrackingSeparator, .toggleInspector]
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarDefaultItemIdentifiers(toolbar) + (center + extras).map { NSToolbarItem.Identifier($0.id) }
    }

    func toolbarImmovableItemIdentifiers(_ toolbar: NSToolbar) -> Set<NSToolbarItem.Identifier> {
        [.toggleSidebar, .sidebarTrackingSeparator]
    }

    func toolbarWillAddItem(_ notification: Notification) {
        guard let item = notification.userInfo?["item"] as? NSToolbarItem else { return }
        switch item.itemIdentifier {
        case .toggleSidebar: item.view?.setAccessibilityIdentifier(Self.sidebar)
        case .toggleInspector: item.view?.setAccessibilityIdentifier(Self.inspector)
        case NSToolbarItem.Identifier(addSpec.id): DispatchQueue.main.async { [weak self] in self?.identifyAdd() }
        case let id where extras.contains { $0.id == id.rawValue }: DispatchQueue.main.async { [weak self] in self?.keepCentered(id) }
        default: break
        }
    }

    /// Machine actions belong to the center area: a drop after the inspector separator moves back before it.
    private func keepCentered(_ id: NSToolbarItem.Identifier) {
        guard let toolbar = window?.toolbar else { return }
        let ids = toolbar.items.map(\.itemIdentifier)
        guard let index = ids.firstIndex(of: id), let separator = ids.firstIndex(of: .inspectorTrackingSeparator), index > separator else { return }
        toolbar.removeItem(at: index)
        toolbar.insertItem(withItemIdentifier: id, at: separator)
    }

    /// NSMenuToolbarItem has no view of its own: its control is the toolbar's only one that is no button, no field and has no id yet (or only the add id).
    private func identifyAdd() {
        func find(_ view: NSView, where match: (NSView) -> Bool) -> NSView? {
            if match(view) { return view }
            for sub in view.subviews { if let found = find(sub, where: match) { return found } }
            return nil
        }
        let frame = window!.contentView!.superview!
        let toolbarView = find(frame) { String(describing: type(of: $0)) == "NSToolbarView" }!
        let control = find(toolbarView) { $0 is NSControl && !($0 is NSButton) && !($0 is NSTextField) && [addSpec.id, ""].contains($0.accessibilityIdentifier()) }!
        control.setAccessibilityIdentifier(addSpec.id)
        control.setAccessibilityLabel(addLabel)
        // Without the menu indicator the item viewer is the one accessibility button, as for the other toolbar items.
        control.superview?.setAccessibilityIdentifier(addMenu == nil ? addSpec.id : "")
        addControl = control
    }

    func toolbar(
        _ toolbar: NSToolbar, itemForItemIdentifier identifier: NSToolbarItem.Identifier,
        willBeInsertedIntoToolbar flag: Bool
    ) -> NSToolbarItem? {
        switch identifier {
        case Self.centerGroup:
            return ToolbarGroupItem(identifier: identifier, label: groupLabel, items: center.map { ToolbarItem($0, validator: validator) })
        case NSToolbarItem.Identifier(addSpec.id):
            let item = AddToolbarItem(itemIdentifier: identifier)
            item.validator = validator
            item.image = Self.plus(described: addLabel)
            item.label = addLabel
            item.paletteLabel = addLabel
            item.toolTip = addLabel
            item.target = self
            item.action = #selector(addClicked)
            configure(item, menu: addMenu)
            addItem = item
            return item
        case Self.search:
            let item = NSSearchToolbarItem(itemIdentifier: identifier)
            item.searchField.setAccessibilityIdentifier(identifier.rawValue)
            item.searchField.toolTip = "Search"
            item.searchField.setAccessibilityLabel("Search")
            item.label = "Search"
            item.paletteLabel = "Search"
            return item
        default:
            return (center + extras).first { $0.id == identifier.rawValue }.map { ToolbarItem($0, validator: validator) }
        }
    }

    /// The image carries the accessibility description of the item's button.
    private static func plus(described label: String) -> NSImage? {
        NSImage(systemSymbolName: "plus", accessibilityDescription: label)
    }

    private func configure(_ item: NSMenuToolbarItem, menu: NSMenu?) {
        item.menu = menu ?? NSMenu()
        item.showsIndicator = menu != nil
    }

    @objc private func addClicked() { addSpec.primary() }
}
