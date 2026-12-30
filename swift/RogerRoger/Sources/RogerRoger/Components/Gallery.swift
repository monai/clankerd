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
        let byteSize = ByteSizeField()
        let create = NSButton(title: "Create", target: nil, action: nil)
        create.bezelStyle = .push
        create.keyEquivalent = "\r"
        byteSize.onChange = { state in
            if case .invalid = state { create.isEnabled = false } else { create.isEnabled = true }
        }
        let image = "/bin/sh"
        let content: [(String, [NSView])] = [
            ("gallery.byte-size-field", [byteSize, create]),
            ("gallery.entrypoint", [
                EntrypointField(imageValue: "/docker-entrypoint.sh"),
                EntrypointField(imageValue: "/docker-entrypoint.sh", choice: .custom("/init"), isReadOnly: true),
            ]),
            ("gallery.image-override", [ImageOverrideField(imageValue: image)]),
            ("gallery.key-value-table", [KeyValueTable(rows: [("PATH", "/usr/bin"), ("PATH", "/bin")])]),
            ("gallery.mount-list", [MountList(mounts: [
                Mount(kind: .volume, source: "data", target: "/data"),
                Mount(kind: .bind, source: "/Users/me/work", target: "/work", readOnly: true),
            ])]),
            ("gallery.socket-binding-list", [SocketBindingList(rows: [("/var/run/docker.sock", "/var/run/docker.sock")])]),
            ("gallery.subnet-fields", [SubnetFields(ipv4: "192.168.1.0/33")]),
            ("gallery.info-line", [InfoLine("\"team\" doesn't exist. It will be created as Shared, automatic subnet.")]),
        ]
        for (name, views) in content {
            let heading = NSTextField(labelWithString: name.replacing("gallery.", with: ""))
            heading.font = .boldSystemFont(ofSize: NSFont.systemFontSize)
            let section = verticalStack([heading] + views, spacing: 8)
            section.exposeAsGroup(name)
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
