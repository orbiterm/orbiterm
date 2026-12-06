import AppKit
import Foundation
import Security

// Shared env files (docs/env-share.md; the API's envshare.ts): the env view's Team page. People who can push to the same
// GitHub repo share its env files, end to end encrypted (EnvCrypto). This computer's private key stays in KeyFile; the
// team key is opened here and kept only in this model while the page is open. What a file holds is never logged, shown in
// streamer and party mode, or sent anywhere but as ciphertext.

@MainActor
final class EnvTeam: ObservableObject {
    enum Stage: Equatable { case noRepo, loading, offline, unlinked, verify, noKey, join, pending, team }
    struct Device: Identifiable, Equatable {
        let id: String, name: String, login: String, pub: Data, approved: Bool, mine: Bool, me: Bool
        var fingerprint: String { EnvCrypto.fingerprint(pub) }
    }
    struct Shared: Identifiable, Equatable { let path: String, version: Int, by: String?; var id: String { path } }

    let root: String
    /// "owner/repo" of the folder's GitHub remote (origin), nil when it has none.
    let repo: String?
    @Published var stage = Stage.loading
    @Published var busy = false
    @Published var error: String?
    @Published var notice: String?
    @Published var expiresAt: Date?
    @Published var devices: [Device] = []
    @Published var shared: [Shared] = []
    @Published var teamCode = ""
    @Published var rotating = false
    private var repoId = "", gen = 0, rotate = false, deviceId = ""
    private var teamKey: (gen: Int, key: Data)?
    private var registered = false
    private var waiting = false

    init(root: String) {
        self.root = root
        let url = Git.read(root, ["remote", "get-url", "origin"])?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let r = Git.parseRemote(name: "origin", url: url)
        repo = r.kind == "github" && !r.owner.isEmpty && !r.repo.isEmpty ? "\(r.owner)/\(r.repo)" : nil
        if repo == nil { stage = .noRepo }
    }

    var fingerprint: String { (try? EnvCrypto.publicOf(Self.deviceKey())).map(EnvCrypto.fingerprint) ?? "" }

    // MARK: this computer's key

    private static var keyName: String { "env-device-\(Cloud.shared.apiName)" }

    /// This computer's X25519 private key for shared env files, made once.
    private static func deviceKey() -> Data {
        if let k = KeyFile.load(keyName), k.count == 32 { return k }
        KeyFile.save(keyName, EnvCrypto.newDeviceKey().priv, fresh: true)
        return KeyFile.load(keyName) ?? Data()
    }

    // MARK: the API

    private func call(_ method: String, _ path: String, _ body: Any? = nil) async -> [String: Any] {
        (await Cloud.shared.social(method, path, body: body)) as? [String: Any] ?? ["error": "failed"]
    }

    private func fail(_ r: [String: Any]) -> Bool {
        guard let e = r["error"] as? String else { return false }
        let known = ["offline", "not_member", "not_approved", "github_link_required", "github_unavailable", "conflict", "stale_key",
                     "too_big", "too_many", "bad_path", "no_device", "exists", "no_team_key", "not_pending", "stale"]
        error = known.contains(e) ? L("env.team.err.\(e)") : L("env.team.err.failed", ["code": e])
        return true
    }

