import Foundation
import Testing

@testable import RogerRoger

/// A bundle's Helpers folder and an empty target folder, both real, under one temporary root.
private struct Sandbox {
    let root = URL(filePath: NSTemporaryDirectory()).appending(path: "rr-links-\(UUID().uuidString)")
    var helpers: String { root.appending(path: "Roger Roger's Dev.app/Contents/Helpers").path }
    var bin: String { root.appending(path: "usr/local/bin").path }
    var programs: [String] { ["vmctl-dev", "clankerd-mcp-dev"].map { "\(helpers)/\($0)" } }

    init() throws {
        try FileManager.default.createDirectory(atPath: helpers, withIntermediateDirectories: true)
        for program in programs { try Data("#!/bin/sh\n".utf8).write(to: URL(filePath: program)) }
    }

    func path(_ name: String) -> String { "\(bin)/\(name)" }

    func prepare(_ name: String, _ setup: (String) throws -> Void) throws {
        try FileManager.default.createDirectory(atPath: bin, withIntermediateDirectories: true)
        try setup(path(name))
    }

    func link(_ name: String, to destination: String) throws {
        try prepare(name) { try FileManager.default.createSymbolicLink(atPath: $0, withDestinationPath: destination) }
    }

    func states() throws -> [CommandLineLink.State] {
        try CommandLineLinks.read(directory: bin, programs: programs).map(\.state)
    }

    func remove() { try? FileManager.default.removeItem(at: root) }
}

