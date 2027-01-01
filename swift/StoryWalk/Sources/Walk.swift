import AppKit
import Foundation

struct StepResult {
    var id: String
    var title: String
    var verdict: String
    var reason: String
    var seconds: Double
}

struct StoryResult {
    var name: String
    var steps: [StepResult]
    var seconds: Double
}

/// Runs one story file from fresh state: its own run directory, app settings and template store.
final class Walk {
    let ctx = Context()
    let story: JSON
    let name: String
    let root: String
    let channelDefaults: String
    /// The real hypervisor: no fake guest, and only the steps marked `"requires": "real"`.
    let real: Bool

    init(file: String, root: String, appPath: String, outDir: String, real: Bool) throws {
        self.real = real
        let text = try String(contentsOfFile: file, encoding: .utf8)
        name = URL(fileURLWithPath: file).deletingPathExtension().lastPathComponent
        self.root = root
        let runDir = "\(root)/\(name)"
        let plist = NSDictionary(contentsOfFile: appPath + "/Contents/Info.plist")
        guard let bundle = plist?["CFBundleIdentifier"] as? String else { throw Fail("no CFBundleIdentifier in \(appPath)") }
        let replaced = text.replacingOccurrences(of: "$R", with: runDir)
            .replacingOccurrences(of: "$BUNDLE_ID", with: bundle)
            .replacingOccurrences(of: "$APP_PATH", with: appPath)
            .replacingOccurrences(of: "$APP_NAME", with: URL(fileURLWithPath: appPath).deletingPathExtension().lastPathComponent)
        guard let parsed = try JSONSerialization.jsonObject(with: Data(replaced.utf8)) as? JSON else { throw Fail("\(file) is not a JSON object") }
        story = parsed
        ctx.runDir = runDir
        ctx.appPath = appPath
        ctx.outDir = outDir
        ctx.bundleID = bundle
        channelDefaults = bundle
        ctx.env = [
            "R": runDir, "CLANKERD_STATE_DIR": runDir + "/state", "CLANKERD_CACHE_DIR": runDir + "/cache", "CLANKERD_RUNTIME_DIR": runDir + "/run",
            "VMCTL": (try? ctx.cliProgram()) ?? "",
            "MCP": (try? ctx.mcpProgram()) ?? "",
        ]
        if !real { ctx.env["CLANKERD_INTERNAL_HYPERVISOR_GUESTD"] = appPath + "/Contents/Helpers/clankerd-internal-fake-guestd" }
    }

    /// The walk in progress, for the interrupt handler.
    static var current: Walk?

    /// Ends what an interrupted walk started: lock holders, the app, real machines and networks.
    func interrupted() {
        quit()
        teardown()
    }

    var superuser: Bool { (story["superuser"] as? Bool) == true }

    /// A story with nothing to prove under the real hypervisor is skipped in a real walk.
    var hasRealSteps: Bool { ((story["steps"] as? [JSON]) ?? []).contains { ($0["requires"] as? String) == "real" } }

    /// `"requires": "fake"` needs the dev app's fake guest; `"requires": "real"` needs a real walk. Real steps show as not provable in a fake walk.
    private func applies(_ item: JSON) -> Bool {
        switch item["requires"] as? String {
        case "fake": return !real && hasFake
        case "real": return real
        default: return !real
        }
    }

    func run() -> StoryResult {
        let started = Date()
        Walk.current = self
        var results: [StepResult] = []
        var blocked: String?
        say("story \(name)")
        do { try prepare() } catch { blocked = "setup failed: \(error)" }
        for step in ((story["steps"] as? [JSON]) ?? []) where real ? (step["requires"] as? String) == "real" : (step["requires"] as? String) != "fake" || hasFake {
            let id = step["id"] as? String ?? "?"
            if let blocked {
                results.append(finish(step, id: id, verdict: "FAIL", reason: blocked, action: [], cli: "", seconds: 0, shown: false))
                continue
            }
            let result = runStep(step, id: id)
            results.append(result)
            if result.verdict == "FAIL" && (step["continue"] as? Bool) != true {
                blocked = "not run: \(id) failed"
            }
        }
        quit()
        teardown()
        for op in (story["cleanup"] as? [JSON]) ?? [] {
            say("  cleanup \(Ops.describe(op))")
            do { try setup(op) } catch { results.append(StepResult(id: "\(name)-cleanup", title: "cleanup", verdict: "FAIL", reason: "\(error)", seconds: 0)) }
        }
        return StoryResult(name: name, steps: results, seconds: Date().timeIntervalSince(started))
    }

