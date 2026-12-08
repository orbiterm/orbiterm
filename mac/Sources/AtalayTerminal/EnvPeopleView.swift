import AppKit
import SwiftUI

// Who is in a share: the owner, admins, members and invites, what may be done on each, and the names kept only on this computer.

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

struct ManageView: View {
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
