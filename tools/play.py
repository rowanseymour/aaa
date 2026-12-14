#!/usr/bin/env python3
"""Plays a map through from a playthrough file, pressing what a player
presses, and says whether it came out as the file expects.

    tools/play.py [--data DIR] [--poll SECONDS] [--perf] [-v] FILE...

The game folder comes from --data, else AA_INSTALL (or K2_INSTALL for K2).
Each file runs in a game of its own, started with no window and played in
real time, as a player plays it. Exits non-zero at the first step that
fails, with a screenshot of the moment.

A playthrough file is lines of these, with # starting a comment:

    game aa                       which program plays it (default aa)
    map tutorial01                the map to play, before any other step
    seed <n>                      what the match's chances are drawn from
                                  (default 1)
    <console line>                an action, sent to the console as is
    wait <s>                      waits until s more game seconds have gone
    until <s> trigger <id> [n]    waits until the trigger has run, or run n
                                  times, for at most s game seconds
    until <s> objective <name> active|completed|failed
                                  ... until the played kingdom's objective
                                  stands so
    until <s> exists <what>...    ... until `objects <what>...` lists
                                  something, e.g. a template and a kingdom
    until <s> gone <what>...      ... until it lists nothing
    until <s> still <what>...     ... until it lists something, none of it
                                  moving
    until <s> still camera        ... until the map's script isn't moving
                                  the view
    until <s> over                ... until the match is over
    expect <kingdom> won|lost     fails unless the kingdom, by name, has

Actions are limited to what a player could do and to reading the match:
verbs that change the match outright, give orders without the press a
player makes, or change how time passes are refused, since the file
couldn't then show the map can be played. Point at things by id or
template where they move or appear in play (`lookat` and `pointer` take
either), rather than at places. Waits look again every --poll real
seconds, so a run takes as long as the match does.
"""

import argparse
import os
import re
import shlex
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Console verbs an action may use: a player's presses, the camera, and
# reading the match. Everything else is refused.
ALLOWED = {
    "ui", "click", "drag", "slide", "hover", "pointer", "mouse", "press", "ask",
    "skipcutscene", "lookat", "camera", "zoom", "yaw", "pitch", "defaultangles",
    "screenshot", "echo",
    "outcome", "objectives", "heroes", "settlements", "triggers", "objects",
    "perf", "record", "save", "time",
}


class Failed(Exception):
    pass


class Console:
    """A connection to a game's console port."""

    def __init__(self, port):
        self.sock = socket.create_connection(("127.0.0.1", port))
        self.file = self.sock.makefile("rw", encoding="utf-8", newline="\n")

    def say(self, line):
        """Sends a line and returns its answer, failing on an error."""
        answer = self.ask(line)
        verb = line.split()[0].lower()
        if answer.startswith(f"{verb}: "):
            raise Failed(answer)
        return answer

    def ask(self, line):
        """Sends a line and returns its answer, whatever it is."""
        self.file.write(line + "\n")
        self.file.flush()
        lines = []
        for got in self.file:
            got = got.rstrip("\n")
            if not got:
                break
            lines.append(got)
        else:
            raise Failed(f"the game closed its console after {line!r}")
        return "\n".join(lines)


def ran(line):
    """How many times the trigger a line of `triggers` lists has run."""
    if m := re.search(r"ran (\d+) times", line):
        return int(m.group(1))
    return int("ran once" in line)


def runs(console, trigger):
    """How many times a trigger has run."""
    return ran(console.say(f"triggers {trigger}").splitlines()[0])


def objective(console, name):
    """Where an objective of the played kingdom stands, if it holds it."""
    for line in console.say("objectives").splitlines():
        if line.startswith(f"{name} "):
            return line.split()[1].rstrip(":")
    return None


def listed(console, what):
    """Whether `objects` lists anything of what's named."""
    return console.say("objects " + " ".join(what)) != "nothing on the map"


def still(console, what):
    """Whether what's named stands still: the view, or things `objects` lists."""
    if what == ["camera"]:
        return not console.say("lookat").endswith(", panning")
    lines = console.say("objects " + " ".join(what)).splitlines()
    return lines != ["nothing on the map"] and not any(l.endswith(", moving") for l in lines)


def over(console):
    return console.say("outcome").startswith("match over")


