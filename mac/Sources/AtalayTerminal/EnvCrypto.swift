import CryptoKit
import Foundation

/// Shared env files' cryptography (docs/env-share.md), Windows' envcrypto.js: X25519 device keys, a team key wrapped to
/// each approved computer, AES-256-GCM files under a key derived from it. CryptoKit and Foundation only, so the check in
/// mac/tests/envcrypto (run.sh) builds it alone and opens what node made, and node opens what it makes.
enum EnvCrypto {
    enum Failure: Error { case badKey, badBox }

    struct Wrap { let repo: String; let gen: Int; let to: String; let from: String }
    struct File { let repo: String; let gen: Int; let path: String; let version: Int }

    static func newDeviceKey() -> (priv: Data, pub: Data) {
        let k = Curve25519.KeyAgreement.PrivateKey()
        return (k.rawRepresentation, k.publicKey.rawRepresentation)
    }

    static func publicOf(_ priv: Data) throws -> Data {
        guard let k = try? Curve25519.KeyAgreement.PrivateKey(rawRepresentation: priv) else { throw Failure.badKey }
        return k.publicKey.rawRepresentation
    }

    static func fingerprint(_ pub: Data) -> String {
        groups(Data(SHA256.hash(data: Data("orbiterm env fp v1\n".utf8) + pub)).prefix(10))
    }

    static func teamCode(repo: String, gen: Int, key: Data) -> String {
        groups(Data(SHA256.hash(data: Data("orbiterm env team v1\n\(repo)\n\(gen)\n".utf8) + key)).prefix(6))
    }

    /// The team key in a box only `toPub` opens, made by `fromPriv`'s owner (92 bytes: eph ‖ nonce ‖ ciphertext ‖ tag).
    static func wrap(_ teamKey: Data, fromPriv: Data, toPub: Data, _ c: Wrap, eph: Data? = nil, nonce: Data? = nil) throws -> Data {
        guard teamKey.count == 32 else { throw Failure.badKey }
        let e = try eph.map { try key($0) } ?? Curve25519.KeyAgreement.PrivateKey()
        let from = try key(fromPriv)
        let ephPub = e.publicKey.rawRepresentation
        let ikm = try agree(e, toPub) + agree(from, toPub)
        let k = derive(ikm, salt: ephPub + from.publicKey.rawRepresentation + toPub, info: "orbiterm env wrap v1")
        return ephPub + (try seal(k, teamKey, aad: wrapAad(c), nonce: nonce))
    }

    /// The team key out of a box for `toPriv`, made by `fromPub`'s owner; throws if anything differs.
    static func unwrap(_ box: Data, toPriv: Data, fromPub: Data, _ c: Wrap) throws -> Data {
        guard box.count == 92 else { throw Failure.badBox }
        let me = try key(toPriv)
        let ephPub = Data(box.prefix(32))
        let ikm = try agree(me, ephPub) + agree(me, fromPub)
        let k = derive(ikm, salt: ephPub + fromPub + me.publicKey.rawRepresentation, info: "orbiterm env wrap v1")
        return try open(k, Data(box.dropFirst(32)), aad: wrapAad(c))
    }

    static func encryptFile(_ teamKey: Data, _ plain: Data, _ c: File, nonce: Data? = nil) throws -> Data {
        try seal(fileKey(teamKey, c), plain, aad: fileAad(c), nonce: nonce)
    }

    static func decryptFile(_ teamKey: Data, _ ct: Data, _ c: File) throws -> Data {
        try open(fileKey(teamKey, c), ct, aad: fileAad(c))
    }

    // MARK: parts

    private static func wrapAad(_ c: Wrap) -> String { "orbiterm env key v1\n\(c.repo)\n\(c.gen)\n\(c.to)\n\(c.from)" }
    private static func fileAad(_ c: File) -> String { "orbiterm env file v1\n\(c.repo)\n\(c.gen)\n\(c.path)\n\(c.version)" }

    private static func fileKey(_ teamKey: Data, _ c: File) throws -> SymmetricKey {
        guard teamKey.count == 32 else { throw Failure.badKey }
        return derive(teamKey, salt: Data(), info: "orbiterm env file v1\n\(c.repo)\n\(c.gen)")
    }

    private static func key(_ raw: Data) throws -> Curve25519.KeyAgreement.PrivateKey {
        guard raw.count == 32, let k = try? Curve25519.KeyAgreement.PrivateKey(rawRepresentation: raw) else { throw Failure.badKey }
        return k
    }

    /// An all-zero result is a low-order public key: refused, as node's side does.
    private static func agree(_ priv: Curve25519.KeyAgreement.PrivateKey, _ pub: Data) throws -> Data {
        guard pub.count == 32, let p = try? Curve25519.KeyAgreement.PublicKey(rawRepresentation: pub),
              let s = try? priv.sharedSecretFromKeyAgreement(with: p) else { throw Failure.badKey }
        let raw = s.withUnsafeBytes { Data($0) }
        guard raw.contains(where: { $0 != 0 }) else { throw Failure.badKey }
        return raw
    }

    private static func derive(_ ikm: Data, salt: Data, info: String) -> SymmetricKey {
        HKDF<SHA256>.deriveKey(inputKeyMaterial: SymmetricKey(data: ikm), salt: salt, info: Data(info.utf8), outputByteCount: 32)
    }

    private static func seal(_ k: SymmetricKey, _ plain: Data, aad: String, nonce: Data?) throws -> Data {
        let n = try nonce.map { try AES.GCM.Nonce(data: $0) } ?? AES.GCM.Nonce()
        let s = try AES.GCM.seal(plain, using: k, nonce: n, authenticating: Data(aad.utf8))
        return Data(n) + s.ciphertext + s.tag
    }

    private static func open(_ k: SymmetricKey, _ box: Data, aad: String) throws -> Data {
        guard box.count >= 28 else { throw Failure.badBox }
        guard let s = try? AES.GCM.SealedBox(nonce: AES.GCM.Nonce(data: box.prefix(12)), ciphertext: box.dropFirst(12).dropLast(16), tag: box.suffix(16)),
              let plain = try? AES.GCM.open(s, using: k, authenticating: Data(aad.utf8)) else { throw Failure.badBox }
        return plain
    }

    private static func groups(_ d: Data) -> String {
        let hex = d.map { String(format: "%02X", $0) }.joined()
        return stride(from: 0, to: hex.count, by: 4).map { i -> String in
            let a = hex.index(hex.startIndex, offsetBy: i)
            return String(hex[a..<hex.index(a, offsetBy: 4)])
        }.joined(separator: "-")
    }
}
