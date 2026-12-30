import AppKit

final class ContentViewController: NSViewController {
    private let machines = MachinesViewController()
    private let placeholder = NSTextField(labelWithString: "")

    override func loadView() {
        view = NSView()
        placeholder.font = .preferredFont(forTextStyle: .title2)
        placeholder.textColor = .secondaryLabelColor
        placeholder.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(placeholder)
        NSLayoutConstraint.activate([
            placeholder.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            placeholder.centerYAnchor.constraint(equalTo: view.centerYAnchor),
        ])
        addChild(machines)
        machines.view.frame = view.bounds
        machines.view.autoresizingMask = [.width, .height]
        view.addSubview(machines.view)
        show(.machines)
    }

    func show(_ page: SidebarPage) {
        machines.view.isHidden = page != .machines
        placeholder.isHidden = page == .machines
        placeholder.stringValue = page.title
    }
}
