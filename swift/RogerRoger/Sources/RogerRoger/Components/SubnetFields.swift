import AppKit
import Darwin

enum Subnet {
    enum Family {
        case v4, v6

        var addressFamily: Int32 { self == .v4 ? AF_INET : AF_INET6 }
        var prefixLimit: Int { self == .v4 ? 32 : 128 }
        var name: String { "IPv\(self == .v4 ? 4 : 6)" }
    }

    static func error(_ text: String, family: Family) -> String? {
        if text.isEmpty { return nil }
        let parts = text.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 2 else { return "Use CIDR notation, such as \(family == .v4 ? "192.168.1.0/24" : "fd42:1::/64")." }
        var storage = in6_addr()
        if inet_pton(family.addressFamily, String(parts[0]), &storage) != 1 { return "Not a valid \(family.name) address." }
        guard let prefix = Int(parts[1]), (0...family.prefixLimit).contains(prefix) else {
            return "The prefix length must be 0 to \(family.prefixLimit)."
        }
        return nil
    }
}

final class SubnetFields: NSStackView, NSTextFieldDelegate {
    let ipv4 = NSTextField()
    let ipv6 = NSTextField()
    var onChange: (() -> Void)?
    private var grid = NSGridView()
    private let ipv4Error = NSTextField.message(color: .systemRed)
    private let ipv6Error = NSTextField.message(color: .systemRed)

    init(ipv4: String = "", ipv6: String = "") {
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 4
        for (field, text, placeholder) in [(self.ipv4, ipv4, "Automatic"), (self.ipv6, ipv6, "Automatic")] {
            field.stringValue = text
            field.placeholderString = placeholder
            field.delegate = self
            field.widthAnchor.constraint(equalToConstant: 200).isActive = true
        }
        let grid = NSGridView(views: [
            [NSTextField(labelWithString: "IPv4 subnet:"), self.ipv4],
            [NSGridCell.emptyContentView, NSTextField.message("Aligned private range, /8 to /30.")],
            [NSGridCell.emptyContentView, ipv4Error],
            [NSTextField(labelWithString: "IPv6 subnet:"), self.ipv6],
            [NSGridCell.emptyContentView, NSTextField.message("Aligned /64 inside fd00::/8.")],
            [NSGridCell.emptyContentView, ipv6Error],
        ])
        grid.column(at: 0).xPlacement = .trailing
        grid.rowAlignment = .firstBaseline
        grid.rowSpacing = 4
        self.grid = grid
        addArrangedSubview(grid)
        update()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    func controlTextDidChange(_ notification: Notification) {
        update()
    }

    /// The entered subnets, IPv4 first; an empty field is left to clankerd.
    var subnets: [String] {
        [ipv4, ipv6].map(\.stringValue).filter { !$0.isEmpty }
    }

    var isValid: Bool {
        grid.row(at: 2).isHidden && grid.row(at: 5).isHidden
    }

    func identify(_ id: String) {
        exposeAsGroup(id)
        ipv4.setAccessibilityIdentifier("\(id).ipv4")
        ipv6.setAccessibilityIdentifier("\(id).ipv6")
    }

    private func update() {
        for (field, label, family, row) in [(ipv4, ipv4Error, Subnet.Family.v4, 2), (ipv6, ipv6Error, .v6, 5)] {
            let text = Subnet.error(field.stringValue, family: family)
            label.stringValue = text ?? ""
            grid.row(at: row).isHidden = text == nil
        }
        onChange?()
    }
}
