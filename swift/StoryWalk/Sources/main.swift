import AppKit
import ApplicationServices
import Foundation

let usage = """
usage: storywalk run [--root DIR] [--out DIR] [--app BUNDLE.app] [--superuser] [--real] story.json...
       storywalk op '<json op>' [--app-id BUNDLE_ID | --pid N]
       storywalk dump [--app-id BUNDLE_ID | --pid N] [id]
--real runs the steps marked "requires": "real" against the real hypervisor, not the fake guest.
Stories with "superuser": true run only with --superuser, and only those then.
Needs STORYWALK_ADMIN_PASSWORD (user STORYWALK_ADMIN_USER, default the current user) for admin prompts and the helper setup.
"""

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

var arguments = Array(CommandLine.arguments.dropFirst())
guard let command = arguments.first else { fail(usage) }
arguments.removeFirst()

func option(_ name: String) -> String? {
    guard let index = arguments.firstIndex(of: name), index + 1 < arguments.count else { return nil }
    let value = arguments[index + 1]
    arguments.removeSubrange(index...index + 1)
    return value
}

func flag(_ name: String) -> Bool {
    guard let index = arguments.firstIndex(of: name) else { return false }
    arguments.remove(at: index)
    return true
}

guard AXIsProcessTrusted() else { fail("the terminal running storywalk is not trusted for Accessibility: allow it in System Settings > Privacy & Security > Accessibility, then run again") }

func target() -> Context {
    let ctx = Context()
    if let pid = option("--pid").flatMap({ pid_t($0) }) { ctx.pid = pid } else if let id = option("--app-id") { ctx.pid = Apps.pid(id) }
    return ctx
}

switch command {
case "op":
    let ctx = target()
    guard let text = arguments.first, let op = try JSONSerialization.jsonObject(with: Data(text.utf8)) as? JSON else { fail(usage) }
    do { try Ops.run(op, ctx) } catch { fail("FAIL: \(error)") }
case "dump":
    let ctx = target()
    let id = arguments.first
    guard let pid = ctx.pid else { fail("no app: pass --app-id or --pid") }
    let app = Apps.element(pid: pid)
    var root = app
    if let id {
        guard let found = Finder(root: app).first(Query(["id": id])) else { fail("no element with id \(id)") }
        root = found
    }
    root.walk { element, depth in
        print(String(repeating: " ", count: depth) + element.role, "id=\(element.id)", element.enabled ? "" : "disabled", element.selected ? "selected" : "", "frame=\(element.frame.map { "\($0)" } ?? "-")", element.texts.map { "\"\($0)\"" }.joined(separator: " "))
        return true
    }
case "run":
    let root = option("--root") ?? "/tmp/storywalk-run"
    let out = option("--out") ?? "/tmp/storywalk-evidence"
    let app = option("--app") ?? NSHomeDirectory() + "/work/clankerd/build/app-dev/Roger Roger Dev.app"
    let superuser = flag("--superuser")
    let real = flag("--real")
    try FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)
    var interrupts: [DispatchSourceSignal] = []
    for number in [SIGINT, SIGTERM] {
        signal(number, SIG_IGN)
        let source = DispatchSource.makeSignalSource(signal: number, queue: .global())
        source.setEventHandler {
            say("interrupted: stopping lock holders, the app and the machines of this walk…")
            Walk.current?.interrupted()
            exit(130)
        }
        source.resume()
        interrupts.append(source)
    }
    let started = Date()
    var results: [StoryResult] = []
    for file in arguments {
        let walk: Walk
        do { walk = try Walk(file: file, root: root, appPath: app, outDir: out, real: real) } catch { fail("\(file): \(error)") }
        if walk.superuser != superuser || (real && !walk.hasRealSteps) { continue }
        let result = walk.run()
        results.append(result)
        let failed = result.steps.filter { $0.verdict == "FAIL" }
        print("\(failed.isEmpty ? "PASS" : "FAIL") \(result.name) \(Int(result.seconds)) s")
        for step in failed { print("  \(step.id): \(step.reason)") }
    }
    var summary = "storywalk summary, \(Date().formatted(.iso8601)) (UTC); app \(app)\n"
    var totals = ["PASS": 0, "FAIL": 0, "NOT PROVABLE": 0]
    for story in results {
        summary += String(format: "\n%@  %.1f s\n", story.name, story.seconds)
        for step in story.steps {
            totals[step.verdict, default: 0] += 1
            summary += String(format: "  %-14@ %@  %@%@  (%.1f s)\n", step.verdict, step.id, step.title, step.reason.isEmpty ? "" : " -- " + step.reason.components(separatedBy: "\n")[0], step.seconds)
        }
    }
    summary += String(format: "\nTOTAL pass %d, fail %d, not provable %d; wall-clock %.1f s\n", totals["PASS"]!, totals["FAIL"]!, totals["NOT PROVABLE"]!, Date().timeIntervalSince(started))
    try summary.write(toFile: out + "/summary.txt", atomically: true, encoding: .utf8)
    if real { print("\n" + summary) }
    if totals["FAIL"]! > 0 { exit(1) }
default:
    fail(usage)
}