    /// What the team looks like now; the page calls it when shown and every few seconds while open.
    func refresh() async {
        guard let repo else { return }
        if !registered {
            guard let pub = try? EnvCrypto.publicOf(Self.deviceKey()) else { error = L("env.team.err.key"); return }
            let r = await call("PUT", "v1/env/device", ["pub": pub.base64EncodedString()])
            if r["error"] as? String == "offline" { stage = .offline; return }
            if fail(r) { return }
            registered = true
        }
        let q = repo.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? repo
        let s = await call("GET", "v1/env/state?repo=\(q)")
        if s["error"] as? String == "offline" { stage = .offline; return }
        if fail(s) { return }
        let member = s["member"] as? [String: Any]
        expiresAt = (member?["expiresAt"] as? String).flatMap(Self.date)
        guard s["linked"] as? Bool == true else { return set(.unlinked) }
        guard let member, member["expired"] as? Bool != true, let r = s["repo"] as? [String: Any] else { return set(.verify) }
        waiting = false
        repoId = r["id"] as? String ?? ""
        gen = r["gen"] as? Int ?? 0
        rotate = r["rotate"] as? Bool ?? false
        let me = s["device"] as? [String: Any]
        deviceId = me?["id"] as? String ?? ""
        devices = (s["devices"] as? [[String: Any]] ?? []).compactMap { d in
            guard let id = d["id"] as? String, let pub = (d["pub"] as? String).flatMap({ Data(base64Encoded: $0) }) else { return nil }
            let a = d["account"] as? [String: Any]
            return Device(id: id, name: a?["name"] as? String ?? "?", login: a?["login"] as? String ?? "", pub: pub,
                          approved: d["state"] as? String == "approved", mine: d["mine"] as? Bool == true, me: d["me"] as? Bool == true)
        }
        shared = (s["files"] as? [[String: Any]] ?? []).compactMap { f in
            (f["path"] as? String).map { Shared(path: $0, version: f["version"] as? Int ?? 0, by: f["by"] as? String) }
        }
        if gen == 0 { return set(.noKey) }
        switch me?["state"] as? String {
        case "approved": break
        case "pending": return set(.pending)
        default: return set(.join)
        }
        guard await key() != nil else { return }
        set(.team)
        if rotate && !rotating { await rotateKey() }
    }

    private func set(_ s: Stage) {
        if s != .team { teamKey = nil; teamCode = "" }
        stage = s
    }

    /// The current team key, opened from this computer's box (and the team code that goes with it).
    private func key() async -> Data? {
        if let k = teamKey, k.gen == gen { return k.key }
        let r = await call("GET", "v1/env/\(repoId)/key")
        if fail(r) { return nil }
        guard let g = r["gen"] as? Int, let box = (r["box"] as? String).flatMap({ Data(base64Encoded: $0) }),
              let from = r["from"] as? [String: Any], let fromDevice = from["device"] as? String,
              let fromPub = (from["pub"] as? String).flatMap({ Data(base64Encoded: $0) }),
              let k = try? EnvCrypto.unwrap(box, toPriv: Self.deviceKey(), fromPub: fromPub,
                                            .init(repo: repoId, gen: g, to: deviceId, from: fromDevice)) else {
            error = L("env.team.err.unwrap")
            return nil
        }
        teamKey = (g, k)
        teamCode = EnvCrypto.teamCode(repo: repoId, gen: g, key: k)
        return k
    }

    // MARK: actions

    private func run(_ work: @escaping () async -> Void) {
        guard !busy else { return }
        busy = true
        error = nil
        notice = nil
        Task { await work(); await refresh(); busy = false }
    }

    /// GitHub, in the browser: a one-time sign-in that only tells the API whether this account can push to the repo.
    func verify() {
        guard let repo else { return }
        run {
            let r = await self.call("POST", "v1/env/verify", ["repo": repo])
            if self.fail(r) { return }
            if let s = r["url"] as? String, let url = URL(string: s), url.host == "github.com" {
                self.waiting = true
                NSWorkspace.shared.open(url)
            }
        }
    }
    /// Looked at again while the browser is open (the page polls).
    var waitingForGitHub: Bool { waiting }

    /// The first member makes the team key, wrapped to this computer.
    func start() {
        run {
            let k = Self.random32()
            guard let box = try? EnvCrypto.wrap(k, fromPriv: Self.deviceKey(), toPub: EnvCrypto.publicOf(Self.deviceKey()),
                                                .init(repo: self.repoId, gen: 1, to: self.deviceId, from: self.deviceId)) else { return }
            _ = self.fail(await self.call("POST", "v1/env/\(self.repoId)/init", ["box": box.base64EncodedString()]))
        }
    }

    func join() { run { _ = self.fail(await self.call("POST", "v1/env/\(self.repoId)/join")) } }

