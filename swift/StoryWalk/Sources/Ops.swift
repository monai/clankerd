import AppKit
import ApplicationServices
import Foundation

typealias JSON = [String: Any]

/// What ops need to know about the walk in progress.
final class Context {
    var pid: pid_t?
    var bundleID = ""
    var appPath = ""
    var env: [String: String] = [:]
    var runDir = ""
    var outDir = ""
    var timeout: TimeInterval = 10
    var shots: [String] = []

    var adminUser: String { ProcessInfo.processInfo.environment["STORYWALK_ADMIN_USER"] ?? NSUserName() }

    func adminPassword() throws -> String {
        guard let password = ProcessInfo.processInfo.environment["STORYWALK_ADMIN_PASSWORD"], !password.isEmpty else {
            throw Fail("STORYWALK_ADMIN_PASSWORD is not set")
        }
        return password
    }

    func root(_ query: Query) throws -> Element {
        if let app = query.app {
            guard let pid = Apps.pid(app) else { throw Fail("app \(app) is not running") }
            return Apps.element(pid: pid)
        }
        guard let pid else { throw Fail("no app is launched") }
        return Apps.element(pid: pid)
    }

    func find(_ query: Query) throws -> Element { try Finder(root: root(query)).require(query) }

    func activate(_ name: String? = nil) {
        guard let target = name.flatMap({ Apps.pid($0) }) ?? pid, let app = NSRunningApplication(processIdentifier: target) else { return }
        app.activate()
        usleep(300_000)
    }

    func cliProgram() throws -> String { try helper("cli_program") }
    func mcpProgram() throws -> String { try helper("mcp_program") }

    private func helper(_ key: String) throws -> String {
        let plist = NSDictionary(contentsOfFile: appPath + "/Contents/Info.plist")
        guard let program = (plist?["ClankerdChannel"] as? [String: Any])?[key] as? String else { throw Fail("no ClankerdChannel \(key) in \(appPath)") }
        return appPath + "/Contents/Helpers/" + program
    }

    /// `limit` kills a command that runs longer and fails with what it was running.
    func run(_ launch: String, _ args: [String], stdin: String? = nil, limit: TimeInterval? = nil) throws -> (status: Int32, out: String, err: String) {
        let process = Process()
        var timedOut = false
        // Progress ticker: a command still running after 5 s is named every 10 s.
        let began = Date()
        let label = ((launch as NSString).lastPathComponent + " " + args.joined(separator: " ")).prefix(120)
        let ticker = DispatchSource.makeTimerSource(queue: .global())
        ticker.schedule(deadline: .now() + 5, repeating: 10)
        ticker.setEventHandler { say("  still running: \(label) (\(Int(Date().timeIntervalSince(began))) s)") }
        ticker.resume()
        defer { ticker.cancel() }
        let killer = DispatchSource.makeTimerSource(queue: .global())
        killer.setEventHandler { timedOut = true; Holders.stop(process) }
        defer { killer.cancel() }
        process.executableURL = URL(fileURLWithPath: launch)
        process.arguments = args
        // A bounded command leads its own process group, so stopping it stops what it started.
        if limit != nil {
            process.executableURL = URL(fileURLWithPath: "/usr/bin/perl")
            process.arguments = ["-e", "setpgrp(0, 0); exec @ARGV", launch] + args
        }
        process.environment = ProcessInfo.processInfo.environment.merging(env) { $1 }
        let out = Pipe(), err = Pipe(), input = Pipe()
        process.standardOutput = out
        process.standardError = err
        process.standardInput = input
        try process.run()
        if limit != nil { Holders.track(process) }
        defer { if limit != nil { Holders.untrack(process) } }
        if let stdin { input.fileHandleForWriting.write(Data(stdin.utf8)) }
        input.fileHandleForWriting.closeFile()
        killer.schedule(deadline: limit.map { .now() + $0 } ?? .distantFuture)
        killer.resume()
        let outData = out.fileHandleForReading.readDataToEndOfFile()
        let errData = err.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        if timedOut { throw Fail("`\(label)` still running after \(Int(limit ?? 0)) s; stopped it. Output so far: \(String(decoding: outData + errData, as: UTF8.self).suffix(300))") }
        return (process.terminationStatus, String(decoding: outData, as: UTF8.self), String(decoding: errData, as: UTF8.self))
    }

