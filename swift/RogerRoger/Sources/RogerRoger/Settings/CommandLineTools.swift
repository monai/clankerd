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
                await show(notice: Texts.cliAlreadyInstalled, info: Texts.cliAlreadyInstalledInfo.filling(names(programs)))
            case .blocked(let blocked):
                let list = blocked.map { ($0.state == .folder ? Texts.cliBlockedFolder : Texts.cliBlockedFile).filling($0.path) }.joined(separator: "\n")
                await show(notice: Texts.cliNotInstalled, info: Texts.cliBlockedInfo.filling(list))
            case .install(let write, let replacing):
                if !replacing.isEmpty {
                    let list = replacing.map { "\($0.path) → \($0.state.destination)" }.joined(separator: "\n")
                    let alert = AlertBuilder.destructive(
                        id: "cli-replace", message: Texts.cliReplace, info: Texts.cliReplaceInfo.filling(list), confirmTitle: Texts.cliReplaceConfirm)
                    guard await alert.presentOnCurrentWindow() == .alertSecondButtonReturn else { return }
                }
                try await Self.write(write)
            }
        } catch {
            _ = await AlertBuilder.error(PlainError(error), headline: Texts.cliNotInstalled).presentOnCurrentWindow()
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
            if plan.remove.isEmpty || !plan.notLinks.isEmpty {
                var info = plan.remove.isEmpty ? Texts.cliNoneFound : Texts.cliRemoved.filling(names(plan.remove.map(\.path)))
                if !plan.notLinks.isEmpty {
                    info += "\n\n" + Texts.cliLeftAlone.filling(plan.notLinks.map(\.path).joined(separator: "\n"))
                }
                await show(notice: Texts.cliUninstalled, info: info)
            }
        } catch {
            _ = await AlertBuilder.error(PlainError(error), headline: Texts.cliNotRemoved).presentOnCurrentWindow()
        }
    }

    private static func write(_ links: [CommandLineLink]) async throws {
        guard try await run(privileged: installScript(links), unprivileged: { try CommandLineLinks.create(links, directory: directory) }) else { return }
        try CommandLineLinks.verify(links)
    }

    private static func run(privileged: String, unprivileged: () throws -> Void) async throws -> Bool {
        do {
            try unprivileged()
            return true
        } catch where CommandLineLinks.isDenied(error) {
            return try await AdminPrompt.run(privileged)
        }
    }

    /// Checks again that no target is a regular file or folder; `ln -sfn` replaces a link to a folder instead of following it. A failed later link puts the earlier ones back.
    private static func installScript(_ links: [CommandLineLink]) -> String {
        let q = AdminPrompt.quoted
        var lines = ["set -e", "mkdir -p \(q(directory))"]
        for link in links {
            lines.append("if [ -e \(q(link.path)) ] && [ ! -L \(q(link.path)) ]; then echo \(q(Texts.cliNotALink.filling(link.path))) >&2; exit 1; fi")
        }
        for (index, link) in links.enumerated() {
            lines.append("previous\(index)=$(readlink \(q(link.path)) || true)")
        }
        for (index, link) in links.enumerated() {
            var line = "ln -sfn \(q(link.program)) \(q(link.path))"
            if index > 0 {
                let undo = links.prefix(index).enumerated().map { done, link in
                    "if [ -n \"$previous\(done)\" ]; then ln -sfn \"$previous\(done)\" \(q(link.path)); else rm -f \(q(link.path)); fi"
                }.joined(separator: "; ")
                line += " || { \(undo); exit 1; }"
            }
            lines.append(line)
        }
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
