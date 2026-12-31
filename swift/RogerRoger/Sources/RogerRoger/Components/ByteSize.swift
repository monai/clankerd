import Foundation

enum ByteSize {
    struct Failure: Error, CustomStringConvertible {
        let description: String
    }

    private static let pattern = try! NSRegularExpression(
        pattern: #"^([0-9]+(?:\.[0-9]+)?)\s*(?:([kmgt])(?:i?b)?|b)?$"#, options: .caseInsensitive)

    static func parse(_ text: String) throws -> UInt64 {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        if trimmed.isEmpty { throw Failure(description: "Enter a size.") }
        if trimmed.hasPrefix("-") { throw Failure(description: "A size can't be negative.") }
        let whole = NSRange(trimmed.startIndex..., in: trimmed)
        let notASize = Failure(description: "\"\(trimmed)\" isn't a size. Use a number with k, m, g or t, such as 8G.")
        guard let match = pattern.firstMatch(in: trimmed, range: whole),
            let numberRange = Range(match.range(at: 1), in: trimmed),
            let number = Decimal(string: String(trimmed[numberRange]), locale: Locale(identifier: "en_US_POSIX"))
        else { throw notASize }
        var multiplier = Decimal(1)
        if let unitRange = Range(match.range(at: 2), in: trimmed) {
            guard let power = ["k", "m", "g", "t"].firstIndex(of: trimmed[unitRange].lowercased()) else { throw notASize }
            for _ in 0...power { multiplier *= 1024 }
        }
        let bytes = number * multiplier
        if bytes != bytes.rounded(0) { throw Failure(description: "\"\(trimmed)\" isn't a whole number of bytes.") }
        if bytes > Decimal(UInt64.max) { throw Failure(description: "\"\(trimmed)\" is too large.") }
        return NSDecimalNumber(decimal: bytes).uint64Value
    }

    /// `bytes` in the largest unit that divides it evenly, as typed into a size field.
    static func text(_ bytes: UInt64) -> String {
        for (unit, power) in [("T", 40), ("G", 30), ("M", 20), ("K", 10)] where bytes >= 1 << power && bytes % (1 << power) == 0 {
            return "\(bytes >> UInt64(power))\(unit)"
        }
        return String(bytes)
    }

    static func describe(_ bytes: UInt64) -> String {
        let grouped = bytes.formatted(.number.locale(Locale(identifier: "en_US")))
        if bytes < 1024 * 1024 { return "\(grouped) bytes" }
        return "\(Format.bytes(bytes)) (\(grouped) bytes)"
    }
}

private extension Decimal {
    func rounded(_ scale: Int) -> Decimal {
        var source = self
        var result = Decimal()
        NSDecimalRound(&result, &source, scale, .plain)
        return result
    }
}
