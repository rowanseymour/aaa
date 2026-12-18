"""A playtest run: the tools a model plays a map with, which are
tools/play.py's requests, plus report for findings, and what the run leaves:
a log of every call and a report of how it went and what was found."""

import json
import shutil
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(HERE.parent))

import play  # noqa: E402

RUNS = ROOT / "target" / "playtest"
NOTES = HERE / "notes"
# What a run allows unless told otherwise: game seconds, and tool calls.
GAME_TIME = 3600
TURNS = 400
# Requests that only read the screen, whose replies the log leaves out of
# what a call sent, since they're large and the call's own look has them.
READS = {"look", "ui", "outcome"}
# How much of a request's answer report.md quotes.
ANSWER_SHOWN = 200

THING = {"anyOf": [{"type": "integer"}, {"type": "string"}],
         "description": "a thing by its id, or one of yours by its template"}
PLACE = {"anyOf": [THING, {"type": "array", "items": {"type": "number"},
                           "minItems": 2, "maxItems": 2}],
         "description": "a thing, or a place as [x, y] in metres"}
THINGS = {"type": "array", "items": THING, "minItems": 1}
WHY = {"type": "string", "description": "what you mean this to do, for the run's log"}


def tool(description, required=(), **properties):
    """A tool's description and the JSON schema of what it takes."""
    properties = {**properties, "why": WHY}
    return {"description": description,
            "inputSchema": {"type": "object", "properties": properties,
                            "required": list(required), "additionalProperties": False}}


TOOLS = {
    "start": tool(
        "Starts a map, paused, with no cheats, and answers with the notes on how the game is "
        "played and the first look. One match at a time.",
        ["map"],
        map={"type": "string", "description": "the map, such as tutorial01"},
        game={"type": "string", "enum": ["aa", "k2"], "default": "aa"},
        hud={"type": "string", "enum": ["modern", "original"], "default": "modern",
             "description": "the interface: this project's own, or the original's"},
        seed={"type": "integer", "default": 1},
        limit={"type": "number", "default": GAME_TIME,
               "description": "game seconds before the run ends unwon"},
        turns={"type": "integer", "default": TURNS,
               "description": "tool calls before the run ends unwon"},
    ),
    "look": tool(
        "What the player can see. After the first, things that haven't changed since the last "
        "look are left out, and those no longer seen are listed in gone; full gives them all.",
        full={"type": "boolean", "default": False},
    ),
    "select": tool("Clicks the first thing and shift-clicks the rest.", ["things"],
                   things=THINGS),
    "move": tool("Selects things and right-clicks a place or thing.", ["things", "to"],
                 things=THINGS, to=PLACE),
    "attack": tool("Selects things, presses Attack and clicks a place or thing.",
                   ["things", "target"], things=THINGS, target=PLACE),
    "order": tool(
        "Selects things and presses an order's action button by its command, such as guard "
        "(the button action.guard), then clicks a target if given.",
        ["action", "things"], action={"type": "string"}, things=THINGS, target=PLACE),
    "recruit": tool(
        "Has a building recruit a template from its Deploy menu, or deliver one to a place "
        "(Deploy to Location). Answers once it's paid for; a later look shows it out.",
        ["template", "building"], template={"type": "string"}, building=THING, at=PLACE),
    "build": tool("Has a builder put up a template at a place.",
                  ["template", "builder", "at"], template={"type": "string"},
                  builder=THING, at=PLACE),
    "research": tool("Has a building research a technology from its Research menu.",
                     ["technology", "building"], technology={"type": "string"},
                     building=THING),
    "hover": tool(
        "Holds the pointer over one of the action grid's buttons (action.*), by its id, and "
        "answers with its tooltip: its name, what it costs and what it's for. Other buttons' "
        "tooltips aren't read, so they answer null.", ["button"], button={"type": "string"}),
    "press": tool("Presses a button on screen by its id, as look lists it.", ["button"],
                  button={"type": "string"},
                  mouse={"type": "string", "enum": ["left", "right"], "default": "left"}),
    "click": tool("Clicks the map at a place or thing.", ["at"], at=PLACE,
                  button={"type": "string", "enum": ["left", "right"], "default": "left"},
                  held={"type": "string", "enum": ["shift", "ctrl", "alt"]}),
    "key": tool("Presses a key as a hotkey file writes it, such as esc or ctrl-s.", ["chord"],
                chord={"type": "string"}),
    "wait": tool(
        "Plays the match on, which is paused otherwise, for game seconds or until what's named "
        "comes about: \"end\", \"objective NAME active|completed|failed\", \"exists THING\", "
        "\"gone THING\" or \"still THING\", within limit game seconds. Answers with a look.",
        seconds={"type": "number"}, until={"type": "string"},
        limit={"type": "number", "default": play.WAIT_LIMIT}),
    "report": tool(
        "Writes down a finding, as a playtester would tell it: a press refused for no reason "
        "the screen gave, an order not followed, a mission waiting on something it never said. "
        "It goes into the run's report with this moment's look and requests; it doesn't end "
        "the run.", ["finding"], finding={"type": "string"}),
    "end": tool("Gives the run up, ending the match, and answers with the run's report."),
}