    /// A shell command never waits longer than the step's timeout.
    func shell(_ command: String) throws -> (status: Int32, out: String, err: String) {
        try run("/bin/sh", ["-c", command], limit: timeout)
    }
}

enum Matching {
    static func label(_ element: Element) -> String {
        [element.value, element.title, element.desc].first { !$0.isEmpty } ?? ""
    }

    /// `~text` means contains, anything else must equal.
    static func text(_ actual: String, _ expected: String) -> Bool {
        expected.hasPrefix("~") ? actual.contains(expected.dropFirst()) : actual == expected
    }

    static func check(_ actual: String, _ op: JSON, _ what: String) throws {
        if let expected = op["equals"] as? String, actual != expected { throw Fail("\(what): expected \"\(expected)\", got \"\(actual)\"") }
        if let expected = op["contains"] as? String, !actual.contains(expected) { throw Fail("\(what): expected to contain \"\(expected)\", got \"\(actual)\"") }
        if let expected = op["notContains"] as? String, actual.contains(expected) { throw Fail("\(what): expected not to contain \"\(expected)\", got \"\(actual)\"") }
        if let pattern = op["matches"] as? String, actual.range(of: pattern, options: .regularExpression) == nil {
            throw Fail("\(what): expected to match /\(pattern)/, got \"\(actual)\"")
        }
    }
}

enum Table {
    /// The element itself, or the table inside a labelled group such as a mount list.
    static func table(_ element: Element) -> Element {
        if element.role == "AXTable" || element.role == "AXOutline" { return element }
        var found: Element?
        element.walk { candidate, _ in
            if found == nil && candidate.role == "AXTable" { found = candidate }
            return found == nil
        }
        return found ?? element
    }

    static func rows(_ element: Element) -> [Element] { table(element).children.filter { $0.role == "AXRow" } }

    static func match(_ rows: [Element], _ has: [String]) -> Element? {
        rows.first { row in
            let cells = row.cellTexts
            return has.allSatisfy { wanted in cells.contains { Matching.text($0, wanted) } }
        }
    }

    static func describe(_ rows: [Element]) -> String {
        rows.map { "[" + $0.cellTexts.joined(separator: " | ") + "]" }.joined(separator: " ")
    }
}

enum Ops {
    /// A one-line description for the evidence file; secrets never appear in ops.
    static func describe(_ op: JSON) -> String {
        let data = (try? JSONSerialization.data(withJSONObject: op, options: [.sortedKeys, .withoutEscapingSlashes])) ?? Data()
        return String(decoding: data, as: UTF8.self)
    }

