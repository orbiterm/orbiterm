import AppKit
import SwiftUI

// The screens of the shared env (EnvSync.swift): the Share sheet and its manage view, the window an invite opens ("where do the
// files go"), and the bands the env view shows. Values reach these only as far as they are needed (what the user ticks to send, a
// count of names that differ); they stay in memory and go nowhere but the API call the user asked for.

/// A folder as the windows say it: with the streamer on, the made-up one the dashboard uses.
@MainActor
private func folderText(_ path: String) -> String { Streamer.on ? Streamer.folder(path) : tildify(path) }

@MainActor
private func openWindow(_ w: NSWindow) {
    w.center()
    NSApp.activate(ignoringOtherApps: true)
    w.makeKeyAndOrderFront(nil)
}

@MainActor
private func makeWindow<V: View>(_ title: String, width: CGFloat, height: CGFloat, resizable: Bool = false, _ view: V) -> NSWindow {
    let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: height), styleMask: resizable ? [.titled, .closable, .resizable] : [.titled, .closable], backing: .buffered, defer: false)
    w.title = title
    w.isReleasedWhenClosed = false
    w.appearance = NSAppearance(named: .darkAqua)
    w.backgroundColor = Theme.bg
    w.contentView = NSHostingView(rootView: view)
    return w
}

@MainActor
private func confirm(_ title: String, _ text: String, _ button: String) -> Bool {
    let a = NSAlert()
    a.messageText = title
    a.informativeText = text
    a.addButton(withTitle: button)
    a.addButton(withTitle: L("common.cancel"))
    return a.runModal() == .alertFirstButtonReturn
}

private struct Face: View {
    let name: String
    let avatar: String?
    var size: CGFloat = 22
    var body: some View {
        ZStack {
            Circle().fill(Theme.cAccent.opacity(0.28))
            Text(String(name.trimmingCharacters(in: .whitespaces).prefix(1)).uppercased()).font(.system(size: size * 0.5, weight: .semibold)).foregroundColor(Theme.cHi)
            if let avatar, let url = URL(string: avatar) {
                AsyncImage(url: url) { img in img.resizable().scaledToFill() } placeholder: { Color.clear }.clipShape(Circle())
            }
        }
        .frame(width: size, height: size)
    }
}

private struct Section_: View {
    let title: String
    let content: AnyView
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.system(size: 11, weight: .semibold)).foregroundColor(Theme.cDim)
            content
        }
    }
}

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

// MARK: - Small building blocks of the share windows

/// Chips and tags that wrap onto the next line.
private struct FlowLayout: Layout {
    var spacing: CGFloat = 6

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let w = proposal.width ?? 400
        var x: CGFloat = 0, y: CGFloat = 0, rowH: CGFloat = 0, maxX: CGFloat = 0
        for s in subviews {
            let sz = s.sizeThatFits(.unspecified)
            if x > 0 && x + sz.width > w { y += rowH + spacing; x = 0; rowH = 0 }
            x += sz.width + spacing
            rowH = max(rowH, sz.height)
            maxX = max(maxX, x - spacing)
        }
        return CGSize(width: maxX, height: y + rowH)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX, y = bounds.minY, rowH: CGFloat = 0
        for s in subviews {
            let sz = s.sizeThatFits(.unspecified)
            if x > bounds.minX && x + sz.width > bounds.maxX { y += rowH + spacing; x = bounds.minX; rowH = 0 }
            s.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(sz))
            x += sz.width + spacing
            rowH = max(rowH, sz.height)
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

/// A small text tag (role, state). Words, never colour alone.
private struct Tag: View {
    let text: String
    var body: some View {
        Text(text.prefix(1).uppercased() + text.dropFirst()).font(.system(size: 11, weight: .medium)).foregroundColor(Theme.cText)
            .padding(.horizontal, 7).padding(.vertical, 2)
            .background(Capsule().fill(Theme.cDim.opacity(0.14)))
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
private struct FriendPicker: View {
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

/// A primary button that shows its work: a spinner and a present-tense word while it runs, a check when done.
private struct ProgressButton: View {
    let title: String
    let busyTitle: String
    let doneTitle: String
    let busy: Bool
    let done: Bool
    let enabled: Bool
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                if busy { ProgressView().controlSize(.small) }
                if done { Image(systemName: "checkmark") }
                Text(done ? doneTitle : (busy ? busyTitle : title))
            }
            .frame(minWidth: 130)
        }
        .keyboardShortcut(.defaultAction)
        .disabled(!enabled || busy || done)
    }
}

// MARK: - Share sheet view

private struct ShareSheetView: View {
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

// MARK: - Manage view

@MainActor
final class ManageModel: ObservableObject {
    let id: String
    @Published var query = ""
    @Published var pick = Set<String>()
    @Published var adding = false
    @Published var error: String?
    @Published var busy = false
    @Published var invited = false
    @Published var rowBusy = Set<String>()
    @Published var rowError: [String: String] = [:]
    @Published var onlyMeOpen = false
    var close: () -> Void = {}
    init(id: String) { self.id = id }
}

private struct ManageView: View {
    @ObservedObject var model: ManageModel
    @ObservedObject var sync = EnvSync.shared

