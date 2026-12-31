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
        return try JSONDecoder().decode([MachineTemplate].self, from: Data(contentsOf: url))
    }

    func template(named name: String) throws -> MachineTemplate? {
        try all().first { $0.name == name }
    }

    /// Adds `template`, or replaces `replacing` with it.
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
        guard var template = try template(named: name) else { return }
        template.name = newName
        try save(template, replacing: name)
    }

    /// A copy named “<name> copy”, or “<name> copy 2” and so on; returns its name.
    func duplicate(_ name: String) throws -> String? {
        guard var template = try template(named: name) else { return nil }
        let taken = Set(try all().map(\.name))
        var copy = "\(name) copy"
        var number = 2
        while taken.contains(copy) {
            copy = "\(name) copy \(number)"
            number += 1
        }
        template.name = copy
        try save(template)
        return copy
    }

    /// The page's rows: each template's cells in the page's column order.
    func rows() throws -> [PageRow] {
        let columns = SidebarPage.templates.columns.map(\.id)
        return try all().map { template in
            let values = [
                template.name, template.image, template.pattern, template.cpus.map { "\($0)" } ?? "", template.memory.map(Format.bytes) ?? "",
                template.network ?? "default", String(template.mounts.count),
            ]
            return PageRow(key: template.name, cells: Dictionary(uniqueKeysWithValues: zip(columns, values)))
        }
    }

    private func write(_ templates: [MachineTemplate]) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(templates).write(to: url, options: .atomic)
    }
}
