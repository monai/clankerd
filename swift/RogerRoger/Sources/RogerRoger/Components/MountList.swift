import AppKit
import ClankerdFFI

struct Mount: Equatable {
    enum Kind: String, Codable { case bind, volume }
    var kind: Kind
    var source: String
    var target = ""
    var readOnly = false
    /// A bind with ownership and mode kept in the host's extended attributes.
    var keepsOwnership = false
    /// A volume's size as typed; empty means the default.
    var sizeText = ""

    init(kind: Kind, source: String, target: String = "", readOnly: Bool = false, keepsOwnership: Bool = false) {
        (self.kind, self.source, self.target, self.readOnly, self.keepsOwnership) = (kind, source, target, readOnly, keepsOwnership)
    }

    init(_ record: MountRecord) {
        switch record {
        case .bind(let source, let target, let readOnly, let semantics):
            self.init(kind: .bind, source: source, target: target, readOnly: readOnly, keepsOwnership: semantics == .complete)
        case .volume(let name, let target):
            self.init(kind: .volume, source: name, target: target)
        }
    }

    /// The `--mount` value. Only bind mounts can be read-only.
    var spec: String {
        "type=\(kind.rawValue),source=\(source),target=\(target)" + (kind == .bind && readOnly ? ",readonly" : "")
            + (kind == .bind && keepsOwnership ? ",semantics=complete" : "")
    }

    /// Why the mount can't be sent, or nil. The mount value separates its fields with commas and has no quoting.
    var problem: String? {
        if source.isEmpty || target.isEmpty { return "Each mount needs a source and a path in the machine." }
        if source.contains(",") || target.contains(",") { return "A comma in a mount path isn't supported." }
        if kind == .volume, !sizeText.isEmpty, size == nil { return "A volume size is a number with k, m, g or t, such as 16G." }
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
    var isEnabled = true {
        didSet {
            bar.isEnabled = isEnabled
            refresh()
        }
    }
    /// Volume rows carry the size the volume is created with when it does not exist.
    var showsSize = false {
        didSet { refresh() }
    }
    private let table = NSTableView()
    private let list = DropScrollView()
    private let bar = AddRemoveBar(width: 560)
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
        list.widthAnchor.constraint(equalToConstant: 560).isActive = true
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

    func load(_ mounts: [Mount]) {
        self.mounts = mounts
        refresh()
    }

    private func refresh() {
        table.reloadData()
        list.hint.isHidden = !mounts.isEmpty
        bar.canRemove = isEnabled && table.selectedRow >= 0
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
        source.isEnabled = isEnabled
        source.identifier = NSUserInterfaceItemIdentifier("source")
        source.widthAnchor.constraint(equalToConstant: 140).isActive = true
        let arrow = NSImageView(image: NSImage(systemSymbolName: "arrow.right", accessibilityDescription: "Mounted at")!)
        let target = DropPassthroughField(string: mount.target)
        target.isEnabled = isEnabled
        target.identifier = NSUserInterfaceItemIdentifier("target")
        target.placeholderString = "Path in machine"
        target.delegate = self
        target.widthAnchor.constraint(equalToConstant: 140).isActive = true
        let stack = NSStackView(views: [icon, source, arrow, target])
        if showsSize, !isBind {
            let size = DropPassthroughField(string: mount.sizeText)
            size.isEnabled = isEnabled
            size.identifier = NSUserInterfaceItemIdentifier("volume-size")
            size.placeholderString = Format.bytes(Constants.defaultVolumeSize).replacingOccurrences(of: " GiB", with: "G")
            size.delegate = self
            size.widthAnchor.constraint(equalToConstant: 60).isActive = true
            stack.addArrangedSubview(size)
        }
        if isBind {
            let readOnly = NSButton(checkboxWithTitle: "Read-only", target: self, action: #selector(readOnlyToggled))
            readOnly.state = mount.readOnly ? .on : .off
            readOnly.isEnabled = isEnabled
            stack.addArrangedSubview(readOnly)
            let ownership = NSPopUpButton()
            ownership.addItems(withTitles: [Texts.mountOwnershipSimplified, Texts.mountOwnershipComplete])
            ownership.target = self
            ownership.action = #selector(ownershipChosen)
            ownership.selectItem(at: mount.keepsOwnership ? 1 : 0)
            ownership.isEnabled = isEnabled
            ownership.identifier = NSUserInterfaceItemIdentifier("ownership")
            ownership.setAccessibilityLabel(Texts.mountOwnershipLabel)
            stack.addArrangedSubview(ownership)
        }
        stack.alignment = .centerY
        return stack
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        bar.canRemove = isEnabled && table.selectedRow >= 0
    }

    func controlTextDidChange(_ notification: Notification) {
        guard let field = notification.object as? NSTextField else { return }
        let row = table.row(for: field)
        guard mounts.indices.contains(row) else { return }
        switch field.identifier?.rawValue {
        case "source": mounts[row].source = field.stringValue
        case "volume-size": mounts[row].sizeText = field.stringValue
        default: mounts[row].target = field.stringValue
        }
    }

    @objc private func readOnlyToggled(_ sender: NSButton) {
        let row = table.row(for: sender)
        guard mounts.indices.contains(row) else { return }
        mounts[row].readOnly = sender.state == .on
    }

    @objc private func ownershipChosen(_ sender: NSPopUpButton) {
        let row = table.row(for: sender)
        guard mounts.indices.contains(row) else { return }
        mounts[row].keepsOwnership = sender.indexOfSelectedItem == 1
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
        mounts += urls.map { Mount(kind: .bind, source: $0.path, target: Constants.mountTargetFolder + $0.lastPathComponent) }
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
