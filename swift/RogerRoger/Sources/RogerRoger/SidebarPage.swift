enum SidebarPage: String, CaseIterable {
    case machines, running, templates, volumes, networks, images

    static let sections: [(title: String, pages: [SidebarPage])] = [
        ("Machines", [.machines, .running, .templates]),
        ("Resources", [.volumes, .networks, .images]),
    ]

    var title: String { rawValue.capitalized }

    var symbol: String {
        switch self {
        case .machines: "shippingbox"
        case .running: "play.circle"
        case .templates: "doc.on.doc"
        case .volumes: "externaldrive"
        case .networks: "network"
        case .images: "photo.stack"
        }
    }

    var accessibilityIdentifier: String { "sidebar.\(rawValue)" }
}
