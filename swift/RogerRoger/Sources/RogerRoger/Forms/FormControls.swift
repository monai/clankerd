import AppKit

/// A form control that can be incomplete or wrong. The form disables its confirm button until every input is valid.
protocol FormInput: NSView {
    var isValid: Bool { get }
}

extension ByteSizeField: FormInput {
    var isValid: Bool {
        if case .invalid = state { false } else { true }
    }
}

extension IntegerField: FormInput {
    var isValid: Bool {
        if case .invalid = state { false } else { true }
    }
}

extension MountList: FormInput {}
extension PairTable: FormInput {}
extension EntrypointField: FormInput {}
extension SubnetFields: FormInput {}

enum FormControls {
    static func make(_ field: FormField) -> NSView {
        let defaultValue = field.defaultValue
        if field.isFixed { return FixedValue(label: field.argument.label, isToggle: field.component == .toggle) }
        switch field.component {
        case .text: return textField(width: 240)
        case .imageReference: return NSComboBox().sized(width: 320)
        case .imageOverride: return ImageOverrideField(imageValue: "")
        case .integer:
            let control = IntegerField()
            control.field.placeholderString = defaultValue
            return control
        case .byteSize:
            let control = ByteSizeField()
            control.field.placeholderString = bytesPlaceholder(defaultValue)
            return control
        case .keyValue: return KeyValueTable()
        case .mountList: return MountList()
        case .socketList: return SocketBindingList()
        case .entrypoint: return EntrypointField(imageValue: nil)
        case .toggle: return NSButton(checkboxWithTitle: field.argument.label, target: nil, action: nil)
        case .networkPicker: return NetworkPopUp(defaultName: defaultValue)
        case .pullPolicy: return PullPolicyPopUp(choices: field.choices, defaultValue: defaultValue)
        case .runMode: return RunModeControl(choices: field.choices)
        case .networkMode: return NetworkModePopUp(choices: field.choices, defaultValue: defaultValue)
        case .bridgeInterface: return BridgeInterfacePopUp()
        case .subnet: return SubnetFields()
        }
    }

    static func bytesPlaceholder(_ defaultValue: String?) -> String? {
        defaultValue.flatMap { UInt64($0) }.map(Format.bytes)
    }

    static func identify(_ view: NSView, as id: String, label: String) {
        switch view {
        case let field as ByteSizeField: field.field.setAccessibilityIdentifier(id)
        case let field as IntegerField: field.field.setAccessibilityIdentifier(id)
        case let fixed as FixedValue: fixed.identify(id)
        case let field as EntrypointField: field.identify(id)
        case let control as RunModeControl: control.identify(id)
        case let fields as SubnetFields: fields.identify(id)
        case is KeyValueTable, is SocketBindingList, is MountList: view.exposeAsGroup(id)
        default: view.setAccessibilityIdentifier(id)
        }
        view.setAccessibilityLabel(label)
    }

    private static func textField(width: CGFloat) -> NSTextField {
        NSTextField().sized(width: width)
    }
}

private extension NSView {
    func sized(width: CGFloat) -> Self {
        widthAnchor.constraint(equalToConstant: width).isActive = true
        return self
    }
}