    var body: some View {
        if let s = sync.share(model.id) {
            let owner = sync.isOwner(s)
            let manager = sync.canManage(s)
            let waiting = s.members.filter { $0.invited == true && $0.owner != true && $0.id != s.owner.id }
            let inside = s.members.filter { $0.invited != true && $0.owner != true && $0.id != s.owner.id }
            VStack(alignment: .leading, spacing: 14) {
                header(s)
                ScrollView {
                    VStack(alignment: .leading, spacing: 16) {
                        Section_(title: L("env.share.manage.people"), content: AnyView(VStack(alignment: .leading, spacing: 2) {
                            person(s.owner.name, s.owner.avatar, role: L("env.share.manage.owner"), id: s.owner.id, s: s)
                            ForEach(inside, id: \.id) { m in
                                person(m.name, m.avatar, role: m.admin == true ? L("env.share.manage.admin") : L("env.share.manage.member"), id: m.id, s: s, member: m)
                            }
                        }))
                        if !waiting.isEmpty {
                            Section_(title: L("env.share.manage.waiting"), content: AnyView(VStack(alignment: .leading, spacing: 2) {
                                ForEach(waiting, id: \.id) { m in person(m.name, m.avatar, role: L("env.share.manage.invited"), id: m.id, s: s, member: m) }
                            }))
                        }
                        if manager { addArea(s) }
                        onlyMe(s)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.trailing, 4)
                }
                if let e = model.error { Text(e).font(.system(size: 12)).foregroundColor(Theme.cRed) }
                HStack {
                    Button(L("env.share.manage.history")) { EnvHistoryWindow.show(shareId: s.id) }
                    Spacer()
                    if owner {
                        Button(L("env.share.manage.stop")) { stop(s) }.foregroundColor(Theme.cRed)
                    } else {
                        Button(L("env.share.manage.leave")) { leave(s) }.foregroundColor(Theme.cRed)
                    }
                    Button(L("common.close")) { model.close() }.keyboardShortcut(.defaultAction)
                }
            }
            .padding(20)
            .frame(minWidth: 480, maxWidth: .infinity, minHeight: 560, maxHeight: .infinity)
            .background(Theme.cBg)
        } else {
            Color.clear.frame(width: 480, height: 120).onAppear { model.close() }
        }
    }

    private func header(_ s: EnvShare) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(sync.shown(s.title)).font(.system(size: 16, weight: .semibold)).foregroundColor(Theme.cHi).lineLimit(1)
            if !s.paths.isEmpty {
                FlowLayout(spacing: 6) {
                    ForEach(s.paths, id: \.self) { p in
                        Text(sync.shown(p)).font(.system(size: 11, design: .monospaced)).foregroundColor(Theme.cText)
                            .padding(.horizontal, 7).padding(.vertical, 2)
                            .background(RoundedRectangle(cornerRadius: 5).fill(Theme.cDim.opacity(0.14)))
                    }
                }
            }
            HStack(spacing: 6) {
                if sync.online && sync.syncing { ProgressView().controlSize(.mini) }
                else { Image(systemName: sync.online ? "checkmark.circle" : "wifi.slash").font(.system(size: 11)) }
                Text(L(!sync.online ? "env.share.offline" : sync.syncing ? "env.share.syncing" : "env.share.synced"))
            }
            .font(.system(size: 11)).foregroundColor(sync.online ? Theme.cDim : Theme.cAmber)
        }
    }