@Suite struct CommandLineLinksTests {
    @Test func classifiesEachOfTheSixCases() throws {
        let box = try Sandbox()
        defer { box.remove() }
        let fm = FileManager.default
        try box.prepare("a-file") { try Data("keep".utf8).write(to: URL(filePath: $0)) }
        try box.prepare("a-folder") { try fm.createDirectory(atPath: $0, withIntermediateDirectories: false) }
        try box.link("ours", to: "\(box.helpers)/ours")
        try box.link("elsewhere", to: "/usr/bin/true")
        try box.link("to-folder", to: box.root.path)
        try box.link("broken", to: "/nonexistent/Roger Roger Dev.app/Contents/Helpers/vmctl-dev")
        let names = ["missing", "ours", "elsewhere", "to-folder", "broken", "a-file", "a-folder"]
        let states = try CommandLineLinks.read(directory: box.bin, programs: names.map { "\(box.helpers)/\($0)" }).map(\.state)
        #expect(
            states == [
                .missing, .ours, .working(to: "/usr/bin/true"), .working(to: box.root.path),
                .broken(to: "/nonexistent/Roger Roger Dev.app/Contents/Helpers/vmctl-dev"), .file, .folder,
            ], "got \(states)")
    }

    @Test func installsBothAndReplacesALinkToAFolderWithoutFollowingIt() throws {
        let box = try Sandbox()
        defer { box.remove() }
        let folder = "\(box.root.path)/precious"
        try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        try box.link("vmctl-dev", to: folder)
        let links = try CommandLineLinks.read(directory: box.bin, programs: box.programs)
        guard case .install(let write, let replacing) = CommandLineLinks.installPlan(links) else { Issue.record("not an install plan"); return }
        #expect(replacing.map(\.path) == [box.path("vmctl-dev")])
        try CommandLineLinks.create(write, directory: box.bin)
        #expect(try box.states() == [.ours, .ours])
        #expect(try FileManager.default.contentsOfDirectory(atPath: folder).isEmpty)
        #expect(try FileManager.default.contentsOfDirectory(atPath: box.bin).sorted() == ["clankerd-mcp-dev", "vmctl-dev"])
    }

    @Test func aTargetThatBecameAFileLeavesBothLinksAlone() throws {
        let box = try Sandbox()
        defer { box.remove() }
        let links = try CommandLineLinks.read(directory: box.bin, programs: box.programs)
        try box.prepare("clankerd-mcp-dev") { try Data("keep".utf8).write(to: URL(filePath: $0)) }
        #expect(throws: Failure.self) { try CommandLineLinks.create(links, directory: box.bin) }
        #expect(try box.states() == [.missing, .file])
    }

    @Test func aFailedSecondLinkPutsTheFirstBack() throws {
        let box = try Sandbox()
        defer { box.remove() }
        try box.link("vmctl-dev", to: "/usr/bin/true")
        let links = try CommandLineLinks.read(directory: box.bin, programs: box.programs)
        let unreachable = CommandLineLink(program: links[1].program, path: "\(box.root.path)/no-such-folder/clankerd-mcp-dev", state: .missing)
        #expect(throws: POSIXError.self) { try CommandLineLinks.create([links[0], unreachable], directory: box.bin) }
        #expect(try box.states() == [.working(to: "/usr/bin/true"), .missing])
    }

    @Test func createsTheFolderWhenItIsMissing() throws {
        let box = try Sandbox()
        defer { box.remove() }
        let links = try CommandLineLinks.read(directory: box.bin, programs: box.programs)
        #expect(CommandLineLinks.installPlan(links) == .install(write: links, replacing: []))
        try CommandLineLinks.create(links, directory: box.bin)
        #expect(try box.states() == [.ours, .ours])
    }

    @Test func installDecisionPerCase() throws {
        let box = try Sandbox()
        defer { box.remove() }
        func plan() throws -> CommandLineLinks.InstallPlan {
            CommandLineLinks.installPlan(try CommandLineLinks.read(directory: box.bin, programs: box.programs))
        }
        try box.link("vmctl-dev", to: box.programs[0])
        try box.link("clankerd-mcp-dev", to: box.programs[1])
        #expect(try plan() == .alreadyInstalled)

        try FileManager.default.removeItem(atPath: box.path("clankerd-mcp-dev"))
        guard case .install(let write, let replacing) = try plan() else { Issue.record("expected install"); return }
        #expect(write.map(\.path) == [box.path("clankerd-mcp-dev")], "our link is left alone")
        #expect(replacing.isEmpty)

        try FileManager.default.removeItem(atPath: box.path("vmctl-dev"))
        try box.link("vmctl-dev", to: "/usr/bin/true")
        guard case .install(let write, let replacing) = try plan() else { Issue.record("expected install"); return }
        #expect(write.count == 2 && replacing.map(\.path) == [box.path("vmctl-dev")], "a working foreign link asks first")

        try FileManager.default.removeItem(atPath: box.path("vmctl-dev"))
        try box.link("vmctl-dev", to: "/nonexistent/Old.app/Contents/Helpers/vmctl-dev")
        guard case .install(_, let replacing) = try plan() else { Issue.record("expected install"); return }
        #expect(replacing.isEmpty, "a broken link is replaced silently")

        try FileManager.default.removeItem(atPath: box.path("vmctl-dev"))
        try Data("keep".utf8).write(to: URL(filePath: box.path("vmctl-dev")))
        guard case .blocked(let blocked) = try plan() else { Issue.record("expected blocked"); return }
        #expect(blocked.map(\.path) == [box.path("vmctl-dev")], "a regular file blocks both")

        try FileManager.default.removeItem(atPath: box.path("vmctl-dev"))
        try FileManager.default.createDirectory(atPath: box.path("vmctl-dev"), withIntermediateDirectories: false)
        guard case .blocked = try plan() else { Issue.record("expected blocked"); return }
    }

    @Test func uninstallRemovesOnlyOurLinksAndBrokenOnesOfAnApp() throws {
        let box = try Sandbox()
        defer { box.remove() }
        try box.link("vmctl-dev", to: "/gone/Moved.app/Contents/Helpers/vmctl-dev")
        try Data("keep".utf8).write(to: URL(filePath: box.path("clankerd-mcp-dev")))
        try box.link("other", to: "/usr/bin/true")
        try box.link("stale", to: "/gone/elsewhere/vmctl-dev")
        let links = try CommandLineLinks.read(directory: box.bin, programs: box.programs + ["\(box.helpers)/other", "\(box.helpers)/stale"])
        let plan = CommandLineLinks.uninstallPlan(links)
        #expect(plan.remove.map(\.path) == [box.path("vmctl-dev")])
        #expect(plan.notLinks.map(\.path) == [box.path("clankerd-mcp-dev")])
        try CommandLineLinks.remove(plan.remove)
        let left = try FileManager.default.contentsOfDirectory(atPath: box.bin).sorted()
        #expect(left == ["clankerd-mcp-dev", "other", "stale"], "got \(left)")
        #expect(try String(contentsOfFile: box.path("clankerd-mcp-dev"), encoding: .utf8) == "keep")
    }
}
