#!/bin/sh
# Rebuilds the README's screenshots in docs/screenshots/: those from the game
# each set up by a script of console commands, and the editor's with a window
# open on an object. Name some to rebuild only those. K2's, named k2-*, are
# shot from the folder K2_INSTALL names, and skipped without it.
#
#   tools/screenshots.sh "/path/to/Axis and Allies 2004" [name...]
#
# With --compare, shoots the same scenes several times each from this
# checkout and from a git ref, and says which differ by more than shots from
# one build differ among themselves: for checking that a change draws what it
# drew before. The shots, and for each scene that differs an image of where,
# go in target/screenshots-compare/. TAKES sets how many shots each build
# takes of a scene (default 2); more catch rarer flickers. The ref's game has
# to understand the console commands the scenes below use.
#
#   tools/screenshots.sh --compare main "/path/to/Axis and Allies 2004" [name...]
#
# Needs ImageMagick 7 (`magick`).

set -eu

usage() {
    echo "usage: $0 [--compare <ref>] <game dir> [name...]" >&2
    exit 2
}

ref=
if [ "${1:-}" = --compare ]; then
    [ $# -ge 2 ] || usage
    ref=$2
    shift 2
fi
[ $# -ge 1 ] || usage
game=$1
shift
k2=${K2_INSTALL:-}
only=" $* "
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
cleanup() {
    if [ -n "$ref" ] && [ -d "$work/base" ]; then
        git -C "$root" worktree remove --force "$work/base" || true
    fi
    rm -rf "$work"
}
trap cleanup EXIT
# Not every shell runs the EXIT trap when interrupted.
trap 'exit 130' INT TERM

# Scenes whose shot couldn't be taken, reported once they've all been tried.
failed=

# shoot <name> <command...>: runs the command that saves <name>'s frame,
# noting the scene as failed if it doesn't.
shoot() {
    name=$1
    shift
    if "$@"; then
        taken "$name"
    else
        failed="$failed $name"
    fi
}

W=1000
H=562

wanted() {
    [ "$only" = "  " ] || case $only in *" $1 "*) true ;; *) false ;; esac
}

# play <name>: the program and game folder a scene is shot from, as "$prog"
# and "$dir", or false for a K2 scene with no K2 to shoot it from.
play() {
    case $1 in
    k2-*)
        prog=$bin/k2 dir=$k2
        if [ -z "$k2" ]; then
            echo "skipping $1: K2_INSTALL isn't set" >&2
            return 1
        fi
        ;;
    *) prog=$bin/aa dir=$game ;;
    esac
}

# taken <name>: the scene's frame is in $work/<name>.png. For the README it's
# cropped into docs/screenshots/; when comparing it's kept as this take.
taken() {
    if [ -z "$ref" ]; then
        magick "$work/$1.png" -resize "${W}x$H^" -gravity center -extent "${W}x$H" \
            -strip -quality 85 "$root/docs/screenshots/$1.jpg"
        echo "wrote docs/screenshots/$1.jpg"
    else
        mkdir -p "$out/$1"
        mv "$work/$1.png" "$out/$1/$side-$take.png"
    fi
}

# options <hud>: an options file of the game's that chooses that HUD and
# leaves the rest as they start, so shots don't take the player's own.
# Without subtitles, which a mission's opening scene leaves up once skipped.
options() {
    printf 'hud = "%s"\nsubtitles = false\n' "$1" >"$work/$1.toml"
    echo "$work/$1.toml"
}

# created <name> <map>: the ids the scene's `create` lines answer with, in
# order, from playing its script that far with nothing drawn. They're the
# same every run of a build, but not from one build to the next.
created() {
    last=$(grep -n '^create ' "$work/$1.txt" | tail -n 1 | cut -d: -f1)
    [ -n "$last" ] || return 0
    {
        head -n "$last" "$work/$1.txt"
        echo quit
    } >"$work/$1.create.txt"
    "$prog" "$dir" "$2" --headless --dev --exec "$work/$1.create.txt" \
        --options "$(options modern)" 2>&1 |
        sed -n 's/.*console: [^ ]* \([0-9][0-9]*\) of [0-9]* units at .*/\1/p' | tr '\n' ' '
}

