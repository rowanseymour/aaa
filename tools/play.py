#!/usr/bin/env python3
"""Plays a map through from a playthrough file, pressing what a player
presses, and says whether it came out as the file expects.

    tools/play.py [--data DIR] [--poll SECONDS] [--perf] [-v]
                  [--repeat N] [--load SAVE --from LINE] FILE...

The game folder comes from --data, else AA_INSTALL (or K2_INSTALL for K2).
Each file runs in a game of its own, started with no window and played in
real time, as a player plays it. Exits non-zero at the first step that
fails, or once a unit is stuck, leaving a screenshot and a save of the
moment, saves from a little earlier and the game's log, and saying how to
play the failed step again from each save.

A playthrough file is lines of these, with # starting a comment:

    game aa                       which program plays it (default aa)
    map tutorial01                the map to play, before any other step
    seed <n>                      what the match's chances are drawn from
                                  (default 1)
    <console line>                an action, sent to the console as is
    wait <s>                      waits until s more game seconds have gone
    wait <what> [within <s>]      waits until what's named comes about, and
                                  fails if it hasn't within s game seconds
                                  (default 30), what being one of:
      trigger @<id> [times <n>]   the trigger has run, or run n times
      objective <name> active|completed|failed
                                  the played kingdom's objective stands so
      exists <what>...            `objects <what>...` lists something, e.g.
                                  a template and a kingdom
      gone <what>...              it lists nothing
      still <what>...             it lists something, none of it moving
      still camera                the map's script isn't moving the view
      money <n>                   the played kingdom has n money
      experience <n>              ... or n experience, for special operations
      end                         the match is over
      end winner|loser <kingdom>  ... and the kingdom, by name, won or lost,
                                  failing at once if it's come out the
                                  other way

Actions are limited to what a player could do and to reading the match:
verbs that change the match outright, give orders without the press a
player makes, or change how time passes are refused, since the file
couldn't then show the map can be played. A click on a button that buys
something waits first, as a player hovering it would, until the money's
there. Point at things by id or template where they move or appear in
play (`mouse`, `lookat` and `pointer` take either), rather than at places. Waits
look again every --poll real seconds, so a run takes as long as the match
does.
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
    "outcome", "objectives", "resources", "heroes", "settlements", "triggers", "objects",
    "perf", "record", "save", "time", "trace", "stuck",
}

# Game seconds between the saves kept from earlier in a run, and how many
# are kept: the lead-up to a failure, to play again from.
EARLIER_EVERY = 30
EARLIER_KEPT = 2

# How many lines of the game's log are shown when it ends mid-run.
LOG_SHOWN = 20

# Real seconds the game is given to answer a line before it's taken as hung.
ANSWER_WAIT = 180
# How long a click on a button that buys something waits for the money,
# in game seconds.
BUY_WAIT = 600
# Game seconds a wait on something allows unless it says `within`.
DEFAULT_LIMIT = 30


class Failed(Exception):
    pass


class Closed(Failed):
    """The game's console is no use any more: closed, as it is when the game
    ends, or not answering."""


class Console:
    """A connection to a game's console port."""

    def __init__(self, port):
        self.sock = socket.create_connection(("127.0.0.1", port))
        self.sock.settimeout(ANSWER_WAIT)
        self.file = self.sock.makefile("r", encoding="utf-8", newline="\n")

    def say(self, line):
        """Sends a line and returns its answer, failing on an error."""
        answer = self.ask(line)
        verb = line.split()[0].lower()
        if answer.startswith(f"{verb}: "):
            raise Failed(answer)
        return answer

    def ask(self, line):
        """Sends a line and returns its answer, whatever it is."""
        lines = []
        try:
            self.sock.sendall((line + "\n").encode())
            for got in self.file:
                got = got.rstrip("\n")
                if not got:
                    return "\n".join(lines)
                lines.append(got)
        except TimeoutError:
            raise Closed(f"the game didn't answer {line!r} in {ANSWER_WAIT}s") from None
        except OSError:
            pass
        raise Closed(f"the game closed its console after {line!r}")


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


def affordable(console):
    """Whether what the hovered button buys leaves money; None if it buys
    nothing."""
    for line in console.say("resources").splitlines():
        if line.startswith("after money "):
            return float(line.split()[2]) >= 0
    return None


