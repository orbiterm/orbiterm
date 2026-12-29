import Foundation

/// The AIs that can work for one another. Everything the helpers' code knows of a single AI is its row here; the code itself
/// (Helpers.swift, HelperLinks.swift, AIWork.swift) treats them all alike and names none. A new AI is one new row.
///
/// Sources of the command lines: Claude Code, Codex, Antigravity and Cursor: `--help` of the installed ones (claude [prompt],
/// codex [PROMPT], agy --prompt-interactive, cursor-agent [prompt...]); Gemini CLI: docs/cli/cli-reference.md of
/// google-gemini/gemini-cli (`--prompt-interactive`/`-i`); Factory Droid: docs.factory.com CLI reference (`droid "prompt"`); GitHub
/// Copilot CLI: its command reference (`-i`/`--interactive`); Kiro: kiro.dev CLI commands (`kiro-cli chat "question"`); Augment:
/// docs.augmentcode.com CLI reference (`auggie "instruction"`). Only the first four are installed on the Mac this was written on, so
/// the others weren't run. Left out, with no documented way to start interactively on a first prompt: Aider, Amp, Crush, Grok, Kimi,
/// Plandex, Cline, Kilo Code. OpenCode: only its V1 docs (opencode.ai/v1/docs/cli) list a TUI `--prompt`; the current docs show none.
/// Qwen Code: `-i`/`--prompt-interactive` shows on third-party pages only.
struct HelperAgent {
    /// What the tools call it, what the user reads, the name the dashboard knows it by (Proc.otherAI), and its command.
    let key: String, title: String, proc: String, binary: String
    /// Other names it is asked for by.
    var aliases: [String] = []
    /// The session tools (Mcp.swift) reach it too, not only the helpers'.
    var sessions = false
    /// TerminalFactory puts its command in front itself.
    var implied = false
    /// Options it is started with when its `--help` lists them.
    var wants: [String] = []
    /// Its option for the model, when it has one.
    var model: String?
    /// How long it waits for a tool's answer, in seconds, with room to spare. Under the bridge's own limit (McpBridge.call).
    var patience = 45
    /// Its input box shows whole only while its terminal has the keyboard (McpTools.sendCareful).
    var needsFocus = false
    /// Its last reply, by the session's id; nil for one that keeps no record Orbiterm reads.
    var lastReply: ((String) -> String?)?
    /// Its arguments for an interactive chat that starts on this first prompt. The prompt never starts with "-" (Helpers.start).
    let prompt: (String) -> [String]

    static let all: [HelperAgent] = [
        HelperAgent(key: "claude", title: "Claude", proc: "Claude Code", binary: "claude", aliases: ["claude code", "claude-code"], sessions: true, implied: true,
                    model: "--model", patience: 170, lastReply: { LastReply.text(sessionId: $0) }, prompt: { ["--", $0] }),
        // Without its background service its tools run under its own process, so a call from it is known by its terminal.
        HelperAgent(key: "codex", title: "Codex", proc: "Codex", binary: "codex", sessions: true, wants: ["--no-daemon"],
                    model: "--model", lastReply: log(McpReply.codex), prompt: { ["--", $0] }),
        HelperAgent(key: "agy", title: "Antigravity", proc: "Antigravity", binary: "agy", aliases: ["antigravity"], sessions: true,
                    model: "--model", lastReply: log(McpReply.agy), prompt: { ["--prompt-interactive=" + $0] }),
        HelperAgent(key: "cursor", title: "Cursor", proc: "Cursor", binary: "cursor-agent", aliases: ["cursor agent"], sessions: true,
                    model: "--model", needsFocus: true, lastReply: log(McpReply.cursor), prompt: { ["--", $0] }),
        HelperAgent(key: "gemini", title: "Gemini", proc: "Gemini", binary: "gemini", model: "--model", prompt: { ["--prompt-interactive=" + $0] }),
        HelperAgent(key: "droid", title: "Droid", proc: "Droid", binary: "droid", prompt: { [$0] }),
        HelperAgent(key: "copilot", title: "Copilot", proc: "Copilot", binary: "copilot", prompt: { ["--interactive", $0] }),
        HelperAgent(key: "kiro", title: "Kiro", proc: "Kiro", binary: "kiro-cli", prompt: { ["chat", $0] }),
        HelperAgent(key: "auggie", title: "Auggie", proc: "Auggie", binary: "auggie", prompt: { [$0] }),
    ]

