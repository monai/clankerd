import Foundation

/// The channel's templates: one JSON file in the app's own Application Support folder.
final class TemplateStore: @unchecked Sendable {
    let url: URL

    init(url: URL = TemplateStore.channelURL) {
        self.url = url
    }

    static let channelURL = URL.applicationSupportDirectory.appending(path: Bundle.main.bundleIdentifier!, directoryHint: .isDirectory)
        .appending(path: "templates.json")

    func all() throws -> [MachineTemplate] {
        guard FileManager.default.fileExists(atPath: url.path) else { return [] }
        do {
            return try JSONDecoder().decode([MachineTemplate].self, from: Data(contentsOf: url))
        } catch {
            throw Failure(message: "The templates in \(url.path) can't be read: \(error.localizedDescription)")
        }
    }

    func template(named name: String) throws -> MachineTemplate {
        guard let template = try all().first(where: { $0.name == name }) else {
            throw Failure(message: "There is no template named “\(name)”.", kind: ErrorKind.notFound.rawValue)
        }
        return template
    }

    func save(_ template: MachineTemplate, replacing name: String? = nil) throws {
        var templates = try all()
        if template.name != name, templates.contains(where: { $0.name == template.name }) {
            throw Failure(message: "A template named “\(template.name)” already exists.", kind: ErrorKind.conflict.rawValue)
        }
        if let index = templates.firstIndex(where: { $0.name == name }) { templates[index] = template } else { templates.append(template) }
        try write(templates)
    }

    func remove(named name: String) throws {
        try write(try all().filter { $0.name != name })
    }

    func rename(_ name: String, to newName: String) throws {
        try save(try template(named: name).named(newName), replacing: name)
    }

    /// A copy named “<name> copy”, or “<name> copy 2” and so on; returns its name.
    func duplicate(_ name: String) throws -> String {
        let template = try template(named: name)
        let taken = Set(try all().map(\.name))
        let copy = NamePattern.lowestFree(in: taken) { $0 == 1 ? "\(name) copy" : "\(name) copy \($0)" }
        try save(template.named(copy))
        return copy
    }

    func rows() throws -> [PageRow] {
        let columns = SidebarPage.templates.columns
        return try all().map { template in
            PageRow(key: template.name, cells: Dictionary(uniqueKeysWithValues: columns.map { ($0.id, Self.text(of: $0, in: template)) }))
        }
    }

    private enum Cell: String {
        case name, image, pattern, cpus, memory, network, mounts
    }

    private static func text(of column: PageColumn, in template: MachineTemplate) -> String {
        if column.derived == .startsAfterCreating { return template.startAfterCreating ? "Yes" : "No" }
        guard let cell = Cell(rawValue: column.id) else { preconditionFailure("the Templates page has an unknown column \(column.id)") }
        switch cell {
        case .name: return template.name
        case .image: return template.image
        case .pattern: return template.pattern
        case .cpus: return template.cpus.map { "\($0)" } ?? ""
        case .memory: return template.memory.map(Format.bytes) ?? ""
        case .network: return template.network ?? "default"
        case .mounts: return String(template.mounts.count)
        }
    }

    private func write(_ templates: [MachineTemplate]) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(templates).write(to: url, options: .atomic)
    }
}
