#!/bin/sh
# The app's updater, end to end, with nothing published: a local server plays
# GitHub, serving a feed and a zipped newer copy of the debug build, and the
# updater in a scratch copy of the app must
#
#   1. install it: the bundle is swapped and says the new version;
#   2. refuse a download whose checksum does not match the feed;
#   3. refuse a bundle signed by someone else (here: ad hoc);
#   4. as an ad-hoc signed copy, install nothing and name the download page.
#
#   cargo build && scripts/test-update-e2e.sh [scratch folder]
#
# Needs python3 and a code-signing identity in the keychain (WRAT_SIGN_ID, or
# the first one there). Runs with a scratch HOME. The local server is only
# accepted by debug builds (WRAT_UPDATE_ORIGIN).
set -eu
cd "$(dirname "$0")/.."
ROOT=$(pwd)
WORK=${1:-$(mktemp -d)}
mkdir -p "$WORK"
WORK=$(cd "$WORK" && pwd)
BIN=$ROOT/target/debug/wrat-app
[ -x "$BIN" ] || { echo "build first: cargo build"; exit 1; }
ID=${WRAT_SIGN_ID:-$(security find-identity -v -p codesigning 2>/dev/null | awk '/[0-9A-F]{40}/{print $2; exit}')}
[ -n "$ID" ] || { echo "no code-signing identity in the keychain"; exit 1; }
case $(uname -m) in arm64) ARCH=aarch64 ;; *) ARCH=x86_64 ;; esac
PORT=${PORT:-18765}
ORIGIN=http://127.0.0.1:$PORT
SERVE=$WORK/server
DL=$SERVE/egesecgin/wrat-app/releases/download/v0.3.0
FEED=$SERVE/egesecgin/wrat-app/releases/latest/download/latest.json
APP=$WORK/Applications/Wrat.app

# A bundle of the debug binary that says it is $2, signed by $3.
bundle() {
  rm -rf "$1"
  mkdir -p "$1/Contents/MacOS"
  cp "$BIN" "$1/Contents/MacOS/wrat-app"
  cat > "$1/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>dev.wrat.desk</string>
    <key>CFBundleExecutable</key><string>wrat-app</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$2</string>
    <key>CFBundleVersion</key><string>$2</string>
    <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST
  codesign --force --sign "$3" "$1" >/dev/null 2>&1
}

# Publish $1 (a bundle) as release 0.3.0; with $2 = bad, a feed whose
# checksum is wrong.
publish() {
  rm -rf "$SERVE/egesecgin"
  mkdir -p "$DL" "$(dirname "$FEED")"
  ditto -c -k --keepParent "$1" "$DL/Wrat-macos.zip"
  python3 "$ROOT/scripts/make-feed.py" --repo wrat-app --version 0.3.0 --base "$ORIGIN" \
    --asset "macos-$ARCH=$DL/Wrat-macos.zip" --minimum-os macos=12.0 > "$FEED"
  if [ "${2:-}" = bad ]; then
    sed -i '' 's/"sha256": "[0-9a-f]*"/"sha256": "0000000000000000000000000000000000000000000000000000000000000000"/' "$FEED"
  fi
}

run_update() {
  rm -rf "$WORK/home"
  mkdir -p "$WORK/home"
  HOME=$WORK/home WRAT_UPDATE_ORIGIN=$ORIGIN "$APP/Contents/MacOS/wrat-app" --update
}

version() { plutil -extract CFBundleShortVersionString raw "$1/Contents/Info.plist"; }

mkdir -p "$SERVE"
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$SERVE" >/dev/null 2>&1 &
SERVER=$!
trap 'kill $SERVER 2>/dev/null; rm -rf "$WORK/Applications" "$WORK/build" "$SERVE" "$WORK/home"' EXIT
sleep 1
fail=0

echo "== 1. a newer version, same signer: installed"
bundle "$APP" 0.2.0 "$ID"
bundle "$WORK/build/Wrat.app" 0.3.0 "$ID"
publish "$WORK/build/Wrat.app"
before=$(stat -f %i "$APP")
if run_update && [ "$(version "$APP")" = 0.3.0 ] && codesign --verify --deep --strict "$APP" && [ -x "$APP/Contents/MacOS/wrat-app" ]; then
  echo "ok: $(version "$APP") in place (inode $before -> $(stat -f %i "$APP")), signature valid, executable"
else
  echo "FAILED"; fail=1
fi
ls -a "$WORK/Applications"

echo "== 2. a checksum that does not match: refused"
bundle "$APP" 0.2.0 "$ID"
publish "$WORK/build/Wrat.app" bad
if run_update; then echo "FAILED: installed"; fail=1; fi
[ "$(version "$APP")" = 0.2.0 ] && echo "ok: still 0.2.0" || { echo "FAILED: changed"; fail=1; }

echo "== 3. signed by someone else: refused"
bundle "$APP" 0.2.0 "$ID"
bundle "$WORK/build/Wrat.app" 0.3.0 -
publish "$WORK/build/Wrat.app"
if run_update; then echo "FAILED: installed"; fail=1; fi
[ "$(version "$APP")" = 0.2.0 ] && codesign --verify --deep --strict "$APP" && echo "ok: still 0.2.0, signature intact" || { echo "FAILED: changed"; fail=1; }
ls -a "$WORK/Applications"

echo "== 4. this copy is signed ad hoc: it only points to the download page"
bundle "$APP" 0.2.0 -
bundle "$WORK/build/Wrat.app" 0.3.0 "$ID"
publish "$WORK/build/Wrat.app"
if run_update; then echo "FAILED: installed"; fail=1; fi
[ "$(version "$APP")" = 0.2.0 ] && echo "ok: still 0.2.0" || { echo "FAILED: changed"; fail=1; }

[ $fail = 0 ] && echo "all passed" || echo "some failed"
exit $fail
