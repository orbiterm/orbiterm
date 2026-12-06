#!/bin/bash
# EnvCrypto.swift against the vectors node made (no XCTest target in Package.swift: the file is pure, so it builds on its own).
set -euo pipefail
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
swiftc -O ../../Sources/AtalayTerminal/EnvCrypto.swift main.swift -o "$out/envcrypto-tests"
"$out/envcrypto-tests" ../envcrypto-vectors.json