class Run:
    def __init__(self, path, args):
        self.path = path
        self.args = args
        self.game = "aa"
        self.map = None
        self.seed = "1"
        self.steps = []
        for number, line in enumerate(path.read_text().splitlines(), 1):
            line = line.split("#", 1)[0].strip()
            if not line:
                continue
            words = shlex.split(line)
            if words[0] == "game":
                self.game = words[1]
            elif words[0] == "map":
                self.map = words[1]
            elif words[0] == "seed":
                self.seed = words[1]
            else:
                self.check(number, words)
                self.steps.append((number, line, words))
        if not self.map:
            raise SystemExit(f"{path}: no map line")

    def check(self, number, words):
        verb = words[0].lower()
        if verb == "until":
            shapes = {
                "trigger": lambda w: len(w) in (4, 5) and all(x.isdigit() for x in w[3:]),
                "objective": lambda w: len(w) == 5
                and w[4] in ("active", "completed", "failed"),
                "exists": lambda w: len(w) > 3,
                "gone": lambda w: len(w) > 3,
                "still": lambda w: len(w) > 3,
                "over": lambda w: len(w) == 3,
            }
            ok = (len(words) >= 3 and is_number(words[1])
                  and words[2] in shapes and shapes[words[2]](words))
        elif verb == "wait":
            ok = len(words) == 2 and is_number(words[1])
        elif verb == "expect":
            ok = len(words) == 3 and words[2] in ("won", "lost")
        elif verb == "select":
            ok = len(words) == 1  # saying what's selected, not selecting
        else:
            ok = verb in ALLOWED
        if not ok:
            raise SystemExit(f"{self.path}:{number}: not a step a playthrough can take")

    def play(self):
        scratch = Path(tempfile.mkdtemp(prefix="play-"))
        port = free_port()
        data = self.args.data or os.environ.get(f"{self.game.upper()}_INSTALL")
        if not data:
            raise SystemExit(f"no game folder: give --data or set {self.game.upper()}_INSTALL")
        subprocess.run(
            ["cargo", "build", "--release", "--quiet", "-p", self.game], cwd=ROOT, check=True
        )
        log = open(scratch / "game.log", "w")
        game = subprocess.Popen(
            [ROOT / "target/release" / self.game, os.path.expanduser(data), self.map,
             "--headless", "--dev", "--console", str(port),
             "--options", scratch / "options.toml", "--seed", self.seed],
            cwd=ROOT, stdout=log, stderr=subprocess.STDOUT,
        )
        began = time.monotonic()
        console = None
        passed = False
        try:
            console = connect(port, game)
            self.clock(console)
            for number, line, words in self.steps:
                started, real = self.now, time.monotonic()
                try:
                    if words[0] == "until":
                        self.until(console, words)
                    elif words[0] == "expect":
                        self.expect(console, words)
                    elif words[0] == "wait":
                        self.wait(console, float(words[1]))
                    else:
                        answer = console.say(line)
                        if self.args.verbose and answer:
                            print(f"  {line}:\n    " + answer.replace("\n", "\n    "))
                except Failed as e:
                    shot = scratch / "failed.png"
                    try:
                        console.ask(f"screenshot {shot}")
                        seen = f"screenshot {shot}, "
                    except (Failed, OSError):
                        seen = ""
                    raise Failed(
                        f"{self.path}:{number}: {line}\n  {e}\n"
                        f"  at {self.now:.1f} game seconds; {seen}log {log.name}"
                    ) from None
                if words[0] == "until":
                    print(f"  {line}: after {self.now - started:.1f}s"
                          f" ({time.monotonic() - real:.1f}s real)")
            self.clock(console)
            print(f"{self.path}: passed, {self.now:.0f} game seconds in"
                  f" {time.monotonic() - began:.0f}s")
            if self.args.perf:
                print(console.say("perf"))
            passed = True
        finally:
            if console:
                try:
                    console.ask("quit")
                except (Failed, OSError):
                    pass
            try:
                game.wait(10)
            except subprocess.TimeoutExpired:
                game.kill()
            log.close()
            if passed:
                shutil.rmtree(scratch, ignore_errors=True)

    def clock(self, console):
        """Reads the game time, playing none."""
        self.now = float(console.say("time").removeprefix("at "))
        return self.now

    def wait(self, console, seconds):
        """Waits for the match to play `seconds` on."""
        self.until(console, [None, str(seconds), None], lambda: False, quiet=True)

    def until(self, console, words, met=None, quiet=False):
        limit = float(words[1])
        kind = words[2]
        if met:
            pass
        elif kind == "trigger":
            trigger, times = words[3], int(words[4]) if len(words) > 4 else 1
            met = lambda: runs(console, trigger) >= times
        elif kind == "objective":
            name, state = words[3], words[4]
            met = lambda: objective(console, name) == state
        elif kind == "exists":
            met = lambda: listed(console, words[3:])
        elif kind == "gone":
            met = lambda: not listed(console, words[3:])
        elif kind == "still":
            met = lambda: still(console, words[3:])
        else:
            met = lambda: over(console)
        until = self.clock(console) + limit
        moved = time.monotonic()
        while not met():
            if self.now >= until:
                if quiet:
                    return
                raise Failed(f"not within {limit:g} game seconds")
            time.sleep(self.args.poll)
            was = self.now
            if self.clock(console) > was:
                moved = time.monotonic()
            elif time.monotonic() - moved > 30:
                raise Failed(f"the match stopped moving at {self.now:.1f} game seconds")

    def expect(self, console, words):
        kingdom, wanted = words[1], words[2]
        outcome = console.say("outcome")
        if not re.search(rf'"{re.escape(kingdom)}" \(\d+\) {wanted}\b', outcome):
            raise Failed(outcome)


def is_number(word):
    try:
        float(word)
        return True
    except ValueError:
        return False


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def connect(port, game):
    """Connects once the game's console answers in a match."""
    deadline = time.monotonic() + 180
    while time.monotonic() < deadline:
        if game.poll() is not None:
            raise Failed(f"the game ended before the match began ({game.returncode})")
        try:
            console = Console(port)
        except OSError:
            time.sleep(0.2)
            continue
        while "only during a match" in console.ask("outcome"):
            if time.monotonic() > deadline or game.poll() is not None:
                raise Failed("the game never started the match")
            time.sleep(0.2)
        return console
    raise Failed("the game's console never answered")


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("files", nargs="+", type=Path)
    parser.add_argument("--data", help="the game's folder")
    parser.add_argument("--poll", type=float, default=0.1,
                        help="real seconds a wait lets go by before looking again")
    parser.add_argument("-v", "--verbose", action="store_true",
                        help="print what the console answers to each action")
    parser.add_argument("--perf", action="store_true", help="print the game's perf report")
    args = parser.parse_args()
    for run in [Run(path, args) for path in args.files]:
        try:
            run.play()
        except Failed as e:
            print(e, file=sys.stderr)
            sys.exit(1)


if __name__ == "__main__":
    main()
