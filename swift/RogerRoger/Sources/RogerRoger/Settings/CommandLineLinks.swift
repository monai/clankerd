import Foundation

/// One program's link in the target folder, read without following links.
struct CommandLineLink: Equatable {
    enum State: Equatable {
        case missing, ours, file, folder
        case working(to: String)
        case broken(to: String)
    }

    /// The bundled program the link should point to.
    let program: String
    let path: String
    let state: State
}

/// Classifies, plans and applies the links in the target folder. Pure file system work: no prompts, no UI.
enum CommandLineLinks {
    enum InstallPlan: Equatable {
        case alreadyInstalled
        /// A regular file or folder is in the way. Nothing is changed.
        case blocked([CommandLineLink])
        /// `write` is everything that is not ours already; `replacing` is the part of it that asks first.
        case install(write: [CommandLineLink], replacing: [CommandLineLink])
    }

    struct UninstallPlan: Equatable {
        let remove: [CommandLineLink]
        /// Regular files and folders under our names: left alone and reported.
        let notLinks: [CommandLineLink]
    }

    static func read(directory: String, programs: [String]) throws -> [CommandLineLink] {
        try programs.map { program in
            let path = directory + "/" + URL(filePath: program).lastPathComponent
            return CommandLineLink(program: program, path: path, state: try classify(path, program: program))
        }
    }

    /// `lstat` and `readlink` only: a link to a folder is a link.
    private static func classify(_ path: String, program: String) throws -> CommandLineLink.State {
        var info = stat()
        guard lstat(path, &info) == 0 else {
            if errno == ENOENT { return .missing }
            throw POSIXError(POSIXErrorCode(rawValue: errno)!)
        }
        switch info.st_mode & S_IFMT {
        case S_IFLNK:
            let destination = try FileManager.default.destinationOfSymbolicLink(atPath: path)
            if destination == program { return .ours }
            var target = stat()
            return stat(path, &target) == 0 ? .working(to: destination) : .broken(to: destination)
        case S_IFDIR: return .folder
        default: return .file
        }
    }

    static func installPlan(_ links: [CommandLineLink]) -> InstallPlan {
        let blocked = links.filter { $0.state == .file || $0.state == .folder }
        if !blocked.isEmpty { return .blocked(blocked) }
        let write = links.filter { $0.state != .ours }
        if write.isEmpty { return .alreadyInstalled }
        return .install(write: write, replacing: write.filter { if case .working = $0.state { true } else { false } })
    }

    static func uninstallPlan(_ links: [CommandLineLink]) -> UninstallPlan {
        let remove = links.filter {
            switch $0.state {
            case .ours: true
            case .broken(let destination): destination.hasSuffix(".app/Contents/Helpers/" + URL(filePath: $0.program).lastPathComponent)
            default: false
            }
        }
        return UninstallPlan(remove: remove, notLinks: links.filter { $0.state == .file || $0.state == .folder })
    }

    /// Without privileges, both links or neither. Throws a `POSIXError` with `EACCES` or `EPERM` when the folder is not ours to change.
    static func create(_ links: [CommandLineLink], directory: String) throws {
        let previous = try links.map { try classify($0.path, program: $0.program) }
        for (link, state) in zip(links, previous) where state == .file || state == .folder {
            throw Failure(message: Texts.cliNotALink.filling(link.path))
        }
        try makeFolder(directory)
        var staged: [String] = []
        defer { for temporary in staged { unlink(temporary) } }
        for link in links {
            let temporary = "\(directory)/.\(URL(filePath: link.path).lastPathComponent).\(getpid())"
            try check(symlink(link.program, temporary))
            staged.append(temporary)
        }
        var renamed = 0
        do {
            for (temporary, link) in zip(staged, links) {
                try check(rename(temporary, link.path))
                renamed += 1
            }
        } catch {
            for (link, state) in zip(links, previous).prefix(renamed) { restore(link, to: state, directory: directory) }
            throw error
        }
    }

    /// Puts back what `link` was before `create` replaced it.
    private static func restore(_ link: CommandLineLink, to state: CommandLineLink.State, directory: String) {
        switch state {
        case .working(let destination), .broken(let destination):
            let temporary = "\(directory)/.\(URL(filePath: link.path).lastPathComponent).\(getpid()).undo"
            if symlink(destination, temporary) == 0, rename(temporary, link.path) != 0 { unlink(temporary) }
        case .ours:
            break
        default:
            unlink(link.path)
        }
    }

    static func remove(_ links: [CommandLineLink]) throws {
        for link in links { try check(unlink(link.path)) }
    }

    /// Every link must read back as its bundled program.
    static func verify(_ links: [CommandLineLink]) throws {
        for link in links where try FileManager.default.destinationOfSymbolicLink(atPath: link.path) != link.program {
            throw Failure(message: Texts.cliLinkMismatch.filling(link.path, link.program))
        }
    }

    static func isDenied(_ error: Error) -> Bool {
        guard let code = (error as? POSIXError)?.code else { return false }
        return code == .EACCES || code == .EPERM
    }

    private static func makeFolder(_ path: String) throws {
        var prefix = ""
        for component in path.split(separator: "/") {
            prefix += "/" + component
            if mkdir(prefix, 0o755) != 0 && errno != EEXIST { throw POSIXError(POSIXErrorCode(rawValue: errno)!) }
        }
    }

    private static func check(_ result: Int32) throws {
        if result != 0 { throw POSIXError(POSIXErrorCode(rawValue: errno)!) }
    }
}