def resource(console, name):
    """How much money or experience the played kingdom has."""
    for line in console.say("resources").splitlines():
        if line.startswith(f"{name} "):
            return float(line.split()[1])
    return 0.0


def ended(console, side=None, kingdom=None):
    """Whether the match is over, with the kingdom, by name, its winner
    or loser as `side` says; failing once it's come out the other way."""
    outcome = console.say("outcome")
    if side:
        wanted = {"winner": "won", "loser": "lost"}[side]
        found = re.search(rf'"{re.escape(kingdom)}" \(@\d+\) (\w+)', outcome)
        if not found:
            raise Failed(f"no kingdom {kingdom!r}: {outcome}")
        if found.group(1) not in ("playing", wanted):
            raise Failed(outcome)
    return outcome.startswith("match over")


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
                if number >= args.start:
                    self.steps.append((number, line, words))
        if not self.map:
            raise SystemExit(f"{path}: no map line")

    def check(self, number, words):
        verb = words[0].lower()
        if verb == "until":
            raise SystemExit(f"{self.path}:{number}: `until <s> <what>` is now"
                             " `wait <what> within <s>`")
        if verb == "wait":
            ok = len(words) == 2 and is_number(words[1]) or awaited(words) is not None
        elif verb == "expect":
            raise SystemExit(f"{self.path}:{number}: `expect <kingdom> won|lost` is now"
                             " `wait end winner|loser <kingdom>`")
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
        self.scratch, self.earlier, self.saved_at = scratch, [], None
        # A save keeps its own map and chances.
        match = (["--load", self.args.load.resolve()] if self.args.load
                 else [self.map, "--seed", self.seed])
        log = open(scratch / "game.log", "w")
        game = subprocess.Popen(
            [ROOT / "target/release" / self.game, os.path.expanduser(data), *match,
             "--headless", "--dev", "--console", str(port),
             "--options", scratch / "options.toml"],
            cwd=ROOT, stdout=log, stderr=subprocess.STDOUT,
        )
        began = time.monotonic()
        console = None
        passed = False
        try:
            console = connect(port, game)
            self.clock(console)
            for number, line, words in self.steps:
                self.number = number
                started, real = self.now, time.monotonic()
                try:
                    self.keep_earlier(console)
                    if words[0] == "wait" and is_number(words[1]):
                        self.wait(console, float(words[1]))
                    elif words[0] == "wait":
                        self.until(console, *awaited(words))
                    elif words[0] == "click" and len(words) == 2:
                        buys = self.afford(console, words[1])
                        before = resource(console, "money")
                        answer = console.say(line)
                        console.ask("hover")
                        # Spent at the next step, so the next buy doesn't
                        # count this one's money.
                        if buys:
                            self.until(console, None, [], 5, quiet=True,
                                       met=lambda: resource(console, "money") < before)
                    else:
                        answer = console.say(line)
                        if self.args.verbose and answer:
                            print(f"  {line}:\n    " + answer.replace("\n", "\n    "))
                except Failed as e:
                    raise Failed(
                        f"{self.path}:{number}: {line}\n  {e}\n"
                        f"  at {self.now:.1f} game seconds\n"
                        + self.left(console, game, log)
                    ) from None
                if words[0] == "wait" and not is_number(words[1]):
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

    def keep_earlier(self, console):
        """Saves the match if the last save kept is old enough, dropping the
        oldest kept beyond those the lead-up to a failure needs."""
        now = self.clock(console)
        if self.saved_at is not None and now - self.saved_at < EARLIER_EVERY:
            return
        self.saved_at = now
        save = self.scratch / f"line-{self.number}-at-{self.now:.0f}s.RSG"
        # A match that can't be saved plays on without.
        if console.ask(f"save {save}").startswith("save: "):
            return
        self.earlier.append((self.number, save))
        for _, old in self.earlier[:-EARLIER_KEPT]:
            old.unlink(missing_ok=True)
        del self.earlier[:-EARLIER_KEPT]

    def left(self, console, game, log):
        """What a failed run leaves to look into it with, a line each: of a
        game still running, a screenshot and a save of the moment."""
        lines = []
        again = lambda number, save: (
            f"{save}\n      to play on from it:"
            f" tools/play.py {self.path} --load {save} --from {number}")
        try:
            shot, save = self.scratch / "failed.png", self.scratch / "failed.RSG"
            if not console.ask(f"screenshot {shot}").startswith("screenshot: "):
                lines.append(f"screenshot {shot}")
            if not console.ask(f"save {save}").startswith("save: "):
                lines.append("save " + again(self.number, save))
        except Failed:
            try:
                status = f"ended with status {game.wait(10)}"
            except subprocess.TimeoutExpired:
                status = "is still running"
            log.flush()
            # Without the console's own lines, which this script's asking fills it with.
            logged = Path(log.name).read_text(errors="replace").splitlines()
            ended = [l for l in logged if " console: " not in l][-LOG_SHOWN:]
            lines.append(f"the game {status}; its log ends:\n      " + "\n      ".join(ended))
        lines += [f"earlier save {again(number, save)}" for number, save in self.earlier]
        lines.append(f"log {log.name}")
        return "\n".join("  " + l for l in lines)

    def clock(self, console):
        """Reads the game time, playing none."""
        self.now = float(console.say("time").removeprefix("at "))
        return self.now

    def wait(self, console, seconds):
        """Waits for the match to play `seconds` on."""
        self.until(console, None, [], seconds, lambda: False, quiet=True)

    def until(self, console, kind, what, limit, met=None, quiet=False):
        """Waits until what `awaited` read comes about."""
        if met:
            pass
        elif kind == "trigger":
            trigger, times = what
            met = lambda: runs(console, trigger) >= times
        elif kind == "objective":
            name, state = what
            met = lambda: objective(console, name) == state
        elif kind in ("money", "experience"):
            met = lambda: resource(console, kind) >= float(what[0])
        elif kind == "exists":
            met = lambda: listed(console, what)
        elif kind == "gone":
            met = lambda: not listed(console, what)
        elif kind == "still":
            met = lambda: still(console, what)
        else:
            met = lambda: ended(console, *what)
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
            stuck = console.say("stuck")
            if stuck != "nothing stuck":
                raise Failed("stuck:\n    " + stuck.replace("\n", "\n    "))
            self.keep_earlier(console)

    def afford(self, console, button):
        """Waits, as a player would, until what the button buys is
        affordable: hovering it, until the preview of what it leaves
        isn't short. Says whether it buys anything."""
        if console.ask(f"hover {button}").startswith("hover: "):
            return False
        self.until(console, None, [], BUY_WAIT, met=lambda: affordable(console) is not False)
        return affordable(console) is not None


