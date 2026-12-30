import AppKit

struct Mount: Equatable {
    enum Kind: String { case bind, volume }
    var kind: Kind
    var source: String
    var target = ""
    var readOnly = false

    /// The `machine create --mount` value. Only bind mounts can be read-only.
    var spec: String {
        "type=\(kind.rawValue),source=\(source),target=\(target)" + (kind == .bind && readOnly ? ",readonly" : "")
    }

    /// Why the mount can't be sent, or nil. The mount value separates its fields with commas and has no quoting.
    var problem: String? {
        if source.isEmpty || target.isEmpty { return "Each mount needs a source and a path in the machine." }
        if source.contains(",") || target.contains(",") { return "A comma in a mount path isn't supported." }
        return nil
    }
}

final class MountList: NSStackView, NSTableViewDataSource, NSTableViewDelegate, NSTextFieldDelegate {
    private(set) var mounts: [Mount] {
        didSet {
            showProblem()
            onChange?()
        }
    }
    var onChange: (() -> Void)?
    private let table = NSTableView()
    private let list = DropScrollView()
    private let bar = AddRemoveBar(width: 520)
    private let errorLabel = NSTextField.message(color: .systemRed)

    init(mounts: [Mount] = []) {
        self.mounts = mounts
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 0

        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("mount-row"))
        table.addTableColumn(column)
        table.headerView = nil
        table.rowHeight = 28
        table.dataSource = self
        table.delegate = self
        list.documentView = table
        list.hasVerticalScroller = true
        list.borderType = .bezelBorder
        list.onDrop = { [weak self] urls in self?.addBinds(urls) }
        list.widthAnchor.constraint(equalToConstant: 520).isActive = true
        list.heightAnchor.constraint(equalToConstant: 160).isActive = true

        let menu = NSMenu()
        menu.addItem(withTitle: "Add Folder…", action: #selector(addFolder), keyEquivalent: "").target = self
        menu.addItem(withTitle: "Add Volume", action: #selector(addVolume), keyEquivalent: "").target = self
        bar.addMenu = menu
        bar.onRemove = { [weak self] in self?.removeSelected() }
        bar.canRemove = false
        errorLabel.isHidden = true
        for view in [list, bar, errorLabel] { addArrangedSubview(view) }
        setCustomSpacing(4, after: bar)
        refresh()
        showProblem()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    var isValid: Bool {
        mounts.allSatisfy { $0.problem == nil }
    }

    private func showProblem() {
        let problem = mounts.lazy.compactMap(\.problem).first
        errorLabel.stringValue = problem ?? ""
        errorLabel.isHidden = problem == nil
    }

    private func refresh() {
        table.reloadData()
        list.hint.isHidden = !mounts.isEmpty
        bar.canRemove = table.selectedRow >= 0
    }

    func numberOfRows(in tableView: NSTableView) -> Int { mounts.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let mount = mounts[row]
        let isBind = mount.kind == .bind
        let icon = NSImageView(image: NSImage(systemSymbolName: isBind ? "folder" : "externaldrive", accessibilityDescription: isBind ? "Bind mount" : "Volume")!)
        let source: NSTextField
        if isBind {
            source = NSTextField(labelWithString: mount.source)
            source.lineBreakMode = .byTruncatingMiddle
        } else {
            source = DropPassthroughField(string: mount.source)
            source.placeholderString = "Volume name"
            source.delegate = self
        }
        source.identifier = NSUserInterfaceItemIdentifier("source")
        source.widthAnchor.constraint(equalToConstant: 160).isActive = true
        let arrow = NSImageView(image: NSImage(systemSymbolName: "arrow.right", accessibilityDescription: "Mounted at")!)
        let target = DropPassthroughField(string: mount.target)
        target.identifier = NSUserInterfaceItemIdentifier("target")
        target.placeholderString = "Path in machine"
        target.delegate = self
        target.widthAnchor.constraint(equalToConstant: 160).isActive = true
        let stack = NSStackView(views: [icon, source, arrow, target])
        if isBind {
            let readOnly = NSButton(checkboxWithTitle: "Read-only", target: self, action: #selector(readOnlyToggled))
            readOnly.state = mount.readOnly ? .on : .off
            stack.addArrangedSubview(readOnly)
        }
        stack.alignment = .centerY
        return stack
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        bar.canRemove = table.selectedRow >= 0
    }

    func controlTextDidChange(_ notification: Notification) {
        guard let field = notification.object as? NSTextField else { return }
        let row = table.row(for: field)
        guard mounts.indices.contains(row) else { return }
        if field.identifier?.rawValue == "source" { mounts[row].source = field.stringValue } else { mounts[row].target = field.stringValue }
    }

    @objc private func readOnlyToggled(_ sender: NSButton) {
        let row = table.row(for: sender)
        guard mounts.indices.contains(row) else { return }
        mounts[row].readOnly = sender.state == .on
    }

    private func removeSelected() {
        guard mounts.indices.contains(table.selectedRow) else { return }
        mounts.remove(at: table.selectedRow)
        refresh()
    }

    @objc private func addVolume() {
        mounts.append(Mount(kind: .volume, source: ""))
        refresh()
    }

    @objc private func addFolder() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        let completion: (NSApplication.ModalResponse) -> Void = { [self] response in
            if response == .OK { addBinds(panel.urls) }
        }
        if let window { panel.beginSheetModal(for: window, completionHandler: completion) } else { completion(panel.runModal()) }
    }

    private func addBinds(_ urls: [URL]) {
        mounts += urls.map { Mount(kind: .bind, source: $0.path) }
        refresh()
    }
}

/// A bordered list that accepts dropped folders anywhere on it and highlights while a drag is over it.
private final class DropScrollView: NSScrollView {
    var onDrop: (([URL]) -> Void)?
    let hint = NSTextField(labelWithString: "Drop a folder to mount it")

    override init(frame: NSRect) {
        super.init(frame: frame)
        hint.font = .preferredFont(forTextStyle: .callout)
        hint.textColor = .secondaryLabelColor
        addSubview(hint)
        wantsLayer = true
        registerForDraggedTypes([.fileURL])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func tile() {
        super.tile()
        hint.sizeToFit()
        hint.setFrameOrigin(NSPoint(x: (bounds.width - hint.frame.width) / 2, y: (bounds.height - hint.frame.height) / 2))
    }

    private func folders(_ info: NSDraggingInfo) -> [URL] {
        let urls = info.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        return urls.filter { (try? $0.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true }
    }

    private func highlight(_ on: Bool) {
        layer?.borderWidth = on ? 3 : 0
        layer?.borderColor = NSColor.controlAccentColor.cgColor
    }

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        guard !folders(sender).isEmpty else { return [] }
        highlight(true)
        return .copy
    }

    override func draggingExited(_ sender: NSDraggingInfo?) { highlight(false) }

    override func draggingEnded(_ sender: NSDraggingInfo) { highlight(false) }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        onDrop?(folders(sender))
        return true
    }
}
