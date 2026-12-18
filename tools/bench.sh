#!/bin/bash
# Times a battle in AA's second tutorial: raises a row of regiments for
# each side and sends each at the one opposite, as tools/bench.py does
# over the game's driving port. For comparing how long the game takes
# before and after a change.
#
#   tools/bench.sh "/path/to/Axis and Allies 2004" [game seconds]
#
# plays the game seconds (default 600) at once, with no window, and prints
# how long the sim alone took, from the file its --perf kept.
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
trap '[ -z "$capture" ] || kill $capture 2>/dev/null; rm -rf "$scratch"' EXIT

cd "$root"

if [ -n "$tracy" ]; then
    trace=target/bench.tracy
    # The game keeps what it records until this connects.
    tracy-capture -o "$trace" -f >"$scratch/capture.log" 2>&1 &
    capture=$!
    python3 tools/bench.py "$data" "$seconds" --tracy
    # It finishes writing once the game has gone.
    wait "$capture" || true
    capture=
    python3 -I tools/slowest_frames.py "$trace"
    exit
fi
python3 tools/bench.py "$data" "$seconds"
