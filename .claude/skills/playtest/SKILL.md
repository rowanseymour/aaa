---
name: playtest
description: Playtests a map of AA or K2 as a person would. A playtester agent plays it through the playtest MCP server's tools, then this skill judges the run from what it leaves: whether the objectives were really completed, which findings are the game's fault, how the game ran and how well the playtester played. Triggers on "/playtest MAP [modern|original] [haiku|sonnet|opus|fable]" or a request to playtest a map.
---

# Playtest

A run has two parts. The `playtester` agent plays the map, and you judge what it leaves. Its
model can be a cheaper one than yours, to see how well it plays, so judge from the run's files,
not from what the playtester says it did.

`docs/playtesting.md` says what a run is for and what it leaves.

## Playing

Start the `playtester` agent with the Agent tool, giving `model` the model named. With none
named, pick by the map's notes, `tools/playtest/<game>/<map>/notes.md`. With no notes yet,
the run is finding out how the map is played, so take `opus`. Once the map has notes from
earlier runs, a faster model can follow them, so take `haiku`. Tell it:

- the map, and the interface: ours, `modern`, unless another was named;
- to pass `model` to `start` as the full id of the model it runs on, such as
  `claude-haiku-5-5`, and `judge` as yours.

Wait for it to finish. It answers with the run's folder.

## Judging

Read the run's `report.json` and look at its screenshots. Then:

- **Objectives**: whether each was completed, by the debriefing's screenshot, which a match
  that's over ends on, and the report's objectives, which should agree. Say where they
  don't. With no debriefing, the match didn't end: say how it did.
- **Findings**: for each, whether it's the game's fault or the playtester's own mistake, from
  its moment's requests and look. Check a rule it hangs on in `docs/spec` with
  `tools/spec.py find`.
- **The playtester**: how well it played, from `log.jsonl`: turns used, the requests that
  failed and why, time spent stuck or going round in circles, and objectives it could have
  completed but didn't.
- **How the game ran**: the report's `perf`, the frame and tick times the game kept. Go by
  the ticks: the match is paused while the playtester thinks and has no window, so its frame
  times say little.
- **Notes**: tidy the lines the run added to the map's `notes.md`, in the playtester's
  checkout. Cut any that are wrong, repeat another or work round a fault, which is a finding.

Write that up as `summary.md` in the run's folder, with the debriefing's screenshot. Then say
in the conversation whether the run passed, which objectives were completed, the findings
you'd keep in a line each, how the playtester did and how the game ran, and give the run's
folder. Show the debriefing's screenshot, and those of the findings you kept, sent as files if
you can.
