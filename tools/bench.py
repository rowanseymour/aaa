#!/usr/bin/env python3
"""Times a battle, for comparing how long the game takes before and after a
change: raises a row of regiments for each side of AA's second tutorial,
through the driving port's cheats, sends each at the one opposite, plays
it, and prints how long its ticks took, from the file the game's --perf
kept.

    tools/bench.py DATA [SECONDS] [--window | --tracy]

With no window, it plays SECONDS of game time (default 600) as fast as it
can, timing the sim alone. With --window, it plays SECONDS of real time
(default 60) in a window, and also says how fast frames came. With
--tracy, it does that from a build for Tracy while Tracy's tracy-capture
records it into target/bench.tracy, then lists the slowest frames and what
took most of each, from tools/slowest_frames.py. Both Tracy tools come
with the profiler, which has to be the version the game's tracy-client
pairs with.
"""

import argparse
import json
import os
import shutil
import statistics
import subprocess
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

TRACE = play.ROOT / "target/bench.tracy"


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


def rates(frames_ms):
    """How fast frames came, in frames a second: on average, at the slowest
    and quickest frame, and over the slowest 1% of frames."""
    ordered = sorted(frames_ms, reverse=True)
    slowest = ordered[:max(1, len(ordered) // 100)]
    return (f"mean {1000 * len(ordered) / sum(ordered):.1f} fps, "
            f"min {1000 / ordered[0]:.1f}, max {1000 / ordered[-1]:.1f}, "
            f"1% low {1000 * len(slowest) / sum(slowest):.1f}")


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
            times = [f["frame_ms"] for f in seen.values()]
            out.append(f"frames: {len(seen)}, {rates(times)}")
            out.append(f"  {took(times)}; ticks a frame: {spread} (most {most})")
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
    parser.add_argument("seconds", type=int, nargs="?")
    shown = parser.add_mutually_exclusive_group()
    shown.add_argument("--window", action="store_true", help="play in a window, in real time")
    shown.add_argument("--tracy", action="store_true", help="as --window, recorded by Tracy")
    args = parser.parse_args()
    window = args.window or args.tracy
    seconds = args.seconds or (60 if window else 600)
    scratch = tempfile.mkdtemp(prefix="bench-")
    perf = os.path.join(scratch, "perf.jsonl")
    capture, log = None, os.path.join(scratch, "capture.log")
    if args.tracy:
        if not shutil.which("tracy-capture"):
            sys.exit("bench.py: --tracy needs Tracy's tracy-capture")
        TRACE.parent.mkdir(exist_ok=True)
        TRACE.unlink(missing_ok=True)
    try:
        match = play.Match("tutorial02", data=os.path.abspath(args.data), seed=1, dev=True, realtime=window,
                           headless=not window, features=["tracy"] if args.tracy else [],
                           args=["--perf", perf])
        if args.tracy:
            # Connecting before the game is listening fails its handshake.
            # The game keeps what it records until this connects, and this
            # finishes writing once the game has gone.
            with open(log, "w") as out:
                capture = subprocess.Popen(["tracy-capture", "-o", TRACE, "-f"],
                                           stdout=out, stderr=subprocess.STDOUT)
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
            if window:
                time.sleep(seconds)
            else:
                left = seconds
                while left > 0:
                    step = min(left, 600)
                    match.port.ask("advance", seconds=step)
                    left -= step
        except (play.Failed, play.Ended):
            match.close()
            raise
        match.close(leave=False)
        if capture:
            capture.wait()
            capture = None
            if not TRACE.exists():
                with open(log) as f:
                    sys.exit(f"bench.py: tracy-capture kept no trace:\n{f.read()}")
        with open(perf) as f:
            lines = f.readlines()
    except (play.Failed, play.Ended) as e:
        sys.exit(f"bench.py: {e}")
    finally:
        if capture:
            capture.kill()
        shutil.rmtree(scratch, ignore_errors=True)
    # Its frames say nothing without a window, as advancing plays every
    # tick in one.
    print(summary(lines, began, frames=window))
    if args.tracy:
        sys.stdout.flush()
        subprocess.run([sys.executable, "-I", play.ROOT / "tools/slowest_frames.py", TRACE])


if __name__ == "__main__":
    main()
