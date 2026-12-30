import AppKit

final class AppDelegate: NSObject, NSApplicationDelegate {
    static let appName = Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as! String

    private var windowController: MainWindowController?

    func applicationDidFinishLaunching(_ notification: Notification) {
        GeneratedMenus.install(appName: Self.appName)
        windowController = MainWindowController()
        windowController?.showWindow(nil)
        NSApplication.shared.activate()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}
