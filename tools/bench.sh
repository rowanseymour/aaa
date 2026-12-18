#!/bin/bash
# Times a battle in AA's second tutorial: raises regiments for both sides
# and sends each at the other's base through the town. For comparing how
# long the game takes before and after a change.
#
#   tools/bench.sh "/path/to/Axis and Allies 2004" [game seconds]
#
# plays the game seconds (default 600) at once, with no window, and prints
# the console's perf report: the sim alone.
#
#   tools/bench.sh --tracy "/path/to/Axis and Allies 2004" [seconds]
#
# plays the battle in a window for that many seconds of real time (default
# 60) while Tracy's tracy-capture records it, into target/bench.tracy, then
# lists the slowest frames and the zones that took most of each, from
# tracy-csvexport. Both come with the Tracy profiler, which has to be the
# version the game's tracy-client pairs with.

set -eu

tracy=
[ "${1:-}" = --tracy ] && { tracy=1; shift; }
[ $# -ge 1 ] || { echo "usage: $0 [--tracy] <game dir> [seconds]" >&2; exit 2; }
data=$(cd "$1" && pwd)
seconds=${2:-$([ -n "$tracy" ] && echo 60 || echo 600)}
root=$(git rev-parse --show-toplevel)
scratch=$(mktemp -d)
capture=
trap 'kill $capture 2>/dev/null; rm -rf "$scratch"' EXIT

cd "$root"
cargo build --release -p aa ${tracy:+--features tracy}

# Plays tutorial02 with the console lines in a file, then prints what the
# console said. The same seed and lines raise the same ids every run.
play() {
    local script=$1
    shift
    target/release/aa "$data" tutorial02 --dev --seed 1 --exec "$script" \
        --options "$scratch/options.toml" "$@" >"$scratch/game.log" 2>&1
    sed -n 's/.* console: //p' "$scratch/game.log"
}

# The lines that raise a row of regiments for a kingdom, each sent at x y.
raise() {
    local kingdom=$1 nation=$2 y=$3 x=$4
    echo "placementkingdom $kingdom"
    for i in 0 1 2 3 4 5; do
        for template in infantry tank_light; do
            echo "create regiment_${nation}_$template $((x + i * 6)) $y"
            [ "$template" = infantry ] && y=$((y + 10)) || y=$((y - 10))
        done
    done
}
raising() {
    raise 3172 usa 60 150
    raise 782 ger 190 80
}

# A first run only to learn the ids the regiments are raised with.
{ raising; echo quit; } >"$scratch/raise.txt"
ids=($(play "$scratch/raise.txt" --headless --log warn,tgclient::console=info |
    awk '$1 ~ /^regiment_/ {print $2}'))
[ ${#ids[@]} -eq 24 ] || { echo "$0: raised ${#ids[@]} regiments, not 24" >&2; exit 1; }

{
    raising
    for i in "${!ids[@]}"; do
        # The first twelve are America's, sent at Germany's base.
        [ "$i" -lt 12 ] && at="89 217" || at="188 77"
        echo "attack ${ids[$i]} $at"
    done
    echo "perf clear"
    if [ -n "$tracy" ]; then
        # Looking over the town, where they meet.
        echo "camera 120 150 60 45"
        verb=wait
    else
        verb=advance
    fi
    left=$seconds
    while [ "$left" -gt 0 ]; do
        step=$((left < 600 ? left : 600))
        echo "$verb $step"
        left=$((left - step))
    done
    echo "echo perf follows"
    echo perf
    echo quit
} >"$scratch/battle.txt"

if [ -n "$tracy" ]; then
    trace=target/bench.tracy
    # The game keeps what it records until this connects.
    tracy-capture -o "$trace" -f >"$scratch/capture.log" 2>&1 &
    capture=$!
    # At the default log level, since the level filters what Tracy gets too.
    play "$scratch/battle.txt" | sed -n '/^perf follows$/,$p' | tail -n +2
    # It finishes writing once the game has gone.
    wait "$capture" || true
    capture=
    python3 -I tools/slowest_frames.py "$trace"
    exit
fi
# Its frames say nothing here, as advancing plays every tick in one.
play "$scratch/battle.txt" --headless --log warn,tgclient::console=info |
    sed -n '/^perf follows$/,$p' | tail -n +2 | grep -v '^frames:'
