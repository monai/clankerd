import AppKit

/// A read-only text view over bytes loaded off the main thread, with Reload and Save….
@MainActor
final class ConsoleView: NSStackView {
    var onError: (Error) -> Void = { _ in }
    private let textView: NSTextView
    private let saveButton: NSButton
    private let fileName: String
    private let load: () async throws -> Data
    private var data: Data?
    private var generation = 0

    init(id: String, reloadTitle: String, saveTitle: String, fileName: String, size: NSSize = NSSize(width: 420, height: 100), load: @escaping () async throws -> Data) {
        self.fileName = fileName
        self.load = load
        let scroll = NSTextView.scrollableTextView()
        textView = scroll.documentView as! NSTextView
        let reload = NSButton(title: reloadTitle, target: nil, action: nil)
        saveButton = NSButton(title: saveTitle, target: nil, action: nil)
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .trailing
        spacing = 6
        textView.isEditable = false
        textView.font = .monospacedSystemFont(ofSize: NSFont.smallSystemFontSize, weight: .regular)
        textView.setAccessibilityIdentifier(id)
        scroll.borderType = .bezelBorder
        scroll.widthAnchor.constraint(equalToConstant: size.width).isActive = true
        scroll.heightAnchor.constraint(equalToConstant: size.height).isActive = true
        reload.target = self
        reload.action = #selector(reloadText)
        reload.setAccessibilityIdentifier("\(id).reload")
        saveButton.target = self
        saveButton.action = #selector(save)
        saveButton.isEnabled = false
        saveButton.setAccessibilityIdentifier("\(id).save")
        addArrangedSubview(scroll)
        addArrangedSubview(horizontalStack([reload, saveButton]))
        reloadText()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    /// A result that arrives after a newer Reload, or after the view is gone, is dropped.
    @objc private func reloadText() {
        generation += 1
        let current = generation
        Task { [weak self, load] in
            let result: Result<Data, Error>
            do { result = .success(try await load()) } catch { result = .failure(error) }
            guard let self, current == self.generation else { return }
            switch result {
            case .success(let loaded):
                data = loaded
                textView.string = String(decoding: loaded, as: UTF8.self)
                textView.scrollToEndOfDocument(nil)
                saveButton.isEnabled = true
            case .failure(let error):
                onError(error)
            }
        }
    }

    @objc private func save() {
        guard let data, let window else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = fileName
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            do { try data.write(to: url) } catch { self?.onError(error) }
        }
    }
}
