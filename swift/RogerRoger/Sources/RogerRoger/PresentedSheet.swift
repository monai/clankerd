import AppKit

/// A sheet the main window presents and keeps until it closes.
@MainActor
protocol PresentedSheet: AnyObject {
    var onClose: () -> Void { get set }
    func begin(on parent: NSWindow)
    /// Ends the sheet; `onClose` follows once it is gone.
    func close()
}

/// A sheet window that Escape dismisses, unless `canDismiss` says it must stay.
final class SheetWindow: NSWindow {
    var canDismiss: () -> Bool = { true }

    override func cancelOperation(_ sender: Any?) {
        if canDismiss() { sheetParent?.endSheet(self) }
    }
}
