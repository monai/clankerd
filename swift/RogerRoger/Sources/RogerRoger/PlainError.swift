import ClankerdFFI

/// A clankerd error in plain language; `detail` keeps the engine's own text.
struct PlainError: Error {
    let headline: String
    let text: String
    let detail: String

    init(kind: String, detail: String) {
        self.detail = detail
        switch kind {
        case "NotFound":
            (headline, text) = ("Not found", "It may have been removed. Reload, then try again.")
        case "Conflict":
            (headline, text) = ("In the way", "It is in use or already exists. Resolve that, then try again.")
        case "InvalidParameter":
            (headline, text) = ("Not accepted", "A value was rejected. Check it, then try again.")
        case "Unavailable":
            (headline, text) = ("Not available", "Something it needs is not ready. Fix that, then try again.")
        default:
            (headline, text) = ("Something went wrong", "The engine reported an error. The details may say what to fix.")
        }
    }

    init(_ error: Error) {
        if let plain = error as? PlainError {
            self = plain
        } else if let error = error as? ClankerdError {
            self.init(kind: error.kind, detail: error.message)
        } else {
            self.init(kind: "", detail: error.localizedDescription)
        }
    }
}

extension Failure {
    /// The failure in plain words, then the engine's own text.
    var plain: String {
        let error = PlainError(kind: kind, detail: message)
        return "\(error.headline). \(error.text)\n\(error.detail)"
    }
}

extension ClankerdError {
    var kind: String {
        switch self {
        case .NotFound: "NotFound"
        case .Conflict: "Conflict"
        case .InvalidParameter: "InvalidParameter"
        case .Unavailable: "Unavailable"
        case .System: "System"
        }
    }
}
