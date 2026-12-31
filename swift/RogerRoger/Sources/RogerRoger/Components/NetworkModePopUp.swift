import AppKit
import ClankerdFFI

extension NetworkMode {
    init?(contractValue: String) {
        switch contractValue {
        case "shared": self = .shared
        case "host-only": self = .hostOnly
        case "bridged": self = .bridged
        default: return nil
        }
    }
}

extension NetworkMode {
    var contractValue: String {
        switch self {
        case .shared: "shared"
        case .hostOnly: "host-only"
        case .bridged: "bridged"
        }
    }
}

final class NetworkModePopUp: NSPopUpButton {
    init(choices: [String], defaultValue: String?) {
        super.init(frame: .zero, pullsDown: false)
        for choice in choices {
            guard let mode = NetworkMode(contractValue: choice) else { preconditionFailure("unknown network mode \(choice)") }
            addItem(withTitle: choice.prefix(1).uppercased() + choice.dropFirst())
            lastItem?.representedObject = mode
            if choice == defaultValue { select(lastItem) }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    var mode: NetworkMode {
        selectedItem!.representedObject as! NetworkMode
    }
}