# game <name> <map> [seconds [hud]], with the script on stdin, in which $1 is
# the first organization its `create` lines raise, $2 the second and so on.
# Effects only play as frames are drawn, not through `advance`, so seconds
# plays on that long before the shot. Campaign maps open on a scripted scene,
# which scripts skip first, since it plays on through frames rather than
# `advance`.
game() {
    cat >"$work/$1.txt"
    wanted "$1" && play "$1" || return 0
    hud=${4:-modern}
    # The game reads an options file it can't make sense of as the defaults.
    case $hud in
    modern | original) ;;
    *)
        echo "no HUD called $hud" >&2
        exit 2
        ;;
    esac
    if grep -q '\$[0-9]' "$work/$1.txt"; then
        ids=$(created "$1" "$2")
        # One that wasn't raised would leave the later ones misnumbered.
        if [ "$(echo "$ids" | wc -w)" -ne "$(grep -c '^create ' "$work/$1.txt")" ]; then
            echo "$1: not everything its script creates was raised" >&2
            failed="$failed $1"
            return 0
        fi
        awk -v ids="$ids" '
            BEGIN { n = split(ids, id, " ") }
            { for (i = n; i >= 1; i--) gsub("\\$" i, id[i]); print }
        ' "$work/$1.txt" >"$work/$1.ids.txt"
        mv "$work/$1.ids.txt" "$work/$1.txt"
    fi
    shoot "$1" "$prog" "$dir" "$2" --dev --exec "$work/$1.txt" --shot-after "${3:-0}" \
        --options "$(options "$hud")" --screenshot "$work/$1.png"
}

# menus <name> [hud], with the script on stdin, which starts from the first menu.
menus() {
    cat >"$work/$1.txt"
    wanted "$1" && play "$1" || return 0
    shoot "$1" "$prog" "$dir" --dev --exec "$work/$1.txt" --options "$(options "${2:-modern}")" \
        --screenshot "$work/$1.png"
}

# editor <name> <map> <camera> <ids to inspect>
editor() {
    wanted "$1" || return 0
    shoot "$1" "$editor" "$game" "$2" --camera "$3" --inspect "$4" \
        --screenshot "$work/$1.png"
}

scenes() {
    menus main-menu </dev/null

    game stalingrad allies03_stalingrad <<'EOF'
skipcutscene
mouse left object 2551
destroyselected
advance 1
mouse left object 2762
mouse left ui action.recruit
mouse left ui action.recruit.regiment-rus-tank-light
advance 4
lookat map 30 423
zoom 0.55
EOF

    game normandy allies06_normandy <<'EOF'
skipcutscene
create regiment_usa_infantry_flame 334 224
create regiment_usa_infantry 342 226
mouse left object $1; mouse shift-left object $2
lookat map 336 230
zoom 0.6
advance 3
EOF

    game el-alamein allies01_el_alamein 2.65 <<'EOF'
skipcutscene
create regiment_gbr_tank_heavy 340 300
create regiment_gbr_tank_medium 348 294
placementkingdom kingdom_1
create regiment_ger_tank_heavy 330 280
create regiment_ger_halftrack_at 342 278
advance 4
mouse left object $1
lookat map 342 289
zoom 0.6
EOF

    # Japan's corps HQ just after commissioning an infantry division HQ.
    menus berlin original <<'EOF'
mouse left ui menu.new-game
mouse left ui menu.custom
mouse left ui lobby.side1.nation; mouse left ui lobby.side1.nation.nation-jpn
mouse left ui lobby.side1.general; mouse left ui lobby.side1.general.yamamoto
mouse left ui lobby.launch
mouse left ui loading.continue
mouse left object 13392
mouse left ui action.recruit
mouse left ui action.recruit.regiment-jpn-hq-infantry
advance 34
lookat map 56 377
zoom 0.5
EOF

    game pearl-harbor axis12_hawaii <<'EOF'
skipcutscene
lookat map 312 155
zoom 0.4
pitch 30
EOF

    game okinawa allies12_okinawa <<'EOF'
skipcutscene
lookat map 215 205
zoom 0.7
EOF

    # Each side's nation, then the list of the first side's generals.
    menus lobby <<'EOF'
mouse left ui menu.new-game
mouse left ui menu.custom
mouse left ui lobby.side3.nation; mouse left ui lobby.side3.nation.nation-ger
mouse left ui lobby.side4.nation; mouse left ui lobby.side4.nation.nation-jpn
mouse left ui lobby.side1.nation; mouse left ui lobby.side1.nation.nation-usa
mouse left ui lobby.side2.nation; mouse left ui lobby.side2.nation.nation-gbr
mouse left ui lobby.side3.general
EOF

    editor berlin-editor '(2v2)Berlin' 0.235,0.26,70,0.785,0.75 12193

    menus k2-main-menu </dev/null

    game k2-battleground '(1v1)Battleground' </dev/null

    # Three of the Drauga's companies meet two of the Gauri's.
    game k2-skirmish '(1v1)Battleground' 2.5 <<'EOF'
create company_swordsman 66 318
create company_lancer 72 316
create company_bowman 62 322
placementkingdom kingdom_1
create company_juggernaut 72 306
create company_pikeman 78 308
advance 4
lookat map 68 316
zoom 0.6
EOF
}

