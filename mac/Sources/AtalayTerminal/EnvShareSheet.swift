import AppKit
import SwiftUI

// The Share sheet: which friends get which env files of a project, and the friend picker the people view uses too.

// MARK: - Share sheet

@MainActor
final class ShareSheetModel: ObservableObject {
    struct VarRow: Identifiable {
        let id = UUID()
        var name: String
        var value: String
        var enabled: Bool
        var ticked = true
    }
    struct FileRow: Identifiable {
        var id: String { path }
        var path: String
        var ticked: Bool
        var prod: Bool
        var vars: [VarRow]
        var open = false
    }

    let folder: String
    let sync = EnvSync.shared
    @Published var files: [FileRow] = []
    @Published var loading = true
    @Published var chosen = Set<String>()
    @Published var query = ""
    @Published var busy = false
    @Published var error: String?
    @Published var adding = false
    @Published var done = false
    var root = ""
    var remotes: [String] = []
    @Published var title = ""
    var close: () -> Void = {}

    init(folder: String) { self.folder = folder }

    func load() {
        let folder = folder
        DispatchQueue.global(qos: .userInitiated).async {
            let root = EnvSync.rootOf(folder)
            let found = EnvFiles.discover(in: root).files.filter { $0.kind == .env && EnvFiles.canShare($0.rel) }
            let keys = EnvSync.remoteKeys(root)
            let rows: [FileRow] = found.map { f in
                let text = (try? EnvFiles.read(f.rel, in: root).text) ?? ""
                let eff = EnvSync.effective(EnvFiles.parse(text))
                let vars = eff.sorted { $0.key < $1.key }.map { VarRow(name: $0.key, value: $0.value.value, enabled: $0.value.enabled) }
                let prod = f.name.lowercased().contains("prod")
                return FileRow(path: f.rel, ticked: !prod, prod: prod, vars: vars)
            }
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    self.root = root
                    self.remotes = keys
                    self.title = (root as NSString).lastPathComponent
                    self.files = rows
                    self.loading = false
                }
            }
        }
    }

    var friends: [EnvPerson] {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        return sync.friends.filter { q.isEmpty || $0.name.lowercased().contains(q) }
    }

    /// Sharing is running or just finished: nothing in the sheet may change.
    var locked: Bool { busy || done }

    var canGo: Bool { !busy && !done && !chosen.isEmpty && files.contains { $0.ticked } }

    func go() {
        busy = true
        error = nil
        var out: [(path: String, vars: [(name: String, value: String, enabled: Bool)], onlyMe: [String])] = []
        for f in files where f.ticked {
            var send: [(name: String, value: String, enabled: Bool)] = [], mine: [String] = []
            for v in f.vars {
                if v.ticked && EnvSync.sendable(v.name, v.value) { send.append((v.name, v.value, v.enabled)) } else { mine.append(v.name) }
            }
            out.append((f.path, send, mine))
        }
        Task {
            let e = await sync.create(title: title, remotes: remotes, members: Array(chosen), root: root, files: out)
            busy = false
            if let e { error = e; return }
            done = true
            try? await Task.sleep(nanoseconds: 700_000_000)
            // The people window of the new share takes the sheet's place (it closes the sheet).
            if let l = sync.link(for: folder) { EnvShareWindow.show(manage: l.share, folder: folder) } else { close() }
        }
    }
}

private struct FadeMetrics: PreferenceKey {
    static var defaultValue = CGPoint.zero
    static func reduce(value: inout CGPoint, nextValue: () -> CGPoint) { value = nextValue() }
}

/// A bordered scrolling box. A fade at its bottom edge says "more below". `grow`: takes all the room it is given (at least `minHeight`);
/// otherwise it is as tall as its content, up to `maxHeight`.
private struct FadeScroll<C: View>: View {
    var grow = false
    var minHeight: CGFloat = 0
    var maxHeight: CGFloat = 200
    @ViewBuilder var content: C
    @State private var m = CGPoint.zero

    var body: some View {
        GeometryReader { geo in
            ScrollView {
                content
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(GeometryReader { g in
                        Color.clear.preference(key: FadeMetrics.self, value: CGPoint(x: g.frame(in: .named("fade")).minY, y: g.size.height))
                    })
            }
            .coordinateSpace(name: "fade")
            .onPreferenceChange(FadeMetrics.self) { m = $0 }
            .overlay(alignment: .bottom) {
                if m.y + m.x - geo.size.height > 4 {
                    LinearGradient(colors: [Theme.cBg.opacity(0), Theme.cBg.opacity(0.95)], startPoint: .top, endPoint: .bottom)
                        .frame(height: 28).allowsHitTesting(false)
                }
            }
        }
        .frame(minHeight: grow ? minHeight : nil, maxHeight: grow ? .infinity : nil)
        .frame(height: grow ? nil : min(max(m.y, 1), maxHeight))
        .background(RoundedRectangle(cornerRadius: 8).fill(Theme.cPanel.opacity(0.35)))
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(Theme.cLine, lineWidth: 1))
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }
}

