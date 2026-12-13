#!/bin/bash
# Times the sim through a battle in AA's second tutorial: raises regiments
# for both sides, sends each at the other's base through the town, plays
# some game time at once and prints the console's perf report. For
# comparing how long ticks take before and after a change.
#
#   tools/bench.sh "/path/to/Axis and Allies 2004" [game seconds]
#
# Game seconds default to 600. PORT sets the console's port (default 4747).

set -eu

[ $# -ge 1 ] || { echo "usage: $0 <game dir> [game seconds]" >&2; exit 2; }
data=$(cd "$1" && pwd)
seconds=${2:-600}
port=${PORT:-4747}
root=$(git rev-parse --show-toplevel)
scratch=$(mktemp -d)
game=
trap 'kill $game 2>/dev/null; rm -rf "$scratch"' EXIT

cd "$root"
cargo build --release -p aa
target/release/aa "$data" tutorial02 --headless --dev --console "$port" \
    --options "$scratch/options.toml" --log warn &
game=$!

for _ in $(seq 100); do
    { exec 3<>"/dev/tcp/127.0.0.1/$port"; } 2>/dev/null && break
    sleep 0.2
done
{ true >&3; } 2>/dev/null || { echo "$0: the game's console never answered" >&2; exit 1; }

# Sends a line and prints what the console answers, up to its empty line.
say() {
    echo "$1" >&3
    while IFS= read -r line <&3 && [ -n "$line" ]; do
        echo "$line"
    done
}

until ! say outcome | grep -q "only during a match"; do sleep 0.2; done

# Raises a row of regiments for a kingdom and sends each at x y.
raise() {
    local kingdom=$1 nation=$2 y=$3 x=$4 at=$5
    say "placementkingdom $kingdom" >/dev/null
    for i in 0 1 2 3 4 5; do
        for template in infantry tank_light; do
            local id
            id=$(say "create regiment_${nation}_$template $((x + i * 6)) $y")
            [[ $(awk '{print $2}' <<<"$id") =~ ^[0-9]+$ ]] || { echo "$0: $id" >&2; exit 1; }
            id=$(awk '{print $2}' <<<"$id")
            say "attack $id $at" >/dev/null
            [ "$template" = infantry ] && y=$((y + 10)) || y=$((y - 10))
        done
    done
}
raise 3172 usa 60 150 "89 217"
raise 782 ger 190 80 "188 77"

say "perf clear" >/dev/null
left=$seconds
while [ "$left" -gt 0 ]; do
    step=$((left < 600 ? left : 600))
    say "advance $step" >/dev/null
    left=$((left - step))
done
# Its frames say nothing here, as advancing plays every tick in one.
say perf | grep -v '^frames:'
say quit >/dev/null || true
