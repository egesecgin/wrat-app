#!/bin/sh
# The README's pictures: every page, the capsule and the display in every
# view and palette, drawn headlessly from made-up content (WRAT_PREVIEW in
# src/main.rs), then laid out into docs/shots by scripts/shots.py.
#
#   scripts/shots.sh            build, render, compose
#   scripts/shots.sh compose    compose again from what was rendered
#
# Needs a debug build (or a release one with --features tooling), Python 3
# with Pillow, and ffmpeg for the moving picture. Runs with HOME set to a
# throwaway folder: no settings, history or microphone are read.
set -eu
cd "$(dirname "$0")/.."
root=$PWD
raw=$root/target/shots
bin=$root/target/debug/wrat-app

if [ "${1:-}" != compose ]; then
    cargo build --quiet
    rm -rf "$raw"
    mkdir -p "$raw/scripts"
    home=$(mktemp -d)
    trap 'rm -rf "$home"' EXIT
    # A Parakeet install and one downloaded model, as names on disk only, so
    # the pages show a set-up Mac instead of install hints.
    mkdir -p "$home/.local/bin" "$home/Library/Application Support/wrat/models"
    printf '#!/bin/sh\n' > "$home/.local/bin/parakeet-mlx"
    chmod +x "$home/.local/bin/parakeet-mlx"
    truncate -s 155000000 "$home/Library/Application Support/wrat/models/ggml-base.bin"

    echo '{"events":[{"t":0.1,"type":"tap","key":"find"},{"t":0.3,"type":"type","text":"tusday slides"}]}' \
        > "$raw/scripts/history.json"
    echo '{"events":[{"t":0.1,"type":"tap","key":"custom"}]}' > "$raw/scripts/look.json"

    custom=custom=ff4f8b,ffb02e,3ddc84,4d9dff
    palettes="magma aurora synthwave ember ice spectrum rose citrus graphite $custom"
    views="wave bars aura scope waterfall pixel ridge rings lissa swarm plasma warp"

    # One line per picture: name|preview spec|extra flags.
    jobs=$raw/jobs.txt
    : > "$jobs"
    for a in dark light; do
        echo "page-home-$a|studio:home:$a:wave:magma|" >> "$jobs"
        echo "page-history-$a|studio:history:$a|--script target/shots/scripts/history.json" >> "$jobs"
        echo "page-look-$a|studio:look:$a:bars:$custom|--script target/shots/scripts/look.json --size 800x1000" >> "$jobs"
        echo "page-speech-$a|studio:engine:$a:::whispercpp:large-v3-turbo-q5_0@62|--size 800x900" >> "$jobs"
        echo "page-shortcuts-$a|studio:shortcuts:$a:::key|--size 800x1100" >> "$jobs"
        echo "page-cleanup-$a|studio:cleanup:$a|--size 800x1600" >> "$jobs"
        echo "page-permissions-$a|studio:access:$a|" >> "$jobs"
        echo "page-about-$a|studio:about:$a:::available|" >> "$jobs"
        for i in 0 1 2 3 4 5; do echo "setup$i-$a|studio:setup$i:$a|" >> "$jobs"; done
        echo "sheet-$a|sheet:$a:key|" >> "$jobs"
    done
    for p in $palettes; do
        n=${p%%=*}
        for v in $views; do
            echo "capsule-$v-$n|capsule:recording:medium:$v:$p|" >> "$jobs"
            echo "display-$v-$n|display:recording:$v:$p:380:290|" >> "$jobs"
        done
    done
    # The states a take goes through, and what the capsule says about it.
    echo "state-recording|capsule:recording:medium:wave:magma|" >> "$jobs"
    echo "state-styled|capsule:recording:medium:bars:aurora:Email|" >> "$jobs"
    echo "state-marked|capsule:recording:medium:wave:synthwave:Casual:marked|" >> "$jobs"
    echo "state-locked|capsule:recording:medium:ridge:ice::locked|" >> "$jobs"
    echo "state-transcribing|capsule:transcribing:medium:wave:magma|" >> "$jobs"
    echo "state-polishing|capsule:polishing:medium:wave:rose|" >> "$jobs"
    echo "state-pasted|capsule:pasted:medium:wave:citrus|" >> "$jobs"
    echo "display-routed|display:recording:rings:spectrum:540:300:Email:audio → on this Mac · text → Groq:locked:marked|" >> "$jobs"
    echo "display-routed-cloud|display:recording:plasma:synthwave:540:300:Notes:audio → Groq · text → OpenRouter|" >> "$jobs"
    # The moving picture: the made-up voice a frame at a time, over one of
    # its five-second phrases so the loop closes.
    i=0
    while [ $i -lt 60 ]; do
        at=$(awk "BEGIN { printf \"%.3f\", 5.6 + $i / 12 }")
        f=$(printf %02d $i)
        echo "frame-a-$f|capsule:recording:360x56:wave:magma|AT=$at" >> "$jobs"
        echo "frame-b-$f|capsule:recording:360x56:bars:$custom|AT=$at" >> "$jobs"
        echo "frame-c-$f|capsule:recording:360x56:ridge:aurora|AT=$at" >> "$jobs"
        i=$((i + 1))
    done

    render() {
        name=${1%%|*}; rest=${1#*|}; spec=${rest%%|*}; flags=${rest#*|}
        at=
        case $flags in AT=*) at=${flags#AT=}; flags= ;; esac
        # shellcheck disable=SC2086
        HOME=$home WRAT_PREVIEW_AT=$at WRAT_PREVIEW=$spec \
            "$bin" --snap "$raw/$name.png" --scale 2 --at 1.2 $flags \
            > /dev/null 2> "$raw/$name.log" || { echo "failed: $name"; cat "$raw/$name.log"; }
    }
    n=0
    while IFS= read -r line; do
        render "$line" &
        n=$((n + 1))
        [ $((n % 8)) -ne 0 ] || wait
    done < "$jobs"
    wait
    rm -f "$raw"/*.log
fi

python3 scripts/shots.py "$raw" "${SHOTS_OUT:-docs/shots}"