    /// Lets a computer in after the user compared its fingerprint: the team key, wrapped to it.
    func approve(_ d: Device) {
        guard confirm(L("env.team.approve.title", ["name": d.name, "login": d.login]),
                      L("env.team.approve.text", ["fingerprint": d.fingerprint]), L("env.team.approve.ok")) else { return }
        run {
            guard let k = await self.key(),
                  let box = try? EnvCrypto.wrap(k, fromPriv: Self.deviceKey(), toPub: d.pub,
                                                .init(repo: self.repoId, gen: self.gen, to: d.id, from: self.deviceId)) else { return }
            _ = self.fail(await self.call("POST", "v1/env/\(self.repoId)/approve", ["device": d.id, "box": box.base64EncodedString(), "gen": self.gen]))
        }
    }

    /// A computer out (this one leaving, a teammate's old laptop): the team gets a new key next.
    func remove(_ d: Device) {
        let title = d.me ? L("env.team.leave.title") : L("env.team.remove.title", ["name": d.name])
        guard confirm(title, L(d.me ? "env.team.leave.text" : "env.team.remove.text"), L(d.me ? "env.team.leave.ok" : "env.team.remove.ok")) else { return }
        run { _ = self.fail(await self.call("DELETE", "v1/env/\(self.repoId)/devices/\(d.id)")) }
    }

    /// The env files here a team could share (the server takes .env, .env.* and *.env).
    func shareable(_ files: [EnvFiles.Found]) -> [EnvFiles.Found] {
        files.filter { f in f.kind != .envrc && !shared.contains(where: { $0.path == f.rel }) }
    }

    /// This computer's copy up to the team, as the next version.
    func push(_ rel: String) {
        let base = shared.first(where: { $0.path == rel })?.version ?? 0
        if base > 0, !confirm(L("env.team.push.title", ["path": rel]), L("env.team.push.text", ["version": base]), L("env.team.push.ok")) { return }
        run {
            guard let k = await self.key() else { return }
            guard let local = try? EnvFiles.read(rel, in: self.root) else { self.error = L("env.err.unreadable"); return }
            var data = Data(local.bom ? [0xEF, 0xBB, 0xBF] : [])
            data.append(Data(local.text.utf8))
            guard let ct = try? EnvCrypto.encryptFile(k, data, .init(repo: self.repoId, gen: self.gen, path: rel, version: base + 1)) else { return }
            let r = await self.call("PUT", "v1/env/\(self.repoId)/files", ["path": rel, "base": base, "gen": self.gen, "ct": ct.base64EncodedString()])
            if !self.fail(r) { self.notice = L("env.team.pushed", ["path": rel]) }
        }
    }

    /// The team's copy down to this folder; a different copy here is replaced only after asking.
    func pull(_ rel: String, then: @escaping () -> Void) {
        run {
            guard let k = await self.key() else { return }
            let r = await self.call("GET", "v1/env/\(self.repoId)/files")
            if self.fail(r) { return }
            guard let f = (r["files"] as? [[String: Any]])?.first(where: { $0["path"] as? String == rel }),
                  let ct = (f["ct"] as? String).flatMap({ Data(base64Encoded: $0) }), let g = f["gen"] as? Int, let v = f["version"] as? Int,
                  let plain = try? EnvCrypto.decryptFile(k, ct, .init(repo: self.repoId, gen: g, path: rel, version: v)) else {
                self.error = L("env.team.err.decrypt")
                return
            }
            let bom = plain.starts(with: [0xEF, 0xBB, 0xBF])
            guard let text = String(data: bom ? plain.dropFirst(3) : plain, encoding: .utf8) else { self.error = L("env.err.notText"); return }
            let here = try? EnvFiles.read(rel, in: self.root)
            if let here, here.text == text { self.notice = L("env.team.same", ["path": rel]); return }
            if let here {
                let d = Self.difference(here.text, text)
                guard self.confirm(L("env.team.pull.title", ["path": rel]), L("env.team.pull.text", ["added": d.added, "changed": d.changed, "removed": d.removed]),
                                   L("env.team.pull.ok")) else { return }
            }
            do {
                if here == nil { try EnvFiles.create(rel, in: self.root) }
                _ = try EnvFiles.write(text, bom: bom, rel: rel, in: self.root, base: nil)
                self.notice = L("env.team.pulled", ["path": rel])
                then()
            } catch {
                self.error = L(error as? EnvFiles.Failure == .notAllowed ? "env.team.err.noFolder" : "env.err.failed")
            }
        }
    }

