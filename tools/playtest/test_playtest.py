"""Tests for what a playtest does without a game or a model: the tools'
schemas, how looks are cut down, and what a run leaves.

    python3 -m unittest discover tools/playtest
"""

import inspect
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import server  # noqa: E402
from session import TOOLS, Run, changes, play, shown  # noqa: E402


def thing(id, at, mine=False, moving=False):
    return {"section": "mine" if mine else "seen", "kind": "organization",
            "template": "regiment_rus_infantry", "id": id, "kingdom": 1, "at": at,
            "health": 1.0, "moving": moving, "mine": mine, "x": at[0], "y": at[1]}


class Port:
    def __init__(self, match):
        self.match = match

    def ask(self, request, **fields):
        if request == "record":
            return {"steps": self.match.steps, "orders": 0, "hash": f"{self.match.steps:016x}"}
        if request == "press" and fields["button"] == "action.pack":
            raise play.Failed("dimmed", {"error": "dimmed", "why": "Cannot pack"})
        return None


class Match:
    """Stands in for play.Match: a match whose things are what it's given."""

    def __init__(self, map, **_):
        self.port = Port(self)
        self.scratch = tempfile.mkdtemp()
        self.time, self.steps, self.won = 0.0, 0, False
        self.things = [thing(1, [10.04, 20.0], mine=True), thing(2, [50.0, 50.0])]
        self.closed = None

    def look(self):
        return self._seen()

    def _seen(self):
        return {"time": self.time, "things": [dict(t) for t in self.things],
                "buttons": [], "said": []}

    def now(self):
        return self.time

    def record(self, file=None):
        if file:
            Path(file).write_bytes(b"film")
        return self.port.ask("record")

    def wait(self, seconds=None, until=None, limit=None):
        self.time += seconds
        self.steps += int(seconds * 16)
        if self.won:
            raise play.Ended({"outcome": "match over", "won": True, "time": self.time})

    def press(self, button, mouse="left"):
        self.port.ask("press", button=button, mouse=mouse)

    def select(self, things):
        self.port.ask("click", on={"object": things[0]})
        return things

    def close(self, leave=None):
        self.closed = leave


class Schemas(unittest.TestCase):
    def test_each_tool_takes_what_its_request_does(self):
        run = Run()
        for name, t in TOOLS.items():
            schema = t["inputSchema"]
            does = getattr(run, f"_{name}", None) or getattr(run if name == "start" else play.Match,
                                                            name)
            params = inspect.signature(does).parameters
            takes = {p for p in params if p != "self"}
            needs = {p for p, v in params.items()
                     if p != "self" and v.default is inspect.Parameter.empty}
            self.assertEqual(set(schema["properties"]) - {"why"}, takes, name)
            self.assertEqual(set(schema["required"]), needs, name)
            self.assertFalse(schema["additionalProperties"])
            json.dumps(t)

    def test_the_tools_are_the_requests_and_report(self):
        offered = set(TOOLS) - {"start", "end", "report"}
        self.assertEqual(offered, play.REQUESTS - {"perf", "record"})


class Looks(unittest.TestCase):
    def test_a_look_is_rounded_and_has_only_what_the_game_said(self):
        seen = shown({"time": 1.234, "things": [thing(1, [10.04, 20.06], mine=True)],
                      "buttons": [{"id": "panel.messages"},
                                  {"id": "action.pack", "dimmed": "Cannot pack"}]})
        self.assertEqual(seen["time"], 1.2)
        self.assertEqual(seen["buttons"],
                         ["panel.messages", {"id": "action.pack", "dimmed": "Cannot pack"}])
        self.assertEqual(seen["things"][0]["at"], [10.0, 20.1])
        self.assertNotIn("mine", seen["things"][0])

    def test_a_later_look_has_only_what_changed(self):
        before = {1: shown({"things": [thing(1, [1.0, 1.0])]})["things"][0],
                  2: shown({"things": [thing(2, [2.0, 2.0])]})["things"][0]}
        seen = shown({"things": [thing(1, [1.0, 1.0]), thing(3, [3.0, 3.0])]})
        later = changes(seen, before)
        self.assertEqual([t["id"] for t in later["things"]], [3])
        self.assertEqual(later["gone"], [2])
        self.assertEqual(later["unchanged"], 1)


