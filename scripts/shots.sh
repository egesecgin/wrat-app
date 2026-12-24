#!/bin/sh
# The README's pictures: pages, displays and one whole take, drawn headlessly
# from made-up content (WRAT_PREVIEW in src/main.rs), then laid out into
# docs/shots by scripts/shots.py.
#
#   scripts/shots.sh            build, render, compose
#   scripts/shots.sh compose    compose again from what was rendered
#
# Needs a debug build (or a release one with --features tooling) and Python 3
# with Pillow. Runs with HOME set to a throwaway folder: no settings, history
# or microphone are read.
set -eu
cd "$(dirname "$0")/.."
root=$PWD
raw=$root/target/shots
bin=${WRAT_BIN:-$root/target/debug/wrat-app}

if [ "${1:-}" != compose ]; then
    [ -n "${WRAT_BIN:-}" ] || cargo build --quiet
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

    echo '{"events":[{"t":0.1,"type":"tap","key":"find"},{"t":0.3,"type":"type","text":"plumbr"},{"t":0.6,"type":"key","name":"Down"},{"t":0.8,"type":"key","name":"Down"}]}' \
        > "$raw/scripts/history.json"

    # One line per picture: name|preview spec|extra flags.
    jobs=$raw/jobs.txt
    cat > "$jobs" <<JOBS
setup|studio:setup1:light|--size 640x640
meeting|studio:meeting:light:wave:rose|--size 640x860
cleanup|studio:cleanup:dark:wave:synthwave|--size 640x2200
file|studio:home:light:wave:citrus:file|--size 640x900
history|studio:history:dark:wave:ember|--size 640x640 --script target/shots/scripts/history.json
view-wave|display:recording:wave:aurora:380:290|AT=6.4
view-bars|display:recording:bars:rose:380:290|AT=6.4
view-aura|display:recording:aura:synthwave:380:290|AT=6.4
view-scope|display:recording:scope:citrus:380:290|AT=6.4
view-waterfall|display:recording:waterfall:magma:380:290|AT=6.4
view-pixel|display:recording:pixel:spectrum:380:290|AT=6.4
view-ridge|display:recording:ridge:ice:380:290|AT=6.4
view-rings|display:recording:rings:custom=ff4f8b,4d9dff:380:290|AT=6.4
view-lissa|display:recording:lissa:graphite:380:290|AT=6.4
view-swarm|display:recording:swarm:ember:380:290|AT=6.4
view-plasma|display:recording:plasma:magma:380:290|AT=6.4
view-warp|display:recording:warp:aurora:380:290|AT=6.4
take-a|display:play:wave:spectrum:460:340|TAKE
take-b|display:play:ridge:synthwave:460:340|TAKE
take-c|display:play:rings:aurora:460:340|TAKE
JOBS

    render() {
        name=${1%%|*}; rest=${1#*|}; spec=${rest%%|*}; flags=${rest#*|}
        at= out="--snap $raw/$name.png --at 1.2"
        case $flags in
            AT=*) at=${flags#AT=}; flags= ;;
            # A whole take, 15 frames a second.
            TAKE) mkdir -p "$raw/$name"; out="--fps 15 --frames 292 --out $raw/$name"; flags= ;;
        esac
        # shellcheck disable=SC2086
        HOME=$home WRAT_PREVIEW_AT=$at WRAT_PREVIEW=$spec \
            "$bin" $out --scale 2 $flags \
            > /dev/null 2> "$raw/$name.log" || { echo "failed: $name"; cat "$raw/$name.log"; }
    }
    n=0
    while IFS= read -r line; do
        render "$line" &
        n=$((n + 1))
        [ $((n % 4)) -ne 0 ] || wait
    done < "$jobs"
    wait
    rm -f "$raw"/*.log
fi

python3 scripts/shots.py "$raw" "${SHOTS_OUT:-docs/shots}"
