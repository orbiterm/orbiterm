import AppKit

/// Notices in the screen's corner, the app's own (MessagePanel.notices, not macOS's), for a chat the user isn't looking at:
/// one that needs them (an approval, a question), which stays until the chat moves on or they look at it, and one that
/// finished its turn, which also leaves by itself. "Looking" = the app is in front and the chat's pane is on screen
/// (MainWindowController.isLooking), not just listed on the dashboard.
@MainActor
final class WaitNotifier {
    static let shared = WaitNotifier()

    /// Settings: the corner note for a chat that finished (on by default; the needs-you note has no switch).
    private static let finishedKey = "notifyFinished"
    static var showFinished: Bool {
        get { UserDefaults.standard.object(forKey: finishedKey) as? Bool ?? true }
        set { UserDefaults.standard.set(newValue, forKey: finishedKey) }
    }

    /// The window controller, to ask what the user can see and what a chat is now.
    weak var host: MainWindowController?

    /// What each waiting chat waits for, as last seen.
    private var waits: [String: String] = [:]
    /// Chats with a needs-you notice in the corner, and finished ones, with the chat as it was shown (to ask again whether
    /// the user looks at it without waiting for the next engine state).
    private var shown: [String: SessionBrief] = [:]
    private var done: [String: SessionBrief] = [:]
    /// Each live chat's status and process as last seen: a finish is busy or waiting turning idle in the same process (a
    /// chat moving to another Claude account, or a /clear, starts a new process or session id: no news). `solid`: its status
    /// came from its records, not a guess from its CPU (a Codex or Antigravity chat whose log isn't found yet, or one with no
    /// prompt sent yet): turning idle once the log is found is no finished turn, unless that log says one began in this
    /// process (a new Codex chat's short first turn, over before its log was looked for again).
    private var seen: [String: (status: String, pid: Int32?, solid: Bool)] = [:]
    /// Finishes waiting out a short idle (a queued prompt, a hook that continues the turn): one shot each, no polling.
    private var settling: [String: DispatchWorkItem] = [:]
    private static let settle = 1.5
    /// The first state only says what was already waiting or idle at launch: no notices for that.
    private var primed = false
    private var recheckQueued = false

