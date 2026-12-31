import ClankerdFFI

/// What removing the selected image rows asks the engine: a reference goes alone unless every reference of its image is selected, then the image goes by its ID.
struct ImageRemoval {
    let arguments: [String]
    let imageIDs: [String]
    let references: [String: [String]]

    init(arguments: [String], imageIDs: [String], references: [String: [String]]) {
        (self.arguments, self.imageIDs, self.references) = (arguments, imageIDs, references)
    }

    init(selecting selected: [PageRow], among rows: [PageRow]) {
        let references = Dictionary(grouping: rows, by: \.group).mapValues { $0.map(\.key) }
        var arguments: [String] = []
        var imageIDs: [String] = []
        for id in Set(selected.map(\.group)).sorted() {
            let chosen = selected.filter { $0.group == id }.map(\.key)
            if chosen.count == references[id]?.count {
                arguments.append(id)
                imageIDs.append(id)
            } else {
                arguments += chosen
            }
        }
        self.init(arguments: arguments, imageIDs: imageIDs, references: references)
    }

    var isPartial: Bool { arguments.count > imageIDs.count }

    /// Only an image with several references, removed by ID, is certain to be refused: the force alert then asks.
    var isRefusedWithoutForce: Bool {
        arguments.allSatisfy { id in imageIDs.contains(id) && referenceCount(of: id) > 1 }
    }

    func referenceCount(of id: String) -> Int {
        references[id]?.count ?? 0
    }

    func label(of argument: String) -> String {
        guard let references = references[argument] else { return argument }
        return references.count == 1 ? references[0] : Format.shortID(argument)
    }

    /// The IDs of the images the removal touches, whether it names them or one of their references.
    var affectedImageIDs: Set<String> {
        Set(arguments.compactMap { argument in imageIDs.contains(argument) ? argument : references.first { $0.value.contains(argument) }?.key })
    }

    func forcing(_ ids: [String]) -> ImageRemoval {
        ImageRemoval(arguments: ids, imageIDs: ids, references: references)
    }
}

struct ImageRemovalOutcome {
    var refused: [String] = []
    var failures: [Problem] = []
}

enum DeletableResource: String {
    case volume, network

    var noun: String { rawValue }

    func confirmationInfo(many: Bool, unused: Bool) -> String {
        switch self {
        case .volume: many ? Texts.volumeDeleteInfoMany : Texts.volumeDeleteInfoOne
        case .network: unused ? (many ? Texts.networkDeleteUnusedMany : Texts.networkDeleteUnusedOne) : Texts.networkDeleteInfo
        }
    }

    func deleteTitle(_ names: [String]) -> String {
        switch (self, names.count) {
        case (.volume, 1): Texts.volumeDeleteTitleOne.filling(names[0])
        case (.volume, _): Texts.volumeDeleteTitleMany.filling("\(names.count)")
        case (.network, 1): Texts.networkDeleteTitleOne.filling(names[0])
        case (.network, _): Texts.networkDeleteTitleMany.filling("\(names.count)")
        }
    }

    func inUseInfo(by machines: [String]) -> String {
        let names = machines.joined(separator: ", ")
        switch (self, machines.count) {
        case (.volume, 1): return Texts.volumeInUseOne.filling(names)
        case (.volume, _): return Texts.volumeInUseMany.filling(names)
        case (.network, 1): return Texts.networkInUseOne.filling(names)
        case (.network, _): return Texts.networkInUseMany.filling(names)
        }
    }

    func remove(_ names: [String], with engine: ClankerdEngine) throws -> [ClankerdFFI.Operation] {
        switch self {
        case .volume: try engine.volumeRm(args: VolumeRmArgs(names: names))
        case .network: try engine.networkRm(args: NetworkRmArgs(names: names))
        }
    }
}
