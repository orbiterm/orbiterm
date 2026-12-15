#!/bin/bash
# A new version for everyone: raises CFBundleVersion by one and sets the version, builds the app (Apple Silicon +
# Intel) with its .dmg for new users (scripts/make-dmg.sh), then publishes it as an in-app update for everyone else
# (scripts/publish.sh: a GitHub release, recorded in the API).
#   scripts/release.sh 0.5.1 $'first change\nsecond change'   (one line per change: the app lists them)
#   ATALAY_API_URL=http://127.0.0.1:4800 scripts/release.sh …   to try it against the local API
#   DEVELOPER_ID=1 scripts/release.sh …   signed with Apple's Developer ID and notarized (build-app.sh, make-dmg.sh).
#     Only once a release whose updater takes a Developer ID build (Updater.signedAs) is out.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="${1:?usage: scripts/release.sh <version> [notes]}"
# Before anything changes (a new key, the build number): the Developer ID and Apple's notary service are reachable.
if [ "${DEVELOPER_ID:-}" = 1 ]; then
  export DEVELOPER_ID
  DEVID=${ATALAY_DEVELOPER_ID:-"Developer ID Application: ATALAY KARAHAN (8MPHM92P3S)"}
  security find-identity -v -p codesigning | grep -qF "\"$DEVID\"" \
    || { echo "release: no \"$DEVID\" in the keychain" >&2; exit 1; }
  xcrun notarytool history --keychain-profile "${ATALAY_NOTARY_PROFILE:-orbiterm-notary}" >/dev/null \
    || { echo "release: notarytool can't sign in with its keychain profile" >&2; exit 1; }
fi
# The key the build signs its API calls with, registered with that API before anyone has the build
# (scripts/client-key.sh; a local API pairs with the staging key). For production every release gets a fresh one
# (scripts/rotate-key.sh). Once the release is out the key goes live (below), which ends the Mac keys before it: no XP
# after 10 minutes, dead after 24 hours (API src/clientauth.ts); keys replaced a month ago are revoked for the books.
PRODUCTION=1
case "${ATALAY_API_URL:-}" in
  http://127.0.0.1* | http://localhost*) PRODUCTION=0; export ATALAY_CLIENT_KEY_FILE="$HOME/.atalay-terminal/client-key-staging" ;;
esac
if [ $PRODUCTION = 1 ]; then
  scripts/rotate-key.sh "$HOME/.atalay-terminal/client-key"
  export ATALAY_CLIENT_KEY_LABEL="mac $VERSION"
fi
scripts/client-key.sh
# Admin token through a file descriptor, as in client-key.sh and publish.sh.
API="${ATALAY_API_URL:-https://terminal-api.atalaykarahan.com}"
TOKEN="${ATALAY_ADMIN_TOKEN:-}"
if [ -z "$TOKEN" ]; then
  if [ $PRODUCTION = 0 ]; then TOKEN="$(sed -n 's/^ADMIN_TOKEN=//p' ../../orbiterm-api/.env 2>/dev/null)"
  else TOKEN="$(cat ~/.atalay-terminal/admin-token 2>/dev/null || true)"; fi
fi
KEYFILE="${ATALAY_CLIENT_KEY_FILE:-$HOME/.atalay-terminal/client-key}"
KEY_ID=$(cut -d: -f1 "$KEYFILE")
PLIST=Resources/Info.plist
BUILD=$(( $(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$PLIST") + 1 ))
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $BUILD" -c "Set :CFBundleShortVersionString $VERSION" "$PLIST"
scripts/make-dmg.sh
# The build carries this key's tag (build-app.sh wrote it into ClientKey+Build.swift): the API learns its key now, before
# anyone has the build. Only then, and never changed after (the API refuses another). A failure here only warns: the
# build works as before. Registered only when the API says the key has it: one that doesn't know the field still says 200.
GEN=Sources/AtalayTerminal/ClientKey+Build.swift
if grep -q '^    static let tag: .* = (key: ' "$GEN" 2>/dev/null && grep -qF "(id: \"$KEY_ID\"," "$GEN" \
  && [ "$(cut -d: -f1 "$KEYFILE.tag" 2>/dev/null)" = "$KEY_ID" ]; then
  if python3 - "$KEYFILE" <<'PY' | curl -fsS -X PUT "$API/v1/admin/client-keys/$KEY_ID" -H @<(printf 'authorization: Bearer %s\n' "$TOKEN") -H 'content-type: application/json' --data-binary @- \
    | python3 -c 'import json, sys; sys.exit(0 if json.load(sys.stdin).get("tagged") is True else 1)' 2>/dev/null
import json, sys
secret = open(sys.argv[1]).read().strip().split(':')[1]
tag = open(sys.argv[1] + '.tag').read().strip().split(':')[1]
print(json.dumps({"secret": secret, "tag": tag}))
PY
  then echo "client key $KEY_ID: its tag registered with $API"
  else echo "warning: client key $KEY_ID's tag couldn't be registered with $API; the build works without it" >&2
  fi
fi
scripts/publish.sh "${2:-}"
# The release is visible to installed apps: this build's key goes live, which starts the end of the Mac keys before it.
# The release is already out by now, so a failure here only warns: the keys before it go on working until this is done.
if curl -fsS -X PUT "$API/v1/admin/client-keys/$KEY_ID/live" -H @<(printf 'authorization: Bearer %s\n' "$TOKEN") >/dev/null; then
  echo "client key $KEY_ID is live: the keys before it stop earning XP in 10 minutes and end in 24 hours"
else
  echo "warning: the release is out, but client key $KEY_ID couldn't be marked live, so the keys before it keep working;" >&2
  echo "  mark it by hand: PUT $API/v1/admin/client-keys/$KEY_ID/live with the admin token" >&2
fi
if [ $PRODUCTION = 1 ]; then scripts/retire-keys.sh 30; fi
