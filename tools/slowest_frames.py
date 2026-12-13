"""Says what a Tracy trace of the game spent its time on: the frames' times,
the zones that took most over the whole trace, and for the slowest frames
the zones that took most of each. Zones are counted by their own time, less
the zones inside them, so nothing counts twice.

    python3 tools/slowest_frames.py trace.tracy [frames]

Needs Tracy's tracy-csvexport.
"""

import csv
import subprocess
import sys
from array import array
from collections import Counter

# Bevy's span around each frame's update of the app.
FRAME = "update"


def events(trace):
    """Each zone's name, start, own time and thread, as Tracy recorded them."""
    out = subprocess.Popen(
        ["tracy-csvexport", "-u", "-e", "-s", "\t", trace],
        stdout=subprocess.PIPE,
        text=True,
    )
    for row in csv.DictReader(out.stdout, delimiter="\t"):
        yield row["name"], int(row["ns_since_start"]), int(row["exec_time_ns"]), row["thread"]
    out.wait()


def short(name):
    """A zone's name without the crate paths a system's carries."""
    if name.startswith('system{name="'):
        name = name[len('system{name="') : -len('"}')]
    return name if len(name) < 90 else name[:87] + "..."


def ms(ns):
    return f"{ns / 1e6:8.2f} ms"


def main():
    trace = sys.argv[1]
    slowest = int(sys.argv[2]) if len(sys.argv) > 2 else 10
    names, ids = [], {}
    starts, takes, which = array("q"), array("q"), array("l")
    frames = []
    whole = Counter()
    for name, start, took, _ in events(trace):
        if name == FRAME:
            # Its own time is what's left once what's inside is taken out,
            # so its span, for a frame, comes from the export without -e.
            frames.append(start)
        i = ids.setdefault(name, len(names))
        if i == len(names):
            names.append(name)
        starts.append(start)
        takes.append(took)
        which.append(i)
        whole[i] += took
    if len(frames) < 2:
        sys.exit(f"{trace}: fewer than two frames")
    frames.sort()
    lengths = sorted((b - a, a, b) for a, b in zip(frames, frames[1:]))
    durations = [d for d, _, _ in lengths]
    pick = lambda p: durations[min(len(durations) - 1, int(p * len(durations)))]
    print(
        f"{len(durations)} frames: median {ms(pick(0.5)).strip()}, "
        f"p90 {ms(pick(0.9)).strip()}, p99 {ms(pick(0.99)).strip()}, worst {ms(durations[-1]).strip()}"
    )
    print(f"over {sum(durations) / 1e9:.1f} s, most own time:")
    total = sum(durations) or 1
    for i, took in whole.most_common(15):
        print(f"  {ms(took)}  {100 * took / total:5.1f}%  {short(names[i])}")
    worst = sorted(lengths, reverse=True)[:slowest]
    inside = [Counter() for _ in worst]
    for start, took, i in zip(starts, takes, which):
        for n, (_, a, b) in enumerate(worst):
            if a <= start < b:
                inside[n][i] += took
    for (length, a, _), zones in zip(worst, inside):
        print(f"frame at {a / 1e9:.2f} s took {ms(length).strip()}:")
        for i, took in zones.most_common(6):
            print(f"  {ms(took)}  {short(names[i])}")


if __name__ == "__main__":
    main()
