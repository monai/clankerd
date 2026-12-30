import AppKit

final class ContentViewController: NSViewController {
    private let pages = SidebarPage.allCases.map { PageViewController(page: $0) }

    override func loadView() {
        view = NSView()
        for page in pages {
            addChild(page)
            page.view.frame = view.bounds
            page.view.autoresizingMask = [.width, .height]
            view.addSubview(page.view)
        }
        show(.machines)
    }

    func show(_ page: SidebarPage) {
        for (candidate, controller) in zip(SidebarPage.allCases, pages) {
            controller.view.isHidden = candidate != page
        }
        pages[SidebarPage.allCases.firstIndex(of: page)!].reload()
    }
}
