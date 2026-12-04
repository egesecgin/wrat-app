#!/bin/sh
# Install or update Wrat.app from the latest GitHub release.
#
#   curl -fsSL https://raw.githubusercontent.com/egesecgin/wrat-app/main/install.sh | sh
#
# Downloads Wrat-macos.zip, verifies its SHA-256 checksum against SHA256SUMS,
# and installs Wrat.app into /Applications (or ~/Applications if /Applications
# is not writable). Set WRAT_APP_DIR to choose another folder.
set -eu

REPO="egesecgin/wrat-app"
BASE_URL="https://github.com/${REPO}/releases/latest/download"

die() { printf 'wrat install: %s\n' "$1" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || die "Wrat is for macOS only"

if [ -n "${WRAT_APP_DIR:-}" ]; then
    APP_DIR="$WRAT_APP_DIR"
elif [ -w "/Applications" ]; then
    APP_DIR="/Applications"
else
    APP_DIR="$HOME/Applications"
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT INT TERM

echo "Fetching latest Wrat release..."
curl -fsSL "$BASE_URL/SHA256SUMS" -o "$TMP/SHA256SUMS" || die "could not fetch SHA256SUMS"
EXPECTED=$(awk '$2 == "Wrat-macos.zip" { print $1; exit }' "$TMP/SHA256SUMS")
[ -n "$EXPECTED" ] || die "Wrat-macos.zip missing from SHA256SUMS"

curl -fL --progress-bar "$BASE_URL/Wrat-macos.zip" -o "$TMP/Wrat-macos.zip" || die "could not download Wrat-macos.zip"

ACTUAL=$(shasum -a 256 "$TMP/Wrat-macos.zip" | awk '{ print $1 }')
[ "$ACTUAL" = "$EXPECTED" ] || die "checksum mismatch (expected $EXPECTED, got $ACTUAL)"

ditto -xk "$TMP/Wrat-macos.zip" "$TMP/extract"
[ -d "$TMP/extract/Wrat.app" ] || die "Wrat.app missing from archive"

xattr -dr com.apple.quarantine "$TMP/extract/Wrat.app" 2>/dev/null || true

mkdir -p "$APP_DIR"
DEST="$APP_DIR/Wrat.app"
BACKUP="$APP_DIR/.Wrat.app.old.$$"

# Stop a running copy before swapping the bundle.
if pgrep -x wrat-app >/dev/null 2>&1; then
    osascript -e 'tell application "Wrat" to quit' >/dev/null 2>&1 || true
    sleep 1
fi

if [ -d "$DEST" ]; then
    mv "$DEST" "$BACKUP"
fi
if mv "$TMP/extract/Wrat.app" "$DEST"; then
    rm -rf "$BACKUP"
else
    [ -d "$BACKUP" ] && mv "$BACKUP" "$DEST"
    die "could not move Wrat.app into $APP_DIR"
fi

VERSION=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$DEST/Contents/Info.plist" 2>/dev/null || echo "latest")
echo "Installed Wrat $VERSION to $DEST"
echo "Open it from Spotlight or run: open \"$DEST\""
