// The Swift side of the shared env files' vectors (../envcrypto-vectors.json; ../envcrypto.selfcheck.js is node's): run.sh.
// The same fixed inputs must make node's bytes exactly, and node's bytes must open.
import Foundation

func hex(_ d: Data) -> String { d.map { String(format: "%02x", $0) }.joined() }
func data(_ h: String) -> Data {
    var d = Data(), i = h.startIndex
    while i < h.endIndex { let j = h.index(i, offsetBy: 2); d.append(UInt8(h[i..<j], radix: 16)!); i = j }
    return d
}
func check(_ ok: Bool, _ what: String) { if !ok { print("FAIL:", what); exit(1) } }

let v = try! JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1]))) as! [String: Any]
let s = { (k: String) in v[k] as! String }
let w = v["wrap"] as! [String: Any], wc = w["ctx"] as! [String: Any]
let f = v["file"] as! [String: Any], fc = f["ctx"] as! [String: Any]
let wrapCtx = EnvCrypto.Wrap(repo: wc["repo"] as! String, gen: wc["gen"] as! Int, to: wc["to"] as! String, from: wc["from"] as! String)
let fileCtx = EnvCrypto.File(repo: fc["repo"] as! String, gen: fc["gen"] as! Int, path: fc["path"] as! String, version: fc["version"] as! Int)
let alice = data(s("alicePriv")), bob = data(s("bobPriv")), team = data(s("team"))

check(hex(try! EnvCrypto.publicOf(alice)) == s("alicePub"), "alice pub")
check(hex(try! EnvCrypto.publicOf(bob)) == s("bobPub"), "bob pub")
check(EnvCrypto.fingerprint(data(s("alicePub"))) == s("aliceFingerprint"), "fingerprint")
check(EnvCrypto.teamCode(repo: wrapCtx.repo, gen: wrapCtx.gen, key: team) == s("teamCode"), "team code")
let box = try! EnvCrypto.wrap(team, fromPriv: alice, toPub: data(s("bobPub")), wrapCtx, eph: data(w["eph"] as! String), nonce: data(w["nonce"] as! String))
check(hex(box) == w["box"] as! String, "wrap bytes")
check(try! EnvCrypto.unwrap(data(w["box"] as! String), toPriv: bob, fromPub: data(s("alicePub")), wrapCtx) == team, "unwrap node's box")
check((try? EnvCrypto.unwrap(box, toPriv: bob, fromPub: data(s("bobPub")), wrapCtx)) == nil, "wrong sender refused")
let ct = try! EnvCrypto.encryptFile(team, Data((f["plain"] as! String).utf8), fileCtx, nonce: data(f["nonce"] as! String))
check(hex(ct) == f["ct"] as! String, "file bytes")
check(String(decoding: try! EnvCrypto.decryptFile(team, data(f["ct"] as! String), fileCtx), as: UTF8.self) == f["plain"] as! String, "decrypt node's file")
let other = EnvCrypto.File(repo: fileCtx.repo, gen: fileCtx.gen, path: fileCtx.path, version: fileCtx.version + 1)
check((try? EnvCrypto.decryptFile(team, ct, other)) == nil, "other version refused")
check((try? EnvCrypto.wrap(team, fromPriv: alice, toPub: Data(count: 32), wrapCtx)) == nil, "low-order key refused")
let a = EnvCrypto.newDeviceKey(), b = EnvCrypto.newDeviceKey()
check(try! EnvCrypto.unwrap(try! EnvCrypto.wrap(team, fromPriv: a.priv, toPub: b.pub, wrapCtx), toPriv: b.priv, fromPub: a.pub, wrapCtx) == team, "random round trip")
print("envcrypto (swift): ok")
