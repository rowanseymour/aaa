#!/usr/bin/env python3
"""Plays a map with no window until its mission ends, doing what's asked of
it as a player would, then quits and says how it ended.

    tools/play.py MAP [--game aa|k2] [--data DIR] [--seed N]
                  [--hud modern|original] [--realtime] [--limit SECONDS]
    tools/play.py --load SAVE [...]

Requests come on stdin, a JSON object a line, naming one of Match's
requests and its arguments by name:

    {"request": "move", "things": [4097], "to": [140, 96]}

Each is answered on stdout by a line of {"answer": ...}, or {"error": ...}
if it couldn't be done. Once the mission ends, a last line of
{"ended": ...} says how, and it quits, as it does when stdin ends. It exits
0 only if the player won.

As a module, Match is the same requests as methods:

    with Match("tutorial01") as match:
        match.move([4097], [140, 96])

The game folder comes from --data, else AA_INSTALL (or K2_INSTALL for K2).
The match stays paused between requests, and plays on only while a request
waits on it, unless --realtime has it play on in real time throughout.
A match that ends with the player not winning leaves a screenshot, a save
and the game's log, which stderr names.
"""

import argparse
import json
import math
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Real seconds the game is given to answer a line before it's taken as hung.
ANSWER_WAIT = 180
# Game seconds a paused match is played on at a time while a request waits.
STEP = 0.5
# The least `advance` is asked for, which plays at least a tick.
MIN_STEP = 0.1
# Game seconds a request waits for the match to show it was done.
SHOWN_WITHIN = 5
# Game seconds `wait` allows for what it waits on unless told otherwise.
WAIT_LIMIT = 60
# Where beside a place to click, in metres, when something stands on it:
# the place itself, then a ring around it, then a wider one.
BESIDE = [(0, 0)] + [(round(r * math.cos(a * math.pi / 4), 1), round(r * math.sin(a * math.pi / 4), 1))
                     for r in (3, 6) for a in range(8)]
# How many lines of the game's log are shown when it ends unasked.
LOG_SHOWN = 20


class Failed(Exception):
    """A request that couldn't be done, saying why."""


class Closed(Failed):
    """The game's console is no use any more: closed, as it is when the game
    ends, or not answering."""


class Ended(Exception):
    """The mission is over: `how` says how it ended."""

    def __init__(self, how):
        super().__init__(how["outcome"])
        self.how = how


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
            raise Failed(answer.removeprefix(f"{verb}: "))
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


