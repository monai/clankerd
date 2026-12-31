import AppKit
import SystemConfiguration

final class BridgeInterfacePopUp: NSPopUpButton {
    init() {
        super.init(frame: .zero, pullsDown: false)
        let physical: Set<String> = [kSCNetworkInterfaceTypeEthernet as String, kSCNetworkInterfaceTypeIEEE80211 as String]
        for interface in SCNetworkInterfaceCopyAll() as! [SCNetworkInterface] {
            guard let type = SCNetworkInterfaceGetInterfaceType(interface) as String?, physical.contains(type),
                let name = SCNetworkInterfaceGetBSDName(interface) as String?
            else { continue }
            let display = SCNetworkInterfaceGetLocalizedDisplayName(interface) as String?
            addItem(withTitle: display.map { "\(name) (\($0))" } ?? name)
            lastItem?.representedObject = name
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    var interface: String? {
        selectedItem?.representedObject as? String
    }
}