    static func run(_ op: JSON, _ ctx: Context) throws {
        guard let kind = op["op"] as? String else { throw Fail("op without \"op\": \(describe(op))") }
        let query = Query(op)
        switch kind {
        case "press":
            let element = try enabledElement(query, ctx)
            ctx.activate()
            do { try element.perform("AXPress") } catch {
                // A press that closes or replaces its own sheet reports failure; click only if the element is still there.
                if (try? ctx.find(query)) != nil { Input.click(at: try Input.center(element)) }
            }
        case "click":
            let point = try poll(ctx.timeout) {
                let element = try waitFor(query, ctx)
                ctx.activate(query.app)
                _ = try? element.perform("AXScrollToVisible")
                return try Input.center(element)
            }
            Input.click(at: point, count: (op["double"] as? Bool) == true ? 2 : 1, right: (op["right"] as? Bool) == true, command: (op["cmd"] as? Bool) == true)
        case "type":
            let element = try waitFor(query, ctx)
            ctx.activate()
            _ = try? element.perform("AXScrollToVisible")
            if (try? element.set("AXFocused", true as CFBoolean)) == nil { Input.click(at: try Input.center(element)) }
            if (op["clear"] as? Bool) != false { try Input.key("cmd+a") }
            Input.type(op["text"] as? String ?? "")
        case "set":
            try waitFor(query, ctx).set("AXValue", (op["text"] as? String ?? "") as CFString)
        case "key":
            ctx.activate()
            for chord in (op["keys"] as? [String]) ?? [op["keys"] as? String ?? ""] { try Input.key(chord) }
        case "move":
            var position = CGPoint(x: op["x"] as? Double ?? 0, y: op["y"] as? Double ?? 0)
            try waitFor(query, ctx).set("AXPosition", AXValueCreate(.cgPoint, &position)!)
        case "text":
            ctx.activate()
            Input.type(op["text"] as? String ?? "")
        case "choose-folder":
            try choosePath(op["path"] as? String ?? "", save: false, ctx)
        case "save-file":
            try choosePath(op["path"] as? String ?? "", save: true, ctx)
        case "select":
            try select(op, query, ctx)
        case "menu":
            try enabledElement(query, ctx).perform("AXPress")
        case "choose":
            let wanted = op["item"] as? String ?? ""
            let popup = try waitFor(query, ctx)
            ctx.activate()
            // A pick made while the menu is still opening is ignored, so repeat until the pop-up shows the item.
            _ = try poll(ctx.timeout) { () -> Bool in
                if Matching.text(Matching.label(popup), wanted) { return true }
                try popup.perform("AXPress")
                var item: Element?
                popup.walk { element, _ in
                    if element.role == "AXMenuItem" && Matching.text(Matching.label(element), wanted) { item = element }
                    return item == nil
                }
                guard let item else { throw Fail("pop-up \(query.summary) has no item \(wanted)") }
                try item.perform("AXPress")
                usleep(300_000)
                guard Matching.text(Matching.label(popup), wanted) else { throw Fail("pop-up \(query.summary) shows \"\(Matching.label(popup))\", expected \(wanted)") }
                return true
            }
        case "drag":
            let source = try ctx.find(Query(op["from"] as? JSON ?? [:]))
            ctx.activate(Query(op["from"] as? JSON ?? [:]).app)
            let target = try ctx.find(Query(op["to"] as? JSON ?? [:]))
            Input.drag(from: try Input.center(source), to: try Input.center(target))
        case "sh":
            try shell(op, ctx)
        case "hold-lock":
            try Holders.hold(op["machine"] as? String ?? "", ctx)
        case "release-lock":
            Holders.releaseAll()
        case "cli":
            let result = try ctx.run(ctx.cliProgram(), op["args"] as? [String] ?? [])
            if result.status != 0 && (op["allowFail"] as? Bool) != true { throw Fail("\(describe(op)) exited \(result.status): \(result.err)") }
        case "admin":
            try AdminPrompt.run(op["action"] as? String ?? "submit", ctx)
        case "screenshot":
            let file = ctx.outDir + "/" + (op["name"] as? String ?? "shot") + ".png"
            let result = try ctx.run("/usr/sbin/screencapture", ["-x", file])
            if result.status != 0 { throw Fail("screencapture failed: \(result.err)") }
            ctx.shots.append(file)
        case "pasteboard-clear":
            NSPasteboard.general.clearContents()
        case "exists":
            _ = try ctx.find(query)
        case "gone":
            if let element = try? ctx.find(query) { throw Fail("\(element.describe) is still present") }
        case "enabled", "disabled":
            let element = try ctx.find(query)
            if element.enabled != (kind == "enabled") { throw Fail("\(element.describe) is \(element.enabled ? "enabled" : "disabled"), expected \(kind)") }
        case "value":
            let element = try ctx.find(query)
            let actual = (op["attr"] as? String).map { element.string($0) ?? "" } ?? Matching.label(element)
            var expected = op
            if let command = op["equalsOutputOf"] as? String {
                let result = try ctx.shell(command)
                if result.status != 0 { throw Fail("`\(command)` exited \(result.status): \(result.err)") }
                expected["equals"] = result.out.trimmingCharacters(in: .whitespacesAndNewlines)
            }
            try Matching.check(actual, expected, "\(element.describe) \(op["attr"] as? String ?? "value")")
        case "pasteboard":
            try Matching.check(NSPasteboard.general.string(forType: .string) ?? "", op, "pasteboard")
        case "rows":
            let table = try ctx.find(Query(op, key: "table"))
            let rows = Table.rows(table)
            if let count = op["count"] as? Int, rows.count != count { throw Fail("\(table.id) has \(rows.count) rows, expected \(count): \(Table.describe(rows))") }
            if let has = op["has"] as? [String], Table.match(rows, has) == nil { throw Fail("no row of \(table.id) has \(has): \(Table.describe(rows))") }
            if let none = op["hasNot"] as? [String], Table.match(rows, none) != nil { throw Fail("a row of \(table.id) has \(none): \(Table.describe(rows))") }
            if let selected = op["selectedSet"] as? [String] {
                let names = Set(rows.filter(\.selected).map { $0.cellTexts.first ?? "" })
                if names != Set(selected) { throw Fail("\(table.id) selection is \(names.sorted()), expected \(selected.sorted())") }
            }
            if let selected = op["selected"] as? [String] {
                let chosen = rows.filter(\.selected)
                let names = chosen.map { $0.cellTexts.first ?? "" }
                if names != selected { throw Fail("\(table.id) selection is \(names), expected \(selected)") }
            }
        case "terminal":
            let terminal = try ctx.root(Query(["app": "com.apple.Terminal"]))
            var text = ""
            terminal.walk { element, _ in
                if element.role == "AXTextArea" { text += element.value + "\n" }
                return true
            }
            try Matching.check(text, op, "Terminal text")
        case "process":
            let listing = try ctx.run("/bin/ps", ["-axww", "-o", "command="])
            try Matching.check(listing.out, op, "Process list")
        case "quit-terminal":
            Apps.running("com.apple.Terminal")?.terminate()
        default:
            throw Fail("unknown op \"\(kind)\"")
        }
    }