class Match:
    """A map being played, and the requests a player can make of it. A thing
    is named by id, such as 4097, or by template, for the player's first
    of it; a place is [x, y] in metres."""

    def __init__(self, map=None, game="aa", data=None, seed=1, load=None,
                 hud="modern", realtime=False, limit=None, poll=0.1):
        data = data or os.environ.get(f"{game.upper()}_INSTALL")
        if not data:
            raise Failed(f"no game folder: give data or set {game.upper()}_INSTALL")
        if (map is None) == (load is None):
            raise Failed("takes a map or a save to load, not both")
        self.realtime, self.limit, self.poll = realtime, limit, poll
        self.ended = None
        # Said since the last look, heard by the looks the requests take.
        self.said = []
        if subprocess.run(["cargo", "build", "--release", "--quiet", "-p", game],
                          cwd=ROOT, stdout=sys.stderr).returncode:
            raise Failed(f"couldn't build {game}")
        self.scratch = Path(tempfile.mkdtemp(prefix="play-"))
        # A save keeps its own map and chances.
        match = ["--load", Path(load).resolve()] if load else [map, "--seed", str(seed)]
        port = free_port()
        (self.scratch / "options.toml").write_text(f'hud = "{hud}"\n')
        self.log = open(self.scratch / "game.log", "w")
        self.game = subprocess.Popen(
            [ROOT / "target/release" / game, os.path.expanduser(data), *match,
             "--headless", "--dev", "--console", str(port),
             "--options", self.scratch / "options.toml"],
            cwd=ROOT, stdout=self.log, stderr=subprocess.STDOUT,
        )
        try:
            self.console = connect(port, self.game)
            if not realtime:
                self.console.say("gamepause 1")
            played = re.search(r'\*"[^"]*" \((\d+)\)', self.console.say("playerkingdom"))
            self.kingdom = played.group(1) if played else None
        except BaseException:
            self.close()
            raise

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def look(self):
        """What the player can see, as the game's `look` says it: the time,
        the camera, resources, objectives, what's been said since the last
        look, what's selected, the buttons, each a dict of its id and, if it
        can't do anything now, why it's dimmed, and the things the player
        knows of. Things are each a dict of what `look` says of them, and
        whether they're the player's."""
        seen = self._seen()
        seen["said"], self.said = self.said, []
        return seen

    def _seen(self):
        """What `look` says, keeping what's been said for the next look,
        since each `look` says it only once."""
        seen = {"time": None, "paused": False, "kingdom": self.kingdom, "camera": None,
                "resources": [],
                "objectives": [], "said": [], "selected": [], "buttons": [], "things": []}
        for line in self.console.say("look").splitlines():
            word, _, rest = line.partition(" ")
            if word == "time":
                at, _, paused = rest.partition(" ")
                seen["time"], seen["paused"] = float(at), paused == "paused"
            elif word == "camera":
                seen["camera"] = rest
            elif word == "objective":
                seen["objectives"].append(rest)
            elif word == "said":
                at, _, what = rest.partition(" ")
                self.said.append({"time": float(at), "said": what})
            elif word == "selected":
                seen["selected"] = [] if rest == "nothing" else rest.split()
            elif word == "button":
                id, dimmed = button(rest)
                seen["buttons"].append({"id": id, **({"dimmed": dimmed} if dimmed else {})})
            elif word in ("mine", "seen", "known"):
                seen["things"].append(described(word, rest))
            else:
                seen["resources"].append(line)
        return seen

    def select(self, things):
        """Selects things, clicking the first and shift-clicking the rest.
        Answers with the ids selected."""
        if not things:
            raise Failed("select what?")
        things = [str(t) for t in things]
        self._click_on("left", things[0])
        for other in things[1:]:
            self._click_on("shift-left", other)
        selected = self._seen()["selected"]
        if not selected:
            raise Failed(f"clicking {' '.join(things)} selected nothing")
        missed = [t for t in things if t.isdigit() and t not in selected]
        if missed:
            raise Failed(f"{' '.join(missed)} not selected; selected {' '.join(selected)}")
        return selected

    def move(self, things, to):
        """Selects things and right-clicks a place or thing. Answers once
        they're moving."""
        selected = self.select(things)
        self._click_on("right", to)
        self._until_moving(selected)
        return selected

    def attack(self, things, target):
        """Selects things, presses Attack and clicks a place or thing.
        Answers once they're moving."""
        return self.order("kill", things, target)

    def order(self, action, things, target=None):
        """Selects things and presses the action button of an order, by its
        command, such as "guard", then clicks a place or thing if it takes
        one. Answers with the ids selected once the order shows: given a
        target, once they're moving; without one, once they've stopped or
        started or gone, or the action buttons have changed."""
        selected = self.select(things)
        button = f"action.{slug(action)}"
        self._back_out(button)
        before = self._showing(selected)
        self._press(button)
        if target is None:
            self._play_on(SHOWN_WITHIN, lambda: self._showing(selected) != before,
                          f"nothing showed of {button} on {' '.join(selected)}")
        else:
            self._click_on("left", target)
            self._until_moving(selected)
        return selected

    def recruit(self, template, building, at=None):
        """Has a building recruit a template, as its menu offers it, or
        deliver one to a place or thing, failing if the money's short.
        Answers once it's paid for, as the money shows, without waiting for
        it to come out: a later look says so, with its id."""
        self.select([building])
        menu = "recruit-location" if at is not None else "recruit"
        before = self._money()
        after = self._choose(f"action.{menu}", slug(template))
        if at is not None:
            self._click_on("left", at)
        # Past halfway to what the hovered entry said it would leave, so
        # neither income nor upkeep is taken for paying.
        paid = (before + after) / 2 if after is not None else before
        self._play_on(SHOWN_WITHIN, lambda: self._money() < paid,
                      f"{template} wasn't paid for")

    def build(self, template, builder, at):
        """Has a builder put up a template at a place [x, y]. Answers once
        the order shows: with the site's id once it's laid, or with none
        while the builder goes there to lay it."""
        selected = self.select([builder])
        before = self._mine(template)
        self._choose("action.construct", slug(template))
        self._click_on("left", at)
        laid = set()

        def shown():
            laid.update(self._mine(template) - before)
            return bool(laid) or self._moving(selected)
        self._play_on(SHOWN_WITHIN, shown, f"{builder} didn't take up building {template}")
        return min(laid, key=int) if laid else None

    def research(self, technology, building):
        """Has a building research a technology, as its menu offers it."""
        self.select([building])
        self._choose("action.research", slug(technology))

    def click(self, at, button="left", held=None):
        """Clicks the map at a place or thing with a mouse button, "left" or
        "right", with keys held, such as "shift" or "ctrl"."""
        chord = f"{held}-{button}" if held else button
        self._click_on(chord, at)

    def press(self, button, mouse="left"):
        """Presses a button on screen, by the id look lists it by, failing
        if it isn't there or is dimmed."""
        self._press(button, mouse=mouse)

    def key(self, chord):
        """Presses a key as a hotkey file writes it, such as "esc" or "ctrl-s"."""
        self.console.say(f"press {chord}")

    def wait(self, seconds=None, until=None, limit=WAIT_LIMIT):
        """Plays on for seconds of game time, or until what's named comes
        about, within limit game seconds: "end", "objective <name>
        active|completed|failed", "exists <thing>", "gone <thing>" or "still
        <thing>". Answers with the game time."""
        if (seconds is None) == (until is None):
            raise Failed("wait takes seconds or until")
        if seconds is not None:
            self._play_on(float(seconds), lambda: False, None)
        else:
            self._play_on(float(limit), self._awaited(until),
                          f"not {until} within {limit:g} game seconds")
        return self.now()

    def now(self):
        """The game time, in seconds."""
        return float(self.console.say("time").removeprefix("at "))

    def check(self):
        """Raises Ended once the mission is over."""
        if self.ended:
            raise Ended(self.ended)
        outcome = self.console.say("outcome")
        over = outcome.startswith("match over")
        at = self.now() if over or self.limit else None
        if not over and not (self.limit and at >= self.limit):
            return
        won = over and bool(self.kingdom) and f"({self.kingdom}) won" in outcome
        self._end(outcome if over else f"out of time: {outcome}", at, won)

    def _end(self, outcome, at, won=False):
        """Ends the mission, saying how."""
        self.ended = {"outcome": outcome, "won": won, "time": at}
        raise Ended(self.ended)

    def close(self):
        """Quits the game, leaving what to look into a match not won with."""
        console = getattr(self, "console", None)
        won = bool(self.ended and self.ended["won"])
        left = []
        if console:
            for verb, name in () if won else (("screenshot", "ended.png"), ("save", "ended.RSG")):
                path = self.scratch / name
                try:
                    if not console.ask(f"{verb} {path}").startswith(f"{verb}: "):
                        left.append(f"{verb} {path}")
                except Failed:
                    break
            try:
                console.ask("quit")
            except Failed:
                pass
        try:
            status = self.game.wait(10)
        except subprocess.TimeoutExpired:
            self.game.kill()
            status = self.game.wait()
        self.log.close()
        if won:
            shutil.rmtree(self.scratch, ignore_errors=True)
            return
        if status:
            # Without the console's own lines, which asking fills it with.
            logged = Path(self.log.name).read_text(errors="replace").splitlines()
            ended = [l for l in logged if " console: " not in l][-LOG_SHOWN:]
            left.append(f"the game ended with status {status}; its log ends:\n  "
                        + "\n  ".join(ended))
        left.append(f"log {self.log.name}")
        print("\n".join(left), file=sys.stderr)

    def _play_on(self, limit, met, failing):
        """Plays the match on until met() holds, failing after limit game
        seconds with `failing`, or answering then if that's None. Raises
        Ended once the mission is over or a unit is stuck."""
        until = self.now() + limit
        moved = time.monotonic()
        while True:
            self.check()
            if met():
                return
            now = self.now()
            if now >= until - 1e-3:
                if failing:
                    raise Failed(failing)
                return
            stopped = Failed(f"the match stopped moving at {now:.1f} game seconds")
            if self.realtime:
                time.sleep(self.poll)
                if self.now() > now:
                    moved = time.monotonic()
                elif time.monotonic() - moved > 30:
                    raise stopped
            else:
                # At least a tick's worth, as advance plays none for less.
                step = max(MIN_STEP, min(STEP, until - now))
                if float(self.console.say(f"advance {step:.3f}").removeprefix("at ")) <= now:
                    raise stopped
            stuck = self.console.say("stuck")
            if stuck != "nothing stuck":
                self._end(f"stuck:\n{stuck}", self.now())

    def _click_on(self, chord, at):
        """Clicks a thing or place on the map, as a person would: a place
        where nothing stands, beside it if something does; a thing once
        whatever's in the way has moved off it, waiting a little. A thing
        must be one the player knows of, as the console would find one
        the fog hides too."""
        if isinstance(at, (list, tuple)):
            x, y = at
            for dx, dy in BESIDE:
                try:
                    return self.console.say(f"mouse {chord} {thing([x + dx, y + dy])}")
                except Failed as e:
                    if "isn't clear" not in str(e):
                        raise
                    blocked = e
            raise blocked
        if not self._things(at):
            raise Failed(f"the player knows of no {at}; a template names only the player's")
        blocked = None

        def clicked():
            nonlocal blocked
            try:
                self.console.say(f"mouse {chord} {thing(at)}")
                return True
            except Failed as e:
                if "under the cursor" not in str(e):
                    raise
                blocked = e
                return False

        if not clicked():
            self._play_on(SHOWN_WITHIN, clicked, blocked)

    def _buttons(self):
        """The buttons on screen, by id, each with why it's dimmed or None."""
        return dict(button(line) for line in self.console.say("ui").splitlines()
                    if not line.startswith("#"))

    def _press(self, button, afford=False, mouse="left"):
        """Presses a button that's there and not dimmed, failing with why if
        it isn't. One that buys something is hovered first, as a player
        would, to see what it costs, failing if the money's short; answers
        with the money it said would be left."""
        buttons = self._buttons()
        if button not in buttons:
            raise Failed(f"no {button} to press; there's {', '.join(buttons) or 'nothing'}")
        if afford:
            self.console.say(f"hover {button}")
            after = self._after()
            self.console.say("hover")
            if after is not None and after < 0:
                raise Failed(f"{button} costs {-after:.0f} more money than there is")
        else:
            after = None
        why = buttons.get(button)
        if why:
            raise Failed(f"{button} is dimmed: {why}")
        self.console.say(f"mouse {mouse} ui {button}")
        return after

    def _choose(self, menu, entry):
        """Presses an entry of a menu, opening the menu first unless it's
        open already, and answers as pressing it did."""
        buttons = self._buttons()
        offered = [b.removeprefix(f"{menu}.") for b in buttons if b.startswith(f"{menu}.")]
        if offered and entry not in offered:
            raise Failed(f"{menu} offers no {entry}; it offers {', '.join(offered)}")
        if not offered:
            self._back_out(menu)
            self._press(menu)
        return self._press(f"{menu}.{entry}", afford=True)

    def _back_out(self, button):
        """Backs out of a menu left open, as a player would, when the button
        wanted isn't on the page shown."""
        buttons = self._buttons()
        if button not in buttons and "action.cancel" in buttons:
            self.console.say("mouse left ui action.cancel")

    def _after(self):
        """The money that what the hovered button buys would leave, if it
        buys something."""
        for line in self.console.say("resources").splitlines():
            if line.startswith("after money "):
                return float(line.split()[2])
        return None

    def _money(self):
        """The money the player has, as the screen shows it."""
        return next(float(l.split()[1]) for l in self._seen()["resources"]
                    if l.startswith("money ") and not l.endswith(" a minute"))

    def _things(self, named):
        """What the player knows of that a word names, as `look` says it:
        by id, that thing; by template, the player's."""
        named, things = str(named), self._seen()["things"]
        if named.isdigit():
            return [t for t in things if t["id"] == named]
        return [t for t in things if t["mine"] and t["template"].lower() == named.lower()]

    def _mine(self, template):
        """The ids of the player's things of a template."""
        return {t["id"] for t in self._things(template)}

    def _showing(self, ids):
        """What the screen shows that an order could change: whether each
        thing is there and moving, and the action buttons, which a dialog
        it opens would cover."""
        seen = self._seen()
        things = {t["id"]: t["moving"] for t in seen["things"] if t["id"] in ids}
        return things, [b["id"] for b in seen["buttons"] if b["id"].startswith("action.")]

    def _moving(self, ids):
        return any(t["moving"] for t in self._seen()["things"] if t["id"] in ids)

    def _until_moving(self, ids):
        self._play_on(SHOWN_WITHIN, lambda: self._moving(ids), f"{' '.join(ids)} didn't move")

    def _awaited(self, until):
        """What tells whether what `until` names has come about."""
        words = until.split()
        kind, what = words[0], words[1:]
        if kind == "end" and not what:
            return lambda: False  # check() ends the wait
        if kind == "objective" and len(what) == 2:
            name, state = what
            return lambda: any(o.startswith(f"{name} {state}")
                               for o in self.console.say("objectives").splitlines())
        if kind in ("exists", "gone", "still") and len(what) == 1:
            def come():
                found = self._things(what[0])
                if kind == "still":
                    return bool(found) and not any(t["moving"] for t in found)
                return bool(found) == (kind == "exists")
            return come
        raise Failed(f"can't wait until {until!r}")


