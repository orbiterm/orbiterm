import AppKit
import Foundation
import UniformTypeIdentifiers

/// Photos and videos sent with feedback (web/cloud.js, the feedback window; windows/src/feedbackfiles.js on Windows). The page
/// asks for the file picker and gets back what each file is (name, size, type, kind) under an opaque ref: the path stays here.
/// On send the API checks the list and signs one upload per file, the bytes go straight to the storage from here (as a shared
/// note's files, Attachments.swift), and the API looks at what arrived. Reached through CloudBridge, the dashboard only.
@MainActor
enum FeedbackFiles {
    /// The API's limits (a photo, a video; files and videos per feedback), checked here first so a file that can't go is said at
    /// once, before anything is sent.
    nonisolated static let limit = ["image": 10 * 1024 * 1024, "video": 50 * 1024 * 1024]
    nonisolated static let maxFiles = 4
    nonisolated static let maxVideos = 1
    /// The only types taken, by extension; the first bytes must agree.
    nonisolated static let types = [
        "png": "image/png", "jpg": "image/jpeg", "jpeg": "image/jpeg", "webp": "image/webp", "gif": "image/gif",
        "mp4": "video/mp4", "mov": "video/quicktime", "webm": "video/webm",
    ]
    private static let head = 16

    private struct Picked { let url: URL; let name: String; let size: Int; let mime: String; let kind: String }
    /// The files picked for the feedback window, by ref, until it's sent or one is removed.
    private static var refs: [String: Picked] = [:]

    nonisolated static func kindOf(_ mime: String) -> String { mime.hasPrefix("video/") ? "video" : "image" }

    /// Whether the first bytes are the type `mime` says.
    nonisolated static func magicOk(_ mime: String, _ d: Data) -> Bool {
        let b = [UInt8](d.prefix(16))
        func at(_ off: Int, _ s: String) -> Bool {
            let u = Array(s.utf8)
            return b.count >= off + u.count && Array(b[off..<off + u.count]) == u
        }
        switch mime {
        case "image/png": return b.count >= 8 && Array(b[0..<8]) == [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]
        case "image/jpeg": return b.count >= 3 && b[0] == 0xff && b[1] == 0xd8 && b[2] == 0xff
        case "image/webp": return at(0, "RIFF") && at(8, "WEBP")
        case "image/gif": return at(0, "GIF87a") || at(0, "GIF89a")
        case "video/mp4": return at(4, "ftyp")
        // Old QuickTime files start with an atom other than ftyp.
        case "video/quicktime": return ["ftyp", "moov", "mdat", "wide", "free"].contains { at(4, $0) }
        case "video/webm": return b.count >= 4 && b[0] == 0x1a && b[1] == 0x45 && b[2] == 0xdf && b[3] == 0xa3
        default: return false
        }
    }

    /// A file as the API will take it: `{ mime, kind }`, or `{ error: bad_type | empty | too_big, kind?, limit? }`.
    nonisolated static func check(name: String, size: Int, head: Data) -> [String: Any] {
        guard let mime = types[Attachments.ext(name)] else { return ["error": "bad_type"] }
        let kind = kindOf(mime), max = limit[kind] ?? 0
        if size == 0 { return ["error": "empty"] }
        if size > max { return ["error": "too_big", "kind": kind, "limit": max] }
        if !magicOk(mime, head) { return ["error": "bad_type"] }
        return ["mime": mime, "kind": kind]
    }

    /// Whether one more file of `kind` fits beside `have` (kinds already added): ≤ 4 files, ≤ 1 video.
    nonisolated static func fits(_ have: [String], _ kind: String) -> Bool {
        have.count < maxFiles && (kind != "video" || have.filter { $0 == "video" }.count < maxVideos)
    }

    static func handle(_ body: [String: Any]) async -> [String: Any] {
        switch body["type"] as? String {
        case "fbkPick":
            return await pick(have: body["have"] as? [String] ?? [])
        case "fbkSend":
            return await send(body["body"] as? String, body["refs"] as? [String] ?? [])
        case "fbkDrop":
            for r in body["refs"] as? [String] ?? [] { refs[r] = nil }
            return ["ok": true]
        default:
            return ["error": "unknown request"]
        }
    }

