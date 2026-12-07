import AppKit
import SwiftUI

// The env button's view (the header's "env", ChatWindowController.toggleEnv): the env files under the terminal's folder, as a
// tab-like view over the terminal, inside the same window. One file opens at once; several first show a list. Values are
// masked until the user opens them, and always in streamer and party mode. What a file holds stays in this model: it is
// never logged, put in a note or given to the AI tools, and the model goes away when the view is left. A file is sent only when
// the user shares it with friends (the Share button, EnvSync.swift): then its variables go to the API, which keeps them encrypted.

@MainActor
final class EnvModel: ObservableObject {
    enum Phase { case scanning, empty, picker, editor }
    enum Notice: Equatable { case saved, reloaded, changedOnDisk, copiedAll(Int), error(String) }

    let root: String
    @Published var phase = Phase.scanning
    @Published var files: [EnvFiles.Found] = []
    @Published var truncated = false
    @Published var query = ""
    @Published var selection = 0
    @Published var openRel: String?
    @Published var lines: [EnvFiles.Line] = []
    @Published var dirty = false
    @Published var notice: Notice?
    @Published var revealed = Set<UUID>()
    @Published var revealAll = false
    @Published var copied: UUID?
    @Published var filter = ""
    /// More than one file was found: the editor has a way back to the list.
    @Published var hasList = false
    /// The file is hard-linked (shared with another name): shown and copied, not changed.
    @Published var locked = false
    private var crlf = false, finalNewline = true, bom = false
    private var base: Double = 0
    private var loadToken = 0
    private var noticeWork: DispatchWorkItem?
    private var copiedWork: DispatchWorkItem?
    var onLeave: () -> Void = {}
    var onTitle: () -> Void = {}
    /// The "Files" button: the window asks about unsaved changes first.
    var onBack: () -> Void = {}

    init(root: String) {
        self.root = root
        EnvSync.shared.register(self)
        EnvSync.shared.viewOpened(folder: root)
    }

    /// The shared env wrote this file (a friend's change): shown again, unless something here isn't saved.
    func syncWritten(root shareRoot: String, path: String) {
        guard !dirty, let rel = openRel, let l = EnvSync.shared.link(for: root), l.root == shareRoot, EnvSync.shared.sharePath(l, rel) == path else { return }
        base = EnvFiles.modified(rel, in: root) ?? base
        reload()
    }

    // MARK: files