    @ViewBuilder
    private func addArea(_ s: EnvShare) -> some View {
        if model.adding {
            VStack(alignment: .leading, spacing: 10) {
                Text(L("env.share.manage.add")).font(.system(size: 11, weight: .semibold)).foregroundColor(Theme.cDim)
                FriendPicker(query: $model.query, people: addable(s), pool: addable(s, filtered: false), chosen: $model.pick, multi: true,
                             empty: addable(s, filtered: false).isEmpty, enabled: !model.busy && !model.invited, grow: false)
                if let e = model.error { Text(e).font(.system(size: 12)).foregroundColor(Theme.cRed) }
                HStack {
                    Spacer()
                    Button(L("common.cancel")) { model.adding = false; model.pick = []; model.error = nil }.disabled(model.busy || model.invited)
                    ProgressButton(title: inviteTitle, busyTitle: L("env.share.manage.inviting"), doneTitle: L("env.share.manage.invitedDone"),
                                   busy: model.busy, done: model.invited, enabled: !model.pick.isEmpty) { add(s) }
                }
            }
        } else {
            Button(action: { model.adding = true; model.error = nil }) { Label(L("env.share.manage.add"), systemImage: "person.badge.plus") }
        }
    }

    private var inviteTitle: String {
        let n = model.pick.count
        return n > 1 ? L("env.share.manage.invite_other", ["count": n]) : L("env.share.manage.invite_one")
    }

