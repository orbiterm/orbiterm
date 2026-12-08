import AppKit
import SwiftUI

// A share's history: who changed what, when, grouped by day. Values arrive decrypted and stay in memory, hidden until asked for.

// MARK: - History window

@MainActor
final class HistoryModel: ObservableObject {
    let id: String
    @Published var entries: [EnvLogEntry] = []
    @Published var more = false
    @Published var loading = false
    @Published var loaded = false
    @Published var error: String?
    @Published var revealed = Set<String>()
    @Published var gone = false
    private var lastRefresh = Date.distantPast
    private var want = false
    private var timerOn = false
    private var backoff = 0.0
    var closed = false
    init(id: String) { self.id = id }

    /// Ask for the newest lines. Asks that come while one runs or inside 1.5 s are not lost: one more run follows them.
    func refresh() { want = true; pump() }

    private func pump() {
        guard want, !loading, !gone, !closed else { return }
        let wait = max(1.5, backoff) - Date().timeIntervalSince(lastRefresh)
        if wait > 0 {
            if !timerOn {
                timerOn = true
                Task { try? await Task.sleep(nanoseconds: UInt64(wait * 1_000_000_000)); timerOn = false; pump() }
            }
            return
        }
        want = false
        lastRefresh = Date()
        loading = true
        Task {
            await load()
            loading = false
            loaded = true
            pump()
        }
    }

    /// The first page, then older pages until the line that was on top is reached (one change can add many lines).
    private func load() async {
        var r = await EnvSync.shared.log(id, before: nil)
        if r.gone { markGone(); return }
        if let e = r.error { fail(e, retry: false); return }
        error = nil
        backoff = 0
        guard let oldTop = entries.first.flatMap({ Int64($0.id) }) else { entries = r.entries; more = r.more; return }
        var fresh = r.entries.filter { (Int64($0.id) ?? 0) > oldTop }
        var pages = 1
        while r.more, let last = r.entries.last, (Int64(last.id) ?? 0) > oldTop {
            if pages >= 6 { entries = fresh; more = true; return }
            r = await EnvSync.shared.log(id, before: last.id)
            if r.gone { markGone(); return }
            if let e = r.error { fail(e, retry: true); return }
            fresh += r.entries.filter { (Int64($0.id) ?? 0) > oldTop }
            pages += 1
        }
        entries = fresh + entries
    }

    private func fail(_ e: String, retry: Bool) {
        error = e
        backoff = backoff == 0 ? 1.5 : min(backoff * 2, 30)
        if retry { want = true }
    }

    func markGone() { gone = true; entries = []; more = false; revealed = [] }

    func older() {
        guard !loading, let last = entries.last else { return }
        loading = true
        Task {
            let r = await EnvSync.shared.log(id, before: last.id)
            loading = false
            if r.gone { markGone(); return }
            if let e = r.error { error = e; pump(); return }
            error = nil
            let known = Set(entries.map(\.id))
            entries += r.entries.filter { !known.contains($0.id) }
            more = r.more
            pump()
        }
    }

    func toggle(_ id: String) { if revealed.contains(id) { revealed.remove(id) } else { revealed.insert(id) } }
}

private enum Mark { static let actor = "\u{1}", target = "\u{2}", name = "\u{3}", path = "\u{4}" }

struct HistoryView: View {
    @ObservedObject var model: HistoryModel
    @ObservedObject var sync = EnvSync.shared

    private static func parse(_ s: String) -> Date? {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let d = f.date(from: s) { return d }
        f.formatOptions = [.withInternetDateTime]
        return f.date(from: s)
    }

    private var locale: Locale { Locale(identifier: I18n.lang) }

    private func dayTitle(_ d: Date) -> String {
        let cal = Calendar.current
        if cal.isDateInToday(d) { return L("env.share.history.today") }
        if cal.isDateInYesterday(d) { return L("env.share.history.yesterday") }
        let f = DateFormatter()
        f.locale = locale
        f.dateStyle = .long
        f.timeStyle = .none
        return f.string(from: d)
    }

