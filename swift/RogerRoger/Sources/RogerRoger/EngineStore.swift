import ClankerdFFI
import Foundation

extension ClankerdError {
    var message: String {
        switch self {
        case .NotFound(let message), .Conflict(let message), .InvalidParameter(let message),
            .Unavailable(let message), .System(let message):
            message
        }
    }
}

/// The app's view of clankerd: one engine, the current page's rows, and the machines whose call is in flight.
@MainActor
final class EngineStore {
    private(set) var page = SidebarPage.machines
    private(set) var rows: [[String: String]] = []
    private(set) var machines: [MachineSummaryRecord] = []
    private(set) var pending: [String: String] = [:]
    var onChange: () -> Void = {}
    var onError: (String) -> Void = { _ in }

    private var engine: ClankerdEngine?
    private var refreshTask: Task<Void, Never>?
    private var refreshAgain = false

    func start() {
        Task {
            await refresh()
            guard let engine else { return }
            Task {
                while true {
                    try? await Task.sleep(for: .seconds(Constants.refreshInterval))
                    await refresh()
                }
            }
            do {
                let events = try await Task.detached { try engine.events().stream() }.value
                for try await _ in events { await refresh() }
            } catch {
                onError(describe(error))
            }
        }
    }

    func show(_ page: SidebarPage) {
        self.page = page
        rows = []
        onChange()
        Task { await refresh() }
    }

    func machines(named names: [String]) -> [MachineSummaryRecord] {
        machines.filter { names.contains($0.name) }
    }

    func refresh() async {
        if let refreshTask {
            refreshAgain = true
            return await refreshTask.value
        }
        let task = Task {
            repeat {
                refreshAgain = false
                await load()
            } while refreshAgain
        }
        refreshTask = task
        await task.value
        refreshTask = nil
    }

    /// Runs `call` off the main thread, showing `word` in the machines' rows meanwhile, then reloads.
    func run(_ word: String?, on names: [String], _ call: @escaping @Sendable (ClankerdEngine) throws -> [ClankerdFFI.Operation]) {
        if let word { names.forEach { pending[$0] = word } }
        onChange()
        Task {
            var failure: String?
            do {
                let engine = try await openEngine()
                let operations = try await Task.detached { try call(engine) }.value
                let messages = operations.compactMap { $0.error?.message }
                failure = messages.isEmpty ? nil : messages.joined(separator: "\n")
            } catch {
                failure = describe(error)
            }
            names.forEach { pending[$0] = nil }
            await refresh()
            if let failure { onError(failure) }
        }
    }

    private func load() async {
        let page = page
        do {
            let engine = try await openEngine()
            let (machines, rows) = try await Task.detached {
                try engine.refresh()
                return (try engine.machineLs(args: MachineLsArgs(all: true)), try page.rows(engine: engine))
            }.value
            if page != self.page {
                refreshAgain = true
                return
            }
            self.machines = machines
            self.rows = rows
            onChange()
        } catch {
            onError(describe(error))
        }
    }

    private func openEngine() async throws -> ClankerdEngine {
        if let engine { return engine }
        let opened = try await Task.detached {
            try engineOpen(options: ClankerdEngineOptions(stateDir: nil, cacheDir: nil, runtimeDir: nil, insecureRegistries: nil))
        }.value
        engine = opened
        return opened
    }

    private func describe(_ error: Error) -> String {
        (error as? ClankerdError)?.message ?? error.localizedDescription
    }
}