/// A picked person: picture, name and a × that takes them off again.
private struct PersonChip: View {
    let person: EnvPerson
    let enabled: Bool
    let remove: () -> Void
    var body: some View {
        HStack(spacing: 5) {
            Face(name: person.name, avatar: person.avatar, size: 18)
            Text(person.name).font(.system(size: 12)).foregroundColor(Theme.cHi).lineLimit(1)
            Button(action: remove) { Image(systemName: "xmark.circle.fill").foregroundColor(Theme.cDim) }
                .buttonStyle(.plain).disabled(!enabled)
                .help(L("env.share.picker.remove", ["name": person.name]))
        }
        .padding(.leading, 4).padding(.trailing, 6).padding(.vertical, 3)
        .background(Capsule().fill(Theme.cAccent.opacity(0.18)))
        .overlay(Capsule().stroke(Theme.cLine, lineWidth: 1))
    }
}

private struct FriendRow: View {
    let person: EnvPerson
    let picked: Bool
    let enabled: Bool
    let tap: () -> Void
    @State private var hover = false
    var body: some View {
        Button(action: tap) {
            HStack(spacing: 10) {
                Face(name: person.name, avatar: person.avatar, size: 28)
                Text(person.name).foregroundColor(Theme.cHi).lineLimit(1)
                if let t = person.tag { Text("#" + String(format: "%04d", t)).foregroundColor(Theme.cDim2).font(.system(size: 11)) }
                Spacer()
                if picked { Text(L("env.share.picker.added")).font(.system(size: 11)).foregroundColor(Theme.cDim) }
                Image(systemName: picked ? "checkmark.circle.fill" : "circle").font(.system(size: 17))
                    .foregroundColor(picked ? Theme.cAccent : Theme.cDim2)
            }
            .padding(.horizontal, 10)
            .frame(height: 44)
            .background(picked ? Theme.cAccent.opacity(0.14) : (hover && enabled ? Theme.cHi.opacity(0.07) : Color.clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .onHover { hover = $0 }
    }
}

/// Choosing friends: the picked ones as chips on top (so the choice shows even when the list scrolls), a search, a count and a
/// bordered list of 44 pt rows.
struct FriendPicker: View {
    @Binding var query: String
    /// The friends that match the search.
    let people: [EnvPerson]
    /// Every friend that may be picked (the chips come from here).
    let pool: [EnvPerson]
    @Binding var chosen: Set<String>
    let multi: Bool
    let empty: Bool
    var enabled = true
    var grow = true

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if empty {
                Text(L("env.share.sheet.noFriends")).font(.system(size: 12)).foregroundColor(Theme.cDim)
            } else {
                recipients
                TextField(L("env.share.sheet.search"), text: $query).textFieldStyle(.roundedBorder).disabled(!enabled)
                Text(countText).font(.system(size: 11)).foregroundColor(Theme.cDim)
                if people.isEmpty {
                    Text(L("env.share.picker.none", ["query": query])).font(.system(size: 12)).foregroundColor(Theme.cDim).padding(.vertical, 6)
                    if grow { Spacer(minLength: 0) }
                } else {
                    FadeScroll(grow: grow, minHeight: 44 * 5, maxHeight: 44 * 5) {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            ForEach(people, id: \.id) { p in
                                FriendRow(person: p, picked: chosen.contains(p.id), enabled: enabled) { toggle(p.id) }
                            }
                        }
                    }
                }
            }
        }
    }

    private var countText: String { L("env.share.picker.count", ["count": pool.count]) }

    private func toggle(_ id: String) {
        if chosen.contains(id) { chosen.remove(id) } else { if !multi { chosen = [] }; chosen.insert(id) }
    }

    private var recipients: some View {
        let picked = pool.filter { chosen.contains($0.id) }
        return HStack(alignment: .top, spacing: 8) {
            Text(L("env.share.picker.to")).font(.system(size: 12)).foregroundColor(Theme.cDim).padding(.top, 4)
            if picked.isEmpty {
                Text(L("env.share.picker.hint")).font(.system(size: 12)).foregroundColor(Theme.cDim2).padding(.top, 4)
            } else {
                FlowLayout(spacing: 6) {
                    ForEach(picked, id: \.id) { p in PersonChip(person: p, enabled: enabled) { chosen.remove(p.id) } }
                }
            }
            Spacer(minLength: 0)
        }
        .padding(8)
        .frame(maxWidth: .infinity, minHeight: 36, alignment: .leading)
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(Theme.cLine, lineWidth: 1))
    }
}

