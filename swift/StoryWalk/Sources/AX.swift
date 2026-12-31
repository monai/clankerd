import AppKit
import ApplicationServices

struct Fail: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}

struct Element {
    let ref: AXUIElement

    func raw(_ name: String) -> CFTypeRef? {
        var value: CFTypeRef?
        return AXUIElementCopyAttributeValue(ref, name as CFString, &value) == .success ? value : nil
    }

    func string(_ name: String) -> String? {
        let value = raw(name)
        if let text = value as? String { return text }
        if let number = value as? NSNumber { return number.stringValue }
        return nil
    }

    var role: String { string("AXRole") ?? "" }
    var id: String { string("AXIdentifier") ?? "" }
    var title: String { string("AXTitle") ?? "" }
    var value: String { string("AXValue") ?? "" }
    var desc: String { string("AXDescription") ?? "" }
    var enabled: Bool { (raw("AXEnabled") as? Bool) ?? true }
    var selected: Bool { (raw("AXSelected") as? Bool) ?? false }
    var children: [Element] { ((raw("AXChildren") as? [AXUIElement]) ?? []).map(Element.init) }
    var parent: Element? { (raw("AXParent")).map { Element(ref: $0 as! AXUIElement) } }
    var texts: [String] { [title, value, desc].filter { !$0.isEmpty } }

    var frame: CGRect? {
        guard let position = raw("AXPosition"), let size = raw("AXSize") else { return nil }
        var point = CGPoint.zero
        var extent = CGSize.zero
        AXValueGetValue(position as! AXValue, .cgPoint, &point)
        AXValueGetValue(size as! AXValue, .cgSize, &extent)
        return CGRect(origin: point, size: extent)
    }

    var actions: [String] {
        var names: CFArray?
        AXUIElementCopyActionNames(ref, &names)
        return (names as? [String]) ?? []
    }

    func perform(_ action: String) throws {
        let result = AXUIElementPerformAction(ref, action as CFString)
        if result != .success { throw Fail("\(action) failed on \(describe) (AXError \(result.rawValue))") }
    }

    func set(_ name: String, _ value: CFTypeRef) throws {
        let result = AXUIElementSetAttributeValue(ref, name as CFString, value)
        if result != .success { throw Fail("setting \(name) failed on \(describe) (AXError \(result.rawValue))") }
    }

    var describe: String {
        let label = id.isEmpty ? (title.isEmpty ? value : title) : id
        return "\(role) \"\(label)\""
    }

    func walk(_ visit: (Element, Int) -> Bool, depth: Int = 0) {
        guard visit(self, depth) else { return }
        for child in children { child.walk(visit, depth: depth + 1) }
    }

    /// All text of a row or cell, in order.
    var cellTexts: [String] {
        var found: [String] = []
        walk { element, _ in
            if element.role == "AXCheckBox" {
                found.append((element.value == "1" ? "[x] " : "[ ] ") + (element.title.isEmpty ? element.desc : element.title))
            } else if ["AXStaticText", "AXTextField", "AXButton", "AXPopUpButton", "AXComboBox"].contains(element.role) {
                let text = element.value.isEmpty ? (element.title.isEmpty ? element.desc : element.title) : element.value
                if !text.isEmpty { found.append(text) }
            }
            return true
        }
        return found
    }
}

/// Selects an element: `id`, or `role` with `title`/`contains`, optionally inside the element `in`.
struct Query {
    var id: String?
    var role: String?
    var title: String?
    var contains: String?
    var scope: String?
    var nth = 0
    var app: String?

    init(_ json: [String: Any], key: String? = nil) {
        id = key.flatMap { json[$0] as? String } ?? (json["id"] as? String)
        role = json["role"] as? String
        title = json["title"] as? String
        contains = json["contains"] as? String
        scope = json["in"] as? String
        nth = (json["nth"] as? Int) ?? 0
        app = json["app"] as? String
    }

    var summary: String {
        [id.map { "id=\($0)" }, role.map { "role=\($0)" }, title.map { "title=\($0)" }, contains.map { "contains=\($0)" }, scope.map { "in=\($0)" }].compactMap { $0 }.joined(separator: " ")
    }

    func matches(_ element: Element) -> Bool {
        if let id, element.id != id { return false }
        if let role, element.role != role { return false }
        if let title, !element.texts.contains(title) { return false }
        if let contains, !element.texts.contains(where: { $0.contains(contains) }) { return false }
        return id != nil || role != nil || title != nil || contains != nil
    }
}

enum Apps {
    static func running(_ name: String) -> NSRunningApplication? {
        NSWorkspace.shared.runningApplications.first { $0.bundleIdentifier == name || $0.localizedName == name }
    }

    /// Also finds processes LaunchServices does not list, such as the administrator prompt's SecurityAgent, by the last part of the id.
    static func pid(_ name: String) -> pid_t? {
        if let app = running(name) { return app.processIdentifier }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/pgrep")
        process.arguments = ["-x", String(name.split(separator: ".").last ?? "")]
        let out = Pipe()
        process.standardOutput = out
        guard (try? process.run()) != nil else { return nil }
        let data = out.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return String(decoding: data, as: UTF8.self).split(separator: "\n").first.flatMap { pid_t($0) }
    }

    static func element(pid: pid_t) -> Element {
        let ref = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(ref, 5)
        return Element(ref: ref)
    }
}

struct Finder {
    let root: Element

    func all(_ query: Query) -> [Element] {
        var scopeRoot = root
        if let scope = query.scope {
            var inner = query
            inner.scope = nil
            inner.nth = 0
            inner.id = scope
            inner.role = nil
            inner.title = nil
            inner.contains = nil
            guard let found = first(inner) else { return [] }
            scopeRoot = found
        }
        var out: [Element] = []
        let menuOnly = query.id?.hasPrefix("menu.") ?? false
        scopeRoot.walk { element, _ in
            if element.role == "AXMenuBar" { return menuOnly || query.role == "AXMenuItem" || query.role == "AXMenuBarItem" }
            if menuOnly && !(element.role == "AXApplication" || element.role.hasPrefix("AXMenu")) { return false }
            if query.matches(element) { out.append(element) }
            return true
        }
        return out
    }

    func first(_ query: Query) -> Element? {
        let found = all(query)
        return query.nth < found.count ? found[query.nth] : nil
    }

    func require(_ query: Query) throws -> Element {
        guard let element = first(query) else { throw Fail("no element matches \(query.summary)") }
        return element
    }
}