    /// Names kept only on this computer, per file: never sent, never changed by a friend. One can be added from the file's own names.
    @ViewBuilder
    private func onlyMe(_ s: EnvShare) -> some View {
        let files = sync.onlyMeFiles(shareId: s.id)
        if !files.isEmpty {
            DisclosureGroup(isExpanded: $model.onlyMeOpen) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(L("env.share.manage.onlyMe.hint")).font(.system(size: 11)).foregroundColor(Theme.cDim).fixedSize(horizontal: false, vertical: true)
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(files) { f in
                            VStack(alignment: .leading, spacing: 3) {
                                HStack {
                                    Text(sync.shown(f.path)).font(.system(size: 11, design: .monospaced)).foregroundColor(Theme.cText)
                                    Spacer()
                                    if !f.others.isEmpty {
                                        Menu(L("env.share.manage.onlyMe.add")) {
                                            ForEach(f.others, id: \.self) { n in Button(n) { sync.setLocal(shareId: s.id, path: f.path, name: n, local: true) } }
                                        }
                                        .menuStyle(.borderlessButton).fixedSize()
                                    }
                                }
                                ForEach(f.mine, id: \.self) { n in
                                    HStack {
                                        Image(systemName: "lock.fill").font(.system(size: 9)).foregroundColor(Theme.cDim)
                                        Text(n).font(.system(size: 11, design: .monospaced)).foregroundColor(Theme.cText)
                                        Spacer()
                                        Button(L("env.share.manage.onlyMe.remove")) { sync.setLocal(shareId: s.id, path: f.path, name: n, local: false) }
                                            .buttonStyle(.plain).font(.system(size: 11)).foregroundColor(Theme.cAccent)
                                    }
                                    .padding(.leading, 12)
                                }
                            }
                        }
                    }
                }
                .padding(.top, 6)
            } label: {
                Text(L("env.share.manage.onlyMe.title")).font(.system(size: 12, weight: .semibold)).foregroundColor(Theme.cHi)
            }
        }
    }

    private func addable(_ s: EnvShare, filtered: Bool = true) -> [EnvPerson] {
        let inside = Set(s.members.map(\.id) + [s.owner.id])
        let q = filtered ? model.query.trimmingCharacters(in: .whitespaces).lowercased() : ""
        return sync.friends.filter { !inside.contains($0.id) && (q.isEmpty || $0.name.lowercased().contains(q)) }
    }

    /// One person. The actions sit at the end of their own row, and only the ones this account may do on them.
    private func person(_ name: String, _ avatar: String?, role: String, id: String, s: EnvShare, member: EnvMember? = nil) -> some View {
        let me = sync.accountId
        let isOwnerRow = id == s.owner.id
        let pending = member?.invited == true
        let theirAdmin = !isOwnerRow && member?.admin == true && !pending
        let iOwn = sync.isOwner(s)
        let iAdmin = sync.canManage(s)
        let mine = id == me
        // What may be done on this row (API rules: yoneticiler-gecmis.md, Yetkiler).
        let canPromote = iAdmin && !isOwnerRow && !pending && !theirAdmin
        let canDemote = !isOwnerRow && theirAdmin && (iOwn || mine)
        let canCancel = iAdmin && pending
        let canRemove = !pending && !isOwnerRow && !mine && (iOwn || (iAdmin && !theirAdmin))
        let busy = model.rowBusy.contains(id)
        return VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 10) {
                Face(name: name, avatar: avatar, size: 32)
                Text(name).foregroundColor(Theme.cHi).lineLimit(1)
                Tag(text: role)
                Spacer()
                if busy {
                    ProgressView().controlSize(.small)
                } else {
                    if canCancel { Button(L("env.share.manage.takeBack")) { cancel(id, name) }.buttonStyle(.link) }
                    if canPromote || canDemote || canRemove {
                        Menu {
                            if canPromote { Button(L("env.share.manage.makeAdmin")) { setAdmin(id, true, name) } }
                            if canDemote { Button(L(mine ? "env.share.manage.stopAdmin" : "env.share.manage.removeAdmin")) { setAdmin(id, false, name) } }
                            if canRemove { Button(L("env.share.manage.remove")) { remove(id, name) } }
                        } label: {
                            Image(systemName: "ellipsis.circle").font(.system(size: 16)).foregroundColor(Theme.cDim)
                        }
                        .menuStyle(.borderlessButton)
                        .menuIndicator(.hidden)
                        .fixedSize()
                        .help(L("env.share.manage.actions", ["name": name]))
                    }
                }
            }
            .frame(minHeight: 44)
            if let e = model.rowError[id] {
                Text(e).font(.system(size: 11)).foregroundColor(Theme.cRed).padding(.leading, 42).padding(.bottom, 4)
            }
        }
    }

    /// One row action: a spinner on its row while it runs, an inline message under it if it fails.
    private func run(_ row: String, _ op: @escaping () async -> String?) {
        model.rowBusy.insert(row)
        model.rowError[row] = nil
        Task {
            let e = await op()
            model.rowBusy.remove(row)
            model.rowError[row] = e
        }
    }

    private func add(_ s: EnvShare) {
        let ids = Array(model.pick)
        guard !ids.isEmpty else { return }
        model.busy = true
        model.error = nil
        Task {
            for f in ids {
                if let e = await sync.addMember(s.id, friend: f) { model.error = e; break }
                model.pick.remove(f)
            }
            model.busy = false
            if model.error == nil {
                model.invited = true
                try? await Task.sleep(nanoseconds: 800_000_000)
                model.invited = false
                model.adding = false
                model.pick = []
                model.query = ""
            }
        }
    }

    private func remove(_ member: String, _ name: String) {
        guard confirm(L("env.share.remove.title", ["name": name]), L("env.share.keepNote"), L("env.share.manage.remove")) else { return }
        run(member) { await self.sync.removeMember(self.model.id, member: member) }
    }

    private func cancel(_ member: String, _ name: String) {
        guard confirm(L("env.share.cancelInvite.title", ["name": name]), L("env.share.cancelInvite.text"), L("env.share.manage.cancelInvite")) else { return }
        run(member) { await self.sync.removeMember(self.model.id, member: member) }
    }

    private func setAdmin(_ member: String, _ on: Bool, _ name: String) {
        if !on {
            let mine = member == sync.accountId
            guard confirm(L(mine ? "env.share.stopAdmin.title" : "env.share.removeAdmin.title", ["name": name]), L(mine ? "env.share.stopAdmin.text" : "env.share.removeAdmin.text"),
                          L(mine ? "env.share.manage.stopAdmin" : "env.share.manage.removeAdmin")) else { return }
        }
        run(member) { await self.sync.setAdmin(self.model.id, member: member, admin: on) }
    }

    private func stop(_ s: EnvShare) {
        guard confirm(L("env.share.stop.title", ["title": sync.shown(s.title)]), L("env.share.stop.text"), L("env.share.manage.stop")) else { return }
        Task { model.error = await sync.stopSharing(s.id); if model.error == nil { model.close() } }
    }

    private func leave(_ s: EnvShare) {
        guard confirm(L("env.share.leave.title", ["title": sync.shown(s.title)]), L("env.share.leave.text"), L("env.share.manage.leave")) else { return }
        Task {
            if let me = sync.accountId { model.error = await sync.removeMember(s.id, member: me) }
            if model.error == nil { model.close() }
        }
    }
}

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