// MARK: - Share sheet view

struct ShareSheetView: View {
    @ObservedObject var model: ShareSheetModel
    @ObservedObject var sync = EnvSync.shared

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 2) {
                Text(L("env.share.sheet.title")).font(.system(size: 16, weight: .semibold)).foregroundColor(Theme.cHi)
                Text(L("env.share.sheet.project", ["title": sync.shown(model.title)])).font(.system(size: 12)).foregroundColor(Theme.cDim)
            }
            Section_(title: L("env.share.sheet.friends"), content: AnyView(
                FriendPicker(query: $model.query, people: model.friends, pool: sync.friends, chosen: $model.chosen, multi: true, empty: sync.friends.isEmpty, enabled: !model.locked)
            ))
            .frame(maxHeight: .infinity, alignment: .top)
            Section_(title: L("env.share.sheet.files"), content: AnyView(filesList))
            HStack(alignment: .top, spacing: 6) {
                Image(systemName: "info.circle").font(.system(size: 12)).foregroundColor(Theme.cDim)
                Text(L("env.share.sheet.info")).font(.system(size: 11)).foregroundColor(Theme.cDim).fixedSize(horizontal: false, vertical: true)
            }
            .help(L("env.share.sheet.note") + "\n" + L("env.share.sheet.stored"))
            if let e = model.error {
                Text(e).font(.system(size: 12)).foregroundColor(Theme.cRed).fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Spacer()
                Button(L("common.cancel")) { model.close() }.keyboardShortcut(.cancelAction).disabled(model.locked)
                ProgressButton(title: model.error == nil ? goTitle : L("env.share.sheet.retry"), busyTitle: L("env.share.sheet.sharing"),
                               doneTitle: L("env.share.sheet.shared"), busy: model.busy, done: model.done, enabled: model.canGo) { model.go() }
            }
        }
        .padding(20)
        .frame(minWidth: 500, maxWidth: .infinity, minHeight: 640, maxHeight: .infinity)
        .background(Theme.cBg)
    }

    private var goTitle: String {
        let n = model.chosen.count
        if n == 1, let p = sync.friends.first(where: { model.chosen.contains($0.id) }) { return L("env.share.sheet.go_one", ["name": p.name]) }
        return L("env.share.sheet.go_other", ["count": max(n, 2)])
    }

    @ViewBuilder
    private var filesList: some View {
        if model.loading {
            ProgressView().controlSize(.small)
        } else if model.files.isEmpty {
            Text(L("env.share.sheet.noFiles")).font(.system(size: 12)).foregroundColor(Theme.cDim)
        } else {
            FadeScroll(grow: false, maxHeight: 5 * 34) {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach($model.files) { $f in
                        VStack(alignment: .leading, spacing: 4) {
                            HStack(spacing: 8) {
                                Toggle(isOn: $f.ticked) { Text(f.path).font(.mono(11.5)).foregroundColor(Theme.cHi) }.toggleStyle(.checkbox).disabled(model.locked)
                                Spacer()
                                Button(action: { f.open.toggle() }) {
                                    Text(L("env.variables", ["count": f.vars.count])).font(.system(size: 11)).foregroundColor(Theme.cAccent)
                                }.buttonStyle(.plain)
                                let mine = f.vars.filter { !$0.ticked }.count
                                if mine > 0 { Text(L("env.share.sheet.file.onlyMe", ["count": mine])).font(.system(size: 11)).foregroundColor(Theme.cDim) }
                            }
                            if f.prod { Text(L("env.share.sheet.file.prodHint")).font(.system(size: 11)).foregroundColor(Theme.cAmber).padding(.leading, 22) }
                            if f.open {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(L("env.share.sheet.names")).font(.system(size: 11)).foregroundColor(Theme.cDim)
                                    ForEach($f.vars) { $v in
                                        Toggle(isOn: $v.ticked) { Text(v.name).font(.mono(11)).foregroundColor(Theme.cText) }.toggleStyle(.checkbox).disabled(model.locked)
                                    }
                                }
                                .padding(.leading, 22)
                            }
                        }
                        .padding(.horizontal, 10).padding(.vertical, 8)
                    }
                }
            }
        }
    }
}