def button(line):
    """A button's id, and why it's dimmed or None, from a line `ui` lists."""
    id, _, note = line.partition("  # ")
    return id, note.removeprefix("dimmed: ") if note.startswith("dimmed: ") else None


def thing(at):
    """A thing or place as the console takes it."""
    if isinstance(at, (list, tuple)) and len(at) == 2:
        return f"map {at[0]} {at[1]}"
    if isinstance(at, int) or (isinstance(at, str) and at and " " not in at):
        return f"object {at}"
    raise Failed(f"not a thing or place: {at!r}")


THING = re.compile(r"(\w+) (\S+) (\d+) of kingdom (\d+) at (\S+) (\S+)(?:, (.*))?")


def described(section, said):
    """A thing as a dict, from what `look` says of it after its section:
    its kind, template, id, kingdom and place, then what else it says,
    such as its health, whether it's moving and how its side stands."""
    kind, template, id, kingdom, x, y, more = THING.fullmatch(said).groups()
    thing = {"section": section, "mine": section == "mine", "kind": kind,
             "template": template, "id": id, "kingdom": kingdom, "x": float(x), "y": float(y),
             "moving": False}
    for part in (more or "").split(", "):
        if part == "moving":
            thing["moving"] = True
        elif part in ("ally", "enemy", "neutral"):
            thing["relation"] = part
        elif part.startswith("health "):
            thing["health"] = float(part.removeprefix("health ").rstrip("%"))
        elif part.endswith(" units"):
            thing["units"] = int(part.removesuffix(" units"))
        elif part.startswith("last seen "):
            thing["last_seen"] = float(part.removeprefix("last seen "))
    return thing