    /// A real walk starts machines that outlive the app: remove the ones this walk's state holds (a failed or interrupted run may have left some) before its state directory goes.
    func teardown() {
        Holders.releaseAll()
        guard real, let program = try? ctx.cliProgram() else { return }
        func ids(_ noun: String, _ args: [String]) -> [String] {
            guard let out = try? ctx.run(program, [noun, "ls"] + args + ["--output", "json"], limit: 30), out.status == 0,
                  let records = try? JSONSerialization.jsonObject(with: Data(out.out.utf8)) as? [JSON] else { return [] }
            return records.compactMap { $0["id"] as? String }
        }
        for (noun, args, remove) in [("machine", ["--all"], ["rm", "-f"]), ("network", [], ["rm"]), ("volume", [], ["rm"])] {
            for id in ids(noun, args) {
                say("  teardown \(noun) \(id)")
                if let out = try? ctx.run(program, [noun] + remove + [id], limit: 60), out.status != 0 { say("  teardown \(noun) \(id) failed: \(out.err)") }
            }
        }
    }

    private func prepare() throws {
        quit()
        teardown()
        let fm = FileManager.default
        for path in [ctx.runDir, NSHomeDirectory() + "/Library/Saved Application State/\(ctx.bundleID).savedState",
                     NSHomeDirectory() + "/Library/Application Support/\(ctx.bundleID)/templates.json"] where fm.fileExists(atPath: path) {
            try fm.removeItem(atPath: path)
        }
        for dir in ["state", "cache", "run", "src"] { try fm.createDirectory(atPath: ctx.runDir + "/" + dir, withIntermediateDirectories: true) }
        _ = try ctx.run("/usr/bin/defaults", ["delete", ctx.bundleID])
        ctx.timeout = 20
        for op in (story["setup"] as? [JSON]) ?? [] {
            say("  setup \(Ops.describe(op))")
            try setup(op)
        }
        ctx.timeout = 10
        if (story["launch"] as? Bool) != false {
            say("  launching \(URL(fileURLWithPath: ctx.appPath).lastPathComponent)")
            try launch()
        }
    }

    /// Only the dev app bundles the fake guest.
    private var hasFake: Bool { FileManager.default.fileExists(atPath: ctx.appPath + "/Contents/Helpers/clankerd-internal-fake-guestd") }

    private func setup(_ op: JSON) throws {
        if op["requires"] != nil && !applies(op) { return }
        switch op["op"] as? String {
        case "templates":
            let dir = NSHomeDirectory() + "/Library/Application Support/\(ctx.bundleID)"
            try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
            let data = try JSONSerialization.data(withJSONObject: op["templates"] as Any, options: [.prettyPrinted, .sortedKeys])
            try data.write(to: URL(fileURLWithPath: dir + "/templates.json"))
        case "defaults":
            for (key, value) in (op["write"] as? JSON) ?? [:] {
                var args = ["write", ctx.bundleID, key]
                switch value {
                case let number as NSNumber where CFGetTypeID(number) != CFBooleanGetTypeID(): args += ["-float", number.stringValue]
                case let list as [String]: args += ["-array"] + list
                default: args += ["-string", "\(value)"]
                }
                let result = try ctx.run("/usr/bin/defaults", args)
                if result.status != 0 { throw Fail("defaults \(args) failed: \(result.err)") }
            }
        case "helper":
            try helper(op["state"] as? String ?? "installed")
        default:
            try Ops.run(op, ctx)
        }
    }

    /// Installs or removes the channel's network helper with sudo, so a story that is not about the prompt does not need it.
    private func helper(_ wanted: String) throws {
        let status = try ctx.run(ctx.cliProgram(), ["helper", "status", "--output", "json"])
        guard let installed = (try JSONSerialization.jsonObject(with: Data(status.out.utf8)) as? JSON)?["installed"] as? Bool else {
            throw Fail("helper status did not say whether it is installed: \(status.out)")
        }
        if installed == (wanted == "installed") { return }
        let verb = wanted == "installed" ? "install" : "uninstall"
        let result = try ctx.run("/usr/bin/sudo", ["-S", "-p", "", try ctx.cliProgram(), "helper", verb], stdin: try ctx.adminPassword() + "\n")
        if result.status != 0 { throw Fail("helper \(verb) failed: \(result.err)") }
    }

