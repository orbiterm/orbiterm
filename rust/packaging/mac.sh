#!/bin/bash
# Builds "Orbiterm.app" from the Rust build, as ../mac/build-app.sh does for the Swift one. It builds and bundles and nothing
# else: it never opens the app, installs it, signs with a key it was not given, nor sends anything anywhere.
#
#   packaging/mac.sh                     the trial: "Orbiterm Staging Rust", bundle id com.atalay.orbiterm-rust, beside the installed app. It
#                                        talks to the staging API, as ../mac's STAGING=1 build, with the same keys:
#                                        ~/.atalay-terminal/client-key-staging and staging-access-key
#   RELEASE=1 packaging/mac.sh           the real one: "Orbiterm", the installed app's bundle id; built with ORBITERM_RELEASE=1,
#                                        which turns the trial limits off (crates/orbiterm/src/lib.rs TRIAL). It needs BUILD, and
#                                        the key a release signs its API calls with: ORBITERM_CLIENT_KEY_FILE, or
#                                        ~/.atalay-terminal/client-key, where ../mac/scripts/client-key.sh keeps it
#   OUT=dir                              where the app goes (default: target/bundle)
#   SKIP_SIGN=1                          leave signing out
#   DEVELOPER_ID=1                       sign with Apple's Developer ID instead, as notarization needs (as build-app.sh)
#   BUILD=44                             CFBundleVersion, which the updater compares: installed copies take a higher one only
#                                        (default: 1 for the trial, which doesn't update itself)
#   ARCHS=arm64 | "arm64 x86_64"         default: both when the Intel target is installed (rustup target add x86_64-apple-darwin),
#                                        else arm64 alone
#   RTK=path                             the rtk program to carry (default: ../mac/vendor/rtk/rtk when scripts/fetch-rtk.sh ran)
# The build needs the same environment as any cargo build here: ZIG (zig 0.16) for Ghostty's VT.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
MAC="$ROOT/../mac"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/ s/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ "${RELEASE:-}" = 1 ]; then
  LAST=$(plutil -extract CFBundleVersion raw "$MAC/Resources/Info.plist")
  [[ "${BUILD:-}" =~ ^[0-9]+$ ]] && [ "$BUILD" -gt "$LAST" ] || { echo "mac.sh: RELEASE=1 needs BUILD, a number above the Swift app's last ($LAST)" >&2; exit 1; }
  export ORBITERM_CLIENT_KEY_FILE="${ORBITERM_CLIENT_KEY_FILE:-$HOME/.atalay-terminal/client-key}"
  [ -s "$ORBITERM_CLIENT_KEY_FILE" ] || { echo "mac.sh: no API key ($ORBITERM_CLIENT_KEY_FILE): a build without it can't reach the API, so it is no release" >&2; exit 1; }
  NAME="Orbiterm"
  BUNDLE_ID="com.atalaykarahan.atalay-terminal"
  export ORBITERM_RELEASE=1
  # A release never holds the staging API's key.
  unset ORBITERM_ACCESS_KEY_FILE || true
  FEATURES=()
  ICON_VARIANT=""
  SHORT="$VERSION"
else
  NAME="Orbiterm Staging Rust"
  BUNDLE_ID="com.atalay.orbiterm-rust"
  unset ORBITERM_RELEASE || true
  export ORBITERM_CLIENT_KEY_FILE="${ORBITERM_CLIENT_KEY_FILE:-$HOME/.atalay-terminal/client-key-staging}"
  export ORBITERM_ACCESS_KEY_FILE="${ORBITERM_ACCESS_KEY_FILE:-$HOME/.atalay-terminal/staging-access-key}"
  for KEY in "$ORBITERM_CLIENT_KEY_FILE" "$ORBITERM_ACCESS_KEY_FILE"; do
    [ -s "$KEY" ] || { echo "mac.sh: $KEY is missing or empty: the staging API answers only with its keys, and the trial would have no account, friends or leaderboard" >&2; exit 1; }
  done
  FEATURES=(--features orbiterm-cloud/staging)
  ICON_VARIANT="staging"
  SHORT="$VERSION-rust"
  BUILD="${BUILD:-1}"
