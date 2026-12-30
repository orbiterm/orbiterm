#!/usr/bin/env python3
"""The MCP bridge (`--mcp-bridge`) must end cleanly when whoever started it stops reading its answers.

  swift build && scripts/mcp-pipe-check.py [path to the executable]

Runs with an empty home folder of its own, so it never reaches an Orbiterm that is open on this Mac.
"""
import json, os, subprocess, sys, tempfile

EXE = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.build/debug/atalay-terminal")
PING = {"jsonrpc": "2.0", "id": 1, "method": "ping"}
CALL = {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "none", "arguments": {}}}


def start(home, **kw):
    env = {**os.environ, "CFFIXED_USER_HOME": home}
    return subprocess.Popen([EXE, "--mcp-bridge"], stdin=subprocess.PIPE, stderr=subprocess.PIPE, env=env, **kw)


def ask(p, msg):
    p.stdin.write(json.dumps(msg).encode() + b"\n")
    p.stdin.flush()


def ended(p):
    """The exit code (negative: the signal that killed it). Its stdin stays open: the failed write alone must end it."""
    try:
        code = p.wait(timeout=20)
    except subprocess.TimeoutExpired:
        p.kill()
        return "still running after 20 s"
    err = p.stderr.read().decode(errors="replace").strip()
    return code if code == 0 else f"{code} {err[:200]}"


def healthy(home):
    p = start(home, stdout=subprocess.PIPE)
    for msg in (PING, CALL):
        ask(p, msg)
        if json.loads(p.stdout.readline()).get("id") != msg["id"]:
            return "wrong answer"
    p.stdin.close()
    return ended(p)


def reader_gone(home, msg):
    p = start(home, stdout=subprocess.PIPE)
    ask(p, PING)
    p.stdout.readline()
    p.stdout.close()
    ask(p, msg)
    return ended(p)


def no_stdout(home):
    p = start(home, preexec_fn=lambda: os.close(1))
    ask(p, PING)
    return ended(p)


failed = False
with tempfile.TemporaryDirectory() as home:
    for name, run in [
        ("answers, then ends with its stdin", lambda: healthy(home)),
        ("reader gone, answer from the main thread", lambda: reader_gone(home, PING)),
        ("reader gone, answer from a tool call's thread", lambda: reader_gone(home, CALL)),
        ("started without a stdout", lambda: no_stdout(home)),
    ]:
        result = run()
        failed |= result != 0
        print("ok  " if result == 0 else "FAIL", name, "" if result == 0 else f"-> {result}")
sys.exit(failed)