private struct HistoryView: View {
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

@MainActor
enum EnvHistoryWindow {
    private static var window: NSWindow?
    private static var model: HistoryModel?

    /// Streamer mode turned on: every shown value hides at once and names redraw.
    static func streamerChanged(_ on: Bool) {
        guard let m = model else { return }
        if on { m.revealed = [] }
        m.objectWillChange.send()
    }

    static func show(shareId: String) {
        window?.close()
        let m = HistoryModel(id: shareId)
        model = m
        let w = makeWindow(L("env.share.manage.history"), width: 560, height: 520, HistoryView(model: m))
        window = w
        openWindow(w)
    }
}

@MainActor
enum EnvShareWindow {
    private static var window: NSWindow?

    /// The Share sheet for a folder (`manage` nil), or the manage view of the share the folder is in.
    static func show(manage: EnvShare?, folder: String) {
        window?.close()
        let w: NSWindow
        if let manage {
            let m = ManageModel(id: manage.id)
            w = makeWindow(L("env.share.manage.title"), width: 520, height: 620, resizable: true, ManageView(model: m))
            m.close = { [weak w] in w?.close() }
        } else {
            let m = ShareSheetModel(folder: folder)
            w = makeWindow(L("env.share.sheet.title"), width: 540, height: 720, resizable: true, ShareSheetView(model: m))
            m.close = { [weak w] in w?.close() }
            m.load()
        }
        window = w
        openWindow(w)
    }
}

// MARK: - The window an invite opens

@MainActor
final class LinkModel: ObservableObject {
    struct Preview: Identifiable {
        var id: String { path }
        var path: String
        var creates = false
        var noFolder: String?
        var total = 0
        var same = 0
        var different: [String] = []
        var mine = 0
        var danger: [String] = []
    }

    let share: EnvShare
    let snapshot: [String: [String: EnvRemote]]
    let sync = EnvSync.shared
    @Published var candidates: [(known: EnvSync.Known, same: Bool)] = []
    @Published var root: String?
    @Published var previews: [Preview] = []
    @Published var keepMine = Set<String>()
    @Published var danger = Set<String>()
    @Published var linkedElsewhere = false
    @Published var searched = false
    var close: () -> Void = {}
    private let preselect: String?
    /// Opened by a fresh invite: only then may "I don't want this" leave the share (for everyone's computers of this account).
    let invite: Bool

    init(share: EnvShare, snapshot: [String: [String: EnvRemote]], preselect: String?, invite: Bool) {
        self.share = share
        self.snapshot = snapshot
        self.preselect = preselect
        self.invite = invite
    }

    /// The owner never leaves from here, and a share that was accepted already is only left alone on this folder.
    var canLeave: Bool { invite && share.owner.id != sync.accountId }