    /// An enabled match: a control enables a moment after the change that allows it.
    private static func enabledElement(_ query: Query, _ ctx: Context) throws -> Element {
        try poll(ctx.timeout) { () -> Element in
            let element = try ctx.find(query)
            guard element.enabled else { throw Fail("\(element.describe) is disabled") }
            return element
        }
    }

    private static func waitFor(_ query: Query, _ ctx: Context) throws -> Element {
        let deadline = Date().addingTimeInterval(ctx.timeout)
        while true {
            if let element = try? ctx.find(query) { return element }
            if Date() > deadline { throw Fail("no element matches \(query.summary) within \(Int(ctx.timeout)) s") }
            usleep(100_000)
        }
    }

    /// Types a folder into the open or save panel's Go to Folder sheet.
    private static func goTo(_ path: String, _ ctx: Context) throws {
        _ = try waitFor(Query(["id": "OKButton"]), ctx)
        ctx.activate()
        let goTo = Query(["id": "GoToWindow"])
        var sent = Date.distantPast
        _ = try poll(ctx.timeout) { () -> Element in
            if let sheet = try? ctx.find(goTo) { return sheet }
            if Date().timeIntervalSince(sent) > 1 {
                try Input.key("cmd+shift+g")
                sent = Date()
            }
            throw Fail("the Go to Folder sheet did not open")
        }
        try Input.key("cmd+a")
        Input.type(path)
        try Input.key("return")
        _ = try poll(ctx.timeout) { () -> Bool in
            if (try? ctx.find(goTo)) != nil { throw Fail("the Go to Folder sheet is still open") }
            return true
        }
    }

