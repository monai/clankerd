import AppKit

final class AppDelegate: NSObject, NSApplicationDelegate {
    static let appName = Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as! String

    private var windowController: MainWindowController?
    private var galleryController: GalleryWindowController?

    func applicationDidFinishLaunching(_ notification: Notification) {
        GeneratedMenus.install(appName: Self.appName)
        windowController = MainWindowController()
        windowController?.showWindow(nil)
        if ProcessInfo.processInfo.environment["CLANKERD_INTERNAL_GALLERY"] == "1" {
            galleryController = GalleryWindowController()
            galleryController?.showWindow(nil)
        }
        NSApplication.shared.activate()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}
