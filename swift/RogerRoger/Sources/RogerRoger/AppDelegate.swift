import AppKit

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    static let appName = Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as! String

    private let store = EngineStore()
    private var windowController: MainWindowController?
    private lazy var settingsController = SettingsWindowController(store: store)
    private var galleryController: GalleryWindowController?

    func applicationDidFinishLaunching(_ notification: Notification) {
        GeneratedMenus.install(appName: Self.appName)
        windowController = MainWindowController(store: store)
        windowController?.showWindow(nil)
        if ProcessInfo.processInfo.environment["CLANKERD_INTERNAL_GALLERY"] == "1" {
            galleryController = GalleryWindowController()
            galleryController?.showWindow(nil)
        }
        NSApplication.shared.activate()
        store.start()
    }

    @objc func showSettings(_ sender: Any?) {
        settingsController.showWindow(nil)
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        Task { await store.refresh() }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}
