import AppKit

enum FormControls {
    static func make(_ component: FormComponent, label: String) -> NSView {
        switch component {
        case .text: textField(width: 240)
        case .imageReference: NSComboBox().sized(width: 320)
        case .imageOverride: ImageOverrideField(imageValue: "")
        case .integer: IntegerField()
        case .byteSize: ByteSizeField()
        case .keyValue: KeyValueTable()
        case .mountList: MountList()
        case .socketList: SocketBindingList()
        case .entrypoint: EntrypointField(imageValue: nil)
        case .toggle: NSButton(checkboxWithTitle: label, target: nil, action: nil)
        case .networkPicker, .pullPolicy: NSPopUpButton()
        }
    }

    static func identify(_ view: NSView, as id: String, label: String) {
        switch view {
        case let field as ByteSizeField: field.field.setAccessibilityIdentifier(id)
        case let field as IntegerField: field.field.setAccessibilityIdentifier(id)
        case let field as EntrypointField: field.identify(id)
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
