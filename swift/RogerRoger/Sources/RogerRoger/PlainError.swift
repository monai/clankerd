import ClankerdFFI

enum ErrorKind: String {
    case notFound = "NotFound"
    case conflict = "Conflict"
    case invalidParameter = "InvalidParameter"
    case unavailable = "Unavailable"
    case system = "System"
}

/// A clankerd error in plain language; `detail` keeps the engine's own text.
struct PlainError: Error {
    let kind: ErrorKind?
    let headline: String
    let text: String
    let detail: String

    init(kind: String, detail: String) {
        self.detail = detail
        let errorKind = ErrorKind(rawValue: kind)
        self.kind = errorKind
        switch errorKind {
        case .notFound:
            (headline, text) = ("Not found", "It may have been removed. Reload, then try again.")
        case .conflict:
            (headline, text) = ("In the way", "It is in use or already exists. Resolve that, then try again.")
        case .invalidParameter:
            (headline, text) = ("Not accepted", "A value was rejected. Check it, then try again.")
        case .unavailable:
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
        } else if let error = error as? Failure {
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
        let kind: ErrorKind =
            switch self {
            case .NotFound: .notFound
            case .Conflict: .conflict
            case .InvalidParameter: .invalidParameter
            case .Unavailable: .unavailable
            case .System: .system
            }
        return kind.rawValue
    }
}
