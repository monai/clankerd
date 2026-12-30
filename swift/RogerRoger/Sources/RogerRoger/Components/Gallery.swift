import AppKit

final class GalleryWindowController: NSWindowController {
    init() {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 640, height: 760),
            styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.title = "Gallery"
        window.setAccessibilityIdentifier("gallery")
        super.init(window: window)

        let sections = verticalStack([], spacing: 24)
        let create = NSButton(title: "Create", target: nil, action: nil)
        create.bezelStyle = .push
        create.keyEquivalent = "\r"
        create.isEnabled = true
        let typed = ByteSizeField()
        typed.onChange = { state in
            if case .invalid = state { create.isEnabled = false } else { create.isEnabled = true }
        }
        let image = "/bin/sh"
        let entry = "/docker-entrypoint.sh"
        let mounts = [
            Mount(kind: .volume, source: "data", target: "/data"),
            Mount(kind: .bind, source: "/Users/me/work", target: "/work", readOnly: true),
        ]
        let sockets = [("/var/run/docker.sock", "/var/run/docker.sock")]
        let content: [(id: String, title: String, states: [(String, NSView)])] = [
            ("byte-size-field", "Byte-size field", [
                ("Empty (type to try; Create follows validity)", verticalStack([typed, create], spacing: 8)),
                ("Valid", ByteSizeField(text: "8G")),
                ("Invalid", ByteSizeField(text: "8x")),
            ]),
            ("entrypoint-field", "Entrypoint", [
                ("Editable, Image default", EntrypointField(imageValue: entry)),
                ("Editable, Custom", EntrypointField(imageValue: entry, choice: .custom("/init"))),
                ("Editable, None", EntrypointField(imageValue: entry, choice: .none)),
                ("Read-only, Image default", EntrypointField(imageValue: entry, isReadOnly: true)),
                ("Read-only, Custom", EntrypointField(imageValue: entry, choice: .custom("/init"), isReadOnly: true)),
                ("Read-only, None", EntrypointField(imageValue: entry, choice: .none, isReadOnly: true)),
            ]),
            ("image-override", "Image override", [
                ("Empty", ImageOverrideField(imageValue: image)),
                ("Filled", ImageOverrideField(imageValue: image, text: "/bin/bash")),
            ]),
            ("key-value-table", "Key–value table", [
                ("Empty", KeyValueTable()),
                ("Filled", KeyValueTable(rows: [("PATH", "/usr/bin"), ("LANG", "C.UTF-8")])),
                ("Duplicate key", KeyValueTable(rows: [("PATH", "/usr/bin"), ("PATH", "/bin")])),
            ]),
            ("mount-list", "Mount list", [
                ("Empty", MountList()),
                ("Filled", MountList(mounts: mounts)),
            ]),
            ("socket-binding-list", "Socket bindings", [
                ("Empty", SocketBindingList()),
                ("Filled", SocketBindingList(rows: sockets)),
            ]),
            ("subnet-fields", "Subnets", [
                ("Automatic", SubnetFields()),
                ("Valid IPv4 and IPv6", SubnetFields(ipv4: "192.168.1.0/24", ipv6: "fd42:1::/64")),
                ("Invalid IPv4 and IPv6", SubnetFields(ipv4: "192.168.1.0/33", ipv6: "fd42:1::/129")),
            ]),
            ("info-line", "Info line", [
                ("Info", InfoLine("\"team\" doesn't exist. It will be created as Shared, automatic subnet.")),
            ]),
        ]
        for (id, title, states) in content {
            let heading = NSTextField(labelWithString: title)
            heading.font = .boldSystemFont(ofSize: NSFont.systemFontSize)
            let section = verticalStack([heading], spacing: 8)
            for (caption, view) in states {
                let label = NSTextField(labelWithString: caption)
                label.font = .preferredFont(forTextStyle: .caption1)
                label.textColor = .tertiaryLabelColor
                section.addArrangedSubview(verticalStack([label, view], spacing: 2))
            }
            section.exposeAsGroup("gallery.\(id)")
            sections.addArrangedSubview(section)
        }
        sections.edgeInsets = NSEdgeInsets(top: 16, left: 16, bottom: 16, right: 16)

        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        let document = FlippedView()
        document.translatesAutoresizingMaskIntoConstraints = false
        sections.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(sections)
        NSLayoutConstraint.activate([
            document.widthAnchor.constraint(equalToConstant: 640),
            sections.topAnchor.constraint(equalTo: document.topAnchor),
            sections.leadingAnchor.constraint(equalTo: document.leadingAnchor),
            sections.trailingAnchor.constraint(equalTo: document.trailingAnchor),
            sections.bottomAnchor.constraint(equalTo: document.bottomAnchor),
        ])
        scroll.documentView = document
        window.contentView = scroll
        window.isExcludedFromWindowsMenu = true
        window.setContentSize(NSSize(width: 640, height: 760))
        window.center()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}

private final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}
