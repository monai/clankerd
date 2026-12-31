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

    @objc func installNetworkHelper(_ sender: Any?) {
        Task { await NetworkHelper.installOrReinstall(store: store) }
    }

    @objc func installCommandLineTools(_ sender: Any?) {
        Task { await CommandLineTools.install() }
    }

    @objc func uninstallCommandLineTools(_ sender: Any?) {
        Task { await CommandLineTools.uninstall() }
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        item.action != #selector(installNetworkHelper) || !store.isHelperBusy
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        Task { await store.refresh() }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}
