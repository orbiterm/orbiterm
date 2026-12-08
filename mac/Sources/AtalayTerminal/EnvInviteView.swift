import AppKit
import SwiftUI

// The window an invite opens: where the shared files go on this Mac, what adding them changes, and the choice to say no.

/// A folder as the windows say it: with the streamer on, the made-up one the dashboard uses.
@MainActor
private func folderText(_ path: String) -> String { Streamer.on ? Streamer.folder(path) : tildify(path) }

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

struct LinkView: View {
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
