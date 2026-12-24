#!/usr/bin/env bash
# Is this Wrat.app fit to give to people?
#
#   scripts/ci/check-bundle.sh <Wrat.app> <version>
#
# It has the version, both kinds of Mac and a valid signature, and it starts.
# With Whistle inside (required with WRAT_BUNDLE_WHISTLE=1), it also takes one
# dictation from start to end: a voice made by `say`, no window, no
# microphone, no network, a home folder of its own.
set -euo pipefail

app=${1:?a Wrat.app}
version=${2:?the version it should have}
app=$(cd "$app" && pwd)
bin=$app/Contents/MacOS/wrat-app
res=$app/Contents/Resources

die() { echo "check-bundle: $1" >&2; exit 1; }

plutil -lint -s "$app/Contents/Info.plist" || die "Info.plist cannot be read"
for name in CFBundleShortVersionString CFBundleVersion; do
  has=$(plutil -extract "$name" raw "$app/Contents/Info.plist")
  [ "$has" = "$version" ] || die "$name is $has, expected $version"
done
archs=" $(lipo -archs "$bin") "
[[ $archs = *" arm64 "* && $archs = *" x86_64 "* ]] || die "not for both kinds of Mac:$archs"
[ -s "$res/AppIcon.icns" ] || die "no icon"
[ -s "$res/THIRD-PARTY-LICENSES.txt" ] || die "no open-source licences"

whistle=no
if [ -e "$res/whistle" ] || [ "${WRAT_BUNDLE_WHISTLE:-0}" = 1 ]; then
  whistle=yes
  [ -x "$res/whistle/cactus" ] || die "Whistle's runner is missing or not executable"
  [ -s "$res/whistle/whistle.cact" ] || die "Whistle's weights are missing"
  grep -q "Cactus Whistle" "$res/THIRD-PARTY-LICENSES.txt" || die "Whistle's licence is missing"
  codesign --verify --strict "$res/whistle/cactus" || die "the signature of Whistle's runner is not valid"
fi
codesign --verify --deep --strict "$app" || die "the signature is not valid"

home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
# Nothing of the person's own: not the settings, not the clipboard, no network.
# The clipboard is denied as well, for an app too old to know the stand-in.
sandbox='(version 1)(allow default)(deny network*)(deny mach-lookup (global-name-regex #"^com\.apple\.pasteboard"))'
run() {
  env -i PATH="$PATH" HOME="$home" TMPDIR="$home/" WRAT_NO_UPDATE_CHECK=1 WRAT_SCRIPT= \
    WRAT_CLIPBOARD_FILE="$home/clipboard.txt" WRAT_SYSTEM_CMD="python3 $home/voice.py" \
    sandbox-exec -p "$sandbox" "$@"
}

for arch in arm64 x86_64; do
  # Seen even where that half cannot be run: a library looked for in the app.
  ! otool -arch "$arch" -L "$bin" | grep '@rpath' || die "the $arch half needs a library that is not there"
  if ! arch "-$arch" /usr/bin/true 2>/dev/null; then
    echo "note: this Mac cannot run the $arch half"
    continue
  fi
  says=$(run arch "-$arch" "$bin" --version) || die "the $arch half does not start"
  [ "$says" = "wrat-app $version" ] || die "the $arch half says it is $says"
done

# Whistle's runner is for Apple silicon.
if [ "$whistle" = yes ] && arch -arm64 /usr/bin/true 2>/dev/null; then
  mkdir -p "$home/Library/Application Support/wrat"
  echo '{"engine":"whistle","auto_paste":false,"setup_done":true}' > "$home/Library/Application Support/wrat/config.json"
  say -o "$home/voice.wav" --file-format=WAVE --data-format=LEF32@16000 "The meeting is on Thursday at ten."
  cat > "$home/voice.py" <<'PY'
# The voice as it would arrive from a device, then silence.
import os, sys, time
wav = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "voice.wav"), "rb").read()
sound = wav[wav.index(b"data") + 8:]
step = 320 * 4
at, due = 0, time.time()
try:
    while True:
        sys.stdout.buffer.write(sound[at:at + step].ljust(step, b"\0"))
        sys.stdout.buffer.flush()
        at += step
        due += 0.02
        time.sleep(max(0, due - time.time()))
except BrokenPipeError:
    os._exit(0)
PY
  run "$bin" --check 5 > "$home/take.txt" 2>&1 || { cat "$home/take.txt" >&2; die "a dictation with Whistle failed"; }
  grep -i "^done.*thursday" "$home/take.txt" || { cat "$home/take.txt" >&2; die "Whistle did not hear what was said"; }
fi
echo "$app is ready"