    private init() {
        let nc = NotificationCenter.default
        // What the user can see: the app in front or not, a window up, minimized or covered, another app (a terminal) in front.
        for name in [NSApplication.didBecomeActiveNotification, NSWindow.didBecomeKeyNotification, NSWindow.didMiniaturizeNotification,
                     NSWindow.didDeminiaturizeNotification, NSWindow.didChangeOcclusionStateNotification] {
            nc.addObserver(forName: name, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { WaitNotifier.shared.recheck() }
            }
        }
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { WaitNotifier.shared.recheck() }
        }
    }

    func update(_ briefs: [SessionBrief]) {
        var now: [String: String] = [:]
        var byId: [String: SessionBrief] = [:]
        var next: [String: (status: String, pid: Int32?, solid: Bool)] = [:]
        for b in briefs where b.live {
            next[b.id] = (b.status, b.pid, !b.guessed && !b.fresh)
            if b.status == "waiting" {
                now[b.id] = b.waitingFor ?? ""
                byId[b.id] = b
            }
            if primed, let was = seen[b.id], was.pid == b.pid {
                if b.status == "idle", was.solid || (!b.guessed && b.turnHere), was.status == "busy" || was.status == "waiting" { settleFinish(b) }
                else if b.status != "idle" { cancelFinish(b.id) }
            } else {
                cancelFinish(b.id)
            }
        }
        for id in seen.keys where next[id] == nil { cancelFinish(id) }
        seen = next

        for id in shown.keys where now[id] == nil { MessagePanel.notices.waitOver(id) }
        shown = shown.filter { now[$0.key] != nil }
        if primed {
            for (id, what) in now {
                guard let b = byId[id] else { continue }
                // Still the same wait: one notice is enough. Another question in the same chat is a new one.
                if let before = waits[id], before.isEmpty || what.isEmpty || before == what { continue }
                guard !(host?.isLooking(b, finished: false) ?? false) else { continue }
                // A chat that waits is no longer a finished one.
                dropDone(id)
                // With the app in front the dashboard's own sound (the Settings switch) says it; the notice stays quiet then.
                MessagePanel.notices.wait(notice(b), quiet: NSApp.isActive)
                shown[id] = b
            }
        }
        waits = now
        primed = true
    }

    /// The user can see something else now: the notices of chats they are looking at go. A tab, a window or the app coming
    /// to the front says so many times at once, so it is looked at once, after them.
    func recheck() {
        guard !shown.isEmpty || !done.isEmpty, !recheckQueued else { return }
        recheckQueued = true
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                let me = WaitNotifier.shared
                me.recheckQueued = false
                guard let host = me.host else { return }
                for (id, b) in me.shown where host.isLooking(host.liveBrief(id) ?? b, finished: false) {
                    me.shown[id] = nil
                    MessagePanel.notices.waitOver(id)
                }
                for (id, b) in me.done where host.isLooking(host.liveBrief(id) ?? b, finished: true) { me.dropDone(id) }
            }
        }
    }

    /// The switch went off: what is in the corner goes, and what was about to come doesn't.
    func dropFinished() {
        settling.values.forEach { $0.cancel() }
        settling.removeAll()
        for id in Array(done.keys) { dropDone(id) }
    }

    // MARK: finished

    /// Idle again: told only if it still is after a moment, in the same process, and the user isn't looking.
    private func settleFinish(_ b: SessionBrief) {
        guard Self.showFinished, settling[b.id] == nil, done[b.id] == nil else { return }
        // Watched finishing: nothing to tell, even if the user looks away a moment later.
        if host?.isLooking(b, finished: true) ?? true { return }
        let id = b.id, pid = b.pid
        let work = DispatchWorkItem { [weak self] in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.settling[id] = nil
                guard Self.showFinished, let host = self.host, let now = host.liveBrief(id), now.live, now.status == "idle", now.pid == pid,
                      !host.isSwitching(now), !host.isLooking(now, finished: true) else { return }
                self.done[id] = now
                MessagePanel.notices.done(self.notice(now))
            }
        }
        settling[id] = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.settle, execute: work)
    }

    private func cancelFinish(_ id: String) {
        settling.removeValue(forKey: id)?.cancel()
        dropDone(id)
    }

    private func dropDone(_ id: String) {
        guard done.removeValue(forKey: id) != nil else { return }
        MessagePanel.notices.doneOver(id)
    }

    private func notice(_ b: SessionBrief) -> [String: String] {
        // Streamer mode: the made-up names the dashboard shows.
        let streamer = Streamer.on
        let folder = streamer ? Streamer.project(b.cwd) : (b.cwd as NSString).lastPathComponent
        let real = b.title
        let name = streamer && !real.isEmpty ? Streamer.fake("title", real) : real
        let tool = b.id.hasPrefix("ai:") ? "\(b.name) · " : ""
        let what = b.waitingFor.flatMap { $0.isEmpty ? nil : waitShown(streamer ? Streamer.fake("wait", $0) : $0) } ?? L("notify.waiting.approval")
        return ["sid": b.id, "title": clip(name.isEmpty ? folder : name, 80), "folder": tool + folder, "what": clip(what, 200)]
    }
}

/// What a chat waits for, as the user reads it. The data keeps the English "approval: …" / "question: …" prefix (the
/// pages and the engine match on it); only what is displayed follows the language.
func waitShown(_ s: String) -> String {
    if s.hasPrefix("approval: ") { return L("notify.waiting.prefix.approval", ["what": String(s.dropFirst(10))]) }
    if s.hasPrefix("question: ") { return L("notify.waiting.prefix.question", ["what": String(s.dropFirst(10))]) }
    return s
}