    func scan(refresh: Bool = false) {
        if !refresh { phase = .scanning }
        let root = root
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let found = EnvFiles.discover(in: root)
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard let self else { return }
                    self.files = found.files
                    self.truncated = found.truncated
                    self.selection = 0
                    switch found.files.count {
                    case 0: if self.openRel == nil { self.phase = .empty }
                    case 1:
                        self.hasList = false
                        if self.openRel != found.files[0].rel || self.phase != .editor { self.open(found.files[0]) }
                    default:
                        self.hasList = true
                        // Still in a file after a refresh (the view was shown again): it stays.
                        if self.openRel == nil || !found.files.contains(where: { $0.rel == self.openRel }) { self.openRel = nil; self.phase = .picker }
                    }
                }
            }
        }
    }

    var shown: [EnvFiles.Found] {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        return q.isEmpty ? files : files.filter { ($0.folder + "/" + $0.name).lowercased().contains(q) }
    }

    func moveSelection(_ step: Int) {
        let n = shown.count
        guard n > 0 else { return }
        selection = min(n - 1, max(0, selection + step))
    }

    func openSelected() {
        let list = shown
        if list.indices.contains(selection) { open(list[selection]) }
    }

    /// Reads and parses off the main thread (a big or odd file must not stall the app); the newest ask wins.
    private func fetch(_ rel: String, then: @escaping (EnvFiles.Content, [EnvFiles.Line]) -> Void, failed: @escaping (Error) -> Void) {
        loadToken += 1
        let token = loadToken, root = root
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let result = Result { () -> (EnvFiles.Content, [EnvFiles.Line]) in
                let c = try EnvFiles.read(rel, in: root)
                return (c, EnvFiles.parse(c.text))
            }
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard let self, self.loadToken == token else { return }
                    switch result {
                    case .success(let r): then(r.0, r.1)
                    case .failure(let e): failed(e)
                    }
                }
            }
        }
    }

    func open(_ f: EnvFiles.Found) {
        phase = .scanning
        fetch(f.rel, then: { [weak self] c, lines in self?.load(c, lines, rel: f.rel) }, failed: { [weak self] e in
            guard let self else { return }
            self.openRel = nil
            self.phase = self.hasList ? .picker : .empty
            self.say(.error(Self.words(e)))
        })
    }

    private func load(_ c: EnvFiles.Content, _ parsed: [EnvFiles.Line], rel: String) {
        openRel = rel
        lines = parsed
        crlf = parsed.first?.eol == "\r\n"
        finalNewline = c.text.isEmpty || c.text.utf8.last == 0x0A
        bom = c.bom
        base = c.mtime
        locked = files.first(where: { $0.rel == rel })?.hardLinked ?? false
        dirty = false
        revealed = []
        revealAll = false
        filter = ""
        notice = nil
        phase = .editor
        onTitle()
        EnvSync.shared.editorSettled(folder: root)
    }

    /// Back to the list (the caller has asked about unsaved changes).
    func backToList() {
        forgetFile()
        phase = .picker
        onTitle()
    }

    func forgetFile() {
        openRel = nil
        lines = []
        dirty = false
        revealed = []
        revealAll = false
        notice = nil
        EnvSync.shared.editorSettled(folder: root)
    }

    // MARK: editing

    func change(_ id: UUID, _ edit: (inout EnvFiles.Line) -> Void) {
        guard let i = lines.firstIndex(where: { $0.id == id }) else { return }
        edit(&lines[i])
        lines[i].changed = true
        dirty = true
        if notice == .saved { notice = nil }
    }

    func addVariable() -> UUID {
        var l = EnvFiles.Line(kind: .pair, raw: "")
        l.changed = true
        lines.append(l)
        dirty = true
        return l.id
    }

    func delete(_ id: UUID) {
        lines.removeAll { $0.id == id }
        dirty = true
    }

    /// The text as it would be saved now.
    var text: String { EnvFiles.text(of: cleaned, crlf: crlf, finalNewline: finalNewline) }

    private var cleaned: [EnvFiles.Line] {
        lines.filter { !($0.kind == .pair && $0.key.isEmpty && $0.value.isEmpty && $0.raw.isEmpty) }
    }

    var duplicates: Set<String> {
        var seen = Set<String>(), dup = Set<String>()
        for l in lines where l.kind == .pair && l.enabled && !l.key.isEmpty { if !seen.insert(l.key).inserted { dup.insert(l.key) } }
        return dup
    }

    @discardableResult
    func save(force: Bool = false) -> Bool {
        guard let rel = openRel else { return false }
        if locked { say(.error(L("env.err.hardLinked"))); return false }
        if let bad = cleaned.first(where: { $0.kind == .pair && !EnvFiles.validKey($0.key) }) {
            say(.error(bad.key.isEmpty ? L("env.err.noName") : L("env.err.badName", ["key": bad.key])))
            return false
        }
        do {
            base = try EnvFiles.write(text, bom: bom, rel: rel, in: root, base: force ? nil : base)
            lines = cleaned
            dirty = false
            say(.saved)
            EnvSync.shared.editorSettled(folder: root)
            return true
        } catch EnvFiles.Failure.conflict {
            notice = .changedOnDisk
            return false
        } catch {
            say(.error(Self.words(error)))
            return false
        }
    }

    /// Reads the file again, whatever the buffer holds.
    func reload() {
        guard let rel = openRel else { return }
        fetch(rel, then: { [weak self] c, lines in
            self?.load(c, lines, rel: rel)
            self?.say(.reloaded)
        }, failed: { [weak self] _ in self?.say(.error(L("env.err.unreadable"))) })
    }

    /// Looks at the file's date: a change on disk (Claude, an editor) reloads at once when nothing here is changed, else asks.
    func poll() {
        guard phase == .editor, let rel = openRel else { return }
        guard let now = EnvFiles.modified(rel, in: root) else {
            if notice != .error(L("env.err.gone")) { say(.error(L("env.err.gone"))) }
            return
        }
        guard abs(now - base) > 0.0005 else { return }
        if dirty { notice = .changedOnDisk } else { reload() }
    }

    func say(_ n: Notice) {
        notice = n
        noticeWork?.cancel()
        switch n { case .saved, .reloaded, .copiedAll: break; default: return }
        let work = DispatchWorkItem { [weak self] in
            MainActor.assumeIsolated { if self?.notice == n { self?.notice = nil } }
        }
        noticeWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 2.5, execute: work)
    }

    private static func words(_ e: Error) -> String {
        switch e as? EnvFiles.Failure {
        case .notAllowed: return L("env.err.notAllowed")
        case .notText: return L("env.err.notText")
        case .tooBig: return L("env.err.tooBig")
        case .readOnly: return L("env.err.readOnly")
        case .hardLinked: return L("env.err.hardLinked")
        case .conflict: return L("env.err.conflict")
        default: return L("env.err.failed")
        }
    }

    // MARK: copying

    /// Plain text to the clipboard, marked as a secret so clipboard managers skip it.
    func copy(_ s: String, id: UUID?) {
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(s, forType: .string)
        pb.setData(Data(), forType: NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType"))
        copied = id
        copiedWork?.cancel()
        let work = DispatchWorkItem { [weak self] in MainActor.assumeIsolated { self?.copied = nil } }
        copiedWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.2, execute: work)
        if let w = NSApp.keyWindow {
            NSAccessibility.post(element: w, notification: .announcementRequested, userInfo: [.announcement: L("common.copied"), .priority: NSAccessibilityPriorityLevel.low.rawValue])
        }
    }

    /// The whole file as it would be saved, values and all (even masked on screen), for a teammate. Copies in streamer and
    /// party mode too; the screen shows only how many variables went.
    func copyAll() {
        let n = lines.filter { $0.kind == .pair && $0.enabled }.count
        copy(text, id: nil)
        say(.copiedAll(n))
    }

    /// Masks again: the view was left, or hidden.
    func mask() {
        revealed = []
        revealAll = false
    }
}

