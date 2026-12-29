import Foundation

/// Who opened whom, among all the AIs that run on this Mac, wherever they run: for the map's bridges. Told by the one that knows:
///  1. this app's own helpers (Helpers.swift, by its records);
///  2. a helper of another Orbiterm (the staging app beside the released one): the environment its shell was started with names it;
///  3. Herdr: its own list of terminals says which one opened which;
///  4. any other terminal (tmux, a window opened by a script, Herdr from outside of it): the command an AI ran that opens one, and
///     the AI that came up while it ran (RadarEngine.launches).
/// Never a guess: when two could be the opener, there is no link.
enum HelperLinks {
    typealias Live = (id: String, pid: Int32)
    struct Launch { var by: String, tools: Set<String>, at: Double, end: Double? }

    // MARK: Herdr

    private struct Terminal { let address: String, parent: String?, pid: Int32, created: Double, turn: Int }
    private struct File: Decodable {
        struct One: Decodable { var address: String?, parent: String?, pid: Int32?, state: String?, created_ms: Double?, turn: Int? }
        var terminals: [String: One]?
    }
    private static let lock = NSLock()
    nonisolated(unsafe) private static var folders: (at: Double, paths: [String]) = (0, [])
    /// Each list as last read: read again only when the file changed.
    nonisolated(unsafe) private static var lists: [String: (mtime: Double, size: UInt64, live: [Terminal])] = [:]

    /// The live terminals of each Herdr server (`~/.local/state/herdr-core/<session>/terminals.json`).
    private static func herdr() -> [[Terminal]] {
        lock.withLock {
            let now = Date().timeIntervalSince1970
            if now - folders.at > 15 {
                let root = HOME + "/.local/state/herdr-core"
                folders = (now, ((try? FileManager.default.contentsOfDirectory(atPath: root)) ?? []).map { root + "/" + $0 + "/terminals.json" })
            }
            return folders.paths.compactMap { path in
                var st = stat()
                guard stat(path, &st) == 0, st.st_size < 16 << 20 else { lists[path] = nil; return nil }
                let mtime = Double(st.st_mtimespec.tv_sec) + Double(st.st_mtimespec.tv_nsec) / 1e9
                if let known = lists[path], known.mtime == mtime, known.size == UInt64(st.st_size) { return known.live }
                // Caught in the middle of being written: the last good one, and again at the next look.
                guard let data = FileManager.default.contents(atPath: path), let file = try? JSONDecoder().decode(File.self, from: data) else { return lists[path]?.live }
                let live = (file.terminals ?? [:]).values.compactMap { t -> Terminal? in
                    guard t.state == "live", let a = t.address, let pid = t.pid, pid > 1 else { return nil }
                    return Terminal(address: a, parent: t.parent, pid: pid, created: t.created_ms ?? 0, turn: t.turn ?? 0)
                }
                lists[path] = (mtime, UInt64(st.st_size), live)
                return live
            }
        }
    }

    // MARK: another Orbiterm's

    /// What the environment of an AI's process says, kept by pid and start: it doesn't change.
    nonisolated(unsafe) private static var envs: [Int32: (started: UInt64, session: String?, giver: String?)] = [:]
    private static func env(_ pid: Int32) -> (session: String?, giver: String?) {
        guard let started = Proc.info(pid)?.started else { return (nil, nil) }
        if let e = lock.withLock({ envs[pid] }), e.started == started { return (e.session, e.giver) }
        let s = Proc.environmentVariable(pid, "ORBITERM_SESSION"), g = Proc.environmentVariable(pid, "ORBITERM_GIVER")
        lock.withLock { envs[pid] = (started, s, g) }
        return (s, g)
    }

    // MARK: all of them

    /// The links beside this app's own (`own`): helper → who opened it, and those that opened it less than a moment ago.
    static func others(_ live: [Live], own: [String: String], launches: [Launch]) -> [String: String] {
        guard live.count > 1 else { return [:] }
        var out: [String: String] = [:]
        // Herdr: the terminal an AI runs in is the one whose program is it or started it.
        var inHerdr = Set<String>()
        for terminals in herdr() where !terminals.isEmpty {
            let byPid = Dictionary(terminals.map { ($0.pid, $0) }, uniquingKeysWith: { a, _ in a })
            var host: [(id: String, terminal: Terminal)] = []
            for s in live {
                var cur = s.pid
                for _ in 0..<12 {
                    if let t = byPid[cur] { host.append((s.id, t)); inHerdr.insert(s.id); break }
                    guard let up = Proc.parent(cur), up > 1 else { break }
                    cur = up
                }
            }
            for h in host {
                guard let p = h.terminal.parent, let g = host.first(where: { $0.terminal.address == p }), g.id != h.id else { continue }
                out[h.id] = g.id
            }
        }
        // Another Orbiterm's: not for one in Herdr, whose server passes on the environment it was once started with.
        let named = live.filter { !inHerdr.contains($0.id) }.map { (id: $0.id, env: env($0.pid)) }
        for h in named where own[h.id] == nil && out[h.id] == nil {
            guard let giver = h.env.giver, giver != h.env.session else { continue }
            let g = named.filter { $0.env.session == giver && $0.id != h.id }
            if g.count == 1 { out[h.id] = g[0].id }
        }
        // By the command that opened it.
        if !launches.isEmpty {
            for s in live where own[s.id] == nil && out[s.id] == nil {
                guard let started = Proc.info(s.pid).map({ Double($0.started) / 1000 }), let tool = tool(s) else { continue }
                let by = Set(launches.filter { l in
                    l.by != s.id && l.tools.contains(tool) && started >= l.at - 1_500 && started <= (l.end ?? .infinity) + 8_000
                }.map(\.by))
                if by.count == 1, let g = by.first, live.contains(where: { $0.id == g }), out[g] != s.id { out[s.id] = g }
            }
        }
        let pids = Set(live.map(\.pid))
        lock.withLock { envs = envs.filter { pids.contains($0.key) } }
        return out
    }

    /// The AI of a session, as its command is called.
    private static func tool(_ s: Live) -> String? {
        if Proc.isClaude(s.pid) { return "claude" }
        switch Proc.otherAI(s.pid) {
        case "Codex": return "codex"
        case "Antigravity": return "agy"
        case "Cursor": return "cursor-agent"
        case "Gemini": return "gemini"
        default: return nil
        }
    }

    private static let opens = try! NSRegularExpression(pattern: #"(?:^|[;&|(\s/])(?:(hc)\s+(?:-\S+\s+)*run|tmux|zellij|wezterm|kitty|kitten|alacritty|ghostty|osascript|open|screen|dtach|abduco)(?=\s)"#)
    private static let names = try! NSRegularExpression(pattern: #"(?<![\w.\-])(claude|codex|agy|antigravity|cursor-agent|gemini)(?![\w.\-/])"#)

    /// The AIs a shell command opens in a terminal of its own; empty for any other command. `hc run` may name a template: any AI.
    static func opened(by command: String) -> Set<String> {
        let all = NSRange(command.startIndex..., in: command)
        guard let m = opens.firstMatch(in: command, range: all) else { return [] }
        let found = Set(names.matches(in: command, range: all).compactMap { Range($0.range(at: 1), in: command).map { String(command[$0]) } }
            .map { $0 == "antigravity" ? "agy" : $0 })
        if found.isEmpty, m.range(at: 1).location != NSNotFound { return ["claude", "codex", "agy", "cursor-agent", "gemini"] }
        return found
    }
}
