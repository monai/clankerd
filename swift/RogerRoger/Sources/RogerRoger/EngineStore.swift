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
    var kind = ""
}

struct Problem {
    let target: String?
    let error: PlainError
}

struct Outcome {
    let target: String?
    let error: PlainError?
}

extension Array where Element == Outcome {
    var failures: [Problem] {
        compactMap { outcome in outcome.error.map { Problem(target: outcome.target, error: $0) } }
    }
}

struct CommandHandle: Sendable {
    let chunks: AsyncThrowingStream<OutputChunk, any Error>
    let interrupt: (@Sendable () throws -> Void)?
    let cancel: @Sendable () -> Void
}

struct StartedMachine {
    let name: String
    let startFailure: PlainError?
}

extension MachineSummaryRecord {
    var isRunning: Bool { state.status == "running" }

    var volumeNames: [String] {
        hostConfig.mounts.compactMap { if case .volume(let volume, _) = $0 { volume } else { nil } }
    }

    func uses(volume name: String) -> Bool {
        volumeNames.contains(name)
    }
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
    func store(_ store: EngineStore, didFailInBackground error: PlainError)
}

extension EngineStoreObserver {
    func storeDidChange(_ store: EngineStore) {}
    func store(_ store: EngineStore, didFailInBackground error: PlainError) {}
}

@MainActor
final class EngineStore {
    private(set) var page = SidebarPage.machines
    private(set) var rows: [PageRow] = []
    private(set) var machines: [MachineSummaryRecord] = []
    /// The running machines' inspect records: only inspect knows the workload state.
    private(set) var inspected: [String: MachineRecord] = [:] {
        didSet {
            workloadExited = Set(inspected.values.filter { $0.summary.isRunning && $0.workload.isExited }.map(\.summary.name))
        }
    }
    private(set) var workloadExited: Set<String> = []
    private(set) var pending: [String: String] = [:]
    private(set) var resources = ResourceRecords()
    let templates = TemplateStore()
    /// The rows are the current page's, loaded after it was shown.
    private(set) var isLoaded = false
    /// A volume, network or image removal is running.
    private(set) var isRemoving = false
    /// A refresh has been running for a while, as when another process holds the image cache.
    private(set) var isLoadingSlowly = false
    private(set) var helper: HelperStatusRecord?
    private(set) var helperFailure: PlainError?
    /// An admin prompt for the helper is open.
    private(set) var isHelperBusy = false

    private static let slowLoadDelay = 1.5
    private var observers: [EngineStoreObserver] = []
    private var engine: ClankerdEngine?
    private var refreshTask: Task<PlainError?, Never>?
    private var refreshAgain = false
    private var failureReported = false
    private var timer: Task<Void, Never>?
    private var follower: Task<Void, Never>?
    private var generation = 0

    var runningCount: Int {
        machines.filter(\.isRunning).count
    }

    func addObserver(_ observer: EngineStoreObserver) {
        observers.append(observer)
    }

    var libkrunMissing: Bool {
        !FileManager.default.fileExists(atPath: "/opt/homebrew/opt/libkrun")
    }

    func setHelperBusy(_ busy: Bool) {
        isHelperBusy = busy
        notify()
    }

    func removeObserver(_ observer: EngineStoreObserver) {
        observers.removeAll { $0 === observer }
    }

    func start() {
        scheduleRefreshes()
        Task { await refreshInBackground() }
    }

