import AppKit

/// Install and Uninstall Command Line Tools…: links this channel's `vmctl` and `clankerd-mcp` into `/usr/local/bin`.
enum CommandLineTools {
    static let directory = "/usr/local/bin"
    private static var programs: [String] { [Channel.cliProgram.path, Channel.mcpProgram.path] }
    @MainActor private static var isBusy = false

    /// The MCP server config an agent needs, keyed by the program's name so both channels can coexist.
    static var mcpSnippet: String {
        let path = Channel.mcpProgram.path
        let config = ["mcpServers": [Channel.mcpProgram.lastPathComponent: ["command": path]]]
        let data = try! JSONSerialization.data(withJSONObject: config, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
        return String(decoding: data, as: UTF8.self)
    }

    @MainActor
    static func install() async {
        guard !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            switch CommandLineLinks.installPlan(try CommandLineLinks.read(directory: directory, programs: programs)) {
            case .alreadyInstalled:
                await show(notice: "Command line tools are already installed.", info: "\(names(programs)) link into this app.")
            case .blocked(let blocked):
                let list = blocked.map { "\($0.path) is a \($0.state == .folder ? "folder" : "file")" }.joined(separator: "\n")
                await show(notice: "The command line tools were not installed.", info: "\(list)\n\nMove it away, then install again.")
            case .install(let write, let replacing):
                if !replacing.isEmpty {
                    let list = replacing.map { "\($0.path) → \($0.state.destination)" }.joined(separator: "\n")
                    let alert = AlertBuilder.destructive(
                        id: "cli-replace", message: "Replace the existing links?", info: "\(list)\n\nBoth links will point into this app.", confirmTitle: "Replace")
                    guard await alert.presentOnCurrentWindow() == .alertSecondButtonReturn else { return }
                }
                guard try await Self.write(write) else { return }
                await show(notice: "Command line tools installed.", info: "\(names(programs)) are in \(directory).")
            }
        } catch {
            _ = await AlertBuilder.error(PlainError(error), headline: "The command line tools were not installed.").presentOnCurrentWindow()
        }
    }

    @MainActor
    static func uninstall() async {
        guard !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            let plan = CommandLineLinks.uninstallPlan(try CommandLineLinks.read(directory: directory, programs: programs))
            if !plan.remove.isEmpty {
                guard try await run(privileged: removeScript(plan.remove), unprivileged: { try CommandLineLinks.remove(plan.remove) }) else { return }
            }
            var info = plan.remove.isEmpty ? "No links into this app were found." : "Removed \(names(plan.remove.map(\.path)))."
            if !plan.notLinks.isEmpty {
                info += "\n\nLeft alone, because it is not a link:\n" + plan.notLinks.map(\.path).joined(separator: "\n")
            }
            await show(notice: "Command line tools uninstalled.", info: info)
        } catch {
            _ = await AlertBuilder.error(PlainError(error), headline: "The command line tools were not removed.").presentOnCurrentWindow()
        }
    }

    /// Creates the links, with privileges only when the folder denies it, then reads each link back.
    private static func write(_ links: [CommandLineLink]) async throws -> Bool {
        let script = installScript(links)
        guard try await run(privileged: script, unprivileged: { try CommandLineLinks.create(links, directory: directory) }) else { return false }
        try CommandLineLinks.verify(links)
        return true
    }

    private static func run(privileged: String, unprivileged: () throws -> Void) async throws -> Bool {
        do {
            try unprivileged()
            return true
        } catch where CommandLineLinks.isDenied(error) {
            return try await AdminPrompt.run(privileged)
        }
    }

    /// Checks again that no target is a regular file or folder; `ln -sfn` replaces a link to a folder instead of following it.
    private static func installScript(_ links: [CommandLineLink]) -> String {
        let q = AdminPrompt.quoted
        var lines = ["set -e", "mkdir -p \(q(directory))"]
        for link in links {
            lines.append("if [ -e \(q(link.path)) ] && [ ! -L \(q(link.path)) ]; then echo \(q(link.path + " exists and is not a link.")) >&2; exit 1; fi")
        }
        for link in links { lines.append("ln -sfn \(q(link.program)) \(q(link.path))") }
        return lines.joined(separator: "\n")
    }

    private static func removeScript(_ links: [CommandLineLink]) -> String {
        let q = AdminPrompt.quoted
        return (["set -e"] + links.map { "if [ -L \(q($0.path)) ]; then rm -- \(q($0.path)); fi" }).joined(separator: "\n")
    }

    private static func names(_ paths: [String]) -> String {
        paths.map { URL(filePath: $0).lastPathComponent }.joined(separator: " and ")
    }

    @MainActor
    private static func show(notice message: String, info: String) async {
        _ = await AlertBuilder.notice(id: "cli", message: message, info: info).presentOnCurrentWindow()
    }
}

extension CommandLineLink.State {
    var destination: String {
        switch self {
        case .working(let destination), .broken(let destination): destination
        default: ""
        }
    }
}
