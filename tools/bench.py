#!/usr/bin/env python3
"""Plays tools/bench.sh's battle through the game's driving port, with its
cheats: raises a row of regiments for each side of AA's second tutorial,
facing each other, sends each at the one opposite, plays it, and prints
the perf report.

    tools/bench.py DATA SECONDS [--tracy]

With --tracy, plays it in a window in real time, from a build for Tracy;
otherwise with no window, as fast as it plays.
"""

import argparse
import sys
import time

import play

# Each side's kingdom, by name, its regiments' nation and where its row
# starts, on the island in the south, where a click can send either side
# at the other.
SIDES = [("kingdom_0", "usa", [150, 55]), ("kingdom_1", "ger", [150, 80])]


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


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("data")
    parser.add_argument("seconds", type=int)
    parser.add_argument("--tracy", action="store_true")
    args = parser.parse_args()
    match = play.Match("tutorial02", data=args.data, seed=1, dev=True, realtime=args.tracy,
                       headless=not args.tracy, features=["tracy"] if args.tracy else [])
    try:
        rows = [(kingdom, raise_row(match, kingdom, nation, at))
                for kingdom, nation, at in SIDES]
        # For each side to see the other.
        match.wait(seconds=1)
        for (kingdom, ids), (_, theirs) in zip(rows, reversed(rows)):
            match.play_as(kingdom)
            for mine, opposite in zip(ids, theirs):
                match.attack([mine], opposite)
        match.perf(clear=True)
        if args.tracy:
            time.sleep(args.seconds)
        else:
            left = args.seconds
            while left > 0:
                step = min(left, 600)
                match.port.ask("advance", seconds=step)
                left -= step
        report = match.perf()
    except (play.Failed, play.Ended) as e:
        match.close()
        sys.exit(f"bench.py: {e}")
    match.close(leave=False)
    # Its frames say nothing without a window, as advancing plays every
    # tick in one.
    lines = report.splitlines()
    print("\n".join(lines if args.tracy else [l for l in lines if not l.startswith("frames:")]))


if __name__ == "__main__":
    main()
