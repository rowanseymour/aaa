#!/usr/bin/env python3
"""Plays tools/bench.sh's battle: the match on this project's bench map,
whose own triggers send two armies at each other as it loads and end it at
a set time, so every run plays the same battle. Prints how long its ticks
took, from the file the game's --perf kept.

    tools/bench.py DATA [SECONDS] [--tracy]

It plays to the match's end, or only SECONDS of game time if given. With
--tracy, it plays in a window in real time, from a build for Tracy;
otherwise with no window, as fast as it plays.
"""

import argparse
import json
import os
import shutil
import statistics
import sys
import tempfile
import time

import play

# The bench map, by the name the game finds it by among this project's
# data, `data/aa/Maps/Bench`, where its description says how it's made.
MAP = "bench"

# How many of the slowest parts of a tick the summary lists.
SLOWEST = 10

# Game seconds played between asking whether the match is over, which is
# as long as it might play on past its end.
STEP = 1


def took(values):
    """The mean and worst of some times in milliseconds, in words."""
    return f"mean {statistics.fmean(values):.2f} ms, worst {max(values):.2f} ms"


def summary(lines, last, frames):
    """Says how long the ticks in a --perf file's lines took up to a step,
    for each copy of the match, and with frames, how long frames took."""
    rows = [json.loads(line) for line in lines if line.strip()]
    ticks = [r for r in rows if "copy" in r and r["steps"] <= last]
    out = []
    begun = [r["frame"] for r in ticks if "frame" in r]
    if frames and begun:
        # A frame has a line for each tick it played, or one of its own.
        seen = {r["frame"]: r for r in rows
                if min(begun) <= r.get("frame", -1) <= max(begun)}
        if seen:
            counts = [min(f["frame_ticks"], 3) for f in seen.values()]
            spread = ", ".join(f"{n} {counts.count(i)}"
                               for i, n in enumerate(["none", "1", "2", "3+"]))
            most = max(f["frame_ticks"] for f in seen.values())
            out.append(f"frames: {len(seen)}, {took([f['frame_ms'] for f in seen.values()])}; "
                       f"ticks a frame: {spread} (most {most})")
    for copy in dict.fromkeys(r["copy"] for r in ticks):
        mine = [r for r in ticks if r["copy"] == copy]
        line = f"{copy}'s copy: {len(mine)} ticks, {took([r['tick_ms'] for r in mine])}"
        # Computer players think in whichever copy runs them.
        thinking = [r["thinking_ms"] for r in mine]
        if any(thinking):
            line += f"; computer players {took(thinking)}"
        out.append(line)
        parts = {}
        for r in mine:
            for part, ms in r["parts"].items():
                parts.setdefault(part, []).append(ms)
        whole = sum(r["tick_ms"] for r in mine) or 1
        for part, times in sorted(parts.items(), key=lambda p: -sum(p[1]))[:SLOWEST]:
            out.append(f"  {part}: {took(times)}, {100 * sum(times) / whole:.0f}%")
    return "\n".join(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("data")
    parser.add_argument("seconds", type=float, nargs="?")
    parser.add_argument("--tracy", action="store_true")
    args = parser.parse_args()
    scratch = tempfile.mkdtemp(prefix="bench-")
    perf = os.path.join(scratch, "perf.jsonl")
    match = play.Match(MAP, data=args.data, seed=1, realtime=args.tracy,
                       headless=not args.tracy, features=["tracy"] if args.tracy else [],
                       args=["--perf", perf])
    try:
        # The match plays on past its end, which isn't timed.
        while not match.port.ask("outcome")["over"]:
            if args.seconds is not None and match.now() >= args.seconds:
                break
            if args.tracy:
                time.sleep(1)
            else:
                match.port.ask("advance", seconds=STEP)
        last = match.record()["steps"]
    except (play.Failed, play.Ended) as e:
        match.close()
        shutil.rmtree(scratch, ignore_errors=True)
        sys.exit(f"bench.py: {e}")
    match.close(leave=False)
    with open(perf) as f:
        lines = f.readlines()
    shutil.rmtree(scratch, ignore_errors=True)
    # Its frames say nothing without a window, as advancing plays every
    # tick in one.
    print(summary(lines, last, frames=args.tracy))


if __name__ == "__main__":
    main()
