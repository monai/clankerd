import Testing

@testable import RogerRoger

@Suite struct TemplateTests {
    @Test func patternTakesTheNextFreeNumber() throws {
        #expect(try NamePattern.next("sandbox-{n}", taken: ["sandbox-1", "sandbox-2", "other"]) == "sandbox-3")
        #expect(try NamePattern.next("sandbox-{n}", taken: ["sandbox-2"]) == "sandbox-1")
    }

    @Test func fixedPatternNamesTheTakenName() throws {
        #expect(try NamePattern.next("sandbox", taken: ["other"]) == "sandbox")
        let error = #expect(throws: NamePattern.Taken.self) { try NamePattern.next("sandbox", taken: ["sandbox"]) }
        #expect(error?.message.contains("“sandbox”") == true, "got \(String(describing: error?.message))")
    }

    @Test func resolutionCreatesWhatIsMissingBeforeTheMachine() {
        var home = Mount(kind: .volume, source: "clankerd-home", target: "/home")
        home.sizeText = "32G"
        let mounts = [home]
        let missing = PlannedCreation.missing(
            network: "team", settings: TemplateNetwork(), mounts: mounts, networks: ["default"], volumes: [])
        #expect(missing.map(\.summary) == ["create network team (shared, automatic)", "create volume clankerd-home 32 GiB"])
        let existing = PlannedCreation.missing(
            network: "team", settings: TemplateNetwork(), mounts: mounts, networks: ["default", "team"], volumes: ["clankerd-home"])
        #expect(existing.isEmpty, "got \(existing.map(\.summary))")
    }
}
