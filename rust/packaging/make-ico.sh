#!/bin/bash
# Makes packaging/orbiterm.ico (the Windows exe's and installer's icon) from the Electron app's build/icon.png, as PNG entries of
# 16 to 256 px in one .ico. A Mac does it (sips and python3); the file is kept in the repository, so a Windows build needs nothing.
set -euo pipefail
cd "$(dirname "$0")"
SRC="${1:-../../windows/build/icon.png}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
for S in 16 24 32 48 64 128 256; do sips -z $S $S "$SRC" --out "$WORK/$S.png" >/dev/null; done
python3 -I - "$WORK" orbiterm.ico <<'PY'
import struct, sys
work, out = sys.argv[1], sys.argv[2]
sizes = [16, 24, 32, 48, 64, 128, 256]
images = [open(f"{work}/{s}.png", "rb").read() for s in sizes]
head = struct.pack("<HHH", 0, 1, len(sizes))
offset = 6 + 16 * len(sizes)
entries = b""
for s, data in zip(sizes, images):
    entries += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(data), offset)
    offset += len(data)
open(out, "wb").write(head + entries + b"".join(images))
PY
ls -l orbiterm.ico