    private func launch() throws {
        let before = Set(NSWorkspace.shared.runningApplications.filter { $0.bundleIdentifier == ctx.bundleID }.map(\.processIdentifier))
        var args = ["-n"]
        var env = ctx.env
        env.removeValue(forKey: "R")
        env.removeValue(forKey: "VMCTL")
        env.removeValue(forKey: "MCP")
        for (key, value) in (story["env"] as? [String: String] ?? [:]) { env[key] = value }
        for (key, value) in env.sorted(by: { $0.key < $1.key }) { args += ["--env", "\(key)=\(value)"] }
        args.append(ctx.appPath)
        let result = try ctx.run("/usr/bin/open", args)
        if result.status != 0 { throw Fail("open failed: \(result.err)") }
        let pid = try poll(20) { () -> pid_t in
            guard let app = NSWorkspace.shared.runningApplications.first(where: { $0.bundleIdentifier == ctx.bundleID && !before.contains($0.processIdentifier) }) else {
                throw Fail("\(ctx.bundleID) did not start")
            }
            return app.processIdentifier
        }
        ctx.pid = pid
        _ = try poll(20) { () -> Bool in
            let windows = Apps.element(pid: pid).children.filter { $0.role == "AXWindow" }
            guard windows.contains(where: { !$0.children.isEmpty }) else { throw Fail("no window of \(ctx.bundleID) is readable yet") }
            return true
        }
    }

    private func quit() {
        for app in NSWorkspace.shared.runningApplications where app.bundleIdentifier == ctx.bundleID {
            app.forceTerminate()
        }
        ctx.pid = nil
        _ = try? ctx.run("/usr/bin/pkill", ["-x", "osascript"])
        _ = try? ctx.run("/usr/bin/pkill", ["-f", ctx.runDir + "/state/"])
        for app in NSWorkspace.shared.runningApplications where app.bundleIdentifier == "com.apple.Terminal" { app.forceTerminate() }
        usleep(300_000)
    }

    private func runStep(_ step: JSON, id: String) -> StepResult {
        let started = Date()
        say("step \(id): \(step["title"] as? String ?? "")")
        ctx.timeout = (step["timeout"] as? Double) ?? 10
        var action: [String] = []
        var cliText = ""
        var verdict = "PASS"
        var reason = ""
        if !real, let why = step["notProvable"] as? String {
            return finish(step, id: id, verdict: "NOT PROVABLE", reason: why, action: [], cli: "", seconds: 0, shown: false)
        }
        do {
            for block in [step] + ((step["then"] as? [JSON]) ?? []) {
                for op in (block["do"] as? [JSON]) ?? [] {
                    action.append(Ops.describe(op))
                    say("  do \(Ops.describe(op))")
                    do { try perform(op) } catch { throw Fail("action \(Ops.describe(op)) failed: \(error)") }
                }
                for op in (block["expect"] as? [JSON]) ?? [] {
                    action.append("expect " + Ops.describe(op))
                    say("  expect \(Ops.describe(op)) (up to \(Int(ctx.timeout)) s)")
                    do { _ = try poll(ctx.timeout) { try Ops.run(op, ctx) } } catch { throw Fail("expected \(Ops.describe(op)) but \(error)") }
                }
            }
            for check in (step["cli"] as? [JSON]) ?? [] {
                cliText += try cli(check)
            }
        } catch {
            verdict = "FAIL"
            reason = "\(error)"
        }
        Holders.releaseAll()
        return finish(step, id: id, verdict: verdict, reason: reason, action: action, cli: cliText, seconds: Date().timeIntervalSince(started), shown: true)
    }

    private func perform(_ op: JSON) throws {
        if op["op"] as? String == "relaunch" {
            for app in NSWorkspace.shared.runningApplications where app.bundleIdentifier == ctx.bundleID { app.forceTerminate() }
            usleep(500_000)
            try launch()
        } else if op["op"] as? String == "defaults" {
            try setup(op)
        } else {
            try Ops.run(op, ctx)
        }
    }

