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

struct Failure: Error {
    let message: String
}

struct MachineStatus {
    let word: String
    let tone: StatusTone
}

/// An observer's owner removes it when its screen ends.
@MainActor
protocol EngineStoreObserver: AnyObject {
    func storeDidChange(_ store: EngineStore)
    /// An automatic refresh failed. Reported once, until a refresh succeeds again.
    func store(_ store: EngineStore, didFailInBackground message: String)
}

extension EngineStoreObserver {
    func storeDidChange(_ store: EngineStore) {}
    func store(_ store: EngineStore, didFailInBackground message: String) {}
}

@MainActor
final class EngineStore {
    private(set) var page = SidebarPage.machines
    private(set) var rows: [PageRow] = []
    private(set) var machines: [MachineSummaryRecord] = []
    /// Every machine's inspect record: only inspect knows the workload state.
    private(set) var inspected: [String: MachineRecord] = [:]
    private(set) var pending: [String: String] = [:]

    private var observers: [EngineStoreObserver] = []
    private var engine: ClankerdEngine?
    private var refreshTask: Task<String?, Never>?
    private var refreshAgain = false
    private var failureReported = false

    var runningCount: Int {
        machines.filter { $0.state.status == "running" }.count
    }

    func addObserver(_ observer: EngineStoreObserver) {
        observers.append(observer)
    }

    func removeObserver(_ observer: EngineStoreObserver) {
        observers.removeAll { $0 === observer }
    }

    func start() {
        Task {
            while true {
                try? await Task.sleep(for: .seconds(Constants.refreshInterval))
                await refreshInBackground()
            }
        }
        Task { await refreshInBackground() }
    }

    func show(_ page: SidebarPage) {
        self.page = page
        rows = []
        notify()
        Task { await refreshInBackground() }
    }

    /// Running machines whose workload has exited.
    var workloadExited: Set<String> {
        Set(inspected.values.filter { $0.summary.state.status == "running" && $0.workload.isExited }.map(\.summary.name))
    }

    func machines(named names: [String]) -> [MachineSummaryRecord] {
        machines.filter { names.contains($0.name) }
    }

    func status(ofMachineNamed name: String) -> MachineStatus? {
        guard let machine = machines.first(where: { $0.name == name }) else { return nil }
        if let word = pending[name] { return MachineStatus(word: word, tone: .pending) }
        if workloadExited.contains(name) { return MachineStatus(word: StatusWord.workloadExited, tone: .running) }
        let tone: StatusTone =
            switch machine.state.status {
            case "running": .running
            case "dead": .failed
            default: .stopped
            }
        return MachineStatus(word: StatusWord.word(for: machine.state), tone: tone)
    }

    /// Reloads now and returns the failure, for the user action that asked.
    func refresh() async -> String? {
        let failure = await load()
        if failure != nil { failureReported = true }
        return failure
    }

    func refreshInBackground() async {
        guard let failure = await load() else { return }
        reportInBackground(failure)
    }

    func run(_ word: String?, on names: [String], _ call: @escaping @Sendable (ClankerdEngine) throws -> [ClankerdFFI.Operation]) async -> [String] {
        let owned = word == nil ? [] : names
        if let word { owned.forEach { pending[$0] = word } }
        notify()
        var failures: [String]
        do {
            let operations = try await perform(call)
            failures = operations.compactMap { operation in
                guard let error = operation.error else { return nil }
                return operation.target.map { "\($0): \(error.message)" } ?? error.message
            }
        } catch {
            failures = [describe(error)]
        }
        owned.forEach { pending[$0] = nil }
        await refreshInBackground()
        notify()
        return failures
    }

    /// Runs `call` on the engine. It doesn't refresh: callers that change state do.
    func perform<T: Sendable>(_ call: @escaping @Sendable (ClankerdEngine) throws -> T) async throws -> T {
        let engine = try await openEngine()
        return try await Task.detached { try call(engine) }.value
    }

    /// Creates the machine and returns its name. An unexpected reply is a failure, not a crash.
    func createMachine(_ args: MachineCreateArgs) async -> Result<String, Failure> {
        let result: Result<String, Failure>
        do {
            let operations = try await perform { try $0.machineCreate(args: args) }
            if let error = operations.first?.error {
                result = .failure(Failure(message: error.message))
            } else if operations.count == 1, let name = operations[0].target {
                result = .success(name)
            } else {
                result = .failure(Failure(message: "The engine's reply to create was not one machine: \(operations.count) results."))
            }
        } catch {
            result = .failure(Failure(message: describe(error)))
        }
        await refreshInBackground()
        return result
    }

    private func notify() {
        observers.forEach { $0.storeDidChange(self) }
    }

    private func reportInBackground(_ message: String) {
        guard !failureReported else { return }
        failureReported = true
        observers.forEach { $0.store(self, didFailInBackground: message) }
    }

    private func load() async -> String? {
        if let refreshTask {
            refreshAgain = true
            return await refreshTask.value
        }
        let task = Task {
            var failure: String?
            repeat {
                refreshAgain = false
                failure = await loadOnce()
            } while refreshAgain
            refreshTask = nil
            return failure
        }
        refreshTask = task
        return await task.value
    }

    private func loadOnce() async -> String? {
        let page = page
        do {
            let engine = try await openEngine()
            let (machines, inspected, rows) = try await Task.detached {
                try engine.refresh()
                let machines = try engine.machineLs(args: MachineLsArgs(all: true))
                let names = machines.map(\.name)
                let records = names.isEmpty ? [] : try engine.machineInspect(args: MachineInspectArgs(machines: names)).records
                return (machines, records, try page.rows(engine: engine))
            }.value
            if page != self.page {
                refreshAgain = true
                return nil
            }
            self.machines = machines
            self.inspected = Dictionary(uniqueKeysWithValues: inspected.map { ($0.summary.name, $0) })
            self.rows = rows
            failureReported = false
            notify()
            return nil
        } catch {
            return describe(error)
        }
    }

    private func openEngine() async throws -> ClankerdEngine {
        if let engine { return engine }
        let opened = try await Task.detached {
            try engineOpen(options: ClankerdEngineOptions(stateDir: nil, cacheDir: nil, runtimeDir: nil, insecureRegistries: nil))
        }.value
        if let engine { return engine }
        engine = opened
        Task { await follow(opened) }
        return opened
    }

    private func follow(_ engine: ClankerdEngine) async {
        do {
            let events = try await Task.detached { try engine.events().stream() }.value
            for try await _ in events { await refreshInBackground() }
        } catch {
            reportInBackground(describe(error))
        }
    }

    func describe(_ error: Error) -> String {
        (error as? ClankerdError)?.message ?? error.localizedDescription
    }
}

extension Optional where Wrapped == WorkloadRecord {
    var isExited: Bool {
        if case .exited = self { true } else { false }
    }
}
