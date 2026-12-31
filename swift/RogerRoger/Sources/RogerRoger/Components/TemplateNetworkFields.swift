import AppKit
import ClankerdFFI

/// A template's network settings: a name for a network that may not exist yet, and how to create it.
final class TemplateNetworkFields: NSStackView, NSTextFieldDelegate {
    let newName = NSTextField()
    let mode: NetworkModePopUp
    let interface = BridgeInterfacePopUp()
    let subnets = SubnetFields()
    var onChange: (() -> Void)?
    private let interfaceRow: NSStackView

    init(modeChoices: [String]) {
        mode = NetworkModePopUp(choices: modeChoices, defaultValue: modeChoices.first)
        interfaceRow = NSStackView(views: [NSTextField(labelWithString: "\(Arguments.networkCreateBridgeInterface.label):"), interface])
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 6
        newName.placeholderString = "Name of a network that doesn't exist yet"
        newName.delegate = self
        newName.widthAnchor.constraint(equalToConstant: 280).isActive = true
        newName.setAccessibilityIdentifier("template.edit.network")
        newName.setAccessibilityLabel("New network")
        mode.setAccessibilityIdentifier(Arguments.networkCreateMode.id)
        mode.setAccessibilityLabel(Arguments.networkCreateMode.label)
        mode.target = self
        mode.action = #selector(modeChanged)
        interface.setAccessibilityIdentifier(Arguments.networkCreateBridgeInterface.id)
        subnets.identify(Arguments.networkCreateSubnet.id)
        subnets.onChange = { [weak self] in self?.onChange?() }
        let note = NSTextField.message("Used only if no network has this name; an existing one is used as is.")
        let modeRow = NSStackView(views: [NSTextField(labelWithString: "\(Arguments.networkCreateMode.label):"), mode])
        for row in [modeRow, interfaceRow] { row.alignment = .firstBaseline }
        for view in [NSTextField(labelWithString: "New network:"), newName, note, modeRow, interfaceRow, subnets] { addArrangedSubview(view) }
        showModeFields()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    var isValid: Bool {
        mode.mode == .bridged ? interface.interface != nil : subnets.isValid
    }

    var settings: TemplateNetwork {
        get {
            let bridged = mode.mode == .bridged
            return TemplateNetwork(
                mode: mode.mode.contractValue, bridgeInterface: bridged ? interface.interface : nil, subnets: bridged ? [] : subnets.subnets)
        }
        set {
            if let item = mode.item(representing: NetworkMode(contractValue: newValue.mode)!) { mode.select(item) }
            if let name = newValue.bridgeInterface, let item = interface.item(representing: name) { interface.select(item) }
            subnets.ipv4.stringValue = newValue.subnets.first { !$0.contains(":") } ?? ""
            subnets.ipv6.stringValue = newValue.subnets.first { $0.contains(":") } ?? ""
            subnets.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification))
            showModeFields()
        }
    }

    func controlTextDidChange(_ notification: Notification) {
        onChange?()
    }

    @objc private func modeChanged() {
        showModeFields()
        onChange?()
    }

    private func showModeFields() {
        let bridged = mode.mode == .bridged
        interfaceRow.isHidden = !bridged
        subnets.isHidden = bridged
    }
}
