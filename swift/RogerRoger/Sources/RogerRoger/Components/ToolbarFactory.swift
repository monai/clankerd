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

final class ToolbarItem: NSToolbarItem {
    weak var validator: NSToolbarItemValidation?

    override func validate() {
        isEnabled = validator?.validateToolbarItem(self) ?? true
        (view as? NSControl)?.isEnabled = isEnabled
    }
}

final class ToolbarGroupItem: NSToolbarItem {
    weak var validator: NSToolbarItemValidation?
    private let buttons: [(proxy: NSToolbarItem, view: ToolbarButtonView)]

    init(identifier: NSToolbarItem.Identifier, specs: [ToolbarButton]) {
        buttons = specs.map { (NSToolbarItem(itemIdentifier: NSToolbarItem.Identifier($0.id)), ToolbarButtonView($0)) }
        super.init(itemIdentifier: identifier)
        let stack = NSStackView(views: buttons.map(\.view))
        stack.spacing = 0
        view = stack
    }

    override func validate() {
        for (proxy, view) in buttons {
            view.isEnabled = validator?.validateToolbarItem(proxy) ?? true
        }
    }
}

final class ToolbarButtonView: NSButton {
    private let handler: () -> Void

    init(_ spec: ToolbarButton) {
        handler = spec.action
        super.init(frame: .zero)
        image = NSImage(systemSymbolName: spec.symbol, accessibilityDescription: spec.label)
        imagePosition = .imageOnly
        bezelStyle = .texturedRounded
        toolTip = spec.label
        setAccessibilityLabel(spec.label)
        setAccessibilityIdentifier(spec.id)
        target = self
        action = #selector(fire)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    @objc private func fire() { handler() }
}

final class AddButtonView: NSStackView {
    init(_ spec: ToolbarAdd) {
        super.init(frame: .zero)
        spacing = 0
        let plus = ToolbarButtonView(ToolbarButton(id: spec.id, label: spec.label, symbol: "plus", action: spec.primary))
        addArrangedSubview(plus)
        if let menu = spec.menu {
            let chevron = ToolbarButtonView(ToolbarButton(
                id: "\(spec.id).menu", label: "\(spec.label) Options", symbol: "chevron.down",
                action: { [unowned plus] in menu.popUp(positioning: nil, at: NSPoint(x: 0, y: plus.bounds.height), in: plus) }))
            addArrangedSubview(chevron)
        }
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }
}

final class ToolbarFactory: NSObject, NSToolbarDelegate {
    private static let sidebar = NSToolbarItem.Identifier("toolbar.sidebar")
    private static let inspector = NSToolbarItem.Identifier("toolbar.inspector")
    private static let centerGroup = NSToolbarItem.Identifier("toolbar.center")
    private static let add = NSToolbarItem.Identifier("toolbar.add")
    private static let search = NSToolbarItem.Identifier("toolbar.search")

    private let toggleSidebar: () -> Void
    private let toggleInspector: () -> Void
    private let center: [ToolbarButton]
    private let extras: [ToolbarButton]
    private let addItem: ToolbarAdd
    private weak var validator: NSToolbarItemValidation?

    init(
        toggleSidebar: @escaping () -> Void, toggleInspector: @escaping () -> Void,
        center: [ToolbarButton], extras: [ToolbarButton], add: ToolbarAdd, validator: NSToolbarItemValidation
    ) {
        self.toggleSidebar = toggleSidebar
        self.toggleInspector = toggleInspector
        self.center = center
        self.extras = extras
        addItem = add
        self.validator = validator
    }

    func makeToolbar(identifier: String) -> NSToolbar {
        let toolbar = NSToolbar(identifier: identifier)
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        toolbar.allowsUserCustomization = true
        toolbar.autosavesConfiguration = false
        return toolbar
    }

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [Self.sidebar, .sidebarTrackingSeparator, Self.centerGroup, .flexibleSpace, Self.add, Self.search, .inspectorTrackingSeparator, Self.inspector]
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarDefaultItemIdentifiers(toolbar) + extras.map { NSToolbarItem.Identifier($0.id) }
    }

    func toolbarImmovableItemIdentifiers(_ toolbar: NSToolbar) -> Set<NSToolbarItem.Identifier> {
        [Self.sidebar, .sidebarTrackingSeparator]
    }

    func toolbar(
        _ toolbar: NSToolbar, itemForItemIdentifier identifier: NSToolbarItem.Identifier,
        willBeInsertedIntoToolbar flag: Bool
    ) -> NSToolbarItem? {
        switch identifier {
        case Self.sidebar:
            return item(identifier, ToolbarButton(id: identifier.rawValue, label: "Toggle Sidebar", symbol: "sidebar.leading", action: toggleSidebar), validated: false)
        case Self.inspector:
            return item(identifier, ToolbarButton(id: identifier.rawValue, label: "Toggle Inspector", symbol: "sidebar.trailing", action: toggleInspector), validated: false)
        case Self.centerGroup:
            let group = ToolbarGroupItem(identifier: identifier, specs: center)
            group.validator = validator
            group.label = "Machine"
            group.paletteLabel = "Machine"
            return group
        case Self.add:
            let item = ToolbarItem(itemIdentifier: identifier)
            item.view = AddButtonView(addItem)
            describe(item, addItem.label)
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
            guard let button = extras.first(where: { $0.id == identifier.rawValue }) else { return nil }
            return item(identifier, button)
        }
    }

    private func item(_ identifier: NSToolbarItem.Identifier, _ spec: ToolbarButton, validated: Bool = true) -> ToolbarItem {
        let item = ToolbarItem(itemIdentifier: identifier)
        item.view = ToolbarButtonView(spec)
        if validated { item.validator = validator }
        describe(item, spec.label)
        return item
    }

    private func describe(_ item: NSToolbarItem, _ label: String) {
        item.label = label
        item.paletteLabel = label
        item.toolTip = label
    }
}
