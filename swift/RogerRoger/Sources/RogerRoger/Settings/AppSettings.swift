import ClankerdFFI
import Foundation

/// The app's own overrides. Unset values leave the engine's environment and channel defaults.
enum AppSettings {
    static let refreshChoices: [TimeInterval] = [1, 2, 5, 10, 30, 60]

    private static let defaults = UserDefaults.standard

    static var refreshInterval: TimeInterval {
        get { defaults.object(forKey: "refreshInterval") as? TimeInterval ?? Constants.refreshInterval }
        set { defaults.set(newValue, forKey: "refreshInterval") }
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

    static func restoreDefaults() {
        for key in ["refreshInterval", "stateDir", "cacheDir", "runtimeDir", "insecureRegistries"] { defaults.removeObject(forKey: key) }
    }
}
