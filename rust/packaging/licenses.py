#!/usr/bin/env python3
"""Writes packaging/LICENSES.md: the notices a bundle of Orbiterm must carry.

The Rust crates come from `cargo metadata` (what the `orbiterm` program links on the Mac and on Windows, normal dependencies
only), each with its license and its license files; the texts that are the same file are written once. The rest (Herdr's
parts of GPUI, Ghostty's VT, fonts, the pages' libraries, the programs the bundle carries) is listed by hand below and read
from the files that came with it. Standard library only: `python3 packaging/licenses.py [out.md]`.
"""
import hashlib
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)  # rust/
REPO = os.path.dirname(ROOT)  # the repository
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "LICENSES.md")
TARGETS = ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc"]
NAMES = ("license", "licence", "copying", "notice", "unlicense", "copyright")
# The WebView2 SDK's LICENSE.txt (nuget.org, Microsoft.Web.WebView2): webview2-com-sys carries its loader without it.
WEBVIEW2 = """Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * The name of Microsoft Corporation, or the names of its contributors
may not be used to endorse or promote products derived from this
software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""


def metadata(target):
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--offline", "--filter-platform", target],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout
    return json.loads(out)


def linked(meta, root_name="orbiterm"):
    """The ids of the packages the program links: normal dependencies of `orbiterm`, all the way down."""
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    start = next(i for i, p in packages.items() if p["name"] == root_name and p["source"] is None)
    seen, todo = set(), [start]
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        for d in nodes[i]["deps"]:
            if any(k["kind"] is None for k in d["dep_kinds"]):
                todo.append(d["pkg"])
    return {i: packages[i] for i in seen}


def license_files(pkg):
    folder = os.path.dirname(pkg["manifest_path"])
    found = []
    for name in sorted(os.listdir(folder)):
        path = os.path.join(folder, name)
        if os.path.isfile(path) and name.lower().startswith(NAMES):
            found.append(path)
    return found


def read(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        return f.read().strip()


def highlight():
    """The notice that packaging/highlight-rules.mjs copies out of the library."""
    with open(os.path.join(ROOT, "crates", "orbiterm-ui-messages", "data", "highlight.json"), encoding="utf-8") as f:
        return "\n".join(json.load(f)["notice"]).strip()


def hand_written():
    """What no crate says: (title, text before, files to quote)."""
    mac = os.path.join(REPO, "mac", "Resources")
    fonts = os.path.join(mac, "web", "themes", "fonts")
    assets = os.path.join(ROOT, "crates", "orbiterm-term", "assets")
    return [
        ("Herdr and GPUI",
         "The terminal view and the window layer come from Herdr (github.com/ogulcancelik/herdr, Apache-2.0), with its patched copies of GPUI "
         "(Zed Industries, Apache-2.0; vendor/gpui-pre*, vendor/gpui-kit). vendor/PATCHES-HERDR.md and vendor/PATCHES-ORBITERM.md say what was "
         "changed in each, as the license asks. Apache-2.0 notices:",
         [os.path.join(ROOT, "vendor", "LICENSE-HERDR"), os.path.join(ROOT, "vendor", "gpui-pre", "LICENSE-APACHE")]),
        ("Ghostty's virtual terminal",
         "The escape sequences are parsed by libghostty-vt, built from vendor/ghostty (github.com/ghostty-org/ghostty).",
         [os.path.join(ROOT, "vendor", "ghostty", "LICENSE")]),
        ("Fonts in the program",
         "JetBrains Mono (SIL Open Font License 1.1), Symbols Nerd Font (MIT), Geist and Geist Mono, Share Tech Mono and Black Ops One "
         "(each SIL Open Font License 1.1) and Codicons (Microsoft, CC BY 4.0 for the font, MIT for the code).",
         [os.path.join(assets, "OFL-JetBrainsMono.txt"), os.path.join(assets, "LICENSE-SymbolsNerdFont.txt")]
         + [os.path.join(fonts, f) for f in ("OFL-Geist.txt", "OFL-GeistMono.txt", "OFL-ShareTechMono.txt", "OFL-BlackOpsOne.txt")]),
        ("The pages' libraries (Resources/web)",
         "The editor pages carry Monaco (MIT; the full third-party list is Resources/web/editor/ThirdPartyNotices.txt, which the bundle "
         "holds), vscode-textmate and the TextMate grammars, and the themes' colours come from the projects named below.",
         [os.path.join(mac, "web", "editor", "LICENSE.txt"), os.path.join(mac, "web", "tm", "LICENSES.txt"), os.path.join(mac, "web", "themes", "LICENSES.txt")]),
        ("highlight.js",
         "The colours and the guessed language of the code in messages follow highlight.js's rules (crates/orbiterm-ui-messages/data/highlight.json).\n\n"
         f"```text\n{highlight()}\n```", []),
        ("Microsoft WebView2 loader (Windows)", f"Linked into the Windows program.\n\n```text\n{WEBVIEW2}\n```", []),
        ("Layouts after Herdr's",
         "Orbiterm T3 follows Herdr T3 (github.com/JinJieBeWater/herdr-t3, by JinJieBeWater, Apache-2.0, the license above): its "
         "measures, states and the way its Inbox works, written again in Rust (crates/orbiterm-ui-layouts). Its look and its Settle "
         "follow T3 Code (github.com/pingdotgg/t3code, MIT), its icons are Lucide's (lucide.dev, ISC; crates/orbiterm-ui-layouts/src/lucide.rs) "
         "and its own colours are Catppuccin Mocha (MIT, with the themes above).",
         [os.path.join(ROOT, "crates", "orbiterm-ui-layouts", "licenses", f) for f in ("LICENSE-lucide", "LICENSE-t3code")]),
        ("Programs the bundle carries",
         "caveman (github.com/JuliusBrussee/caveman, MIT): its rules, put in the AIs' settings only when the user turns it on. rtk "
         "(github.com/rtk-ai/rtk, Apache-2.0): a token saver, started only when the user turns it on; its own LICENSE is in the bundle beside it.",
         [os.path.join(mac, "caveman", "LICENSE")]),
    ]


def main():
    merged = {}
    for target in TARGETS:
        for pkg in linked(metadata(target)).values():
            # Our own crates are not third-party.
            if pkg["source"] is None and "vendor" not in pkg["manifest_path"]:
                continue
            merged[(pkg["name"], pkg["version"])] = pkg
    texts, crates = {}, []
    for (name, version), pkg in sorted(merged.items()):
        keys = []
        for path in license_files(pkg):
            text = read(path)
            if text:
                key = hashlib.sha256(text.encode()).hexdigest()[:12]
                texts.setdefault(key, text)
                keys.append(key)
        crates.append((name, version, pkg.get("license") or pkg.get("license_file") or "see its files", pkg.get("repository") or "", keys))

    out = ["# Orbiterm: licenses and notices", "",
           "Orbiterm is all rights reserved. It carries the following software, each under its own license. Generated by "
           "`packaging/licenses.py` from `cargo metadata`; do not edit by hand.", ""]
    for title, intro, files in hand_written():
        out += [f"## {title}", "", intro, ""]
        for f in files:
            if os.path.exists(f):
                out += [f"### {os.path.basename(f)}", "", "```text", read(f), "```", ""]
        out.append("")
    out += ["## Rust crates", "", f"{len(crates)} crates, linked on the Mac or Windows build. Texts are at the end, each written once; "
            "the code beside a crate says which of its files apply.", "",
            "| Crate | Version | License | Texts |", "| --- | --- | --- | --- |"]
    for name, version, lic, repo, keys in crates:
        out.append(f"| {name} | {version} | {lic.replace('|', '/')} | {', '.join(sorted(set(keys))) or 'none shipped'} |")
    out += ["", "### Texts", ""]
    for key, text in sorted(texts.items()):
        users = [c[0] for c in crates if key in c[4]]
        shown = ", ".join(users[:6]) + (f" and {len(users) - 6} more" if len(users) > 6 else "")
        out += [f"#### {key} ({shown})", "", "```text", text, "```", ""]
    with open(OUT, "w", encoding="utf-8") as f:
        f.write("\n".join(out))
    print(f"{OUT}: {len(crates)} crates, {len(texts)} distinct texts, {os.path.getsize(OUT) // 1024} KB")


if __name__ == "__main__":
    main()
