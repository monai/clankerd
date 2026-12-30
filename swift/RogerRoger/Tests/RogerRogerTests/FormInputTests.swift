import ClankerdFFI
import Testing

@testable import RogerRoger

@Suite struct FormInputTests {
    @Test(arguments: [
        (#"sleep 3600"#, ["sleep", "3600"]),
        (#"echo "a b" 'c d'"#, ["echo", "a b", "c d"]),
        (#"echo a\ b"#, ["echo", "a b"]),
        (#"echo "say \"hi\"" 'x\y'"#, ["echo", #"say "hi""#, #"x\y"#]),
        (#"echo "a\nb""#, ["echo", #"a\nb"#]),
        (#"echo """#, ["echo", ""]),
    ] as [(String, [String])])
    func splitsWords(input: String, expected: [String]) throws {
        #expect(try ShellWords.split(input) == expected, "input \(input)")
    }

    @Test(arguments: [#"echo "open"#, #"echo 'open"#, #"echo \"#])
    func rejectsUnterminatedInput(input: String) {
        #expect(throws: ShellWords.Problem.self) { try ShellWords.split(input) }
    }

    @Test func readOnlyAppliesToBindMountsOnly() {
        #expect(Mount(kind: .bind, source: "/a", target: "/b", readOnly: true).spec == "type=bind,source=/a,target=/b,readonly")
        #expect(Mount(kind: .volume, source: "v", target: "/b", readOnly: true).spec == "type=volume,source=v,target=/b")
    }

    @Test(arguments: [("", "/b"), ("/a", ""), ("/a,b", "/b"), ("/a", "/b,c")])
    func rejectsMountsThatCannotBeSent(source: String, target: String) {
        #expect(Mount(kind: .bind, source: source, target: target).problem != nil)
    }

    @Test func aPullDependsOnPolicyAndCache() {
        let catalog = MachineCreateCatalog(images: [image(references: ["docker.io/library/alpine:3.20"])], volumes: [], networks: [])
        #expect(!catalog.willPull(image: "alpine:3.20", policy: .missing))
        #expect(catalog.willPull(image: "alpine", policy: .missing))
        #expect(catalog.willPull(image: "my/alpine:3.20", policy: .missing))
        #expect(catalog.willPull(image: "alpine:3.20", policy: .always))
        #expect(!catalog.willPull(image: "debian:trixie", policy: .never))
    }

    private func image(references: [String]) -> OciImageRecord {
        OciImageRecord(
            id: "sha256:" + String(repeating: "a", count: 64), references: references, layers: [], config: "{}", size: 1, pulled: 0)
    }
}