// MARK: - the view

struct EnvPanel: View {
    @ObservedObject var model: EnvModel
    @ObservedObject var hud: ChatHUD
    @ObservedObject var theme = ThemeStore.shared
    @ObservedObject var sync = EnvSync.shared
    @FocusState private var focus: Field?
    @State private var previous: Field?
    @State private var showDeleted = false
    private enum Field: Hashable { case key(UUID), value(UUID), raw(UUID) }

    var body: some View {
        let hex = ThemeStore.shared.hex("--amber")
        VStack(spacing: 0) {
            strip(hex: hex)
            Divider().overlay(Theme.cLineSoft)
            EnvBands(sync: sync, root: model.root)
            switch model.phase {
            case .scanning: centered(L("env.scanning"), symbol: "magnifyingglass")
            case .empty: empty
            case .picker: picker
            case .editor: editor
            }
            if model.phase == .editor { status }
        }
        .background(Color(Theme.terminalBg))
        .clipShape(RoundedRectangle(cornerRadius: 6))
        .overlay(RoundedRectangle(cornerRadius: 6).stroke(Theme.cLineSoft, lineWidth: 1))
        .font(.mono(11.5))
        .onReceive(Timer.publish(every: 1.5, on: .main, in: .common).autoconnect()) { _ in
            if hud.visible { model.poll() }
        }
        .onChange(of: focus) { new in
            // A value shown only because it was being typed in is masked again when the cursor leaves.
            if previous != new, !model.revealAll {
                if case .value(let id)? = previous { model.revealed.remove(id) }
                if case .raw(let id)? = previous { model.revealed.remove(id) }
            }
            previous = new
        }
    }

    // MARK: the top strip: the way back, the file, the actions

    private func strip(hex: UInt32) -> some View {
        HStack(spacing: 10) {
            Button(action: { model.onLeave() }) {
                Label(L("env.strip.terminal"), systemImage: "chevron.left").labelStyle(.titleAndIcon)
            }
            .buttonStyle(StripButton())
            .help(L("env.strip.back.help"))
            if model.phase == .editor, model.hasList {
                Button(action: { model.onBack() }) {
                    Label(L("env.strip.files"), systemImage: "list.bullet")
                }
                .buttonStyle(StripButton())
                .help(L("env.strip.files.help"))
            }
            Text(title).foregroundColor(Theme.cHi).fontWeight(.semibold).lineLimit(1).truncationMode(.middle)
            if model.dirty { Circle().fill(Theme.cAmber).frame(width: 7, height: 7).help(L("env.unsaved")) }
            Spacer(minLength: 6)
            if hud.streamer {
                Label(L("env.hidden"), systemImage: "eye.slash").foregroundColor(Theme.cDim)
                    .help(L("env.hidden.help"))
            }
            if model.phase == .editor {
                if !hud.streamer {
                    Button(action: { model.revealAll.toggle(); if !model.revealAll { model.revealed = [] } }) {
                        Label(model.revealAll ? L("env.hideAll") : L("env.showAll"), systemImage: model.revealAll ? "eye.slash" : "eye")
                    }
                    .buttonStyle(StripButton(active: model.revealAll))
                    .help(model.revealAll ? L("env.hideAll.help") : L("env.showAll.help"))
                    .accessibilityLabel(model.revealAll ? L("env.hideAll.a11y") : L("env.showAll.a11y"))
                }
                Button(action: { model.copyAll() }) { Label(L("env.copyAll"), systemImage: "doc.on.doc") }
                    .buttonStyle(StripButton())
                    .help(L("env.copyAll.help"))
                    .accessibilityLabel(L("env.copyAll"))
                shareButton
                Button(action: { model.save() }) {
                    Label(L("common.save"), systemImage: "square.and.arrow.down")
                }
                .buttonStyle(StripButton(active: model.dirty))
                .disabled(!model.dirty || model.locked)
                .help(L("env.save.help.mac"))
                .accessibilityLabel(L("common.save"))
            } else if model.phase == .picker {
                shareButton
            }
        }
        .padding(.horizontal, 10)
        .frame(height: 32)
        .font(.mono(10.5))
    }

    /// Share (person.badge.plus), with the pictures of who it is shared with once it is. Guests are told to sign in (EnvSync.openShare).
    private var shareButton: some View {
        let linked = sync.link(for: model.root)
        let names = linked.map { l in
            ([(l.share.owner.id, l.share.owner.name)] + l.share.members.filter { $0.owner != true }.map { ($0.id, $0.name) }).filter { $0.0 != sync.accountId }.map(\.1)
        } ?? []
        return Button(action: { sync.openShare(folder: model.root) }) {
            HStack(spacing: 5) {
                Label(L("env.share.button"), systemImage: "person.badge.plus")
                if let l = linked { EnvFaces(share: l.share) }
            }
        }
        .buttonStyle(StripButton(active: linked != nil))
        .help(linked == nil ? L("env.share.button.help") : L("env.share.button.shared.help", ["names": names.joined(separator: ", ")]))
        .accessibilityLabel(L("env.share.button"))
    }

