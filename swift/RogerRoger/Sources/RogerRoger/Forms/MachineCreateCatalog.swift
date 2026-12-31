import ClankerdFFI
import Foundation

struct ImageDefaults {
    let entrypoint: [String]
    let cmd: [String]
    let user: String
    let workdir: String
    let stopSignal: String
    let env: [String]

    /// Reads the `config` object of an OCI image config document.
    init?(config: String) {
        guard let data = config.data(using: .utf8), let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        let fields = root["config"] as? [String: Any] ?? [:]
        let list = { (key: String) in fields[key] as? [String] ?? [] }
        let string = { (key: String) in fields[key] as? String ?? "" }
        self.init(
            entrypoint: list("Entrypoint"), cmd: list("Cmd"), user: string("User"), workdir: string("WorkingDir"), stopSignal: string("StopSignal"),
            env: list("Env"))
    }

    private init(entrypoint: [String], cmd: [String], user: String, workdir: String, stopSignal: String, env: [String]) {
        (self.entrypoint, self.cmd, self.user, self.workdir, self.stopSignal, self.env) = (entrypoint, cmd, user, workdir, stopSignal, env)
    }
}

struct MachineCreateCatalog: Sendable {
    let images: [OciImageRecord]
    let volumes: [String]
    let networks: [VirtualNetworkRecord]

    static func load(_ engine: ClankerdEngine) throws -> MachineCreateCatalog {
        MachineCreateCatalog(
            images: try engine.imageLs(args: ImageLsArgs(noTrunc: false)),
            volumes: try engine.volumeLs(args: VolumeLsArgs()).map(\.name),
            networks: try engine.networkLs(args: NetworkLsArgs()))
    }

    func networkName(id: String) -> String? {
        networks.first { $0.id == id }?.name
    }

    var references: [String] {
        images.flatMap(\.references).sorted()
    }

    /// The cached image the engine resolves `text` to: by ID or ID prefix, else by canonical reference.
    func image(named text: String) -> OciImageRecord? {
        if let image = images.first(where: { $0.id == text }) { return image }
        let hex = Self.hex(text)
        if hex.count >= 6, hex.allSatisfy(\.isHexDigit), let image = images.first(where: { Self.hex($0.id).hasPrefix(hex) }) {
            return image
        }
        guard let name = Self.canonicalReference(text) else { return nil }
        return images.first { $0.references.contains(name) }
    }

    /// Whether creating from `image` pulls it first.
    func willPull(image text: String, policy: PullPolicy) -> Bool {
        switch policy {
        case .always: true
        case .never: false
        case .missing: image(named: text) == nil
        }
    }

    private static func hex(_ text: String) -> String {
        String(text.split(separator: ":").last ?? "")
    }

    /// `registry/repository:tag` with Docker Hub, `library/` and `latest` filled in, as the engine names references.
    private static func canonicalReference(_ text: String) -> String? {
        var rest = Substring(text)
        var digest = ""
        if let at = rest.firstIndex(of: "@") {
            digest = String(rest[at...])
            rest = rest[..<at]
        }
        var parts = rest.split(separator: "/", omittingEmptySubsequences: false).map(String.init)
        guard !parts.contains(""), !parts.isEmpty else { return nil }
        var registry = "docker.io"
        if parts.count > 1, let first = parts.first, first.contains(".") || first.contains(":") || first == "localhost" {
            registry = first == "index.docker.io" ? "docker.io" : first
            parts.removeFirst()
        }
        if registry == "docker.io", parts.count == 1 { parts.insert("library", at: 0) }
        var path = parts.joined(separator: "/")
        let last = parts.last ?? ""
        if !last.contains(":"), digest.isEmpty { path += ":latest" }
        return "\(registry)/\(path)\(digest)"
    }

    func defaults(ofImageNamed text: String) -> ImageDefaults? {
        image(named: text).flatMap { ImageDefaults(config: $0.config) }
    }

    func missingVolumes(in mounts: [Mount]) -> [String] {
        var seen = Set<String>()
        return mounts.filter { $0.kind == .volume && !$0.source.isEmpty && !volumes.contains($0.source) }
            .map(\.source).filter { seen.insert($0).inserted }
    }
}

enum ShellWords {
    static func join(_ words: [String]) -> String {
        words.map { word in
            guard word.isEmpty || word.contains(where: { $0.isWhitespace || "'\"\\".contains($0) }) else { return word }
            return "'" + word.replacingOccurrences(of: "'", with: "'\\''") + "'"
        }.joined(separator: " ")
    }

    enum Problem: Error {
        case unterminatedQuote
        case trailingBackslash

        var message: String {
            switch self {
            case .unterminatedQuote: "The command has a quote that is never closed."
            case .trailingBackslash: "The command ends with a backslash that escapes nothing."
            }
        }
    }

    /// Splits on whitespace. Single quotes keep everything; double quotes keep everything but `\"` and `\\`; a backslash
    /// outside single quotes escapes the next character.
    static func split(_ text: String) throws -> [String] {
        let characters = Array(text)
        var words: [String] = []
        var word = ""
        var inWord = false
        var quote: Character?
        var index = 0
        while index < characters.count {
            let character = characters[index]
            index += 1
            if character == "\\", quote != "'" {
                guard index < characters.count else { throw Problem.trailingBackslash }
                let next = characters[index]
                if quote == "\"", next != "\"", next != "\\" {
                    word.append(character)
                } else {
                    word.append(next)
                    index += 1
                }
                inWord = true
            } else if let open = quote {
                if character == open { quote = nil } else { word.append(character) }
            } else if character == "'" || character == "\"" {
                quote = character
                inWord = true
            } else if character.isWhitespace {
                if inWord { words.append(word) }
                word = ""
                inWord = false
            } else {
                word.append(character)
                inWord = true
            }
        }
        if quote != nil { throw Problem.unterminatedQuote }
        if inWord { words.append(word) }
        return words
    }
}
