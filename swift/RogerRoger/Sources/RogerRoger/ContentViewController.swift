import AppKit
import ClankerdFFI

final class ContentViewController: NSViewController {
    var onSelectionChange: () -> Void = {}
    private let store: EngineStore
    private let pages: [PageViewController]
    private let notices = SetupNotices()
    private let pageArea = NSView()

    init(store: EngineStore) {
        self.store = store
        pages = SidebarPage.allCases.map { PageViewController(page: $0, store: store) }
        super.init(nibName: nil, bundle: nil)
        for page in pages {
            page.onSelectionChange = { [unowned self] in if page.page == store.page { onSelectionChange() } }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func loadView() {
        view = NSView()
        for subview in [pageArea, notices] {
            subview.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(subview)
        }
        NSLayoutConstraint.activate([
            pageArea.topAnchor.constraint(equalTo: view.topAnchor),
            pageArea.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            pageArea.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            pageArea.bottomAnchor.constraint(equalTo: notices.topAnchor),
            notices.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            notices.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            notices.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        notices.onInstallHelper = { [unowned self] in
            Task { await NetworkHelper.perform(.install, store: store, window: view.window) }
        }
        for page in pages {
            addChild(page)
            page.view.frame = pageArea.bounds
            page.view.autoresizingMask = [.width, .height]
            pageArea.addSubview(page.view)
        }
        show(.machines)
    }

    private var current: PageViewController { pages.first { $0.page == store.page }! }

    func show(_ page: SidebarPage) {
        for controller in pages {
            controller.view.isHidden = controller.page != page
        }
        store.show(page)
    }

    func reveal(key: String, on page: SidebarPage) {
        pages.first { $0.page == page }!.reveal(key: key)
    }

    func render() {
        notices.update(helper: store.helper)
        current.render()
    }

    var selectedKeys: [String] {
        current.selectedKeys
    }

    /// What the inspector looks up: an expanded row stands for its record.
    var inspectedKeys: [String] {
        guard store.page == .images else { return selectedKeys }
        var seen = Set<String>()
        return selectedRows.map(\.group).filter { seen.insert($0).inserted }
    }

    var selectedRows: [PageRow] {
        current.selectedRows
    }

    var selectedMachines: [MachineSummaryRecord] {
        switch store.page {
        case .machines, .running: store.machines(named: current.selectedKeys)
        default: []
        }
    }
}
