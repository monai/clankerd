import AppKit

struct TabSpec {
    let title: String
    let identifier: String
    let content: NSView
}

/// A native segmented tab strip, hidden for a single tab, over the selected tab's content. The strip's segments are exposed to accessibility as
/// radio buttons carrying each tab's identifier.
final class TabbedView: NSStackView {
    private let strip: TabStrip
    private let pages = NSTabView()

    init(tabs: [TabSpec], contentSize: NSSize) {
        strip = TabStrip(tabs: tabs.map { ($0.title, $0.identifier) })
        super.init(frame: .zero)
        orientation = .vertical
        alignment = .centerX
        spacing = 8
        pages.tabViewType = .noTabsNoBorder
        for tab in tabs {
            let item = NSTabViewItem(identifier: tab.identifier)
            item.view = tab.content
            pages.addTabViewItem(item)
        }
        strip.target = self
        strip.action = #selector(tabSelected)
        strip.isHidden = tabs.count == 1
        addArrangedSubview(strip)
        addArrangedSubview(pages)
        pages.widthAnchor.constraint(equalToConstant: contentSize.width).isActive = true
        pages.heightAnchor.constraint(equalToConstant: contentSize.height).isActive = true
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError() }

    @objc private func tabSelected() {
        pages.selectTabViewItem(at: strip.selectedSegment)
    }
}

private final class TabStrip: NSSegmentedControl {
    private static let segmentWidth: CGFloat = 90
    private let tabs: [(title: String, identifier: String)]

    init(tabs: [(title: String, identifier: String)]) {
        self.tabs = tabs
        super.init(frame: .zero)
        segmentCount = tabs.count
        trackingMode = .selectOne
        for (index, tab) in tabs.enumerated() {
            setLabel(tab.title, forSegment: index)
            setWidth(Self.segmentWidth, forSegment: index)
        }
        selectedSegment = 0
        setAccessibilityChildren(tabs.indices.map { TabElement(strip: self, index: $0) })
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    fileprivate func frame(ofSegment index: Int) -> NSRect {
        let rect = NSRect(x: CGFloat(index) * Self.segmentWidth, y: 0, width: Self.segmentWidth, height: bounds.height)
        guard let window else { return rect }
        return window.convertToScreen(convert(rect, to: nil))
    }

    fileprivate func tab(at index: Int) -> (title: String, identifier: String) { tabs[index] }
}

private final class TabElement: NSAccessibilityElement {
    private weak var strip: TabStrip?
    private let index: Int

    init(strip: TabStrip, index: Int) {
        self.strip = strip
        self.index = index
        super.init()
    }

    override func accessibilityRole() -> NSAccessibility.Role? { .radioButton }
    override func accessibilityParent() -> Any? { strip }
    override func accessibilityFrame() -> NSRect { strip?.frame(ofSegment: index) ?? .zero }
    override func accessibilityIdentifier() -> String { strip?.tab(at: index).identifier ?? "" }
    override func accessibilityLabel() -> String? { strip?.tab(at: index).title }
    override func isAccessibilitySelected() -> Bool { strip?.selectedSegment == index }
    override func accessibilityValue() -> Any? { strip?.selectedSegment == index ? 1 : 0 }

    override func accessibilityPerformPress() -> Bool {
        guard let strip else { return false }
        strip.selectedSegment = index
        strip.sendAction(strip.action, to: strip.target)
        return true
    }
}