    /// Opens `path` in the open panel and presses Open, or in the save panel and saves under its last component.
    private static func choosePath(_ path: String, save: Bool, _ ctx: Context) throws {
        let url = URL(fileURLWithPath: path)
        try goTo(save ? url.deletingLastPathComponent().path : path, ctx)
        if save {
            let name = try waitFor(Query(["id": "saveAsNameTextField"]), ctx)
            try name.set("AXValue", url.lastPathComponent as CFString)
        }
        try waitFor(Query(["id": "OKButton"]), ctx).perform("AXPress")
        _ = try poll(ctx.timeout) { () -> Bool in
            if (try? ctx.find(Query(["id": "OKButton"]))) != nil { throw Fail("the panel is still open") }
            return true
        }
    }

    private static func select(_ op: JSON, _ query: Query, _ ctx: Context) throws {
        if let tableID = op["table"] as? String {
            var tableQuery = Query(op)
            tableQuery.id = tableID
            let wanted = (op["rows"] as? [Any])?.map { ($0 as? [String]) ?? [$0 as? String ?? ""] } ?? []
            ctx.activate()
            // The page reloads its table as machines change, which invalidates a table found a moment earlier: look it up again on each try.
            _ = try poll(ctx.timeout) { () -> Bool in
                let table = try ctx.find(tableQuery)
                let rows = Table.rows(table)
                let chosen = try wanted.map { has -> AXUIElement in
                    guard let row = Table.match(rows, has) else { throw Fail("no row of \(tableID) has \(has): \(Table.describe(rows))") }
                    return row.ref
                }
                try Table.table(table).set("AXSelectedRows", chosen as CFArray)
                return true
            }
            return
        }
        var row = try waitFor(query, ctx)
        while row.role != "AXRow" {
            guard let parent = row.parent else { throw Fail("\(query.summary) is not inside a row") }
            row = parent
        }
        guard let table = row.parent else { throw Fail("row has no table") }
        ctx.activate()
        try table.set("AXSelectedRows", [row.ref] as CFArray)
    }

    private static func shell(_ op: JSON, _ ctx: Context) throws {
        let result = try ctx.shell(op["cmd"] as? String ?? "")
        if result.status != 0 && (op["allowFail"] as? Bool) != true {
            throw Fail("`\(op["cmd"] as? String ?? "")` exited \(result.status): \(result.err.isEmpty ? result.out : result.err)")
        }
        try Matching.check(result.out.trimmingCharacters(in: .whitespacesAndNewlines), op, "output of `\(op["cmd"] as? String ?? "")`")
    }
}

/// Processes that hold a machine's lifecycle lock so a call blocks. They end when the step ends, fails or the walk is interrupted.
enum Holders {
    private static let lock = NSLock()
    private static var processes: [Process] = []