    func load() {
        sync.knownRoots { [self] roots in
            let m = sync.matches(share, among: roots)
            candidates = m.same.map { ($0, true) } + m.hint.map { ($0, false) }
            searched = true
            if let p = preselect { choose(p) } else if let first = m.same.first { choose(first.root) }
        }
    }

    func choose(_ path: String) {
        let r = EnvSync.rootOf(path)
        if let other = sync.linkedRoots()[r], other != share.id { linkedElsewhere = true; return }
        linkedElsewhere = false
        root = r
        keepMine = []
        danger = []
        compute(r)
    }

    func pickFolder() {
        let p = NSOpenPanel()
        p.canChooseDirectories = true
        p.canChooseFiles = false
        p.allowsMultipleSelection = false
        p.prompt = L("env.share.accept.choose")
        guard p.runModal() == .OK, let url = p.url else { return }
        choose(url.path)
    }

    private func compute(_ root: String) {
        let paths = share.paths
        let snap = snapshot
        DispatchQueue.global(qos: .userInitiated).async {
            var out: [Preview] = []
            for path in paths {
                var p = Preview(path: path)
                let theirs = (snap[path] ?? [:]).filter { !$0.value.deleted }
                p.total = theirs.count
                if let c = try? EnvFiles.read(path, in: root) {
                    let eff = EnvSync.effective(EnvFiles.parse(c.text))
                    for (n, r) in theirs.sorted(by: { $0.key < $1.key }) {
                        let l = eff[n]
                        let same = l != nil && EnvSync.same(l!.value, r.value) && l!.enabled == r.enabled
                        if same { p.same += 1 } else if l != nil { p.different.append(n) }
                        if !same && EnvSync.isDangerous(n) { p.danger.append(n) }
                    }
                    p.mine = eff.keys.filter { theirs[$0] == nil }.count
                } else {
                    p.creates = true
                    let dir = (path as NSString).deletingLastPathComponent
                    if !dir.isEmpty {
                        var isDir: ObjCBool = false
                        if !(FileManager.default.fileExists(atPath: (root as NSString).appendingPathComponent(dir), isDirectory: &isDir) && isDir.boolValue) { p.noFolder = dir }
                    }
                    p.danger = theirs.keys.filter(EnvSync.isDangerous).sorted()
                }
                out.append(p)
            }
            DispatchQueue.main.async { MainActor.assumeIsolated { self.previews = out } }
        }
    }

    func add() {
        guard let root else { return }
        let key = { (path: String, n: String) in path + "\u{1}" + n }
        var mine = Set<String>()
        for p in previews { for n in p.different where keepMine.contains(key(p.path, n)) { mine.insert(key(p.path, n)) } }
        sync.link(share.id, root: root, initial: EnvInitial(auto: false, link: true, mine: mine, danger: danger))
        close()
    }

    func leave() {
        guard canLeave, confirm(L("env.share.leave.title", ["title": sync.shown(share.title)]), L("env.share.leave.text"), L("env.share.manage.leave")) else { return }
        Task {
            if let me = sync.accountId { _ = await sync.removeMember(share.id, member: me) }
            close()
        }
    }

    /// "Not here": this folder only; the share stays everywhere else and the offer for this folder is not made again.
    func notHere() {
        if let root { sync.dismissOffer(share.id, root: root) }
        close()
    }
}

private struct LinkView: View {
    @ObservedObject var model: LinkModel
    @ObservedObject var sync = EnvSync.shared

