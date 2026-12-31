import ClankerdFFI
import Foundation

enum AppSettings {
    static let refreshChoices: [TimeInterval] = [1, 2, 5, 10, 30, 60]

    private static let defaults = UserDefaults.standard

    static var refreshInterval: TimeInterval {
        get { (defaults.object(forKey: "refreshInterval") as? TimeInterval).flatMap { refreshChoices.contains($0) ? $0 : nil } ?? Constants.refreshInterval }
        set { if refreshChoices.contains(newValue) { defaults.set(newValue, forKey: "refreshInterval") } }
    }

    static var stateDir: String? {
        get { defaults.string(forKey: "stateDir") }
        set { defaults.set(newValue, forKey: "stateDir") }
    }

    static var cacheDir: String? {
        get { defaults.string(forKey: "cacheDir") }
        set { defaults.set(newValue, forKey: "cacheDir") }
    }

    static var runtimeDir: String? {
        get { defaults.string(forKey: "runtimeDir") }
        set { defaults.set(newValue, forKey: "runtimeDir") }
    }

    static var insecureRegistries: [String] {
        get { defaults.stringArray(forKey: "insecureRegistries") ?? [] }
        set { defaults.set(newValue, forKey: "insecureRegistries") }
    }

    static var engineOptions: ClankerdEngineOptions {
        ClankerdEngineOptions(
            stateDir: stateDir, cacheDir: cacheDir, runtimeDir: runtimeDir,
            insecureRegistries: insecureRegistries.isEmpty ? nil : insecureRegistries)
    }

    /// A folder field's value: `nil` when empty, else an absolute path with `~` expanded.
    static func folder(from text: String) throws -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return nil }
        let path = (trimmed as NSString).expandingTildeInPath
        guard path.hasPrefix("/") else { throw Failure(message: "Enter an absolute path, starting with / or ~.") }
        return path
    }

    static func restoreDefaults() {
        for key in ["refreshInterval", "stateDir", "cacheDir", "runtimeDir", "insecureRegistries"] { defaults.removeObject(forKey: key) }
    }
}