fi
# The oldest macOS it says it runs on is the one it is built for.
MACOSX_DEPLOYMENT_TARGET=$(plutil -extract LSMinimumSystemVersion raw "$MAC/Resources/Info.plist")
export MACOSX_DEPLOYMENT_TARGET
RTK="${RTK:-$MAC/vendor/rtk/rtk}"
[ "${RELEASE:-}" != 1 ] || [ -x "$RTK" ] || { echo "mac.sh: no rtk at $RTK (../mac/scripts/fetch-rtk.sh fetches it): the token saver would be missing for everyone" >&2; exit 1; }
OUT="${OUT:-$TARGET_DIR/bundle}"
APP="$OUT/$NAME.app"

# Which processors: Intel only when its target is there already (nothing is downloaded).
if [ -z "${ARCHS:-}" ]; then
  ARCHS=arm64
  rustup target list --installed 2>/dev/null | grep -qx x86_64-apple-darwin && ARCHS="arm64 x86_64"
fi
# An update goes to every installed copy, Intel ones too, and those can't start an arm64 program.
[ "${RELEASE:-}" != 1 ] || [ "$ARCHS" = "arm64 x86_64" ] || { echo "mac.sh: RELEASE=1 is for both processors (ARCHS=\"arm64 x86_64\", rustup target add x86_64-apple-darwin), not $ARCHS" >&2; exit 1; }
BINS=()
for ARCH in $ARCHS; do
  case "$ARCH" in
    arm64) T=aarch64-apple-darwin ;;
    x86_64) T=x86_64-apple-darwin ;;
    *) echo "mac.sh: unknown architecture $ARCH" >&2; exit 1 ;;
  esac
  echo "mac.sh: building $T"
  cargo build --release --locked -p orbiterm ${FEATURES[@]+"${FEATURES[@]}"} --target "$T"
  BINS+=("$TARGET_DIR/$T/release/orbiterm")
done

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
if [ "${#BINS[@]}" -gt 1 ]; then
  lipo -create "${BINS[@]}" -output "$APP/Contents/MacOS/orbiterm"
else
  cp "${BINS[0]}" "$APP/Contents/MacOS/orbiterm"
fi
# Cargo's strip = "symbols" already took the local symbols out (Cargo.toml [profile.release]).

# Info.plist: the Swift app's, with this build's names. AtalayAPIURL and AtalayUpdateKey stay: the updater reads them.
P="$APP/Contents/Info.plist"
cp "$MAC/Resources/Info.plist" "$P"
plutil -replace CFBundleExecutable -string orbiterm "$P"
plutil -replace CFBundleIdentifier -string "$BUNDLE_ID" "$P"
plutil -replace CFBundleName -string "$NAME" "$P"
plutil -replace CFBundleDisplayName -string "$NAME" "$P"
plutil -replace CFBundleShortVersionString -string "$SHORT" "$P"
plutil -replace CFBundleVersion -string "$BUILD" "$P"

# The icon: the Swift app's drawing (tools/make-icon.swift), rendered here so ../mac/build stays as it is. The trial's has the
# sash the staging build has.
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
swift "$MAC/tools/make-icon.swift" "$MAC/tools/icon-logo.png" "$WORK/icon_1024.png" $ICON_VARIANT
mkdir "$WORK/AppIcon.iconset"
for S in 16 32 128 256 512; do
  sips -z $S $S "$WORK/icon_1024.png" --out "$WORK/AppIcon.iconset/icon_${S}x${S}.png" >/dev/null
  sips -z $((S * 2)) $((S * 2)) "$WORK/icon_1024.png" --out "$WORK/AppIcon.iconset/icon_${S}x${S}@2x.png" >/dev/null
done
iconutil -c icns "$WORK/AppIcon.iconset" -o "$APP/Contents/Resources/AppIcon.icns"