class Runs(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        self.run = Run(runs=self.dir, opener=Match)

    def logged(self):
        return [json.loads(line) for line in (self.run.dir / "log.jsonl").read_text().splitlines()]

    def test_a_run_logs_each_call_with_what_it_sent_and_the_hash(self):
        started = self.run.start("tutorial01")
        self.assertEqual(len(started["look"]["things"]), 2)
        self.assertIn("Playing AA", started["notes"])
        self.run.call("select", {"things": [1], "why": "to see what it can do"})
        with self.assertRaises(play.Failed):
            self.run.call("press", {"button": "action.pack"})
        entries = self.logged()
        self.assertEqual(entries[0]["start"]["map"], "tutorial01")
        select, press = entries[1], entries[2]
        self.assertEqual(select["why"], "to see what it can do")
        self.assertEqual(select["sent"], [
            {"sent": {"request": "click", "on": {"object": 1}}, "got": None}])
        self.assertEqual(select["record"]["hash"], "0000000000000000")
        self.assertEqual(press["refused"], {"error": "dimmed", "why": "Cannot pack"})

    def test_a_wait_answers_with_what_changed(self):
        self.run.start("tutorial01")
        self.run.match.things[0] = thing(1, [12.0, 20.0], mine=True, moving=True)
        seen = self.run.call("wait", {"seconds": 5})
        self.assertEqual([t["id"] for t in seen["things"]], [1])
        self.assertEqual(seen["unchanged"], 1)

    def test_findings_keep_their_moment_and_go_into_the_report(self):
        self.run.start("tutorial01")
        self.run.call("look", {})
        self.run.call("select", {"things": [1]})
        self.run.call("report", {"finding": "the regiment's tooltip names no cost"})
        self.run.match.won = True
        ended = self.run.call("wait", {"seconds": 10})
        self.assertTrue(ended["ended"]["won"])
        self.assertIs(self.run.match.closed, False)
        report = json.loads((self.run.dir / "report.json").read_text())
        found, = report["findings"]
        self.assertEqual([r["tool"] for r in found["requests"]], ["select"])
        self.assertEqual(len(found["look"]["things"]), 2)
        self.assertIn("names no cost", (self.run.dir / "report.md").read_text())
        self.assertEqual(self.logged()[-1], {"ended": ended["ended"]})
        self.assertTrue((self.run.dir / "match.film").exists())
        with self.assertRaises(play.Failed):
            self.run.call("look", {})

    def test_a_run_ends_unwon_once_its_turns_are_used(self):
        self.run.start("tutorial01", turns=2)
        self.run.call("look", {})
        self.run.call("look", {})
        ended = self.run.call("look", {})
        self.assertEqual(ended["ended"]["outcome"], "out of turns: 2")
        self.assertFalse(ended["ended"]["won"])
        self.assertIs(self.run.match.closed, True)


class Server(unittest.TestCase):
    def test_it_answers_mcp_requests(self):
        lines = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize",
             "params": {"protocolVersion": "2025-06-18"}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
            {"jsonrpc": "2.0", "id": 3, "method": "tools/call",
             "params": {"name": "look", "arguments": {}}},
            {"jsonrpc": "2.0", "id": 4, "method": "resources/list"},
        ]
        out = io.StringIO()
        server.serve(Run(runs=tempfile.mkdtemp(), opener=Match),
                     [json.dumps(line) for line in lines], out)
        replies = [json.loads(line) for line in out.getvalue().splitlines()]
        self.assertEqual([r["id"] for r in replies], [1, 2, 3, 4])
        self.assertEqual(replies[0]["result"]["protocolVersion"], "2025-06-18")
        self.assertIn("report", [t["name"] for t in replies[1]["result"]["tools"]])
        self.assertEqual(replies[2]["result"]["isError"], True)
        self.assertEqual(replies[2]["result"]["content"][0]["text"], "no match: start one")
        self.assertEqual(replies[3]["error"]["code"], -32601)


if __name__ == "__main__":
    unittest.main()
