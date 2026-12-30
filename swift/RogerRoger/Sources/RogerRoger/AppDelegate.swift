import AppKit

final class AppDelegate: NSObject, NSApplicationDelegate {
    static let appName = Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as! String

    private var windowController: MainWindowController?

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApplication.shared.mainMenu = makeMainMenu()
        windowController = MainWindowController()
        windowController?.showWindow(nil)
        NSApplication.shared.activate()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    private func makeMainMenu() -> NSMenu {
        let name = Self.appName
        let quit = NSMenuItem(title: "Quit \(name)", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        quit.setAccessibilityIdentifier("menu.app.quit")
        let appMenu = NSMenu(title: name)
        appMenu.addItem(quit)
        let appItem = NSMenuItem()
        appItem.submenu = appMenu
        let mainMenu = NSMenu()
        mainMenu.addItem(appItem)
        return mainMenu
    }
}