    private func clock(_ d: Date, seconds: Bool, date: Bool) -> String {
        let f = DateFormatter()
        f.locale = locale
        f.dateStyle = date ? .long : .none
        f.timeStyle = seconds ? .medium : .short
        return f.string(from: d)
    }

    /// Entries grouped by day, newest first.
    private var days: [(id: String, title: String, items: [EnvLogEntry])] {
        var out: [(id: String, title: String, items: [EnvLogEntry])] = []
        for e in model.entries {
            let t = Self.parse(e.at).map(dayTitle) ?? ""
            if let last = out.last, last.title == t { out[out.count - 1].items.append(e) } else { out.append((e.id, t, [e])) }
        }
        return out
    }

    var body: some View {
        let title = sync.share(model.id).map { sync.shown($0.title) } ?? ""
        VStack(alignment: .leading, spacing: 10) {
            Text(L("env.share.history.title", ["title": title])).font(.system(size: 16, weight: .semibold)).foregroundColor(Theme.cHi)
            if model.gone || sync.share(model.id) == nil {
                Text(L("env.share.history.gone")).font(.system(size: 12)).foregroundColor(Theme.cDim)
            } else if !model.loaded {
                Text(L("env.share.history.loading")).font(.system(size: 12)).foregroundColor(Theme.cDim)
            } else if model.entries.isEmpty {
                Text(model.error ?? L("env.share.history.empty")).font(.system(size: 12)).foregroundColor(model.error == nil ? Theme.cDim : Theme.cRed)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 4) {
                        ForEach(days, id: \.id) { day in
                            Text(day.title).font(.system(size: 11, weight: .semibold)).foregroundColor(Theme.cDim).padding(.top, 8)
                            ForEach(day.items) { row($0) }
                        }
                        if model.more {
                            Button(L("env.share.history.older")) { model.older() }.disabled(model.loading).padding(.top, 8)
                        }
                        if let e = model.error { Text(e).font(.system(size: 11)).foregroundColor(Theme.cRed) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            HStack { Spacer(); Button(L("common.close")) { NSApp.keyWindow?.close() }.keyboardShortcut(.defaultAction) }
        }
        .padding(20)
        .frame(width: 560, height: 520)
        .background(Theme.cBg)
        .onAppear { model.closed = false; model.refresh() }
        .onDisappear { model.closed = true }
        .onChange(of: sync.share(model.id) == nil) { gone in if gone { model.markGone() } }
        .onChange(of: sync.share(model.id)?.seq) { _ in model.refresh() }
        .onChange(of: sync.share(model.id)?.members) { _ in model.refresh() }
    }

    private func isValueKind(_ k: String) -> Bool { ["var_added", "var_changed", "var_deleted", "var_restored"].contains(k) }

    private func row(_ e: EnvLogEntry) -> some View {
        let d = Self.parse(e.at)
        let shown = !Streamer.on && model.revealed.contains(e.id)
        return HStack(alignment: .top, spacing: 8) {
            Face(name: e.actor?.name ?? "?", avatar: e.actor?.avatar, size: 20)
            VStack(alignment: .leading, spacing: 3) {
                sentence(e).font(.system(size: 12)).foregroundColor(Theme.cHi).fixedSize(horizontal: false, vertical: true)
                if isValueKind(e.kind), e.old != nil || e.new != nil { values(e, shown: shown).lineLimit(shown ? 4 : 1).truncationMode(.tail) }
            }
            Spacer(minLength: 8)
            if isValueKind(e.kind), e.old == nil, e.new == nil {
                Text(L("env.share.history.notKept")).font(.system(size: 11)).foregroundColor(Theme.cDim2)
            }
            if isValueKind(e.kind), e.old != nil || e.new != nil {
                Button(action: { model.toggle(e.id) }) {
                    Image(systemName: shown ? "eye.slash" : "eye").foregroundColor(Theme.cDim)
                }
                .buttonStyle(.plain)
                .disabled(Streamer.on)
                .help(Streamer.on ? L("env.share.history.streamer") : L(shown ? "env.share.history.hide" : "env.share.history.show"))
            }
            // Only the newest change of a variable can be brought back, and only while the API still allows it (14 days).
            if !Streamer.on, e.kind == "var_changed" || e.kind == "var_deleted", let p = e.path, let n = e.name,
               model.entries.first(where: { ($0.kind == "var_changed" || $0.kind == "var_deleted") && $0.path == p && $0.name == n })?.id == e.id,
               let base = sync.restorableVersion(shareId: model.id, path: p, name: n) {
                Button(L("env.share.history.restore")) {
                    if confirm(L("env.share.history.restore.title", ["name": n]), L("env.share.history.restore.text"), L("env.share.history.restore")) {
                        sync.restore(shareId: model.id, path: p, name: n, base: base)
                    }
                }
                .buttonStyle(.plain).font(.system(size: 11)).foregroundColor(Theme.cAccent)
            }
            Text(d.map { clock($0, seconds: false, date: false) } ?? "").font(.system(size: 11)).foregroundColor(Theme.cDim)
                .help(d.map { clock($0, seconds: true, date: true) } ?? "")
        }
        .padding(.vertical, 3)
    }

    private func values(_ e: EnvLogEntry, shown: Bool) -> Text {
        let mask = "•••••"
        func v(_ s: String?) -> String { shown ? (s ?? "—") : mask }
        let text: String = {
            switch e.kind {
            case "var_added": return v(e.new)
            case "var_deleted": return v(e.old)
            default: return e.old == nil ? v(e.new) : "\(v(e.old)) → \(v(e.new))"
            }
        }()
        return Text(text).font(.system(size: 11, design: .monospaced)).foregroundColor(Theme.cDim)
    }

    /// The sentence of an entry, its people in bold and its file and variable in code type.
    private func sentence(_ e: EnvLogEntry) -> Text {
        let gone = L("env.share.history.deleted")
        let actor = e.actor?.name ?? gone
        let target = e.target?.name ?? gone
        let enabledOnly = e.oldEnabled != e.newEnabled && e.newEnabled != nil && (e.old == e.new || e.old == nil || e.new == nil)
        var key = e.kind
        if e.kind == "invite_cancelled", e.actor == nil { key = "invite_expired" }
        if e.kind == "admin_off", e.actor != nil, e.actor?.id == e.target?.id { key = "admin_off_self" }
        if e.kind == "var_changed", enabledOnly { key = e.newEnabled == true ? "var_on" : "var_off" }
        let known: Set<String> = ["created", "invited", "joined", "declined", "invite_cancelled", "removed", "left", "admin_on", "admin_off", "admin_off_self", "invite_expired",
                                  "file_added", "file_removed", "var_added", "var_changed", "var_on", "var_off", "var_deleted", "var_restored"]
        let raw = L(known.contains(key) ? "env.share.history.k." + key : "env.share.history.k.other", [
            "actor": Mark.actor, "target": Mark.target, "name": Mark.name, "path": Mark.path, "count": e.count ?? 0,
        ])
        var out = Text("")
        var buf = ""
        func flush() { if !buf.isEmpty { out = out + Text(buf); buf = "" } }
        for ch in raw {
            switch String(ch) {
            case Mark.actor: flush(); out = out + Text(actor).fontWeight(.semibold)
            case Mark.target: flush(); out = out + Text(target).fontWeight(.semibold)
            case Mark.name: flush(); out = out + Text(Streamer.on ? Streamer.fake("title", e.name ?? "") : (e.name ?? "")).font(.system(size: 12, design: .monospaced))
            case Mark.path: flush(); out = out + Text(Streamer.on ? Streamer.fake("title", e.path ?? "") : (e.path ?? "")).font(.system(size: 12, design: .monospaced))
            default: buf.append(ch)
            }
        }
        flush()
        return out
    }
}