    func scheduleRefreshes() {
        timer?.cancel()
        timer = Task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(AppSettings.refreshInterval))
                if !Task.isCancelled { await refreshInBackground() }
            }
        }
    }

    func reopenEngine() {
        generation += 1
        follower?.cancel()
        follower = nil
        engine = nil
        helper = nil
        helperFailure = nil
        machines = []
        inspected = [:]
        rows = []
        resources = ResourceRecords()
        isLoaded = false
        notify()
        Task { await refreshInBackground() }
    }

    func show(_ page: SidebarPage) {
        self.page = page
        rows = []
        resources = ResourceRecords()
        isLoaded = false
        notify()
        Task { await refreshInBackground() }
    }

    func machines(named names: [String]) -> [MachineSummaryRecord] {
        machines.filter { names.contains($0.name) }
    }

    func isRunning(machineNamed name: String) -> Bool {
        machines.first { $0.name == name }?.isRunning ?? false
    }

    func network(named name: String) -> VirtualNetworkRecord? {
        resources.networks.first { $0.name == name }
    }

    func volume(named name: String) -> VolumeRecord? {
        resources.volumes.first { $0.name == name }
    }

    func image(withID id: String) -> OciImageRecord? {
        resources.images.first { $0.id == id }
    }

    func machineNames(using network: VirtualNetworkRecord) -> [String] {
        machines.filter { $0.hostConfig.virtualNetwork == network.id }.map(\.name)
    }

    func machineNames(usingImages ids: Set<String>) -> [String] {
        machines.filter { ids.contains($0.imageId) }.map(\.name)
    }

    func machineNames(using volume: VolumeRecord) -> [String] {
        machines.filter { $0.uses(volume: volume.name) }.map(\.name)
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
    func refresh() async -> PlainError? {
        let failure = await load()
        if failure != nil { failureReported = true }
        return failure
    }

    func refreshInBackground() async {
        guard let failure = await load() else { return }
        reportInBackground(failure)
    }

    func run(_ word: String?, on names: [String], _ call: @escaping @Sendable (ClankerdEngine) throws -> [ClankerdFFI.Operation]) async -> [Outcome] {
        let owned = word == nil ? [] : names
        if let word { owned.forEach { pending[$0] = word } }
        notify()
        let outcomes: [Outcome]
        do {
            outcomes = try await perform(call).map { operation in
                Outcome(target: operation.target, error: operation.error.map { PlainError(kind: $0.kind, detail: $0.message) })
            }
        } catch {
            outcomes = [Outcome(target: nil, error: PlainError(error))]
        }
        await refreshInBackground()
        owned.forEach { pending[$0] = nil }
        notify()
        return outcomes
    }

    private func removing<T>(_ body: () async throws -> T) async rethrows -> T {
        isRemoving = true
        defer {
            isRemoving = false
            notify()
        }
        return try await body()
    }

    func remove(_ resource: DeletableResource, names: [String]) async -> [Problem] {
        await removing { await run(nil, on: []) { try resource.remove(names, with: $0) }.failures }
    }

    func removeMachines(_ names: [String], force: Bool) async -> [Outcome] {
        await run(StatusWord.removing, on: names) { try $0.machineRm(args: MachineRmArgs(force: force, machines: names)) }
    }

    func remove(_ removal: ImageRemoval, force: Bool) async throws -> ImageRemovalOutcome {
        try await removing { try await removeImages(removal, force: force) }
    }

    private func removeImages(_ removal: ImageRemoval, force: Bool) async throws -> ImageRemovalOutcome {
        let operations = try await perform { try $0.imageRm(args: ImageRmArgs(force: force, images: removal.arguments)) }
        await refreshInBackground()
        var outcome = ImageRemovalOutcome()
        for operation in operations {
            guard let error = operation.error else { continue }
            if !force, error.kind == ErrorKind.conflict.rawValue, let target = operation.target, removal.imageIDs.contains(target) {
                outcome.refused.append(target)
            } else {
                outcome.failures.append(Problem(target: operation.target, error: PlainError(kind: error.kind, detail: error.message)))
            }
        }
        return outcome
    }

    /// Runs `call` on the engine. It doesn't refresh: callers that change state do.
    func perform<T: Sendable>(_ call: @escaping @Sendable (ClankerdEngine) throws -> T) async throws -> T {
        guard let engine = try await openEngine() else { throw Failure(message: "The engine was reopened. Try again.") }
        return try await Task.detached { try call(engine) }.value
    }

    /// Creates the machine and returns its name. An unexpected reply is a failure, not a crash.
    func createMachine(_ args: MachineCreateArgs) async -> Result<String, Failure> {
        await singleMachine { try $0.machineCreate(args: args) }
    }

    /// Creates the template's missing network and volumes, then the machine, and starts it when asked. A failure names what was already created.
    func createMachine(_ args: MachineCreateArgs, after creations: [PlannedCreation], start: Bool) async -> Result<StartedMachine, Failure> {
        var made: [PlannedCreation] = []
        for creation in creations {
            let result: Result<Void, Failure> =
                switch creation {
                case .network(let name, let settings): await operate { try $0.networkCreate(args: settings.createArgs(named: name)) }
                case .volume(let name, let size): await operate { try $0.volumeCreate(args: VolumeCreateArgs(size: size, name: name)) }
                }
            if case .failure(let failure) = result { return .failure(PlannedCreation.failure(failure, creating: creation.label, after: made)) }
            made.append(creation)
        }
        let result = start ? await runDetached(args) : await createMachine(args).map { StartedMachine(name: $0, startFailure: nil) }
        return result.mapError { PlannedCreation.failure($0, creating: "the machine", after: made) }
    }

    /// Changes the template file, refreshes, and returns what `change` returns.
    func changeTemplates<T>(_ change: (TemplateStore) throws -> T) async -> Result<T, Failure> {
        let result = Result { try change(templates) }.mapError { failure($0) }
        await refreshInBackground()
        return result
    }

    /// Reads machine `name`, its network, volumes and image as a template keeps them.
    func template(savingMachineNamed name: String, as templateName: String) async throws -> MachineTemplate {
        try await perform { engine in
            guard let machine = try engine.machineInspect(args: MachineInspectArgs(machines: [name])).records.first?.summary else {
                throw Failure(message: "There is no machine named “\(name)”.", kind: ErrorKind.notFound.rawValue)
            }
            let network = try machine.hostConfig.virtualNetwork.flatMap { id in
                try engine.networkLs(args: NetworkLsArgs()).first { $0.id == id }.flatMap {
                    try engine.networkInspect(args: NetworkInspectArgs(names: [$0.name])).records.first
                }
            }
            let names = machine.volumeNames
            let volumes = names.isEmpty ? [] : try engine.volumeInspect(args: VolumeInspectArgs(names: names)).records
            guard let image = try engine.imageLs(args: ImageLsArgs(noTrunc: true)).first(where: { $0.id == machine.imageId }).flatMap({ ImageDefaults(config: $0.config) })
            else { throw Failure(message: "The image of “\(name)” is no longer cached, so its defaults can't be told from the machine's own settings. Pull it, then try again.") }
            return try MachineTemplate(saving: machine, as: templateName, network: network, volumes: volumes, image: image)
        }
    }

    func runDetached(_ args: MachineCreateArgs) async -> Result<StartedMachine, Failure> {
        switch await createMachine(args) {
        case .failure(let failure): return .failure(failure)
        case .success(let name):
            let outcomes = await run(StatusWord.starting, on: [name]) { try $0.machineStart(args: MachineStartArgs(machines: [name])) }
            return .success(StartedMachine(name: name, startFailure: outcomes.failures.first?.error))
        }
    }

    func runForeground(_ args: MachineRunArgs) async -> Result<CommandHandle, Failure> {
        do {
            let stream = try await perform { engine in
                guard case .foreground(let stream) = try engine.machineRun(args: args) else {
                    throw Failure(message: "The engine's reply to a foreground run was not an output stream.")
                }
                return stream
            }
            return .success(CommandHandle(chunks: stream.chunks(), interrupt: { try stream.interrupt() }, cancel: { stream.cancel() }))
        } catch {
            return .failure(failure(error))
        }
    }

    func exec(_ args: MachineExecArgs) async -> Result<CommandHandle, Failure> {
        do {
            let stream = try await perform { try $0.machineExec(args: args) }
            return .success(CommandHandle(chunks: stream.chunks(), interrupt: nil, cancel: { stream.cancel() }))
        } catch {
            return .failure(failure(error))
        }
    }

    /// Runs a command that answers with one outcome per target, and returns the first failure.
    func operate(_ call: @escaping @Sendable (ClankerdEngine) throws -> [ClankerdFFI.Operation]) async -> Result<Void, Failure> {
        let result: Result<Void, Failure>
        do {
            if let error = try await perform(call).first?.error {
                result = .failure(Failure(message: error.message, kind: error.kind))
            } else {
                result = .success(())
            }
        } catch {
            result = .failure(failure(error))
        }
        await refreshInBackground()
        return result
    }

    /// Replaces the machine's root disk with `image`'s, pulling it first when asked.
    func reimage(machine: String, image: String, pull: Bool) async -> Result<Void, Failure> {
        if pull {
            do {
                _ = try await perform { try $0.imagePull(args: ImagePullArgs(image: image)) }
            } catch {
                return .failure(failure(error))
            }
        }
        return await operate { try $0.machineReimage(args: MachineReimageArgs(machine: machine, image: image)) }
    }

    private func singleMachine(_ call: @escaping @Sendable (ClankerdEngine) throws -> [ClankerdFFI.Operation]) async -> Result<String, Failure> {
        let result: Result<String, Failure>
        do {
            let operations = try await perform(call)
            if let error = operations.first?.error {
                result = .failure(Failure(message: error.message, kind: error.kind))
            } else if operations.count == 1, let name = try await machineName(of: operations[0]) {
                result = .success(name)
            } else {
                result = .failure(Failure(message: "The engine's reply was not one machine: \(operations.count) results."))
            }
        } catch {
            result = .failure(failure(error))
        }
        await refreshInBackground()
        return result
    }

    private func notify() {
        observers.forEach { $0.storeDidChange(self) }
    }

    private func reportInBackground(_ error: PlainError) {
        guard !failureReported else { return }
        failureReported = true
        observers.forEach { $0.store(self, didFailInBackground: error) }
    }

    private func load() async -> PlainError? {
        if let refreshTask {
            refreshAgain = true
            return await refreshTask.value
        }
        let task = Task {
            var failure: PlainError?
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

    private func loadOnce() async -> PlainError? {
        let page = page
        let generation = generation
        let slow = Task {
            try await Task.sleep(for: .seconds(Self.slowLoadDelay))
            try Task.checkCancellation()
            isLoadingSlowly = true
            notify()
        }
        defer {
            slow.cancel()
            if isLoadingSlowly {
                isLoadingSlowly = false
                notify()
            }
        }
        do {
            guard let engine = try await openEngine(), generation == self.generation else { return nil }
            await loadHelper(with: engine, generation: generation)
            let templates = templates
            let loaded = try await Task.detached {
                try engine.refresh()
                let machines = try engine.machineLs(args: MachineLsArgs(all: true))
                let running = machines.filter(\.isRunning).map(\.name)
                let rows = page == .templates ? try templates.rows() : try page.rows(engine: engine)
                return LoadedPage(machines: machines, inspected: try inspectMachines(running, with: engine), rows: rows, resources: try ResourceRecords(page: page, engine: engine))
            }.value
            guard generation == self.generation else { return nil }
            if page != self.page {
                refreshAgain = true
                return nil
            }
            machines = loaded.machines
            inspected = Dictionary(uniqueKeysWithValues: loaded.inspected.map { ($0.summary.name, $0) })
            rows = loaded.rows
            resources = loaded.resources
            isLoaded = true
            failureReported = false
            notify()
            return nil
        } catch {
            return PlainError(error)
        }
    }

    func pullImage(_ reference: String) async -> Result<OciImageRecord, Failure> {
        let result: Result<OciImageRecord, Failure>
        do {
            result = .success(try await perform { try $0.imagePull(args: ImagePullArgs(image: reference)) })
        } catch {
            result = .failure(failure(error))
        }
        await refreshInBackground()
        return result
    }

    /// Inspects `name`; `nil` when it no longer exists.
    func inspect(_ name: String) async throws -> MachineRecord? {
        try await perform { try inspectMachines([name], with: $0).first }
    }

    /// A failing helper status shows in the helper notice and never stops the page from loading.
    private func loadHelper(with engine: ClankerdEngine, generation: Int) async {
        let result = await Task.detached { Result { try engine.helperStatus(args: HelperStatusArgs()) } }.value
        guard generation == self.generation else { return }
        switch result {
        case .success(let record): (helper, helperFailure) = (record, nil)
        case .failure(let error): (helper, helperFailure) = (nil, PlainError(error))
        }
        notify()
    }

    /// `nil` when the engine was reopened while this one was opening.
    private func openEngine() async throws -> ClankerdEngine? {
        if let engine { return engine }
        let generation = generation
        let opened = try await Task.detached {
            try engineOpen(options: AppSettings.engineOptions)
        }.value
        guard generation == self.generation else { return nil }
        if let engine { return engine }
        engine = opened
        follower = Task { await follow(opened) }
        return opened
    }

    private func follow(_ engine: ClankerdEngine) async {
        do {
            let events = try await Task.detached { try engine.events().stream() }.value
            for try await _ in events { await refreshInBackground() }
        } catch {
            reportInBackground(PlainError(error))
        }
    }

    private func machineName(of operation: ClankerdFFI.Operation) async throws -> String? {
        if let name = operation.target { return name }
        guard let id = operation.id else { return nil }
        return try await inspect(id)?.summary.name
    }

    private func failure(_ error: Error) -> Failure {
        switch error {
        case let error as ClankerdError: Failure(message: error.message, kind: error.kind)
        case let error as Failure: error
        default: Failure(message: error.localizedDescription)
        }
    }

    func describe(_ error: Error) -> String {
        failure(error).message
    }
}

/// The current page's records, which its inspector shows in more detail than its rows.
struct ResourceRecords: Sendable {
    var networks: [VirtualNetworkRecord] = []
    var volumes: [VolumeRecord] = []
    var images: [OciImageRecord] = []

    init() {}

    init(page: SidebarPage, engine: ClankerdEngine) throws {
        switch page {
        case .networks: networks = try engine.networkLs(args: NetworkLsArgs())
        case .volumes: volumes = try engine.volumeLs(args: VolumeLsArgs())
        case .images: images = try engine.imageLs(args: ImageLsArgs(noTrunc: false))
        case .machines, .running, .templates: break
        }
    }
}

extension OciImageRecord {
    /// The engine stores the typed `alpine:3.20` as `docker.io/library/alpine:3.20`.
    func reference(typedAs typed: String) -> String? {
        references.first { $0 == typed || $0.hasSuffix("/\(typed)") } ?? references.first { $0.hasSuffix("/\(typed):latest") }
    }
}

extension Optional where Wrapped == WorkloadRecord {
    var isExited: Bool {
        if case .exited = self { true } else { false }
    }
}

/// A machine that is gone, as when removed since the listing, is left out; any other failure propagates.
private func inspectMachines(_ names: [String], with engine: ClankerdEngine) throws -> [MachineRecord] {
    if names.isEmpty { return [] }
    do {
        let inspection = try engine.machineInspect(args: MachineInspectArgs(machines: names))
        if let other = inspection.diagnostics.first(where: { $0.kind != ErrorKind.notFound.rawValue }) {
            throw PlainError(kind: other.kind, detail: other.message)
        }
        return inspection.records
    } catch ClankerdError.NotFound {
        return []
    }
}

private struct LoadedPage: Sendable {
    let machines: [MachineSummaryRecord]
    let inspected: [MachineRecord]
    let rows: [PageRow]
    let resources: ResourceRecords
}