def awaited(words):
    """What a `wait` line waits on, as (kind, what, limit), or None if it
    isn't one that waits on something."""
    words = list(words[1:])
    limit = DEFAULT_LIMIT
    if len(words) > 2 and words[-2] == "within" and is_number(words[-1]):
        limit = float(words[-1])
        del words[-2:]
    if not words:
        return None
    kind, what = words[0], words[1:]
    if kind == "trigger":
        times = 1
        if len(what) == 3 and what[1] == "times" and what[2].isdigit():
            times = int(what[2])
            del what[1:]
        ok = len(what) == 1 and re.fullmatch(r"@\d+", what[0]) is not None
        what = [what[0] if what else "", times]
    elif kind == "objective":
        ok = len(what) == 2 and what[1] in ("active", "completed", "failed")
    elif kind in ("exists", "gone", "still"):
        ok = bool(what) and "within" not in what
    elif kind in ("money", "experience"):
        ok = len(what) == 1 and is_number(what[0])
    elif kind == "end":
        ok = not what or len(what) == 2 and what[0] in ("winner", "loser")
    else:
        ok = False
    return (kind, what, limit) if ok else None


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
    parser.add_argument("--repeat", type=int, default=1, metavar="N",
                        help="play each file N times, stopping at the first run that fails")
    parser.add_argument("--load", type=Path, metavar="SAVE",
                        help="carry on a saved game rather than starting the map")
    parser.add_argument("--from", type=int, default=1, dest="start", metavar="LINE",
                        help="skip the steps before this line of the file, as a save"
                             " made there has played them")
    args = parser.parse_args()
    if args.load and len(args.files) != 1:
        parser.error("--load takes one file")
    if args.start != 1 and not args.load:
        parser.error("--from needs the --load its line was saved at")
    for run in [Run(path, args) for path in args.files]:
        for n in range(args.repeat):
            if args.repeat > 1:
                print(f"{run.path}: run {n + 1} of {args.repeat}")
            try:
                run.play()
            except Failed as e:
                print(e, file=sys.stderr)
                sys.exit(1)


if __name__ == "__main__":
    main()
