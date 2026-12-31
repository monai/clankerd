import AppKit
import ClankerdFFI

extension PullPolicy {
    /// The contract's name for the policy.
    init?(contractValue: String) {
        switch contractValue {
        case "missing": self = .missing
        case "always": self = .always
        case "never": self = .never
        default: return nil
        }
    }
}

extension PullPolicy {
    var contractValue: String {
        switch self {
        case .missing: "missing"
        case .always: "always"
        case .never: "never"
        }
    }
}

/// Offers the contract's pull policies in the contract's order; each item carries its `PullPolicy`.
final class PullPolicyPopUp: NSPopUpButton {
    init(choices: [String], defaultValue: String?) {
        super.init(frame: .zero, pullsDown: false)
        for choice in choices {
            guard let policy = PullPolicy(contractValue: choice) else { continue }
            addItem(withTitle: choice.capitalized)
            lastItem?.representedObject = policy
            if choice == defaultValue { select(lastItem) }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func select(_ policy: PullPolicy) throws {
        try select(representing: policy)
    }

    var policy: PullPolicy {
        selectedItem?.representedObject as? PullPolicy ?? .missing
    }
}