    var body: some View {
        let s = model.share
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 2) {
                Text(L("env.share.accept.title", ["name": s.owner.name])).font(.system(size: 16, weight: .semibold)).foregroundColor(Theme.cHi)
                Text(L("env.share.accept.subtitle", ["title": sync.shown(s.title), "files": L("env.share.files", ["count": s.files.count]), "vars": L("env.variables", ["count": s.vars])]))
                    .font(.system(size: 12)).foregroundColor(Theme.cDim)
            }
            Section_(title: L("env.share.accept.folder"), content: AnyView(folderRow))
            if model.root != nil { ScrollView { VStack(alignment: .leading, spacing: 10) { ForEach(model.previews) { preview($0) } } }.frame(maxHeight: 230) }
            HStack {
                if model.canLeave {
                    Button(L("env.share.accept.leave")) { model.leave() }.foregroundColor(Theme.cRed)
                } else {
                    Button(L("env.share.offer.dismiss")) { model.notHere() }.help(L("env.share.notHere.help"))
                }
                Spacer()
                Button(L("env.share.accept.later")) { model.close() }.keyboardShortcut(.cancelAction).help(L("env.share.accept.later.help"))
                Button(L("env.share.accept.go")) { model.add() }.keyboardShortcut(.defaultAction).disabled(model.root == nil)
            }
        }
        .padding(20)
        .frame(width: 500)
        .background(Theme.cBg)
        .onAppear { model.load() }
    }

    @ViewBuilder
    private var folderRow: some View {
        VStack(alignment: .leading, spacing: 6) {
            if model.candidates.isEmpty && model.root == nil {
                if model.searched { Text(L("env.share.accept.none")).font(.system(size: 12)).foregroundColor(Theme.cDim) }
            }
            ForEach(model.candidates, id: \.known.root) { c in
                Button(action: { model.choose(c.known.root) }) {
                    HStack(spacing: 8) {
                        Image(systemName: model.root == c.known.root ? "largecircle.fill.circle" : "circle").foregroundColor(model.root == c.known.root ? Theme.cAccent : Theme.cDim2)
                        Text(folderText(c.known.root)).font(.mono(11.5)).foregroundColor(Theme.cHi).lineLimit(1).truncationMode(.middle)
                        Text(c.same ? L("env.share.accept.sameRepo") : L("env.share.accept.maybe")).font(.system(size: 11)).foregroundColor(Theme.cDim)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            if let r = model.root, !model.candidates.contains(where: { $0.known.root == r }) {
                Text(folderText(r)).font(.mono(11.5)).foregroundColor(Theme.cHi)
            }
            if model.linkedElsewhere { Text(L("env.share.accept.linked")).font(.system(size: 11)).foregroundColor(Theme.cAmber) }
            Button(model.candidates.isEmpty && model.root == nil ? L("env.share.accept.choose") : L("env.share.accept.change")) { model.pickFolder() }
        }
    }

    private func preview(_ p: LinkModel.Preview) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(p.path).font(.mono(11.5).weight(.semibold)).foregroundColor(Theme.cHi)
            if let dir = p.noFolder {
                Text(L("env.share.accept.noFolder", ["dir": dir, "file": (p.path as NSString).lastPathComponent])).font(.system(size: 11)).foregroundColor(Theme.cAmber)
            } else if p.creates {
                Text(L("env.share.accept.create", ["file": (p.path as NSString).lastPathComponent, "vars": L("env.variables", ["count": p.total])])).font(.system(size: 11)).foregroundColor(Theme.cDim)
            } else {
                Text(L("env.share.accept.diff", ["same": p.same, "different": p.different.count, "mine": p.mine])).font(.system(size: 11)).foregroundColor(Theme.cDim)
            }
            ForEach(p.different, id: \.self) { n in
                let key = p.path + "\u{1}" + n
                HStack(spacing: 8) {
                    Text(n).font(.mono(11)).foregroundColor(Theme.cText)
                    Spacer()
                    Picker("", selection: Binding(get: { model.keepMine.contains(key) }, set: { if $0 { model.keepMine.insert(key) } else { model.keepMine.remove(key) } })) {
                        Text(L("env.share.accept.theirs")).tag(false)
                        Text(L("env.share.accept.mine")).tag(true)
                    }
                    .pickerStyle(.segmented).labelsHidden().frame(width: 220)
                }
            }
            ForEach(p.danger, id: \.self) { n in
                let key = p.path + "\u{1}" + n
                Toggle(isOn: Binding(get: { model.danger.contains(key) }, set: { if $0 { model.danger.insert(key) } else { model.danger.remove(key) } })) {
                    Text(L("env.share.accept.danger", ["key": n])).font(.system(size: 11)).foregroundColor(Theme.cAmber)
                }
                .toggleStyle(.checkbox)
            }
        }
    }
}