def slug(name):
    """A part of a button's id from a name in the data, as the game makes
    it: lower case, with - for whatever isn't a letter or a digit."""
    return "-".join(re.split(r"[^0-9a-z]+", str(name).lower())).strip("-")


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


# The requests stdin can make: Match's, by name.
REQUESTS = {"look", "select", "move", "attack", "order", "recruit", "build", "research",
            "click", "press", "key", "wait"}


def serve(match, lines, out):
    """Answers requests, a JSON object a line, until the mission ends or
    they do."""
    for line in lines:
        if not line.strip():
            continue
        try:
            asked = json.loads(line)
            name = asked.pop("request", None)
            if name not in REQUESTS:
                raise Failed(f"no request {name!r}; there are {', '.join(sorted(REQUESTS))}")
            match.check()
            answer = {"answer": getattr(match, name)(**asked)}
        except Ended as e:
            answer = {"ended": e.how}
        except Closed as e:
            # Nothing more can be asked of a game that's gone.
            match.ended = {"outcome": str(e), "won": False, "time": None}
            answer = {"ended": match.ended}
        except (Failed, TypeError, ValueError, AttributeError) as e:
            answer = {"error": str(e)}
        print(json.dumps(answer), file=out, flush=True)
        if "ended" in answer:
            return


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("map", nargs="?")
    parser.add_argument("--game", default="aa", choices=["aa", "k2"])
    parser.add_argument("--data", help="the game's folder")
    parser.add_argument("--seed", type=int, default=1,
                        help="what the match's chances are drawn from")
    parser.add_argument("--load", type=Path, metavar="SAVE",
                        help="carry on a saved game rather than starting a map")
    parser.add_argument("--hud", default="modern", choices=["modern", "original"],
                        help="the interface to play with")
    parser.add_argument("--realtime", action="store_true",
                        help="play on in real time, rather than only while a request waits")
    parser.add_argument("--limit", type=float, metavar="SECONDS",
                        help="end the mission after this much game time")
    args = parser.parse_args()
    try:
        match = Match(args.map, game=args.game, data=args.data, seed=args.seed,
                      load=args.load, hud=args.hud, realtime=args.realtime,
                      limit=args.limit)
    except Failed as e:
        sys.exit(f"play.py: {e}")
    with match:
        serve(match, sys.stdin, sys.stdout)
    sys.exit(0 if match.ended and match.ended["won"] else 1)


if __name__ == "__main__":
    main()
