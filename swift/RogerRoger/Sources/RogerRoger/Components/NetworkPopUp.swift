import AppKit

/// The machine's network: the default (when the contract has one), a named network or none. Each item carries the value to send; the default carries `nil`.
final class NetworkPopUp: NSPopUpButton {
    /// The value that detaches the machine from every network.
    static let none = "none"
    let defaultName: String

    init(defaultName: String?) {
        self.defaultName = defaultName ?? ""
        super.init(frame: .zero, pullsDown: false)
        show(networks: [])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    /// Keeps the selected item when it is still offered.
    func show(networks: [String]) {
        let selected = selectedNetwork
        removeAllItems()
        if !defaultName.isEmpty { addItem(withTitle: defaultName.capitalized) }
        for name in networks where name != defaultName {
            addItem(withTitle: name)
            lastItem?.representedObject = name
        }
        addItem(withTitle: "None")
        lastItem?.representedObject = Self.none
        if let selected, let item = itemArray.first(where: { $0.representedObject as? String == selected }) { select(item) }
    }

    var selectedNetwork: String? {
        selectedItem?.representedObject as? String
    }

    /// The selected network by name, the default's included, for a command that must name it.
    var selectedName: String {
        selectedNetwork ?? defaultName
    }

    func select(named name: String) {
        if name == defaultName { selectItem(at: 0) } else if let item = itemArray.first(where: { $0.representedObject as? String == name }) { select(item) }
    }
}
