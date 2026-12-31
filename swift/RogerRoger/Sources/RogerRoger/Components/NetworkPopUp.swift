import AppKit

/// The machine's network: the default, a named network or none. Each item carries the value to send; the default carries `nil`.
final class NetworkPopUp: NSPopUpButton {
    /// The value that detaches the machine from every network.
    static let none = "none"
    let defaultName: String?

    init(defaultName: String?) {
        self.defaultName = defaultName
        super.init(frame: .zero, pullsDown: false)
        menu?.autoenablesItems = false
        show(networks: [])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    /// Keeps the selected item when it is still offered. `unresolved` is a network that has no name: it shows as its own disabled item.
    /// `new` is a name that doesn't exist yet and is created with the machine.
    func show(networks: [String], unresolved: String? = nil, new: String? = nil) {
        let selected = selectedNetwork
        removeAllItems()
        if let defaultName { addItem(withTitle: defaultName.capitalized) }
        for name in networks where name != defaultName {
            addItem(withTitle: name)
            lastItem?.representedObject = name
        }
        if let new, !networks.contains(new), new != defaultName, new != Self.none {
            addItem(withTitle: "\(new) (new)")
            lastItem?.representedObject = new
        }
        if let unresolved {
            addItem(withTitle: "Unknown network \(unresolved)")
            lastItem?.representedObject = unresolved
            lastItem?.isEnabled = false
        }
        addItem(withTitle: "None")
        lastItem?.representedObject = Self.none
        if let selected, let item = item(representing: selected) { select(item) }
    }

    var selectedNetwork: String? {
        selectedItem?.representedObject as? String
    }

    /// The selected network by name, the default's included, for a command that must name it.
    var selectedName: String {
        guard let name = selectedNetwork ?? defaultName else { fatalError("Only the default item carries no value, and then there is a default.") }
        return name
    }

    func select(named name: String) throws {
        if name == defaultName { selectItem(at: 0) } else { try select(representing: name) }
    }
}
