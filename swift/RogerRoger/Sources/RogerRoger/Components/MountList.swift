import AppKit

struct Mount: Equatable {
    enum Kind { case bind, volume }
    var kind: Kind
    var source: String
    var target = ""
    var readOnly = false
}

final class MountList: NSStackView, NSTextFieldDelegate {
    private(set) var mounts: [Mount]
    private let rowsStack = verticalStack([], spacing: 4)
    private let emptyLabel = NSTextField.message("Drop a folder to mount it")

    init(mounts: [Mount] = []) {
        self.mounts = mounts
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .leading
        spacing = 6
        let addFolder = NSButton(title: "Add Folder…", target: self, action: #selector(addFolder))
        let addVolume = NSButton(title: "Add Volume", target: self, action: #selector(addVolume))
        let bar = NSStackView(views: [addFolder, addVolume])
        for view in [emptyLabel, rowsStack, bar] { addArrangedSubview(view) }
        registerForDraggedTypes([.fileURL])
        rebuild()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    private func rebuild() {
        for view in rowsStack.arrangedSubviews { view.removeFromSuperview() }
        for (index, mount) in mounts.enumerated() { rowsStack.addArrangedSubview(row(mount, index)) }
        emptyLabel.isHidden = !mounts.isEmpty
    }

    private func row(_ mount: Mount, _ index: Int) -> NSView {
        let isBind = mount.kind == .bind
        let icon = NSImageView(image: NSImage(systemSymbolName: isBind ? "folder" : "externaldrive", accessibilityDescription: isBind ? "Bind mount" : "Volume")!)
        let source: NSTextField
        if isBind {
            source = NSTextField(labelWithString: mount.source)
            source.lineBreakMode = .byTruncatingMiddle
        } else {
            source = NSTextField(string: mount.source)
            source.placeholderString = "Volume name"
            source.delegate = self
            source.tag = index * 2
        }
        source.widthAnchor.constraint(equalToConstant: 160).isActive = true
        let arrow = NSImageView(image: NSImage(systemSymbolName: "arrow.right", accessibilityDescription: "Mounted at")!)
        let target = NSTextField(string: mount.target)
        target.placeholderString = "Path in machine"
        target.delegate = self
        target.tag = index * 2 + 1
        target.widthAnchor.constraint(equalToConstant: 160).isActive = true
        let readOnly = NSButton(checkboxWithTitle: "Read-only", target: self, action: #selector(readOnlyToggled))
        readOnly.state = mount.readOnly ? .on : .off
        readOnly.tag = index
        let remove = NSButton.symbol("minus", label: "Remove Row", target: self, action: #selector(removeRow))
        remove.tag = index
        return NSStackView(views: [icon, source, arrow, target, readOnly, remove])
    }

    func controlTextDidChange(_ notification: Notification) {
        let field = notification.object as! NSTextField
        if field.tag % 2 == 0 { mounts[field.tag / 2].source = field.stringValue } else { mounts[field.tag / 2].target = field.stringValue }
    }

    @objc private func readOnlyToggled(_ sender: NSButton) {
        mounts[sender.tag].readOnly = sender.state == .on
    }

    @objc private func removeRow(_ sender: NSButton) {
        mounts.remove(at: sender.tag)
        rebuild()
    }

    @objc private func addVolume() {
        mounts.append(Mount(kind: .volume, source: ""))
        rebuild()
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
        rebuild()
    }

    private func droppedFolders(_ info: NSDraggingInfo) -> [URL] {
        let urls = info.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        return urls.filter { (try? $0.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true }
    }

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        droppedFolders(sender).isEmpty ? [] : .copy
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        addBinds(droppedFolders(sender))
        return true
    }
}
