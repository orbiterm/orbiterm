#!/bin/bash
# Discord closing its socket must never end the app. The real DiscordPresence.swift, with stand-ins for the few app types
# it reads, connects over and over to a pretend Discord that answers READY and hangs up at once.
#   scripts/discord-close-check.sh [closes per run, default 5000]
# Four runs side by side, about half a minute. It never talks to the Discord on this Mac: its own folder comes first.
set -euo pipefail
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cat > "$work/main.swift" <<'SWIFT'
import Foundation

struct SessionBrief { var id = "", name = "", cwd = "", status = "", live = false, statusSince = 0.0 }
final class Cloud: @unchecked Sendable {
    struct XP { var today = 0, level = 0, rank = "" }
    struct State { var xp: XP? }
    static let shared = Cloud()
    let state = State()
}
enum Sessions { static func cloexec(_ fd: Int32) -> Int32 { fd } }
func L(_ key: String, _ params: [String: Any] = [:]) -> String { key }

func pretendDiscord(_ path: String) -> Never {
    signal(SIGPIPE, SIG_IGN)
    var addr = sockaddr_un()
    addr.sun_family = sa_family_t(AF_UNIX)
    withUnsafeMutableBytes(of: &addr.sun_path) { $0.copyBytes(from: Array(path.utf8)) }
    let s = socket(AF_UNIX, SOCK_STREAM, 0)
    let bound = withUnsafePointer(to: &addr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(s, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) }
    }
    guard bound == 0, listen(s, 64) == 0 else { fatalError("no socket at \(path)") }
    let body = Array(#"{"evt":"READY"}"#.utf8)
    let ready: [UInt8] = [1, 0, 0, 0, UInt8(body.count), 0, 0, 0] + body
    while true {
        let c = accept(s, nil, nil)
        guard c >= 0 else { continue }
        // The handshake first, as Discord does: hung up on before it, the app waits its 15 s.
        var hello = [UInt8](repeating: 0, count: 4096)
        _ = read(c, &hello, hello.count)
        _ = write(c, ready, ready.count)
        close(c)
    }
}

if CommandLine.arguments[1] == "serve" { pretendDiscord(CommandLine.arguments[2]) }
MainActor.assumeIsolated {
    var left = Int(CommandLine.arguments[1])!
    var was = false
    let discord = DiscordPresence.shared
    discord.onChange = {
        defer { was = discord.connected }
        guard was, !discord.connected else { return }
        left -= 1
        if left == 0 { exit(0) }
        // Not the app's 15 s wait, but long enough for what the last socket still had queued.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.003) { MainActor.assumeIsolated { discord.start() } }
    }
    discord.start()
}
RunLoop.main.run()
SWIFT
swiftc -O -swift-version 5 Sources/AtalayTerminal/DiscordPresence.swift "$work/main.swift" -o "$work/check"
"$work/check" serve "$work/discord-ipc-0" & disown
server=$!
trap 'kill $server 2>/dev/null || true; rm -rf "$work"' EXIT
while [ ! -S "$work/discord-ipc-0" ]; do sleep 0.1; done
runs=()
for i in 1 2 3 4; do TMPDIR="$work" "$work/check" "${1:-5000}" 2> "$work/err$i" & runs+=($!); done
bad=0
for i in 1 2 3 4; do
    code=0
    wait "${runs[$((i - 1))]}" 2>/dev/null || code=$?
    if [ $code = 0 ]; then echo "ok   run $i"; else echo "FAIL run $i: exit $code"; grep -m1 reason "$work/err$i" || true; bad=1; fi
done
exit $bad