@MainActor
enum EnvLinkWindow {
    private static var window: NSWindow?

    static func show(share: EnvShare, snapshot: [String: [String: EnvRemote]], seq: Int, preselect: String?, invite: Bool = false) {
        window?.close()
        let m = LinkModel(share: share, snapshot: snapshot, preselect: preselect, invite: invite)
        let w = makeWindow(L("env.share.accept.title", ["name": share.owner.name]), width: 500, height: 420, LinkView(model: m))
        m.close = { [weak w] in w?.close() }
        window = w
        openWindow(w)
    }
}

// MARK: - Bands in the env view

/// Under the top strip: a share offered for this folder, one that ended, one linked without asking, and the last error.
struct EnvBands: View {
    @ObservedObject var sync = EnvSync.shared
    let root: String

    var body: some View {
        VStack(spacing: 0) {
            if let s = sync.offer(for: root) {
                band(L("env.share.offer", ["name": s.owner.name]), symbol: "person.2.fill") {
                    Button(L("env.share.offer.go")) { if let r = sync.shareRoot(of: root) { sync.openLinkWindow(s, root: r) } }.buttonStyle(BandButton(active: true))
                    Button(L("env.share.offer.dismiss")) { if let r = sync.shareRoot(of: root) { sync.dismissOffer(s.id, root: r) } }.buttonStyle(BandButton())
                }
            }
            if let t = sync.ended {
                band(t, symbol: "person.crop.circle.badge.xmark") { Button(L("common.ok")) { sync.ended = nil }.buttonStyle(BandButton()) }
            }
            if let n = sync.linkedNote, sync.shareRoot(of: root) == n.root {
                band(L("env.share.linked", ["folder": Streamer.on ? Streamer.project(n.root) : n.folder]), symbol: "checkmark.circle.fill") { Button(L("common.ok")) { sync.linkedNote = nil }.buttonStyle(BandButton()) }
            }
            ForEach(sync.missingFiles(root: root), id: \.self) { p in
                band(L("env.share.err.fileMissing", ["file": (p as NSString).lastPathComponent]), symbol: "doc.badge.ellipsis") {
                    Button(L("env.share.file.stopHere")) { sync.stopSyncingHere(folder: root, path: p) }.buttonStyle(BandButton())
                }
            }
            if let l = sync.link(for: root), let e = sync.errorText[l.share.id] {
                band(e, symbol: "exclamationmark.circle", color: Theme.cRed) { EmptyView() }
            }
        }
    }

    private func band<A: View>(_ text: String, symbol: String, color: Color = Theme.cAmber, @ViewBuilder actions: () -> A) -> some View {
        HStack(spacing: 10) {
            Image(systemName: symbol).foregroundColor(color)
            Text(text).foregroundColor(Theme.cText).lineLimit(2)
            Spacer()
            actions()
        }
        .font(.mono(10.5))
        .padding(.horizontal, 14).frame(minHeight: 32)
        .background(color.opacity(0.14))
    }
}

struct BandButton: ButtonStyle {
    var active = false
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundColor(active ? Theme.cInk : Theme.cText)
            .padding(.horizontal, 8)
            .frame(height: 22)
            .background(active ? Theme.cAmber : Color.white.opacity(configuration.isPressed ? 0.16 : 0.07))
            .clipShape(RoundedRectangle(cornerRadius: 4))
    }
}

/// The share button's little row of pictures.
struct EnvFaces: View {
    let share: EnvShare
    var body: some View {
        HStack(spacing: -5) {
            ForEach(Array(([share.owner.name] + share.members.filter { $0.owner != true }.map(\.name)).prefix(3).enumerated()), id: \.offset) { _, n in
                Text(String(n.prefix(1)).uppercased()).font(.system(size: 8, weight: .bold)).foregroundColor(Theme.cInk)
                    .frame(width: 14, height: 14).background(Circle().fill(Theme.cAccent)).overlay(Circle().stroke(Theme.cBg, lineWidth: 1))
            }
        }
    }
}
