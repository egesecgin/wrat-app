#!/bin/sh
# Build wrat as a macOS app: target/bundle/Wrat.app
#
# A bundle is what gives wrat its own identity to macOS: its own microphone
# prompt, its own row under Accessibility, and no Dock icon (LSUIElement), so
# it lives in the menu bar. Unbundled, every permission belongs to whatever
# terminal started it.
#
#   ./bundle.sh            build
#   ./bundle.sh --install  build, then copy to ~/Applications/Wrat.app (the
#                          terminal app's launcher, "Wrat Terminal.app", is
#                          separate and stays)
#   ./bundle.sh --dmg      build for other people's Macs, Apple silicon and
#                          Intel, then make target/bundle/Wrat.dmg: a window
#                          with the app and Applications to drag it onto
#
# Only --dmg makes an app to give away. The others build for the processor of
# this Mac, and on an older one that app can stop with an illegal instruction.
#
# Signing: ad hoc unless you say otherwise.
#   WRAT_SIGN_ID=<name or hash>  sign with that code-signing identity
#   WRAT_SIGN_ID=auto            sign with the first identity in your keychain
# A real identity keeps the app's permissions from build to build; ad hoc,
# macOS asks again after every build.
#
# WRAT_CARGO_ARGS adds to the cargo build call (e.g. "--features tooling").
# WRAT_BUNDLE_WHISTLE=1 downloads the pinned Apache-2.0 Cactus Whistle runner
# and weights into Contents/Resources/whistle/ and appends its attribution to
# THIRD-PARTY-LICENSES.txt (cached in target/whistle-cache/).
# For the release workflow: WRAT_BINARY=<path> bundles a binary built
# elsewhere (a universal one) instead of building, and WRAT_SIGN_FLAGS adds
# to the codesign call (the hardened runtime and entitlements).
set -eu
cd "$(dirname "$0")"

if [ -n "${WRAT_BINARY:-}" ]; then
    BINARY=$WRAT_BINARY
elif [ "${1:-}" = "--dmg" ]; then
    # shellcheck disable=SC2086 # WRAT_CARGO_ARGS is a list of arguments.
    scripts/ci/build-universal.sh ${WRAT_CARGO_ARGS:-}
    BINARY=target/universal/wrat-app
else
    # shellcheck disable=SC2086 # WRAT_CARGO_ARGS is a list of arguments.
    cargo build --release ${WRAT_CARGO_ARGS:-}
    BINARY=target/release/wrat-app
fi
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP=target/bundle/Wrat.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BINARY" "$APP/Contents/MacOS/wrat-app"
# The icon comes from brand/icon.svg; without rsvg-convert the app draws
# the same shape itself.
if command -v rsvg-convert >/dev/null; then
    brand/make.sh --icns "$APP/Contents/Resources/AppIcon.icns"
else
    "$APP/Contents/MacOS/wrat-app" --write-icon "$APP/Contents/Resources/AppIcon.icns"
fi

# Audio and video files can be dropped on the app's icon or opened with it
# (they are transcribed). Ranked Alternate: wrat is offered under "Open With",
# never made the default app for a file type.
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Wrat</string>
    <key>CFBundleDisplayName</key><string>Wrat</string>
    <key>CFBundleIdentifier</key><string>dev.wrat.desk</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleExecutable</key><string>wrat-app</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>LSUIElement</key><true/>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSMicrophoneUsageDescription</key><string>wrat listens to your microphone only while you dictate, to turn what you say into text.</string>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key><string>Audio or video</string>
            <key>CFBundleTypeRole</key><string>Viewer</string>
            <key>LSHandlerRank</key><string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.audio</string>
                <string>public.movie</string>
                <string>public.audiovisual-content</string>
            </array>
        </dict>
    </array>
    <key>NSAudioCaptureUsageDescription</key><string>wrat records what your Mac is playing when you ask it to transcribe system audio.</string>
</dict>
</plist>
PLIST

# The open-source licences of everything inside, for the About page.
if command -v python3 >/dev/null 2>&1; then
    python3 scripts/third-party-licenses.py --target "$(rustc -vV | sed -n "s/^host: //p")" > "$APP/Contents/Resources/THIRD-PARTY-LICENSES.txt" 2>/dev/null \
        || { rm -f "$APP/Contents/Resources/THIRD-PARTY-LICENSES.txt"; echo "note: could not list the open-source licences (scripts/third-party-licenses.py)"; }
else
    echo "note: no python3, so the bundle has no open-source licence list"
fi