    /// The picker (only the allowed types), then each file's size and first bytes (nothing else is read until it's sent). `have`:
    /// the refs already in the window, for the count. `{ files: [{ ref, name, size, mime, kind }], errors: [{ error, name, … }] }`.
    private static func pick(have: [String]) async -> [String: Any] {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        panel.allowedContentTypes = types.keys.compactMap { UTType(filenameExtension: $0) }
        panel.message = L("cloud.feedback.pick")
        panel.prompt = L("attach.pick.add")
        let urls: [URL] = await withCheckedContinuation { c in
            panel.begin { result in c.resume(returning: result == .OK ? panel.urls : []) }
        }
        var kinds = have.compactMap { refs[$0]?.kind }
        var files: [[String: Any]] = [], errors: [[String: Any]] = []
        for u in urls.prefix(20) {
            let name = Attachments.cleanName(u.lastPathComponent)
            var c: [String: Any]
            if let size = try? u.resourceValues(forKeys: [.fileSizeKey]).fileSize {
                let first = size > 0 ? ((try? FileHandle(forReadingFrom: u)).flatMap { h in defer { try? h.close() }; return try? h.read(upToCount: head) } ?? Data()) : Data()
                c = check(name: name, size: size, head: first)
                c["size"] = size
            } else {
                c = ["error": "read"]
            }
            if c["error"] == nil, let kind = c["kind"] as? String, !fits(kinds, kind) { c = ["error": "too_many_files"] }
            guard c["error"] == nil, let mime = c["mime"] as? String, let kind = c["kind"] as? String, let size = c["size"] as? Int else {
                c["name"] = name
                c["size"] = nil
                errors.append(c)
                continue
            }
            let ref = UUID().uuidString.lowercased()
            refs[ref] = Picked(url: u, name: name, size: size, mime: mime, kind: kind)
            kinds.append(kind)
            files.append(["ref": ref, "name": name, "size": size, "mime": mime, "kind": kind])
        }
        return ["files": files, "errors": errors]
    }

    /// The feedback with its files: POST v1/feedback with what each is, a PUT of each to the address it signed, then each one's
    /// done. `{ ok, failed }` (failed: files that didn't make it after the feedback itself was taken) or the API's `{ error, … }`.
    private static func send(_ body: String?, _ list: [String]) async -> [String: Any] {
        guard let body else { return ["error": "bad_request"] }
        let picked = list.compactMap { refs[$0] }
        guard !picked.isEmpty, picked.count == list.count else { return ["error": "read"] }
        var kinds: [String] = []
        var out: [(data: Data, name: String, mime: String, sha: String)] = []
        for f in picked {
            let url = f.url
            let read = await Task.detached { () -> (Data, String)? in
                guard let d = try? Data(contentsOf: url) else { return nil }
                return (d, Attachments.hex(d))
            }.value
            guard let (data, sha) = read else { return ["error": "read", "name": f.name] }
            // Changed since it was picked: checked again as it is now.
            var c = check(name: f.name, size: data.count, head: data.prefix(head))
            if c["error"] != nil { c["name"] = f.name; return c }
            guard let mime = c["mime"] as? String, let kind = c["kind"] as? String else { return ["error": "read"] }
            if !fits(kinds, kind) { return ["error": "too_many_files"] }
            kinds.append(kind)
            out.append((data, f.name, mime, sha))
        }
        let meta = out.map { ["name": $0.name, "size": $0.data.count, "mime": $0.mime, "sha256": $0.sha] as [String: Any] }
        let made = await Cloud.shared.social("POST", "v1/feedback", body: ["body": body, "files": meta])
        guard let m = made as? [String: Any] else { return ["error": "offline"] }
        if m["error"] is String { return m }
        // The feedback is in: from here a failed file is counted, not sent again with the text.
        for r in list { refs[r] = nil }
        let signed = m["files"] as? [[String: Any]] ?? []
        var failed = 0
        for (i, f) in out.enumerated() where !(await upload(i < signed.count ? signed[i] : [:], f.data)) { failed += 1 }
        return ["ok": true, "failed": failed]
    }

    /// One file to the storage at the address the API signed (the files come back in the order they were sent), then done.
    private static func upload(_ s: [String: Any], _ data: Data) async -> Bool {
        guard let id = s["id"] as? String, UUID(uuidString: id) != nil, let str = s["url"] as? String, let url = URL(string: str),
              url.scheme == "https" || url.scheme == "http", let headers = s["headers"] as? [String: String] else { return false }
        var req = URLRequest(url: url)
        req.httpMethod = "PUT"
        for (k, v) in headers where k.lowercased() != "content-length" { req.setValue(v, forHTTPHeaderField: k) }
        do {
            let (_, response) = try await Attachments.session.upload(for: req, from: data)
            guard (200..<300).contains((response as? HTTPURLResponse)?.statusCode ?? 0) else { return false }
        } catch { return false }
        let done = await Cloud.shared.social("POST", "v1/feedback/files/\(id.lowercased())/done", body: [:])
        return (done as? [String: Any])?["error"] == nil
    }
}
