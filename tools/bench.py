#!/usr/bin/env python3
"""Plays tools/bench.sh's battle through the game's driving port, with its
cheats: raises a row of regiments for each side of AA's second tutorial,
facing each other, sends each at the one opposite, plays it, and prints
how long the battle's ticks took, from the file the game's --perf kept.

    tools/bench.py DATA SECONDS [--tracy]

With --tracy, plays it in a window in real time, from a build for Tracy;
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

# Each side's kingdom, by name, its regiments' nation and where its row
# starts, on the island in the south, where a click can send either side
# at the other.
SIDES = [("kingdom_0", "usa", [150, 55]), ("kingdom_1", "ger", [150, 80])]

# How many of the slowest parts of a tick the summary lists.
SLOWEST = 10


def raise_row(match, kingdom, nation, at):
    """Raises six pairs of infantry and light tanks for a kingdom, along
    from a place, answering with their ids."""
    (x, y), ids = at, []
    for i in range(6):
        for template in ("infantry", "tank_light"):
            raised = match.create(f"regiment_{nation}_{template}", at=[x + i * 6, y],
                                  kingdom=kingdom)
            ids.append(raised["id"])
            y += 10 if template == "infantry" else -10
    return ids


def took(values):
    """The mean and worst of some times in milliseconds, in words."""
    return f"mean {statistics.fmean(values):.2f} ms, worst {max(values):.2f} ms"


def summary(lines, after, frames):
    """Says how long the ticks in a --perf file's lines took after a step,
    for each copy of the match, and with frames, how long frames took."""
    rows = [json.loads(line) for line in lines if line.strip()]
    ticks = [r for r in rows if "copy" in r and r["steps"] > after]
    out = []
    begun = [r["frame"] for r in ticks if "frame" in r]
    if frames and begun:
        # A frame has a line for each tick it played, or one of its own.
        seen = {r["frame"]: r for r in rows if r.get("frame", 0) >= min(begun)}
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
    parser.add_argument("seconds", type=int)
    parser.add_argument("--tracy", action="store_true")
    args = parser.parse_args()
    scratch = tempfile.mkdtemp(prefix="bench-")
    perf = os.path.join(scratch, "perf.jsonl")
    match = play.Match("tutorial02", data=args.data, seed=1, dev=True, realtime=args.tracy,
                       headless=not args.tracy, features=["tracy"] if args.tracy else [],
                       args=["--perf", perf])
    try:
        rows = [(kingdom, raise_row(match, kingdom, nation, at))
                for kingdom, nation, at in SIDES]
        # For each side to see the other.
        match.wait(seconds=1)
        for (kingdom, ids), (_, theirs) in zip(rows, reversed(rows)):
            match.play_as(kingdom)
            for mine, opposite in zip(ids, theirs):
                match.attack([mine], opposite)
        began = match.record()["steps"]
        if args.tracy:
            time.sleep(args.seconds)
        else:
            left = args.seconds
            while left > 0:
                step = min(left, 600)
                match.port.ask("advance", seconds=step)
                left -= step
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
    print(summary(lines, began, frames=args.tracy))


if __name__ == "__main__":
    main()