    private static func log(_ read: @escaping (String) -> String?) -> (String) -> String? { { McpEngine.logPath(of: $0).flatMap(read) } }

    // MARK: finding one

    /// By any name it goes by.
    static func named(_ raw: String) -> HelperAgent? {
        let s = raw.lowercased().trimmingCharacters(in: .whitespaces)
        return all.first { $0.key == s || $0.binary == s || $0.aliases.contains(s) }
    }

    /// By the dashboard's name for it.
    static func of(proc: String) -> HelperAgent? { all.first { $0.proc == proc } }

    /// The one this process is; nil when it is none of them.
    static func running(_ pid: Int32) -> HelperAgent? { Proc.isClaude(pid) ? of(proc: "Claude Code") : Proc.otherAI(pid).flatMap(of(proc:)) }

    /// Whether a chat's arguments begin with the AI's own command (TerminalFactory.shellArgs): all but the implied one's.
    static func commands(_ args: [String]?) -> Bool { all.contains { !$0.implied && $0.binary == args?.first } }

    // MARK: starting one

    /// Its arguments as a chat opened from the menu takes them (`makeChat`'s `claudeArgs`), with the task as its first prompt.
    func command(task: String, model name: String? = nil) -> [String] {
        (implied ? [] : [binary]) + wants.filter { Self.options.contains(binary + " " + $0) }
            + (name.flatMap { n in model.map { [$0, n] } } ?? []) + prompt(task)
    }

    private static let lock = NSLock()
    nonisolated(unsafe) private static var found: (at: Double, list: [HelperAgent], options: Set<String>)?
    /// The `wants` their `--help` lists, as "binary option".
    private static var options: Set<String> { lock.withLock { found?.options ?? [] } }

    /// Those whose command the user's login shell finds (as a chat opened from the menu would), in table order. One shell run for
    /// all, not on the main thread (its start files can take a moment); remembered for five minutes.
    static func installed() -> [HelperAgent] {
        let now = ProcessInfo.processInfo.systemUptime
        if let f = lock.withLock({ found }), now - f.at < 300 { return f.list }
        let look = all.map { a in
            let b = TerminalFactory.shellQuote(a.binary)
            let wants = a.wants.map { w in "; \(b) --help 2>/dev/null | grep -q -- \(TerminalFactory.shellQuote(w)) && echo \(TerminalFactory.shellQuote(a.binary + " " + w))" }
            return "if command -v -- \(b) >/dev/null 2>&1; then echo \(b)\(wants.joined()); fi"
        }
        let p = Process()
        p.executableURL = URL(fileURLWithPath: TerminalFactory.userShell())
        p.arguments = ["-ilc", look.joined(separator: "; ") + "; true"]
        let pipe = Pipe()
        p.standardInput = FileHandle.nullDevice
        p.standardOutput = pipe
        p.standardError = FileHandle.nullDevice
        let done = DispatchSemaphore(value: 0)
        p.terminationHandler = { _ in done.signal() }
        guard (try? p.run()) != nil else { return [] }
        var data = Data()
        let reader = DispatchQueue(label: "helpers.which")
        reader.async { data = pipe.fileHandleForReading.readDataToEndOfFile(); done.signal() }
        _ = done.wait(timeout: .now() + 10)
        _ = done.wait(timeout: .now() + 1)
        let seen = Set(String(decoding: data, as: UTF8.self).split(separator: "\n").map(String.init))
        let list = all.filter { seen.contains($0.binary) }
        lock.withLock { found = (now, list, seen) }
        return list
    }
}
