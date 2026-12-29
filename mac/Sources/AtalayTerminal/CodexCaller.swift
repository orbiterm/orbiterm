import Foundation

/// Which terminal a call from Codex comes from. Codex (0.17x on) runs its MCP servers in a background service of its own
/// (`codex app-server … --managed-daemon`, a child of launchd), one for every Codex window on the Mac, so the bridge's process
/// chain never reaches a terminal. Its calls carry the chat's id instead (`_meta.threadId`), and that chat's window is looked for
/// among the Codex windows running. Never a guess: when more than one window fits, the answer is nil and the call is refused.
enum CodexCaller {
    /// What an app answers when the chat isn't in one of its terminals, or can't be told apart from another one.
    static let notHere = "Refused: Orbiterm can't tell which of its terminals this Codex chat runs in, or it runs outside Orbiterm. Tell the user; don't try again."

    /// Whether `pid` runs under Codex's background service (not the desktop app's own copy of it).
    static func viaService(_ pid: pid_t) -> Bool {
        var cur = pid
        for _ in 0..<6 {
            if Proc.name(cur) == "codex", Proc.arguments(cur)?.contains("app-server") == true { return Proc.path(cur)?.contains(".app/Contents/") != true }
            guard let up = Proc.parent(cur), up > 1 else { return false }
            cur = up
        }
        return false
    }

    /// The chat's id in a call's `_meta`.
    static func thread(in meta: Any?) -> String? {
        let m = meta as? [String: Any]
        let id = m?["threadId"] as? String ?? (m?["x-codex-turn-metadata"] as? [String: Any])?["thread_id"] as? String
        return id.flatMap { UUID(uuidString: $0) == nil ? nil : $0.lowercased() }
    }

    private struct Window { let pid: Int32, started: Double, cwd: String, args: [String] }
    private static let lock = NSLock()
    /// The chats matched so far, each to its window's process (its start too: a pid is used again).
    nonisolated(unsafe) private static var known: [String: (pid: Int32, started: Double)] = [:]

    /// The session (of any build) whose terminal shows the chat `thread`.
    static func screen(ofThread thread: String) -> String? {
        let windows = windows()
        let kept = lock.withLock { () -> [String: (pid: Int32, started: Double)] in
            known = known.filter { k in windows.contains { $0.pid == k.value.pid && $0.started == k.value.started } }
            return known
        }
        guard let w = kept[thread].flatMap({ k in windows.first { $0.pid == k.pid } }) ?? match(thread, windows, kept) else { return nil }
        lock.withLock { known[thread] = (w.pid, w.started) }
        return Detached.sessionName(hosting: w.pid, anyBuild: true)
    }

    private static func match(_ thread: String, _ windows: [Window], _ kept: [String: (pid: Int32, started: Double)]) -> Window? {
        // `codex resume <id>`
        if let w = windows.first(where: { $0.args.contains(thread) }) { return w }
        guard let made = made(thread), let log = log(thread, made: made), log.originator.contains("tui") else { return nil }
        let here = windows.filter { $0.cwd == log.cwd }
        // A new window begins its chat as it opens: the one that opened right before the chat did, and has no chat of its own yet.
        let fresh = here.filter { w in made >= w.started - 1 && made - w.started <= 10 && !kept.values.contains { $0.pid == w.pid } }
        if fresh.count == 1 { return fresh[0] }
        // Its chat began later (/new, /resume): the only window in that folder.
        if here.count == 1 { return here[0] }
        // Several: the one whose log the engine follows.
        let pid = McpTools.targets().first { $0.kind == "codex" && $0.brief.convId == thread }?.brief.pid
        return fresh.isEmpty ? here.first { $0.pid == pid } : nil
    }

    private static func windows() -> [Window] {
        Proc.all().compactMap { pid in
            guard Proc.name(pid) == "codex", let info = Proc.info(pid), info.uid == getuid(), info.tty != nil,
                  let args = Proc.arguments(pid), !args.contains("app-server"), !args.contains("exec"),
                  // One that runs without the service runs its MCP servers itself.
                  !args.prefix(while: { $0 != "--" }).contains("--no-daemon"), let cwd = Proc.cwd(pid) else { return nil }
            return Window(pid: pid, started: Double(info.started) / 1_000_000, cwd: real(cwd), args: args.map { $0.lowercased() })
        }
    }

    private static func real(_ path: String) -> String { URL(fileURLWithPath: path).resolvingSymlinksInPath().path }

    /// When the chat began: its id is a UUIDv7, which opens with the time in milliseconds.
    private static func made(_ thread: String) -> Double? {
        let hex = thread.filter { $0 != "-" }
        guard hex.count == 32, hex.dropFirst(12).first == "7", let ms = UInt64(hex.prefix(12), radix: 16) else { return nil }
        return Double(ms) / 1000
    }

    /// The chat's folder and what began it, from the first line of its log (~/.codex/sessions/<local day>/rollout-…-<id>.jsonl).
    private static func log(_ thread: String, made: Double) -> (cwd: String, originator: String)? {
        guard let path = path(thread, made: made), let fh = FileHandle(forReadingAtPath: path) else { return nil }
        defer { try? fh.close() }
        guard let first = fh.readData(ofLength: 512 << 10).split(separator: 0x0A, maxSplits: 1).first,
              let p = (try? JSONSerialization.jsonObject(with: Data(first)) as? [String: Any])?["payload"] as? [String: Any],
              let cwd = p["cwd"] as? String else { return nil }
        return (real(cwd), (p["originator"] as? String ?? "").lowercased())
    }

    /// The log of the conversation a Codex was started on (`codex resume <id>`), known before it writes there again.
    static func resumedLog(_ pid: Int32) -> String? {
        guard let args = Proc.arguments(pid), let i = args.firstIndex(of: "resume"),
              let id = args[(i + 1)...].first(where: { UUID(uuidString: $0) != nil })?.lowercased(), let made = made(id) else { return nil }
        return path(id, made: made)
    }

    private static func path(_ thread: String, made: Double) -> String? {
        let root = (ProcessInfo.processInfo.environment["CODEX_HOME"] ?? HOME + "/.codex") + "/sessions/"
        let day = DateFormatter()
        day.locale = Locale(identifier: "en_US_POSIX")
        day.dateFormat = "yyyy/MM/dd"
        for off in [0.0, -1, 1] {
            let dir = root + day.string(from: Date(timeIntervalSince1970: made + off * 86_400))
            if let name = (try? FileManager.default.contentsOfDirectory(atPath: dir))?.first(where: { $0.hasSuffix(thread + ".jsonl") }) { return dir + "/" + name }
        }
        return nil
    }
}
