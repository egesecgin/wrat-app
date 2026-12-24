#!/usr/bin/env bash
# The binary for other people's Macs: both halves, each built for the oldest
# processor and macOS it is meant for (see baseline.sh) and checked, joined in
# one file.
#
#   scripts/ci/build-universal.sh [cargo build arguments]
#
# Writes target/universal/wrat-app. The halves have a target directory of their
# own, target/universal/build: from the usual one cargo would take a
# whisper.cpp built for this machine only.
set -euo pipefail
cd "$(dirname "$0")/../.."

out=target/universal
build=$out/build
halves=(aarch64-apple-darwin x86_64-apple-darwin)

# The oldest macOS, as in the Info.plist bundle.sh writes. Rust's own default
# for Intel is 10.12, and for that Xcode looks for Swift's libraries inside
# the app, where they are not: it does not start.
export MACOSX_DEPLOYMENT_TARGET=12.0

for target in "${halves[@]}"; do
  [ -d "$(rustc --print sysroot)/lib/rustlib/$target" ] || {
    echo "build-universal: Rust cannot build for $target yet. Run: rustup target add $target" >&2
    exit 1
  }
done

# Built with other flags than today's: start over.
flags=$(
  echo "$MACOSX_DEPLOYMENT_TARGET"
  for target in "${halves[@]}"; do scripts/ci/baseline.sh flags "$target"; done
)
if [ -d "$build" ] && [ "$(cat "$build/flags" 2>/dev/null)" != "$flags" ]; then
  rm -rf "$build"
fi
mkdir -p "$build"
printf '%s\n' "$flags" > "$build/flags"

for target in "${halves[@]}"; do
  settings=$(scripts/ci/baseline.sh flags "$target")
  (
    while IFS= read -r setting; do export "${setting?}"; done <<< "$settings"
    cargo build --release --target "$target" --target-dir "$build" "$@"
  )
  scripts/ci/baseline.sh check "$target" "$build/$target"
done
lipo -create -output "$out/wrat-app" \
  "$build/aarch64-apple-darwin/release/wrat-app" \
  "$build/x86_64-apple-darwin/release/wrat-app"
echo "$out/wrat-app"