# build <checkout> [cargo options...]
build() {
    checkout=$1
    shift
    cargo build --release -p aa -p k2 -p tgeditor --manifest-path "$checkout/Cargo.toml" "$@"
}

# Stops if any scene couldn't be shot, saying which and from what.
check() {
    if [ -n "$failed" ]; then
        echo "couldn't shoot$failed from $1" >&2
        exit 1
    fi
}

if [ -z "$ref" ]; then
    build "$root"
    bin=$root/target/release
    editor=$bin/tgeditor
    mkdir -p "$root/docs/screenshots"
    scenes
    check "this checkout"
    exit 0
fi

# The pixels two frames differ in, ignoring small changes of colour.
differ() {
    n=$(magick compare -metric AE -fuzz 2% "$1" "$2" null: 2>&1 | cut -d' ' -f1)
    case $n in
    '' | *[!0-9.e+-]*)
        echo "can't compare $1 with $2" >&2
        exit 1
        ;;
    esac
    echo "$n"
}

takes=${TAKES:-2}
out=$root/target/screenshots-compare
rm -rf "$out"
mkdir -p "$out"
build "$root"
# Forgets worktrees earlier runs were stopped before removing.
git -C "$root" worktree prune
git -C "$root" worktree add --quiet --detach "$work/base" "$ref"
# The ref builds into a target of its own, kept so later comparisons only
# rebuild what changed.
build "$work/base" --target-dir "$root/target/compare-base"
for side in new base; do
    case $side in
    new) bin=$root/target/release checkout=$root ;;
    base) bin=$root/target/compare-base/release checkout=$work/base ;;
    esac
    editor=$bin/tgeditor
    take=1
    while [ "$take" -le "$takes" ]; do
        log=$out/$side-$take.log
        echo "shooting $side, take $take of $takes"
        scenes >"$log" 2>&1
        check "$side (see $log)"
        take=$((take + 1))
    done
done

# A scene matches if some shot from each build is as close as two shots from
# the same build can be.
printf '%-16s %10s %10s\n' scene noise differs
status=0
for dir in "$out"/*/; do
    name=$(basename "$dir")
    noise=0
    closest=
    for a in "$dir"*.png; do
        after=false
        for b in "$dir"*.png; do
            if $after; then
                n=$(differ "$a" "$b")
                case $(basename "$a")/$(basename "$b") in
                base-*/new-*)
                    if [ -z "$closest" ] || awk "BEGIN { exit !($n < $closest) }"; then
                        closest=$n
                        pair_a=$a
                        pair_b=$b
                    fi
                    ;;
                *) noise=$(awk "BEGIN { print ($n > $noise) ? $n : $noise }") ;;
                esac
            fi
            [ "$b" != "$a" ] || after=true
        done
    done
    if awk "BEGIN { exit !($closest <= $noise) }"; then
        verdict=same
    else
        verdict="DIFFERENT: see target/screenshots-compare/$name/diff.png"
        magick compare -fuzz 2% "$pair_a" "$pair_b" -compose src "$dir/diff.png" 2>/dev/null || true
        status=1
    fi
    printf '%-16s %10s %10s  %s\n' "$name" "$noise" "$closest" "$verdict"
done
exit $status
