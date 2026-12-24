#!/bin/sh
# Install or update Wrat.app from the latest GitHub release.
#
#   curl -fsSL https://raw.githubusercontent.com/egesecgin/wrat-app/main/install.sh | sh
#
# Downloads Wrat-macos.zip, checks it against the release's SHA256SUMS and
# puts Wrat.app where a copy already is, or else into /Applications (or
# ~/Applications if /Applications is not writable). Set WRAT_APP_DIR to choose
# another folder. A running Wrat is quit first and opened again afterwards.
# If anything goes wrong, the copy that was there stays.
set -eu

REPO="egesecgin/wrat-app"
BASE_URL="https://github.com/${REPO}/releases/latest/download"
APP_ID="dev.wrat.desk"

die() { printf 'wrat install: %s\n' "$1" >&2; exit 1; }
running() { pgrep -x -u "$(id -u)" wrat-app >/dev/null 2>&1; }
# The team that signed an app; nothing when it is signed ad hoc.
team() { codesign -dv "$1" 2>&1 | sed -n 's/^TeamIdentifier=//p' | grep -v '^not set$' || true; }

[ "$(uname -s)" = "Darwin" ] || die "Wrat is for macOS only"
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 12 ] || die "Wrat needs macOS 12 or later"

if [ -n "${WRAT_APP_DIR:-}" ]; then
    APP_DIR="$WRAT_APP_DIR"
elif [ -d "/Applications/Wrat.app" ] && [ -w "/Applications" ]; then
    APP_DIR="/Applications"
elif [ -d "$HOME/Applications/Wrat.app" ] || [ ! -w "/Applications" ]; then
    APP_DIR="$HOME/Applications"
else
    APP_DIR="/Applications"
fi
mkdir -p "$APP_DIR" || die "could not make $APP_DIR"
DEST="$APP_DIR/Wrat.app"
# Next to the old copy, so that putting it in place is one rename.
NEW="$APP_DIR/.Wrat.app.new.$$"
BACKUP="$APP_DIR/.Wrat.app.old.$$"

TMP=$(mktemp -d)
clean_up() {
    # Stopped between the two renames: the old copy goes back.
    if [ -d "$BACKUP" ] && [ ! -e "$DEST" ]; then mv "$BACKUP" "$DEST"; fi
    rm -rf "$TMP" "$NEW"
}
trap clean_up EXIT
trap 'exit 1' INT TERM

echo "Fetching latest Wrat release..."
curl -fsSL "$BASE_URL/SHA256SUMS" -o "$TMP/SHA256SUMS" || die "could not fetch SHA256SUMS"
EXPECTED=$(awk '$2 == "Wrat-macos.zip" { print $1; exit }' "$TMP/SHA256SUMS")
[ -n "$EXPECTED" ] || die "Wrat-macos.zip missing from SHA256SUMS"

curl -fL --progress-bar "$BASE_URL/Wrat-macos.zip" -o "$TMP/Wrat-macos.zip" || die "could not download Wrat-macos.zip"

ACTUAL=$(shasum -a 256 "$TMP/Wrat-macos.zip" | awk '{ print $1 }')
[ "$ACTUAL" = "$EXPECTED" ] || die "checksum mismatch (expected $EXPECTED, got $ACTUAL)"

ditto -xk "$TMP/Wrat-macos.zip" "$TMP/extract" || die "could not unpack Wrat-macos.zip"
[ -d "$TMP/extract/Wrat.app" ] || die "Wrat.app missing from archive"
xattr -dr com.apple.quarantine "$TMP/extract/Wrat.app" 2>/dev/null || true
ditto "$TMP/extract/Wrat.app" "$NEW" || die "could not write to $APP_DIR"
codesign --verify --deep --strict "$NEW" 2>/dev/null || die "the signature of the downloaded app is not valid"

# Quit a running copy before the swap: its files are about to go. It may need
# a few seconds to finish what it is recording.
WAS_RUNNING=no
if running; then
    WAS_RUNNING=yes
    echo "Quitting Wrat..."
    osascript -e 'with timeout of 10 seconds' -e "tell application id \"$APP_ID\" to quit" -e 'end timeout' >/dev/null 2>&1 || true
    tries=0
    while running; do
        tries=$((tries + 1))
        [ "$tries" -le 15 ] || die "Wrat is still running. Quit it from its menu, then run this again. Nothing was changed."
        sleep 1
    done
fi

# macOS ties permissions to the signature. An ad hoc one is new every time.
ASKS_AGAIN=no
if [ -d "$DEST" ]; then
    NEW_TEAM=$(team "$NEW")
    if [ -z "$NEW_TEAM" ] || [ "$NEW_TEAM" != "$(team "$DEST")" ]; then
        ASKS_AGAIN=yes
    fi
    mv "$DEST" "$BACKUP" || die "could not replace $DEST"
fi
mv "$NEW" "$DEST" || die "could not move Wrat.app into $APP_DIR"
rm -rf "$BACKUP"

VERSION=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$DEST/Contents/Info.plist" 2>/dev/null || echo "latest")
echo "Installed Wrat $VERSION to $DEST"
if [ "$ASKS_AGAIN" = yes ]; then
    echo "macOS takes this version for a new app and asks for the microphone and Accessibility again."
    echo "In Wrat, press Allow for each. The old entry in System Settings can look switched on and do nothing."
fi
if [ -z "${WRAT_APP_DIR:-}" ]; then
    for other in "/Applications/Wrat.app" "$HOME/Applications/Wrat.app"; do
        if [ "$other" != "$DEST" ] && [ -d "$other" ]; then
            echo "There is another copy in $other. Delete it, so that the old one is not opened by mistake."
        fi
    done
    for room in /opt/homebrew/Caskroom /usr/local/Caskroom; do
        if [ -d "$room/wrat-app" ]; then
            echo "Homebrew installed Wrat before and does not know about this version. Its own way to update: brew upgrade --cask wrat-app"
        fi
    done
fi
if [ "$WAS_RUNNING" = yes ]; then
    open "$DEST" || echo "Open it with: open \"$DEST\""
else
    echo "Open it from Spotlight or run: open \"$DEST\""
fi