# Contents/Resources: exactly what the program looks up.
#   web/      the Orbited page's own files (orbiterm-ui-profile story.rs FILES), found as Resources/web. Nothing else of the old
#             web folder: no Viktoria files, no attack video.
#   rtk       crates/orbiterm/src/joins.rs resource("rtk"): the token saver (a file), with its license beside it.
#   caveman/  resource("caveman"): rules.md and remind.json.
# The sounds, fonts, pictures and translations are inside the program (include_bytes!).
R="$APP/Contents/Resources"
for F in wrapped.js wrapped.css orbited-music.js themes/fonts/Geist-Variable.woff2 themes/fonts/GeistMono-SemiBold.woff2; do
  mkdir -p "$R/web/$(dirname "$F")"
  cp "$MAC/Resources/web/$F" "$R/web/$F"
done
cp -R "$MAC/Resources/caveman" "$R/caveman"
if [ -x "$RTK" ]; then
  cp "$RTK" "$R/rtk"
  [ -f "$(dirname "$RTK")/LICENSE" ] && cp "$(dirname "$RTK")/LICENSE" "$R/rtk-LICENSE"
else
  echo "mac.sh: no rtk at $RTK (../mac/scripts/fetch-rtk.sh fetches it): the bundle goes without it, and the token saver is off" >&2
fi

# The notices (packaging/licenses.py), made again when a manifest is newer.
if [ ! -f packaging/LICENSES.md ] || [ Cargo.lock -nt packaging/LICENSES.md ]; then
  python3 -I packaging/licenses.py
fi
cp packaging/LICENSES.md "$R/LICENSES.md"

# Signed with the app's own certificate when the keychain has it, as build-app.sh does, so macOS keeps the permissions given
# to the app across builds. Without it ad hoc, as there: that needs no key, and macOS asks for the permissions again after each build.
if [ "${SKIP_SIGN:-}" = 1 ]; then
  echo "mac.sh: SKIP_SIGN=1, not signed"
elif [ "${DEVELOPER_ID:-}" = 1 ]; then
  DEVID=${ATALAY_DEVELOPER_ID:-"Developer ID Application: ATALAY KARAHAN (8MPHM92P3S)"}
  security find-identity -v -p codesigning | grep -qF "\"$DEVID\"" || { echo "mac.sh: no \"$DEVID\" in the keychain" >&2; exit 1; }
  [ -f "$R/rtk" ] && codesign --force --options runtime --timestamp --identifier "$BUNDLE_ID.rtk" --sign "$DEVID" "$R/rtk"
  codesign --force --options runtime --timestamp --entitlements "$MAC/Orbiterm.entitlements" --sign "$DEVID" "$APP"
  codesign --verify --deep --strict "$APP"
else
  SIGN_ID=${ATALAY_SIGN_ID:-"Atalay's Terminal"}
  KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"
  if security find-identity -p codesigning 2>/dev/null | grep -qF "\"$SIGN_ID\"" \
     || { security find-certificate -c "$SIGN_ID" "$KEYCHAIN" >/dev/null 2>&1 && security find-key -l "$SIGN_ID" "$KEYCHAIN" >/dev/null 2>&1; }; then
    codesign --force --deep --options runtime --entitlements "$MAC/Orbiterm.entitlements" --sign "$SIGN_ID" "$APP" >/dev/null
    echo "mac.sh: signed as \"$SIGN_ID\""
  else
    codesign --force --deep --options runtime --entitlements "$MAC/Orbiterm.entitlements" --sign - "$APP" >/dev/null 2>&1
    echo "mac.sh: no \"$SIGN_ID\" certificate in the keychain (../mac/scripts/signing-identity.sh puts it there): signed ad hoc, which no installed copy takes as an update" >&2
  fi
fi

echo "mac.sh: built $APP"
echo "  version $SHORT ($BUILD), id $BUNDLE_ID, architectures: $ARCHS"
du -sh "$APP" | awk '{ print "  bundle " $1 }'
ls -l "$APP/Contents/MacOS/orbiterm" | awk '{ printf "  program %.1f MB\n", $5 / 1048576 }'
