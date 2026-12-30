import ClankerdFFI
import Foundation

struct ImageDefaults {
    let entrypoint: [String]
    let cmd: [String]
    let user: String
    let workdir: String
    let stopSignal: String
}

struct MachineCreateCatalog: Sendable {
    let images: [OciImageRecord]
    let volumes: [String]
    let networks: [String]

    static func load(_ engine: ClankerdEngine) throws -> MachineCreateCatalog {
        MachineCreateCatalog(
            images: try engine.imageLs(args: ImageLsArgs(noTrunc: false)),
            volumes: try engine.volumeLs(args: VolumeLsArgs()).map(\.name),
            networks: try engine.networkLs(args: NetworkLsArgs()).map(\.name))
    }

    var references: [String] {
        images.flatMap(\.references).sorted()
    }

    func image(named text: String) -> OciImageRecord? {
        let last = text.split(separator: "/", omittingEmptySubsequences: false).last ?? ""
        let reference = last.contains(":") || last.contains("@") ? text : "\(text):latest"
        return images.first { $0.references.contains { $0 == reference || $0.hasSuffix("/\(reference)") } }
    }

    func defaults(ofImageNamed text: String) -> ImageDefaults? {
        guard let config = image(named: text)?.config.data(using: .utf8),
            let root = try? JSONSerialization.jsonObject(with: config) as? [String: Any]
        else { return nil }
        let fields = root["config"] as? [String: Any] ?? [:]
        let list = { (key: String) in fields[key] as? [String] ?? [] }
        let string = { (key: String) in fields[key] as? String ?? "" }
        return ImageDefaults(
            entrypoint: list("Entrypoint"), cmd: list("Cmd"), user: string("User"), workdir: string("WorkingDir"),
            stopSignal: string("StopSignal"))
    }

    func missingVolumes(in mounts: [Mount]) -> [String] {
        var seen = Set<String>()
        return mounts.filter { $0.kind == .volume && !$0.source.isEmpty && !volumes.contains($0.source) }
            .map(\.source).filter { seen.insert($0).inserted }
    }
}

enum ShellWords {
    static func split(_ text: String) -> [String] {
        var words: [String] = []
        var word = ""
        var inWord = false
        var quote: Character?
        for character in text {
            if let open = quote {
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
        if inWord { words.append(word) }
        return words
    }
}