    private func cli(_ check: JSON) throws -> String {
        var args = check["args"] as? [String] ?? []
        if !args.contains("--output") { args += ["--output", "json"] }
        let program = try ctx.cliProgram()
        let filter = check["jq"] as? String ?? "."
        var report = "$ \((program as NSString).lastPathComponent) \(args.joined(separator: " "))\n"
        var out = ""
        say("  cli \(report.dropFirst(2).dropLast())")
        do {
            out = try poll(ctx.timeout) { () -> String in
                let run = try ctx.run(program, args)
                if run.status != 0 && (check["allowFail"] as? Bool) != true { throw Fail("exited \(run.status): \(run.err)") }
                let text = run.status == 0 ? run.out : run.err
                let jq = try ctx.run("/bin/sh", ["-c", "exec jq -r \"$1\"", "jq", filter], stdin: text)
                if jq.status != 0 { throw Fail("jq \(filter) failed: \(jq.err)") }
                let value = jq.out.trimmingCharacters(in: .whitespacesAndNewlines)
                try Matching.check(value, check, "`\(filter)`")
                return value
            }
        } catch {
            report += "  FAILED: \(error)\n"
            throw Fail("CLI check \(args.joined(separator: " ")) failed: \(error)\n" + report)
        }
        report += "  jq \(filter) => \(out.count > 1500 ? String(out.prefix(1500)) + "…" : out)\n"
        return report
    }

    private func finish(_ step: JSON, id: String, verdict: String, reason: String, action: [String], cli: String, seconds: Double, shown: Bool) -> StepResult {
        let title = step["title"] as? String ?? ""
        var text = "STEP \(id): \(title)\n"
        if let criteria = step["criteria"] as? String { text += "CRITERIA: \(criteria)\n" }
        text += "\nACTION:\n" + (action.isEmpty ? "  (none)\n" : action.map { "  \($0)\n" }.joined())
        text += "\nAX EXCERPT (accessibility tree read by storywalk, in place of the vmpal_tree excerpt):\n"
        text += shown ? excerpt(step["show"] as? [String] ?? []) : "  (not read)\n"
        text += "\nCLI:\n" + (cli.isEmpty ? "  n/a (no state change)\n" : cli)
        if !ctx.shots.isEmpty { text += "\nSCREENSHOTS:\n" + ctx.shots.map { "  \($0)\n" }.joined() }
        ctx.shots = []
        text += "\n\(verdict)" + (reason.isEmpty ? "" : ": \(reason)") + String(format: "  (%.1f s)\n", seconds)
        say(String(format: "  %@ %@ (%.1f s)", verdict, id, seconds) + (reason.isEmpty ? "" : ": " + (reason.components(separatedBy: "\n")[0])))
        try? text.write(toFile: "\(ctx.outDir)/\(id).txt", atomically: true, encoding: .utf8)
        return StepResult(id: id, title: title, verdict: verdict, reason: reason, seconds: seconds)
    }

    private func excerpt(_ show: [String]) -> String {
        guard let pid = ctx.pid, NSRunningApplication(processIdentifier: pid) != nil else { return "  (app is not running)\n" }
        let app = Apps.element(pid: pid)
        var lines: [String] = []
        func dump(_ element: Element, _ depth: Int) {
            if lines.count >= 160 { return }
            let texts = element.texts.map { $0.count > 100 ? String($0.prefix(100)) + "…" : $0 }
            let quiet = ["AXGroup", "AXScrollArea", "AXSplitGroup", "AXLayoutArea", "AXLayoutItem", "AXSplitter"].contains(element.role)
            if element.role == "AXRow" {
                lines.append(String(repeating: "  ", count: depth) + "AXRow\(element.selected ? " selected" : "") [" + element.cellTexts.joined(separator: " | ") + "]")
                return
            }
            let print = !(quiet && element.id.isEmpty && texts.isEmpty)
            if print {
                var line = String(repeating: "  ", count: depth) + element.role
                if !element.id.isEmpty { line += " id=\(element.id)" }
                if !texts.isEmpty { line += " " + texts.map { "\"\($0)\"" }.joined(separator: " ") }
                if !element.enabled { line += " [disabled]" }
                lines.append(line)
            }
            for child in element.children { dump(child, depth + (print ? 1 : 0)) }
        }
        if show.isEmpty {
            for window in app.children where window.role == "AXWindow" { dump(window, 1) }
        } else {
            for id in show {
                if let element = Finder(root: app).first(Query(["id": id])) { dump(element, 1) } else { lines.append("  (\(id) not present)") }
            }
        }
        return lines.joined(separator: "\n") + "\n"
    }
}
