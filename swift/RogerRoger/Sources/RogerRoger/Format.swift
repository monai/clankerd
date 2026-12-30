import Foundation

enum Format {
    static func bytes(_ count: some BinaryInteger) -> String {
        let mib = 1024.0 * 1024
        let value = Double(count)
        if value >= 1024 * mib { return String(format: "%g GiB", (value / (1024 * mib) * 10).rounded() / 10) }
        return String(format: "%g MiB", (value / mib * 10).rounded() / 10)
    }

    static func shortID(_ id: String) -> String {
        String(id.split(separator: ":").last!.prefix(12))
    }
}
