import Foundation
import SwiftTerm

/// What the program in a terminal says it is doing, in its own words (OSC 7501, read and answered by SwiftTerm). Claude Code, Codex
/// and Antigravity all speak it (seen 2026-12-29; Herdr goes by it too), so this one reader serves every AI, and one that learns it
/// later is covered without a change here. The words: idle (ready, or stopped by the user), working, done (its turn is over),
/// blocked (it needs the user: an approval, a question, a folder to trust), error (its turn ended on one).
struct ProgramReport {
    /// Nil when it says nothing (any more).
    private(set) var word: TerminalProgramStatusState?
    /// How many turns it has ended since its terminal opened.
    private(set) var ends = 0
    /// What it needs the user for, when it said so.
    private(set) var note: String?
    /// Parts of it (subagents) are still at work.
    private(set) var parts = false
    /// When it last said anything (seconds since 1970): not the word of a program that started later in the same terminal.
    private(set) var at = 0.0
    private var own: TerminalProgramStatusState?

    /// The program's records as they are now: its own (no id) and those about parts of it (a subagent, a dialog at its start).
    mutating func take(_ records: [TerminalProgramStatus]) {
        let now = records.first { $0.id.isEmpty }?.state
        // Its turn is over: it says so, or it stands idle right after working (stopped by the user).
        if now != own, now == .done || now == .error || (now == .idle && own == .working) { ends += 1 }
        own = now
        let blocked = records.last { $0.state == .blocked }
        word = blocked?.state ?? now
        note = blocked.flatMap { $0.message ?? $0.kind?.rawValue }
        parts = records.contains { !$0.id.isEmpty && $0.state == .working }
        at = Date().timeIntervalSince1970
    }
}

/// What an AI is doing, the same for every AI: by its own word when it gives one, else as the engine reads it from that AI's records.
struct AIWork {
    enum State { case idle, working, blocked, failed }
    let state: State
    /// How many turns it has ended by its own count; nil when it doesn't say.
    let ends: Int?
    /// Idle this many seconds after work, without a word that its turn is over, it is taken to be over.
    let settle: Double
    /// The engine only guesses, from the CPU.
    let guessed: Bool
    /// Parts of it are still at work.
    let parts: Bool
    /// What it needs the user for.
    let note: String?

    init(_ b: SessionBrief, _ report: ProgramReport?) {
        if let r = report, let word = r.word {
            state = switch word { case .idle, .done: .idle; case .working: .working; case .blocked: .blocked; case .error: .failed }
            (ends, settle, guessed, parts, note) = (r.ends, 3, false, r.parts || b.agentsRunning > 0, r.note)
        } else {
            state = switch b.status { case "waiting": .blocked; case "busy": .working; default: .idle }
            (ends, settle, guessed, parts) = (nil, b.guessed ? 20 : 0, b.guessed, b.agentsRunning > 0)
            note = b.actionLabel.isEmpty ? b.waitingFor : b.actionLabel
        }
    }

    /// As the tools say it.
    var word: String { switch state { case .idle: "idle"; case .working: "working"; case .blocked: "needs_you"; case .failed: "error" } }
}