    static func hold(_ machine: String, _ ctx: Context) throws {
        let program = try ctx.cliProgram()
        let inspect = try ctx.run(program, ["machine", "inspect", machine, "--output", "json"], limit: ctx.timeout)
        guard inspect.status == 0, let records = try? JSONSerialization.jsonObject(with: Data(inspect.out.utf8)) as? [JSON], let id = records.first?["id"] as? String else {
            throw Fail("hold-lock: no machine \(machine) in \(ctx.env["CLANKERD_STATE_DIR"] ?? "?"): \(inspect.err)")
        }
        let held = ctx.runDir + "/held"
        try? FileManager.default.removeItem(atPath: held)
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/perl")
        process.arguments = ["-e", "$|=1; use Fcntl ':flock'; open(F, '>>', $ARGV[0]) or die \"$ARGV[0]: $!\"; flock(F, LOCK_EX); print \"held\\n\"; sleep 600",
                             (ctx.env["CLANKERD_STATE_DIR"] ?? "") + "/machines/\(id)/lifecycle.lock"]
        FileManager.default.createFile(atPath: held, contents: nil)
        let log = try FileHandle(forWritingTo: URL(fileURLWithPath: held))
        process.standardOutput = log
        process.standardError = log
        try process.run()
        track(process)
        do {
            try poll(ctx.timeout) {
                let text = (try? String(contentsOfFile: held, encoding: .utf8)) ?? ""
                if !process.isRunning { throw Fail("lock holder for \(machine) exited early: \(text)") }
                if !text.contains("held") { throw Fail("lock of \(machine) not acquired within \(Int(ctx.timeout)) s (another process holds it)") }
            }
        } catch {
            releaseAll()
            throw error
        }
    }

    static func track(_ process: Process) { lock.lock(); processes.append(process); lock.unlock() }

    static func untrack(_ process: Process) { lock.lock(); processes.removeAll { $0 === process }; lock.unlock() }

    /// Stops the process and its process group (a group of its own only for bounded commands).
    static func stop(_ process: Process) {
        guard process.isRunning else { return }
        killpg(process.processIdentifier, SIGTERM)
        process.terminate()
    }

    static func releaseAll() {
        lock.lock()
        let running = processes
        processes = []
        lock.unlock()
        for process in running { stop(process) }
        for process in running { process.waitUntilExit() }
    }
}

enum AdminPrompt {
    /// SecurityAgent keeps the window of an earlier prompt; the open prompt is the main one.
    private static func window() -> Element? {
        guard let pid = Apps.pid("com.apple.SecurityAgent") else { return nil }
        return Apps.element(pid: pid).children.first { $0.role == "AXWindow" && $0.string("AXMain") == "1" && !$0.children.isEmpty }
    }

    static func run(_ action: String, _ ctx: Context) throws {
        let prompt = try poll(ctx.timeout) { () -> Element in
            guard let window = window() else { throw Fail("the administrator prompt did not appear") }
            return window
        }
        switch action {
        case "cancel":
            try Finder(root: prompt).require(Query(["role": "AXButton", "title": "Cancel"])).perform("AXPress")
        case "submit":
            let password = try ctx.adminPassword()
            var fields: [Element] = []
            prompt.walk { element, _ in
                if element.role == "AXTextField" { fields.append(element) }
                return true
            }
            guard fields.count == 2 else { throw Fail("the administrator prompt has \(fields.count) text fields, expected user name and password") }
            if fields[0].value.isEmpty {
                Input.click(at: try Input.center(fields[0]))
                Input.type(ctx.adminUser)
            }
            let field = fields[1]
            for _ in 0..<3 {
                Input.click(at: try Input.center(field))
                try Input.key("cmd+a")
                try Input.key("delete")
                Input.type(password, delay: 30_000)
                if field.value.count == password.count { break }
            }
            guard field.value.count == password.count else { throw Fail("the password field holds \(field.value.count) characters after typing \(password.count)") }
            try Finder(root: prompt).require(Query(["role": "AXButton", "title": "OK"])).perform("AXPress")
        default:
            throw Fail("unknown admin action \"\(action)\"")
        }
        _ = try poll(ctx.timeout) { () -> Bool in
            if window() != nil { throw Fail("the administrator prompt is still open") }
            return true
        }
    }
}

/// One progress line on stdout, flushed at once.
func say(_ line: String) {
    print(line)
    fflush(stdout)
}

func poll<T>(_ timeout: TimeInterval, _ body: () throws -> T) throws -> T {
    let deadline = Date().addingTimeInterval(timeout)
    while true {
        do { return try body() } catch {
            if Date() > deadline { throw error }
            usleep(100_000)
        }
    }
}