    private var title: String {
        let folder = hud.streamer ? Streamer.folder(model.root) : tildify(model.root)
        switch model.phase {
        case .editor:
            guard let rel = model.openRel else { return "env" }
            return L("env.title", ["path": path(rel)])
        default: return L("env.title", ["path": folder])
        }
    }

    /// A file's path below the folder; in streamer and party mode its folders carry made-up names.
    private func path(_ rel: String) -> String {
        guard hud.streamer else { return rel }
        let parts = rel.split(separator: "/").map(String.init)
        return (parts.dropLast().map { Streamer.fake("project", $0) } + [parts.last ?? ""]).joined(separator: "/")
    }

    // MARK: states without a file

    private func centered(_ text: String, symbol: String, detail: String? = nil) -> some View {
        VStack(spacing: 8) {
            Image(systemName: symbol).font(.system(size: 22, weight: .light)).foregroundColor(Theme.cDim)
            Text(text).foregroundColor(Theme.cText)
            if let detail { Text(detail).foregroundColor(Theme.cDim).font(.mono(10.5)).multilineTextAlignment(.center) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(24)
    }

    private var empty: some View {
        centered(L("env.empty.title"), symbol: "doc.badge.gearshape",
                 detail: L("env.empty.detail"))
    }

    // MARK: the list, for more than one file

    private var picker: some View {
        let list = model.shown
        return VStack(spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass").foregroundColor(Theme.cDim)
                Text(model.query.isEmpty ? L("env.filter.placeholder", ["count": model.files.count]) : model.query)
                    .foregroundColor(model.query.isEmpty ? Theme.cDim2 : Theme.cHi)
                Spacer()
                Text(L("env.picker.hint")).foregroundColor(Theme.cDim2).font(.mono(10))
            }
            .padding(.horizontal, 14)
            .frame(height: 34)
            Divider().overlay(Theme.cLineSoft)
            if list.isEmpty {
                centered(L("env.noMatch", ["query": model.query]), symbol: "magnifyingglass")
            } else {
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            ForEach(Array(list.enumerated()), id: \.element.rel) { i, f in
                                if i == 0 || list[i - 1].folder != f.folder {
                                    groupHeader(f.folder, count: list.filter { $0.folder == f.folder }.count)
                                }
                                pickerRow(f, selected: i == model.selection).id(i)
                            }
                            if model.truncated {
                                Text(L("env.truncated", ["max": EnvFiles.maxFiles]))
                                    .foregroundColor(Theme.cDim2).font(.mono(10)).padding(14)
                            }
                        }
                        .padding(.vertical, 6)
                    }
                    .onChange(of: model.selection) { i in proxy.scrollTo(i) }
                }
            }
        }
    }

    private func groupHeader(_ folder: String, count: Int) -> some View {
        let name = folder.isEmpty ? (hud.streamer ? Streamer.folder(model.root) : (model.root as NSString).lastPathComponent) : path(folder + "/x").dropLast(2).description
        return HStack(spacing: 6) {
            Image(systemName: "folder").foregroundColor(Theme.cAmber)
            Text(folder.isEmpty ? L("env.group.thisFolder", ["name": name]) : name).foregroundColor(Theme.cAmber).fontWeight(.semibold)
            Text("\(count)").foregroundColor(Theme.cDim2)
        }
        .font(.mono(10.5))
        .padding(.horizontal, 14).padding(.top, 10).padding(.bottom, 4)
        .accessibilityAddTraits(.isHeader)
    }

    private func pickerRow(_ f: EnvFiles.Found, selected: Bool) -> some View {
        let linked = sync.link(for: model.root)
        let ignored = linked != nil && sync.isIgnored(folder: model.root, rel: f.rel)
        let shared = linked != nil && sync.isShared(folder: model.root, rel: f.rel)
        let canShareToo = linked != nil && !shared && !ignored && f.kind == .env && EnvFiles.canShare(sync.sharePath(linked!, f.rel))
        return HStack(spacing: 0) {
        Button(action: { model.open(f) }) {
            HStack(spacing: 10) {
                Image(systemName: f.kind == .template ? "doc.badge.ellipsis" : f.kind == .envrc ? "terminal" : "doc.text")
                    .foregroundColor(f.kind == .template ? Theme.cDim : Theme.cAccent).frame(width: 16)
                Text(f.name).foregroundColor(f.kind == .template ? Theme.cDim : Theme.cHi).fontWeight(.semibold)
                if f.kind == .template { badge(L("env.badge.template")) } else if f.kind == .envrc { badge("direnv") }
                if f.hardLinked { badge(L("env.badge.hardLink")) }
                if ignored { badge(L("env.share.file.notHere")) } else if shared { badge(L("env.share.file.shared")) } else if canShareToo { badge(L("env.share.file.notShared")) }
                Spacer()
                Text(L("env.variables", ["count": f.keys])).foregroundColor(Theme.cDim)
                Text(Self.ago(f.mtime)).foregroundColor(Theme.cDim2).frame(width: 74, alignment: .trailing)
            }
            .padding(.horizontal, 14)
            .frame(height: 30)
            .background(selected ? Theme.cAccent.opacity(0.16) : Color.clear)
            .overlay(alignment: .leading) { if selected { Rectangle().fill(Theme.cAccent).frame(width: 2) } }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(L(f.kind == .template ? "env.file.a11y.template" : "env.file.a11y", ["name": f.name, "count": f.keys]))
        if ignored {
            Button(L("env.share.file.syncAgain")) { sync.syncHereAgain(folder: model.root, rel: f.rel) }
                .buttonStyle(BandButton(active: true)).padding(.horizontal, 10)
        }
        if canShareToo {
            Button(L("env.share.file.shareToo")) { sync.shareFile(folder: model.root, rel: f.rel) }
                .buttonStyle(BandButton(active: true)).padding(.horizontal, 10)
        }
        }
        .contextMenu {
            if shared, sync.canUnshareFile(folder: model.root, rel: f.rel) { Button(L("env.share.file.unshare")) { sync.unshareFile(folder: model.root, rel: f.rel) } }
        }
    }

    private func badge(_ s: String) -> some View {
        Text(s).font(.mono(9.5)).foregroundColor(Theme.cDim)
            .padding(.horizontal, 5).padding(.vertical, 1)
            .overlay(RoundedRectangle(cornerRadius: 3).stroke(Theme.cDim2, lineWidth: 1))
    }

    static func ago(_ t: Double) -> String {
        let f = RelativeDateTimeFormatter()
        f.unitsStyle = .abbreviated
        f.locale = I18n.locale
        return f.localizedString(for: Date(timeIntervalSince1970: t), relativeTo: Date())
    }

    // MARK: the editor

    private var editor: some View {
        let dup = model.duplicates
        let big = model.lines.filter { $0.kind == .pair }.count > 15
        return VStack(spacing: 0) {
            if big {
                HStack(spacing: 8) {
                    Image(systemName: "line.3.horizontal.decrease").foregroundColor(Theme.cDim)
                    TextField(L("env.filterName"), text: $model.filter).textFieldStyle(.plain).foregroundColor(Theme.cHi)
                }
                .padding(.horizontal, 14).frame(height: 28)
                Divider().overlay(Theme.cLineSoft)
            }
            if model.locked { lockedBanner }
            if let n = model.notice, case .changedOnDisk = n { changedBanner }
            if let rel = model.openRel {
                let held = sync.hasHeld(folder: model.root, rel: rel)
                if held > 0 { infoBand(L("env.share.held", ["count": held]), symbol: "clock") }
                if sync.isLocked(folder: model.root, rel: rel) { infoBand(L("env.share.err.fileLocked", ["file": (rel as NSString).lastPathComponent]), symbol: "lock.fill") }
                // A dangerous name a friend set that is not in the file yet has no row: its band stands here.
                let inFile = Set(model.lines.filter { $0.kind == .pair }.map(\.key))
                ForEach(sync.heldDangers(folder: model.root, rel: rel, inFile: inFile), id: \.name) { d in
                    if let info = sync.row(folder: model.root, rel: rel, name: d.name) { conflictBand(name: d.name, info) }
                }
            }
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(model.lines.filter { visible($0) }) { l in
                            VStack(spacing: 0) {
                                row(l, duplicate: dup.contains(l.key))
                                if l.kind == .pair, let info = rowInfo(l), info.conflict { conflictBand(name: l.key, info) }
                            }
                            .id(l.id)
                        }
                        Button(action: {
                            let id = model.addVariable()
                            DispatchQueue.main.async { focus = .key(id); proxy.scrollTo(id) }
                        }) {
                            Label(L("env.addVariable"), systemImage: "plus")
                        }
                        .buttonStyle(StripButton())
                        .disabled(model.locked)
                        .padding(.horizontal, 14).padding(.vertical, 10)
                        deletedList
                    }
                    .padding(.vertical, 6)
                }
            }
        }
    }

    private func visible(_ l: EnvFiles.Line) -> Bool {
        let q = model.filter.trimmingCharacters(in: .whitespaces).lowercased()
        return q.isEmpty || (l.kind == .pair && l.key.lowercased().contains(q))
    }

    private var lockedBanner: some View {
        HStack(spacing: 10) {
            Image(systemName: "link").foregroundColor(Theme.cAmber)
            Text(L("env.locked.banner")).foregroundColor(Theme.cText)
            Spacer()
        }
        .font(.mono(10.5))
        .padding(.horizontal, 14).frame(height: 30)
        .background(Theme.cAmber.opacity(0.14))
    }

    private var changedBanner: some View {
        HStack(spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundColor(Theme.cAmber)
            Text(L("env.changed.banner")).foregroundColor(Theme.cText)
            Spacer()
            Button(L("env.loadDisk")) { model.reload() }.buttonStyle(StripButton())
            Button(L("env.keepMine")) { model.save(force: true) }.buttonStyle(StripButton(active: true))
        }
        .font(.mono(10.5))
        .padding(.horizontal, 14).frame(height: 34)
        .background(Theme.cAmber.opacity(0.14))
    }

    @ViewBuilder
    private func row(_ l: EnvFiles.Line, duplicate: Bool) -> some View {
        switch l.kind {
        case .blank:
            Color.clear.frame(height: 8)
        case .comment, .other:
            // A comment or a line that isn't NAME=value can hold a secret too: masked like a value, a click opens it.
            // Plain words (a heading, a `use nix` line) show as they are; one with NAME= or NAME: in it may hold a value and is masked.
            let open = !hud.streamer && (!EnvFiles.looksSecret(l.raw) || model.revealAll || model.revealed.contains(l.id) || focus == .raw(l.id))
            Group {
                if open {
                    TextField("", text: Binding(get: { l.raw }, set: { v in model.change(l.id) { $0.raw = v } }))
                        .textFieldStyle(.plain).disableAutocorrection(true).focused($focus, equals: .raw(l.id)).disabled(model.locked)
                } else {
                    Button(action: {
                        guard !hud.streamer else { return }
                        model.revealed.insert(l.id)
                        DispatchQueue.main.async { focus = .raw(l.id) }
                    }) {
                        Text(l.kind == .comment ? "# ••••••••" : "••••••••••")
                            .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(l.kind == .comment ? L("env.hiddenComment") : L("env.hiddenLine"))
                    .help(hud.streamer ? L("env.hiddenStreamer") : L("env.clickShowEdit"))
                }
            }
            .foregroundColor(l.kind == .comment ? Theme.cDim : Theme.cText.opacity(0.8))
            .padding(.horizontal, 14).padding(.vertical, 3)
        case .pair:
            pairRow(l, duplicate: duplicate)
        }
    }

    private func pairRow(_ l: EnvFiles.Line, duplicate: Bool) -> some View {
        let reveal = !hud.streamer && (model.revealAll || model.revealed.contains(l.id) || focus == .value(l.id))
        let invalid = !l.key.isEmpty && !EnvFiles.validKey(l.key)
        let info = rowInfo(l)
        return HStack(alignment: .top, spacing: 8) {
            Button(action: { model.change(l.id) { $0.enabled.toggle() } }) {
                Image(systemName: l.enabled ? "checkmark.circle.fill" : "circle")
                    .foregroundColor(l.enabled ? Theme.cGreen : Theme.cDim2)
                    .frame(width: 20, height: 22)
            }
            .buttonStyle(.plain)
            .help(l.enabled ? L("env.on.help") : L("env.off.help"))
            .disabled(hud.streamer || model.locked)
            TextField(L("env.name.placeholder"), text: Binding(get: { l.key }, set: { v in model.change(l.id) { $0.key = v } }))
                .textFieldStyle(.plain).disableAutocorrection(true)
                .focused($focus, equals: .key(l.id)).disabled(model.locked)
                .foregroundColor(invalid ? Theme.cRed : Theme.cHi).fontWeight(.semibold)
                .frame(width: info?.local == true ? 208 : 230, alignment: .leading)
            if info?.local == true {
                Image(systemName: "lock.fill").font(.system(size: 9)).foregroundColor(Theme.cDim).frame(width: 16, height: 22)
                    .help(L("env.share.row.onlyMe.help")).accessibilityLabel(L("env.share.row.onlyMe"))
            }
            Text("=").foregroundColor(Theme.cDim2).frame(height: 22)
            valueField(l, reveal: reveal)
            HStack(spacing: 2) {
                if duplicate { Image(systemName: "exclamationmark.triangle").foregroundColor(Theme.cAmber).help(L("env.duplicate")).frame(width: 20, height: 22) }
                Button(action: { model.copy(l.value, id: l.id) }) {
                    Image(systemName: model.copied == l.id ? "checkmark" : "doc.on.doc")
                        .foregroundColor(model.copied == l.id ? Theme.cGreen : Theme.cDim).frame(width: 24, height: 22)
                }
                .buttonStyle(.plain).help(L("env.copyValue.help")).accessibilityLabel(L("env.copyValue.a11y", ["key": l.key]))
                if !hud.streamer {
                    Button(action: {
                        if model.revealed.contains(l.id) { model.revealed.remove(l.id) } else { model.revealed.insert(l.id) }
                    }) {
                        Image(systemName: reveal ? "eye.slash" : "eye").foregroundColor(Theme.cDim).frame(width: 24, height: 22)
                    }
                    .buttonStyle(.plain).help(reveal ? L("env.hideValue.help") : L("env.showValue.help"))
                    .accessibilityLabel(reveal ? L("env.hideValue.a11y", ["key": l.key]) : L("env.showValue.a11y", ["key": l.key]))
                }
                Menu {
                    Button(L("env.menu.copyValue")) { model.copy(l.value, id: l.id) }
                    Button(L("env.menu.copyLine")) { model.copy(l.key + "=" + l.value, id: l.id) }
                    Button(L("env.menu.copyName")) { model.copy(l.key, id: nil) }
                    Divider()
                    Button(L("env.menu.copyAll")) { model.copyAll() }
                    Button(L("env.menu.copyPair")) { model.copyAll() }
                    if let info, let rel = model.openRel {
                        Divider()
                        Button(info.local ? L("env.share.row.shareAgain") : L("env.share.row.onlyMe")) {
                            sync.setLocal(folder: model.root, rel: rel, name: l.key, local: !info.local)
                        }
                        if info.undo { Button(L("env.share.row.restore")) { sync.restore(folder: model.root, rel: rel, name: l.key, base: info.version) } }
                    }
                    Divider()
                    Button(L("env.menu.delete"), role: .destructive) { model.delete(l.id) }.disabled(hud.streamer || model.locked)
                } label: {
                    Image(systemName: "ellipsis").foregroundColor(Theme.cDim)
                        .frame(width: 24, height: 22, alignment: .center).contentShape(Rectangle())
                }
                .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                .frame(width: 24, height: 22, alignment: .center)
                .help(L("env.more.help")).accessibilityLabel(L("env.more.a11y", ["key": l.key]))
            }
        }
        .opacity(l.enabled ? 1 : 0.55)
        .padding(.horizontal, 14).padding(.vertical, 2)
        .contextMenu {
            Button(L("env.menu.copyValue")) { model.copy(l.value, id: l.id) }
            Button(L("env.menu.copyLine")) { model.copy(l.key + "=" + l.value, id: l.id) }
            Button(L("env.menu.copyName")) { model.copy(l.key, id: nil) }
            Button(L("env.menu.copyAll")) { model.copyAll() }
        }
    }

    @ViewBuilder
    private func valueField(_ l: EnvFiles.Line, reveal: Bool) -> some View {
        if reveal {
            TextField(L("env.value.placeholder"), text: Binding(get: { l.value }, set: { v in model.change(l.id) { $0.value = v } }), axis: .vertical)
                .textFieldStyle(.plain).disableAutocorrection(true).lineLimit(1...8)
                .focused($focus, equals: .value(l.id)).disabled(model.locked)
                .foregroundColor(Theme.cText)
                .frame(maxWidth: .infinity, minHeight: 22, alignment: .leading)
        } else {
            // Masked: the same dots for every value, so not even its length shows. A click opens it for typing.
            Button(action: {
                guard !hud.streamer else { return }
                model.revealed.insert(l.id)
                DispatchQueue.main.async { focus = .value(l.id) }
            }) {
                Text(l.value.isEmpty ? L("env.empty.value") : "••••••••••")
                    .foregroundColor(l.value.isEmpty ? Theme.cDim2 : Theme.cDim)
                    .italic(l.value.isEmpty)
                    .frame(maxWidth: .infinity, minHeight: 22, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(L("env.hiddenValue.a11y", ["key": l.key]))
            .help(hud.streamer ? L("env.hiddenStreamer") : L("env.clickShowEdit"))
        }
    }

    // MARK: the bottom line

    /// The bottom line when nothing was just saved or copied: what a friend changed (with Undo for 8 s), how the share is doing, or the hint.
    @ViewBuilder
    private var statusTail: some View {
        if let rel = model.openRel, let line = sync.statusLine(folder: model.root, rel: rel) {
            HStack(spacing: 8) {
                Text(line).foregroundColor(Theme.cCyan)
                Button(L("env.share.undo")) { sync.undoApplied() }.buttonStyle(StripButton(active: true))
            }
        } else if model.openRel != nil, sync.link(for: model.root) != nil {
            Text(L(!sync.online ? "env.share.offline" : sync.syncing ? "env.share.syncing" : "env.share.synced")).foregroundColor(sync.online ? Theme.cDim2 : Theme.cAmber)
        } else {
            Text(L("env.status.hint")).foregroundColor(Theme.cDim2)
        }
    }

    private func rowInfo(_ l: EnvFiles.Line) -> EnvRowInfo? {
        guard let rel = model.openRel, l.kind == .pair, !l.key.isEmpty else { return nil }
        return sync.row(folder: model.root, rel: rel, name: l.key)
    }

    private func infoBand(_ text: String, symbol: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: symbol).foregroundColor(Theme.cAmber)
            Text(text).foregroundColor(Theme.cText).lineLimit(2)
            Spacer()
        }
        .font(.mono(10.5))
        .padding(.horizontal, 14).frame(minHeight: 28)
        .background(Theme.cAmber.opacity(0.14))
    }

    /// A name a friend changed too (Theirs / Mine), or one that can make programs run code (Apply / Don't apply).
    private func conflictBand(name: String, _ info: EnvRowInfo) -> some View {
        let rel = model.openRel ?? ""
        let words = info.unwritable ? L("env.share.unwritable", ["by": info.by, "key": name])
            : info.danger ? L("env.share.danger", ["name": info.by, "key": name])
            : L(info.conflictDeleted ? "env.share.conflict.deleted" : "env.share.conflict", ["name": info.by])
        return HStack(spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundColor(Theme.cAmber)
            Text(words).foregroundColor(Theme.cText).lineLimit(2)
            Spacer()
            if info.unwritable {
                Button(L("env.share.danger.skip")) { sync.skipDanger(folder: model.root, rel: rel, name: name) }.buttonStyle(BandButton(active: true))
            } else if info.danger {
                Button(L("env.share.danger.skip")) { sync.skipDanger(folder: model.root, rel: rel, name: name) }.buttonStyle(BandButton())
                Button(L("env.share.danger.apply")) { sync.resolve(folder: model.root, rel: rel, name: name, theirs: true) }.buttonStyle(BandButton(active: true))
            } else {
                Button(L("env.share.conflict.theirs")) { sync.resolve(folder: model.root, rel: rel, name: name, theirs: true) }.buttonStyle(BandButton())
                Button(L("env.share.conflict.mine")) { sync.resolve(folder: model.root, rel: rel, name: name, theirs: false) }.buttonStyle(BandButton(active: true))
            }
        }
        .font(.mono(10.5))
        .padding(.horizontal, 14).padding(.vertical, 4)
        .background(Theme.cAmber.opacity(0.14))
    }

    /// Under "Add variable": what was deleted in the last 14 days, with Restore.
    @ViewBuilder
    private var deletedList: some View {
        if let rel = model.openRel {
            let list = sync.deleted(folder: model.root, rel: rel)
            if !list.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 8) {
                        Text(L("env.share.deleted.summary", ["count": list.count])).foregroundColor(Theme.cDim)
                        Button(showDeleted ? L("common.close") : L("env.share.deleted.show")) { showDeleted.toggle() }.buttonStyle(StripButton())
                    }
                    if showDeleted {
                        ForEach(list) { d in
                            HStack(spacing: 8) {
                                Text(d.name).foregroundColor(Theme.cText).fontWeight(.semibold)
                                Text(d.by + (d.at.map { " · " + Self.ago($0.timeIntervalSince1970) } ?? "")).foregroundColor(Theme.cDim2)
                                Spacer()
                                Button(L("env.share.deleted.restore")) { sync.restore(folder: model.root, rel: rel, name: d.name, base: d.version) }.buttonStyle(StripButton())
                            }
                        }
                    }
                }
                .padding(.horizontal, 14).padding(.bottom, 10)
            }
        }
    }

    private var status: some View {
        HStack(spacing: 10) {
            let n = model.lines.filter { $0.kind == .pair && $0.enabled }.count
            Text(L("env.variables", ["count": n])).foregroundColor(Theme.cDim)
            Spacer()
            switch model.notice {
            case .saved?: Label(L("env.status.saved"), systemImage: "checkmark").foregroundColor(Theme.cGreen)
            case .copiedAll(let n)?: Label(L("env.status.copied", ["count": n]), systemImage: "checkmark").foregroundColor(Theme.cGreen)
            case .reloaded?: Label(L("env.status.reloaded"), systemImage: "arrow.clockwise").foregroundColor(Theme.cCyan)
            case .error(let m)?: Label(m, systemImage: "exclamationmark.circle").foregroundColor(Theme.cRed)
            default: statusTail
            }
        }
        .font(.mono(10))
        .padding(.horizontal, 14)
        .frame(height: 24)
        .background(Color.black.opacity(0.16))
        .overlay(alignment: .top) { Rectangle().fill(Theme.cLineSoft).frame(height: 1) }
    }
}