    func unshare(_ s: Shared) {
        guard confirm(L("env.team.unshare.title", ["path": s.path]), L("env.team.unshare.text"), L("env.team.unshare.ok")) else { return }
        let q = s.path.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? s.path
        run { _ = self.fail(await self.call("DELETE", "v1/env/\(self.repoId)/files?path=\(q)&base=\(s.version)")) }
    }

    /// Someone left: a new team key for the computers still in, every file encrypted again under it, all in one call.
    private func rotateKey() async {
        rotating = true
        defer { rotating = false }
        for _ in 0..<2 {
            guard let old = await key() else { return }
            let r = await call("GET", "v1/env/\(repoId)/files")
            if fail(r) { return }
            let next = gen + 1, k = Self.random32(), me = Self.deviceKey()
            var files: [[String: Any]] = []
            for f in r["files"] as? [[String: Any]] ?? [] {
                guard let path = f["path"] as? String, let v = f["version"] as? Int, let g = f["gen"] as? Int,
                      let ct = (f["ct"] as? String).flatMap({ Data(base64Encoded: $0) }),
                      let plain = try? EnvCrypto.decryptFile(old, ct, .init(repo: repoId, gen: g, path: path, version: v)),
                      let again = try? EnvCrypto.encryptFile(k, plain, .init(repo: repoId, gen: next, path: path, version: v + 1)) else {
                    error = L("env.team.err.decrypt")
                    return
                }
                files.append(["path": path, "ct": again.base64EncodedString()])
            }
            let boxes: [[String: Any]] = devices.filter(\.approved).compactMap { d in
                (try? EnvCrypto.wrap(k, fromPriv: me, toPub: d.pub, .init(repo: repoId, gen: next, to: d.id, from: deviceId)))
                    .map { ["device": d.id, "box": $0.base64EncodedString()] }
            }
            let res = await call("POST", "v1/env/\(repoId)/rotate", ["gen": next, "boxes": boxes, "files": files])
            if res["error"] == nil { notice = L("env.team.rotated"); return }
            // Someone else changed the team meanwhile: looked at again, once.
            guard ["devices", "files", "stale"].contains(res["error"] as? String ?? "") else { _ = fail(res); return }
            await refresh()
            if !rotate { return }
        }
    }

    // MARK: parts

    private func confirm(_ title: String, _ text: String, _ ok: String) -> Bool {
        let a = NSAlert()
        a.messageText = title
        a.informativeText = text
        a.addButton(withTitle: ok)
        a.addButton(withTitle: L("common.cancel"))
        return a.runModal() == .alertFirstButtonReturn
    }

    private static func random32() -> Data {
        var b = [UInt8](repeating: 0, count: 32)
        _ = SecRandomCopyBytes(kSecRandomDefault, 32, &b)
        return Data(b)
    }

    private static func date(_ s: String) -> Date? {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f.date(from: s) ?? ISO8601DateFormatter().date(from: s)
    }

    /// How many variables a pull adds, changes and removes (names and values aren't shown).
    static func difference(_ a: String, _ b: String) -> (added: Int, changed: Int, removed: Int) {
        func pairs(_ t: String) -> [String: String] {
            var out: [String: String] = [:]
            for l in EnvFiles.parse(t) where l.kind == .pair && l.enabled { out[l.key] = l.value }
            return out
        }
        let x = pairs(a), y = pairs(b)
        return (y.keys.filter { x[$0] == nil }.count, y.keys.filter { x[$0] != nil && x[$0] != y[$0] }.count, x.keys.filter { y[$0] == nil }.count)
    }
}
