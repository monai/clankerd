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
