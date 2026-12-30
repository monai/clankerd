import AppKit

/// The machine's network: the default, a named network or none. Each item carries the value to send; the default carries `nil`.
final class NetworkPopUp: NSPopUpButton {
    private let defaultName: String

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
        addItem(withTitle: defaultName.capitalized)
        for name in networks where name != defaultName {
            addItem(withTitle: name)
            lastItem?.representedObject = name
        }
        addItem(withTitle: "None")
        lastItem?.representedObject = "none"
        if let selected, let item = itemArray.first(where: { $0.representedObject as? String == selected }) { select(item) }
    }

    var selectedNetwork: String? {
        selectedItem?.representedObject as? String
    }
}
