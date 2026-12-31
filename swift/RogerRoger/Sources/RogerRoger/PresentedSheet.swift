import AppKit

@MainActor
protocol PresentedSheet: AnyObject {
    var onClose: () -> Void { get set }
    func begin(on parent: NSWindow)
    func close()
}

final class SheetWindow: NSWindow {
    var canDismiss: () -> Bool = { true }

    override func cancelOperation(_ sender: Any?) {
        if canDismiss() { sheetParent?.endSheet(self) }
    }
}

/// A sheet that runs one piece of work at a time: busy while it runs, closed when it succeeds, its failure shown on the sheet when it fails.
@MainActor
protocol SubmittingSheet: PresentedSheet {
    var id: String { get }
    var window: NSWindow { get }
    var isSubmitting: Bool { get set }
    func showFailure(_ text: String?)
    /// Shows `failure` on the sheet; the default is its plain words.
    func show(_ failure: Failure)
}

extension SubmittingSheet {
    func show(_ failure: Failure) { showFailure(failure.plain) }

    /// Runs `work`, behind the progress sheet when `progress` is given.
    func runWork<T>(progress: (title: String, note: String)? = nil, work: @escaping () async -> Result<T, Failure>, then: @escaping (T) -> Void) {
        guard !isSubmitting else { return }
        isSubmitting = true
        showFailure(nil)
        let hideProgress: (@escaping () -> Void) -> Void =
            progress.map { ProgressSheet.present(on: window, id: "\(id).pull", title: $0.title, note: $0.note) } ?? { $0() }
        Task { [weak self] in
            let result = await work()
            hideProgress {
                guard let sheet = self else { return }
                sheet.isSubmitting = false
                switch result {
                case .failure(let failure): sheet.show(failure)
                case .success(let value):
                    sheet.close()
                    then(value)
                }
            }
        }
    }
}
