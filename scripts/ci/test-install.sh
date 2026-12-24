#!/usr/bin/env bash
# install.sh with a pretend release and a pretend Mac: small ad hoc signed
# apps, and stand-ins for the commands that would reach the network or a
# running Wrat. Everything happens in a scratch folder.
set -euo pipefail
cd "$(dirname "$0")/../.."
repo=$PWD
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/release" "$work/home"

# An app that says it is version $2, in the folder $1.
app() {
  mkdir -p "$1/Wrat.app/Contents/MacOS"
  printf '#!/bin/sh\necho %s\n' "$2" > "$1/Wrat.app/Contents/MacOS/wrat-app"
  chmod +x "$1/Wrat.app/Contents/MacOS/wrat-app"
  plutil -create xml1 "$1/Wrat.app/Contents/Info.plist"
  plutil -insert CFBundleIdentifier -string dev.wrat.desk "$1/Wrat.app/Contents/Info.plist"
  plutil -insert CFBundleExecutable -string wrat-app "$1/Wrat.app/Contents/Info.plist"
  plutil -insert CFBundlePackageType -string APPL "$1/Wrat.app/Contents/Info.plist"
  plutil -insert CFBundleShortVersionString -string "$2" "$1/Wrat.app/Contents/Info.plist"
  codesign --force --sign - "$1/Wrat.app" 2>/dev/null
}
publish() {
  ditto -c -k --sequesterRsrc --keepParent "$1/Wrat.app" "$work/release/Wrat-macos.zip"
  (cd "$work/release" && shasum -a 256 Wrat-macos.zip > SHA256SUMS)
}

cat > "$work/bin/curl" <<'SH'
#!/bin/sh
# curl [options] <address> -o <file>
for a; do
  case $prev$a in -o*) out=$a ;; esac
  case $a in https://*) url=$a ;; esac
  prev=; [ "$a" = -o ] && prev=-o
done
cp "$WORK/release/${url##*/}" "$out"
SH
# The pretend Wrat runs while there is a file "running", which holds how many
# more looks it takes to be gone once it was asked to quit.
cat > "$work/bin/pgrep" <<'SH'
#!/bin/sh
[ -f "$WORK/running" ] || exit 1
[ -f "$WORK/asked" ] || exit 0
left=$(cat "$WORK/running")
if [ "$left" -le 0 ]; then rm "$WORK/running"; exit 1; fi
echo $((left - 1)) > "$WORK/running"
SH
printf '#!/bin/sh\ntouch "$WORK/asked"\n' > "$work/bin/osascript"
printf '#!/bin/sh\necho "$1" >> "$WORK/opened"\n' > "$work/bin/open"
printf '#!/bin/sh\n:\n' > "$work/bin/sleep"
chmod +x "$work"/bin/*

install() {
  rm -f "$work/asked" "$work/opened"
  env WORK="$work" HOME="$work/home" PATH="$work/bin:$PATH" WRAT_APP_DIR="$work/apps" \
    sh "$repo/install.sh" > "$work/out" 2>&1
}
version() { "$work/apps/Wrat.app/Contents/MacOS/wrat-app"; }
fail() { echo "FAILED: $1"; cat "$work/out"; exit 1; }
# Nothing half done is left next to the app.
tidy() { [ "$(ls -A "$work/apps")" = Wrat.app ] || fail "$1: left something behind"; }

app "$work/old" 0.4.0
app "$work/new" 0.5.0
publish "$work/new"

install || fail "a fresh install"
[ "$(version)" = 0.5.0 ] || fail "a fresh install: wrong version"
grep -q "asks for the microphone" "$work/out" && fail "a fresh install speaks of old permissions"
[ ! -e "$work/opened" ] || fail "a fresh install opened the app"
tidy "a fresh install"
echo "ok: a fresh install"

rm -rf "$work/apps/Wrat.app"
ditto "$work/old/Wrat.app" "$work/apps/Wrat.app"
echo 4 > "$work/running"
install || fail "an upgrade"
[ "$(version)" = 0.5.0 ] || fail "an upgrade: wrong version"
[ ! -e "$work/running" ] || fail "an upgrade: did not wait for Wrat to quit"
[ "$(cat "$work/opened")" = "$work/apps/Wrat.app" ] || fail "an upgrade: did not open Wrat again"
grep -q "asks for the microphone" "$work/out" || fail "an upgrade: silent about permissions"
codesign --verify --deep --strict "$work/apps/Wrat.app" || fail "an upgrade: broken signature"
tidy "an upgrade"
echo "ok: an upgrade of a running, ad hoc signed copy"

# From here on, the old copy has to stay.
rm -rf "$work/apps/Wrat.app"
ditto "$work/old/Wrat.app" "$work/apps/Wrat.app"
refused() {
  if install; then fail "$1: installed anyway"; fi
  [ "$(version)" = 0.4.0 ] || fail "$1: the old copy is gone"
  tidy "$1"
  echo "ok: $1, the old copy stays"
}

echo 1000 > "$work/running"
refused "Wrat does not quit"
rm -f "$work/running"

echo "$(printf '0%.0s' $(seq 64))  Wrat-macos.zip" > "$work/release/SHA256SUMS"
refused "a wrong checksum"

ditto "$work/new/Wrat.app" "$work/broken/Wrat.app"
echo "echo more" >> "$work/broken/Wrat.app/Contents/MacOS/wrat-app"
publish "$work/broken"
refused "a broken signature"
