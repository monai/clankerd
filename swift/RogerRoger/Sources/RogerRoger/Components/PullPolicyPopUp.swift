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

    func select(_ policy: PullPolicy) {
        if let item = itemArray.first(where: { $0.representedObject as? PullPolicy == policy }) { select(item) }
    }

    var policy: PullPolicy {
        selectedItem?.representedObject as? PullPolicy ?? .missing
    }
}
