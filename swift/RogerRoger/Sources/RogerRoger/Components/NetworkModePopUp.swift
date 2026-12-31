import AppKit
import ClankerdFFI

extension NetworkMode {
    /// The contract's name for the mode.
    init?(contractValue: String) {
        switch contractValue {
        case "shared": self = .shared
        case "host-only": self = .hostOnly
        case "bridged": self = .bridged
        default: return nil
        }
    }
}

/// Offers the contract's network modes in the contract's order; each item carries its `NetworkMode`.
final class NetworkModePopUp: NSPopUpButton {
    init(choices: [String], defaultValue: String?) {
        super.init(frame: .zero, pullsDown: false)
        for choice in choices {
            guard let mode = NetworkMode(contractValue: choice) else { continue }
            addItem(withTitle: choice.prefix(1).uppercased() + choice.dropFirst())
            lastItem?.representedObject = mode
            if choice == defaultValue { select(lastItem) }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    var mode: NetworkMode {
        selectedItem?.representedObject as? NetworkMode ?? .shared
    }
}