def rounded(value):
    """A reply with its numbers to a tenth, for reading and comparing."""
    if isinstance(value, float):
        return round(value, 1)
    if isinstance(value, list):
        return [rounded(v) for v in value]
    if isinstance(value, dict):
        return {k: rounded(v) for k, v in value.items()}
    return value


def shown(seen):
    """A look as the model's given it: rounded, without what play.py adds
    for its own use."""
    seen = rounded(seen)
    # A button that's neither dimmed nor chosen is its id alone.
    seen["buttons"] = [b["id"] if b.keys() == {"id"} else b for b in seen.get("buttons", [])]
    for thing in seen["things"]:
        for key in ("mine", "x", "y"):
            thing.pop(key, None)
    return seen


def changes(seen, before):
    """A look with only the things that differ from those of the look
    before, by id, and the ids of those it no longer lists."""
    now = {t["id"]: t for t in seen["things"]}
    changed = [t for id, t in now.items() if before.get(id) != t]
    gone = sorted(set(before) - set(now))
    return {**seen, "things": changed, "gone": gone, "unchanged": len(now) - len(changed)}


class Run:
    """One playtest at a time: the match it plays, and what it leaves."""

    def __init__(self, runs=RUNS, opener=play.Match):
        self.runs, self.opener = Path(runs), opener
        self.match = None
        self.dir = None
        self.ended = None

    def call(self, name, args):
        """Calls a tool by name, answering with what it found, logged."""
        if name not in TOOLS:
            raise play.Failed(f"no tool {name!r}")
        args = dict(args or {})
        why = args.pop("why", None)
        if name == "start":
            return self.start(**args)
        if not self.match:
            raise play.Failed("no match: start one")
        if self.ended:
            raise play.Failed("the match is over: start another")
        self.turn += 1
        entry = {"turn": self.turn, "tool": name, "args": args}
        if why:
            entry["why"] = why
        self.sent = []
        try:
            if self.turn > self.turns:
                return self._finish({"outcome": f"out of turns: {self.turns}", "won": False,
                              "time": self.match.now()})
            answer = getattr(self, f"_{name}", None)
            answer = answer(**args) if answer else getattr(self.match, name)(**args)
            entry["answer"] = answer
            return answer
        except play.Ended as e:
            entry["ended"] = e.how
            return self._finish(e.how)
        except play.Closed as e:
            return self._finish({"outcome": str(e), "won": False, "time": None})
        except play.Failed as e:
            entry["error"] = str(e)
            if e.refused:
                entry["refused"] = e.refused
            raise
        finally:
            entry["sent"], self.sent = self.sent, []
            if not self.ended:
                try:
                    entry["time"] = self.match.now()
                    entry["record"] = self.match.record()
                except play.Failed:
                    pass
            self._log(entry)
            if name != "look":
                self.since_look.append(entry)
            if self.ended:
                self._close_log()

    def start(self, map, game="aa", hud="modern", seed=1, limit=GAME_TIME, turns=TURNS):
        if self.match and not self.ended:
            raise play.Failed("a match is being played: end it first")
        self.dir = self.runs / f"{map}-{hud}-{time.strftime('%Y%m%d-%H%M%S')}"
        self.dir.mkdir(parents=True)
        self.args = {"map": map, "game": game, "hud": hud, "seed": seed,
                     "limit": limit, "turns": turns}
        self.turn, self.turns = 0, turns
        self.findings, self.since_look, self.last = [], [], {}
        self.ended, self.sent, self.match = None, [], None
        self.logged = open(self.dir / "log.jsonl", "w")
        self._log({"start": self.args})
        self.match = self.opener(map, game=game, hud=hud, seed=seed, limit=limit)
        self._listen(self.match.port)
        notes = NOTES / f"{game}.md"
        return {"run": str(self.dir),
                "notes": notes.read_text() if notes.exists() else None,
                "look": self._look(full=True)}

    def _listen(self, port):
        """Keeps each request a call sends the game, with what came back."""
        ask = port.ask

        def asked(request, **fields):
            sent = {"request": request, **fields}
            try:
                got = ask(request, **fields)
            except play.Failed as e:
                self.sent.append({"sent": sent, "refused": e.refused or str(e)})
                raise
            self.sent.append({"sent": sent} if request in READS else {"sent": sent, "got": got})
            return got
        port.ask = asked

    def _look(self, full=False):
        seen = shown(self.match.look())
        before, self.last = self.last, {t["id"]: t for t in seen["things"]}
        self.since_look = []
        return seen if full or not before else changes(seen, before)

    def _wait(self, seconds=None, until=None, limit=play.WAIT_LIMIT):
        self.match.wait(seconds=seconds, until=until, limit=limit)
        return self._look()

    def _report(self, finding):
        seen = shown(self.match._seen())
        self.findings.append({"turn": self.turn, "time": seen["time"], "finding": finding,
                              "requests": list(self.since_look), "look": seen})
        return f"noted, finding {len(self.findings)}"

    def _end(self):
        return self._finish({"outcome": "given up", "won": False, "time": self.match.now()})

    def _finish(self, how):
        """Ends the match, keeping its film, and writes the run's report."""
        self.ended = how
        try:
            self.match.record(file=self.dir / "match.film")
        except play.Failed:
            pass
        self.match.close(leave=not how["won"])
        # What the game left to look into a loss with goes with the run.
        scratch = Path(self.match.scratch)
        if scratch.exists():
            for left in scratch.iterdir():
                shutil.move(str(left), self.dir / left.name)
            shutil.rmtree(scratch, ignore_errors=True)
        report = {**self.args, **how, "turns_used": self.turn, "findings": self.findings}
        (self.dir / "report.json").write_text(json.dumps(report, indent=1))
        (self.dir / "report.md").write_text(written(report))
        return {"ended": how, "findings": len(self.findings), "run": str(self.dir)}

    def _close_log(self):
        self._log({"ended": self.ended})
        self.logged.close()

    def _log(self, entry):
        self.logged.write(json.dumps(entry) + "\n")
        self.logged.flush()

    def close(self):
        """Quits a match left playing, as when the model's session ends."""
        if self.match and not self.ended:
            self._finish({"outcome": "the playtester left", "won": False,
                          "time": None})
            self._close_log()


def written(report):
    """A run's report, for a person to read and sort its findings."""
    passed = "passed" if report["won"] else "didn't pass"
    at = f" at {report['time']:.0f} game seconds" if report.get("time") is not None else ""
    lines = [f"# {report['map']} under the {report['hud']} interface",
             "", f"{passed.capitalize()}: {report['outcome']}{at}, "
                 f"in {report['turns_used']} turns.", ""]
    if not report["findings"]:
        lines.append("No findings.")
    for n, found in enumerate(report["findings"], 1):
        lines += [f"## {n}. At {found['time']:.0f} game seconds", "", found["finding"], ""]
        for r in found["requests"]:
            how = r.get("error") or json.dumps(r.get("answer"))
            # report.json keeps a long answer, such as a look, whole.
            how = how if len(how) <= ANSWER_SHOWN else how[:ANSWER_SHOWN] + "…"
            lines.append(f"- {r['tool']} {json.dumps(r['args'])}: {how}")
        lines.append("")
    return "\n".join(lines)