# Optional: bundle the pinned Apache-2.0 Cactus Whistle runner + weights
# (matching wrat-core's pinned URLs and SHA-256s in engine/library.rs).
if [ "${WRAT_BUNDLE_WHISTLE:-0}" = "1" ]; then
    WHISTLE_CACHE=target/whistle-cache
    WHISTLE_DIR="$APP/Contents/Resources/whistle"
    mkdir -p "$WHISTLE_CACHE" "$WHISTLE_DIR"

    fetch_pinned() {
        name=$1
        url=$2
        expected=$3
        cached="$WHISTLE_CACHE/$name"
        if [ -f "$cached" ]; then
            got=$(shasum -a 256 "$cached" | awk '{print $1}')
            if [ "$got" != "$expected" ]; then
                rm -f "$cached"
            fi
        fi
        if [ ! -f "$cached" ]; then
            echo "downloading $name..."
            curl -fSL --retry 3 --retry-delay 2 -o "$cached.part" "$url"
            got=$(shasum -a 256 "$cached.part" | awk '{print $1}')
            if [ "$got" != "$expected" ]; then
                rm -f "$cached.part"
                echo "error: sha256 mismatch for $name (got $got, expected $expected)" >&2
                exit 1
            fi
            mv "$cached.part" "$cached"
        fi
        cp "$cached" "$WHISTLE_DIR/$name"
    }

    fetch_pinned \
        "cactus" \
        "https://huggingface.co/Cactus-Compute/cactus/resolve/f4ab2741203a282c6e7b89983de2b5e5b2e805a8/releases/4.1.1/macos-arm64/cactus" \
        "4624dbbdf0e81ad61f4824cd708382313431a4419fd780f834d12bf8e4e723c2"
    chmod +x "$WHISTLE_DIR/cactus"

    fetch_pinned \
        "whistle.cact" \
        "https://huggingface.co/Cactus-Compute/whistle/resolve/88cb00eeb8928ddbcd410b491584f938ba030b07/whistle.cact" \
        "b6e02f048568ac5d01a2042556c658061e699acbc0aa2a1439f52f3d461dffeb"

    cat >> "$APP/Contents/Resources/THIRD-PARTY-LICENSES.txt" <<'WHISTLE_LICENSE'
------------------------------------------------------------------------
Cactus Whistle (cactus 4.1.1 + whistle.cact)
Licence: Apache-2.0
Source: https://huggingface.co/Cactus-Compute/whistle
        https://huggingface.co/Cactus-Compute/cactus

--- Apache-2.0 Notice ---

Copyright Cactus Compute

Licensed under the Apache License, Version 2.0 (the "License");
you may not use these files except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.

WHISTLE_LICENSE
    echo "bundled Cactus Whistle into $WHISTLE_DIR"
fi

# Sign it (see the top of this file for WRAT_SIGN_ID).
SIGN_ID=${WRAT_SIGN_ID:-}
[ "$SIGN_ID" != "-" ] || SIGN_ID=
if [ "$SIGN_ID" = "auto" ]; then
    SIGN_ID=$(security find-identity -v -p codesigning 2>/dev/null | awk '/[0-9A-F]{40}/{print $2; exit}')
    [ -n "$SIGN_ID" ] || echo "note: WRAT_SIGN_ID=auto found no code-signing identity in the keychain"
fi
SIGN_NAME=
if [ -n "$SIGN_ID" ]; then
    SIGN_NAME=$(security find-identity -v -p codesigning 2>/dev/null | awk -v id="$SIGN_ID" '$2 == id { sub(/^[^"]*"/, ""); sub(/"[^"]*$/, ""); print; exit }')
    SIGN_NAME=${SIGN_NAME:-$SIGN_ID}
fi
# Sign any bundled helper executable before signing the outer app bundle.
if [ -f "$APP/Contents/Resources/whistle/cactus" ]; then
    # shellcheck disable=SC2086 # WRAT_SIGN_FLAGS is a list of flags.
    if [ -n "$SIGN_ID" ]; then
        codesign --force ${WRAT_SIGN_FLAGS:-} --sign "$SIGN_ID" "$APP/Contents/Resources/whistle/cactus" >/dev/null 2>&1 || true
    else
        codesign --force --sign - "$APP/Contents/Resources/whistle/cactus" >/dev/null 2>&1 || true
    fi
fi
# shellcheck disable=SC2086 # WRAT_SIGN_FLAGS is a list of flags.
if [ -n "$SIGN_ID" ] && codesign --force ${WRAT_SIGN_FLAGS:-} --sign "$SIGN_ID" "$APP" >/dev/null 2>&1; then
    echo "signed with \"$SIGN_NAME\": permissions survive updates"
else
    [ -z "$SIGN_ID" ] || echo "note: could not sign with \"$SIGN_NAME\"; signing ad hoc instead"
    if codesign --force --sign - "$APP" >/dev/null 2>&1; then
        echo "signed ad hoc: macOS asks for permissions again after each build (set WRAT_SIGN_ID to keep them)"
    else
        echo "note: could not sign the bundle; macOS may ask for permissions on every launch"
    fi
fi

echo "built $APP ($(du -sh "$APP" | cut -f1))"
if [ "${1:-}" = "--install" ]; then
    mkdir -p "$HOME/Applications"
    rm -rf "$HOME/Applications/Wrat.app"
    cp -R "$APP" "$HOME/Applications/Wrat.app"
    echo "installed to ~/Applications/Wrat.app: open it from Spotlight"
fi
if [ "${1:-}" = "--dmg" ]; then
    scripts/ci/check-bundle.sh "$APP" "$VERSION"
    STAGE=target/bundle/dmg
    rm -rf "$STAGE" target/bundle/Wrat.dmg
    mkdir -p "$STAGE"
    cp -R "$APP" "$STAGE/Wrat.app"
    ln -s /Applications "$STAGE/Applications"
    hdiutil create -volname Wrat -srcfolder "$STAGE" -ov -format UDZO target/bundle/Wrat.dmg >/dev/null
    rm -rf "$STAGE"
    echo "made target/bundle/Wrat.dmg: open it and drag Wrat onto Applications"
fi
