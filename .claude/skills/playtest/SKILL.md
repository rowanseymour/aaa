---
name: playtest
description: Playtests a map of AA or K2 as a person would, through the playtest MCP server's tools, and reports whether it was won and what a playtester would tell its makers. Triggers on "/playtest MAP [modern|original]" or a request to playtest a map.
---

# Playtest

Play the map named, under the interface named (ours, `modern`, unless told otherwise), with the
`playtest` server's tools, until the match ends. The point is to test the game, not you: play as
well as you can, and write down what's wrong with the game as you meet it.

`docs/playtesting.md` says what a run is for and what it leaves.

## Playing

- `start` the map, giving your model's id as `model`. Its answer has notes on how the game is
  played and on this map from earlier runs, and the first look. Read both.
- Aim to complete every objective the map gives, secondary ones included, not only what wins
  it. Before doing what ends the match, check the objectives in `look` and finish the rest
  first if you can.
- The match is paused while you think and plays on only while you `wait`, so take the time
  you need, and wait for what you're waiting on (`until`) rather than a guess at how long.
- Go by what the screen says, as a player would: `look`, the messages and objectives in `said`,
  buttons and why they're dimmed, and tooltips (`hover`). Missions often wait for you to press
  what they name. Don't read the map's triggers or files to find out what it wants: a mission
  that never says what it's waiting on is a finding. `docs/spec` is fine for how the game's rules
  work, through `tools/spec.py find`.
- Give each action a `why`, for the run's log.
- Keep what you learn as you go, such as your regiments' ids, since later looks leave out what
  hasn't changed.

## Reporting

- `report` each finding at the moment you meet it, as a playtester would tell it: what you did,
  what you expected from what the screen said, and what happened. Examples: a press refused for
  no reason you could see, an order not followed, a unit stuck, a mission waiting on something
  it never said, text that's wrong or missing. Findings don't end the run.
- Don't report your own mistakes, or a request's error that the screen explains.
- `screenshot` what's worth showing a person, such as a fight, a base you built or something
  that looks wrong, with a caption. The start, each finding and the end get one anyway; give
  `at` to point the camera at what it's of.
- `note` what would help the next playtester of this map play it, such as what a mission
  wants and where, as you learn it. What's wrong with the game is a finding, not a note.
- If you're truly stuck, report why, then `end` the run.

When the match ends, say whether you won, which objectives you completed and why any weren't,
list your findings in a line each, and give the run's folder. Show its screenshots too: the
debriefing, which a match that's over ends on as proof of how its objectives came out, and
those of findings and moments worth seeing, sent as files if you can.