private struct StripButton: ButtonStyle {
    var square = false
    var active = false
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundColor(active ? Theme.cInk : Theme.cText)
            .padding(.horizontal, square ? 0 : 8)
            .frame(width: square ? 26 : nil, height: 22)
            .background(active ? Theme.cAmber : Color.white.opacity(configuration.isPressed ? 0.16 : 0.07))
            .clipShape(RoundedRectangle(cornerRadius: 4))
            .opacity(configuration.isPressed ? 0.8 : 1)
    }
}

// MARK: - the keys

/// Hosts the panel and owns its keys: Esc steps out of a field, then leaves; ⌘S saves; in the list, arrows, Return and typing
/// choose and filter.
final class EnvHostingView: NSHostingView<EnvPanel> {
    weak var model: EnvModel?
    override var acceptsFirstResponder: Bool { true }

    private var editingText: Bool { (window?.firstResponder as? NSText).map { $0.isDescendant(of: self) } ?? false }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard let model, window?.isKeyWindow == true else { return false }
        let mods = event.modifierFlags.intersection([.command, .shift, .option, .control])
        if event.keyCode == 53, mods.isEmpty {
            if editingText { window?.makeFirstResponder(self) } else { model.onLeave() }
            return true
        }
        if mods == .command, event.charactersIgnoringModifiers == "s", model.phase == .editor {
            model.save()
            return true
        }
        guard !editingText, window?.firstResponder === self, model.phase == .picker, mods.isEmpty else { return false }
        switch event.keyCode {
        case 125: model.moveSelection(1)
        case 126: model.moveSelection(-1)
        case 36, 76: model.openSelected()
        case 51:
            model.query = String(model.query.dropLast())
            model.selection = 0
        default:
            guard let s = event.characters, s.count == 1, let c = s.unicodeScalars.first, c.value >= 32, c.value != 127 else { return false }
            model.query += s
            model.selection = 0
        }
        return true
    }
}
