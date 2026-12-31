import ClankerdFFI
import Foundation
import Testing

@testable import RogerRoger

@Suite struct TemplateTests {
    @Test func patternTakesTheNextFreeNumber() throws {
        #expect(try NamePattern.next("sandbox-{n}", taken: ["sandbox-1", "sandbox-2", "other"]) == "sandbox-3")
        #expect(try NamePattern.next("sandbox-{n}", taken: ["sandbox-2"]) == "sandbox-1")
    }

    @Test func fixedPatternThrowsTheTakenName() throws {
        #expect(try NamePattern.next("sandbox", taken: ["other"]) == "sandbox")
        let error = #expect(throws: NamePattern.Taken.self) { try NamePattern.next("sandbox", taken: ["sandbox"]) }
        #expect(error?.name == "sandbox")
    }

    @Test func resolutionCreatesWhatIsMissingBeforeTheMachine() {
        var home = Mount(kind: .volume, source: "clankerd-home", target: "/home")
        home.sizeText = "32G"
        let settings = TemplateNetwork(mode: .hostOnly, subnets: ["10.1.0.0/24"])
        let missing = PlannedCreation.missing(network: "team", settings: settings, mounts: [home], networks: ["default"], volumes: [])
        #expect(missing == [.network(name: "team", settings: settings), .volume(name: "clankerd-home", size: 32 << 30)])
        let existing = PlannedCreation.missing(
            network: "team", settings: settings, mounts: [home], networks: ["default", "team"], volumes: ["clankerd-home"])
        #expect(existing.isEmpty, "got \(existing)")
    }

    @Test func aFailureNamesWhatWasCreated() {
        let made: [PlannedCreation] = [.network(name: "team", settings: TemplateNetwork()), .volume(name: "home", size: 1)]
        let failure = PlannedCreation.failure(Failure(message: "name taken", kind: "Conflict"), creating: "the machine", after: made)
        #expect(failure.kind == "Conflict")
        for part in ["team", "home", "name taken"] { #expect(failure.message.contains(part), "got \(failure.message)") }
        let first = Failure(message: "boom")
        #expect(PlannedCreation.failure(first, creating: "volume", after: []).message == "boom")
    }

    @Test func storeKeepsTemplatesAndRejectsACorruptFile() throws {
        let url = FileManager.default.temporaryDirectory.appending(path: "templates-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: url) }
        let store = TemplateStore(url: url)
        let template = MachineTemplate(
            name: "box", pattern: "box-{n}", startAfterCreating: true, image: "debian", cmd: [], entrypoint: nil, env: [], user: nil, workdir: nil,
            tty: false, interactive: false, stopSignal: nil, cpus: 2, memory: nil, pull: "missing", network: "team",
            networkSettings: TemplateNetwork(mode: .bridged, bridgeInterface: "en0"),
            mounts: [TemplateMount(kind: .volume, source: "home", target: "/home", readOnly: false, keepsOwnership: false, size: 1 << 30)], sockets: [])
        try store.save(template)
        try store.rename("box", to: "crate")
        #expect(try store.duplicate("crate") == "crate copy")
        #expect(try store.duplicate("crate") == "crate copy 2")
        #expect(try store.template(named: "crate") == template.named("crate"))
        #expect(throws: Failure.self) { try store.rename("missing", to: "x") }
        #expect(throws: Failure.self) { try store.duplicate("missing") }

        try Data("[{\"name\": 3}]".utf8).write(to: url)
        #expect(throws: Failure.self) { try store.all() }
        var broken = try JSONEncoder().encode([template])
        broken = Data(String(decoding: broken, as: UTF8.self).replacingOccurrences(of: "\"bridged\"", with: "\"mesh\"").utf8)
        try broken.write(to: url)
        #expect(throws: Failure.self) { try store.all() }
    }

    private static let image = ImageDefaults(
        config: #"{"config":{"Entrypoint":["/init"],"Cmd":["sh"],"Env":["PATH=/bin","MODE=image"],"User":"agent","WorkingDir":"/srv"}}"#)!

    private static func machine(
        entrypoint: [String] = ["/init"], cmd: [String] = ["sh"], env: [String] = ["PATH=/bin", "MODE=image"], user: String = "agent",
        workingDir: String = "/srv", network: String? = nil, mounts: [MountRecord] = []
    ) -> MachineSummaryRecord {
        MachineSummaryRecord(
            id: "id", name: "box", created: 0, imageId: "sha256:1",
            config: ConfigRecord(
                image: "debian", entrypoint: entrypoint, cmd: cmd, env: env, user: user, workingDir: workingDir, tty: false, openStdin: false,
                stopSignal: ""),
            hostConfig: HostRecord(virtualNetwork: network, cpus: 2, memory: nil, mounts: mounts, socketBindings: [], pullPolicy: "missing"),
            state: StateRecord(status: "created", exitCode: 0, error: "", pid: nil, startedAt: nil, finishedAt: nil), networkStatus: nil)
    }

    @Test func savingKeepsOnlyWhatDiffersFromTheImage() throws {
        let plain = try MachineTemplate(saving: Self.machine(), as: "t", network: nil, volumes: [], image: Self.image)
        #expect(plain.env.isEmpty && plain.cmd.isEmpty && plain.entrypoint == nil && plain.user == nil && plain.workdir == nil)
        #expect(plain.network == NetworkPopUp.none)

        let changed = try MachineTemplate(
            saving: Self.machine(entrypoint: [], cmd: ["bash"], env: ["PATH=/bin", "MODE=mine", "X=1"], user: "root", workingDir: "/"), as: "t",
            network: nil, volumes: [], image: Self.image)
        #expect(changed.entrypoint == "" && changed.cmd == ["bash"] && changed.user == "root" && changed.workdir == "/")
        #expect(changed.env == ["MODE=mine", "X=1"])
    }

    @Test func anImageWithoutEntrypointStaysImageDefault() throws {
        let bare = try #require(ImageDefaults(config: #"{"config":{"Cmd":["sh"]}}"#))
        let template = try MachineTemplate(
            saving: Self.machine(entrypoint: [], user: "", workingDir: "/"), as: "t", network: nil, volumes: [], image: bare)
        #expect(template.entrypoint == nil && template.workdir == nil)
    }

    @Test func savingFailsWhenARecordIsMissing() {
        let attached = Self.machine(network: "net-1")
        #expect(throws: Failure.self) { try MachineTemplate(saving: attached, as: "t", network: nil, volumes: [], image: Self.image) }
        let mounted = Self.machine(mounts: [.volume(name: "home", target: "/home")])
        #expect(throws: Failure.self) { try MachineTemplate(saving: mounted, as: "t", network: nil, volumes: [], image: Self.image) }
    }
}
