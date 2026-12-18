# Playtesting with a model

A plan for a model to playtest a map as a person would: reading what the screen tells them,
deciding, and pressing buttons and clicking the map, with nothing done through verbs a player
doesn't have. The point is to test the game, not the model, so the model is told whatever helps
it play. It's for both games, on any map, under either interface, and builds on
[driving the game](driving.md).

## Why not recordings

A [recorded playthrough](driving.md#recording-one) presses what was pressed, where it was. That
breaks within minutes of a battle, for three reasons:

- `action.N` is a slot, and what's in a slot depends on what's selected.
- Things made in play take ids from one count shared by everything the map makes, so another run
  gives them other ids.
- A click on the ground is only right while the battle stands as it did.

A model doesn't have those problems, since it looks before each press. But it's slow, and it
doesn't play the same way twice. So the plan has three parts. Stable names for what can be
pressed let anything press it again, under either interface. A view of the match tells the
model what a player would know. A runner has the model decide, keeps track of what it made,
and writes down what it did so a run can be played again without it.

## 1. Pressing by name

### Names for buttons

`ButtonId`s are names already: most menus and panels have ids named for what they do, such as
`lobby.ready` or `worldwar.buy.<kind>`. The exceptions are numbered by place:

| Id | Where it's made | Named instead by |
|---|---|---|
| `action.N` | [`actions`](../crates/tgclient/src/actions/mod.rs), drawn by both HUDs | what fills the slot, below |
| `object.slot.N`, `object.queued.N` | each HUD's object display | the template in it, with `:n` for the nth of several |
| `special_op.N` | each HUD's special operations | the operation's id in the data |
| `mission.N` | the campaign screen | the map's name |

The action grid needs the most work, and it's in one place. `fill_slots` already knows what each
slot holds, as an `Entry`: an order by its command id, a menu, a template to recruit or build, or
a technology. So the slot's id can come from that, and both HUDs take it from there.

- An order or a menu takes the data's command name: `action.move`, `action.deploy`,
  `action.research`.
- An entry on a menu takes the template or technology id: `action.recruit.usa_truck_supply`,
  `action.build.<template>`.
- Cancel, rally and the team commands take fixed names.

`ui` lists the names, and `click action.7` still works, as the widget names in the hotkey files
are numbered too. Each name says why it's dimmed or refused, which is what a playtester most
wants to know.

### The same names in both HUDs

A playthrough should play the same under our interface and the original, so a button that does
the same thing has the same name in both. Where one HUD makes a button the other doesn't, the
name is still the same as the other's would be. A test opens each screen under both interfaces
and checks `ui` lists the same names, apart from a short list of buttons one HUD has and the
other doesn't, each with why.

### Intents

With buttons named, most of what a player does is a press or two, and the model can do them
itself. For the rest, a few *intents* each expand to the presses a person would make, and each
press goes through the console as `click`, `mouse` or `press`, logged as it goes:

| Intent | Presses |
|---|---|
| `select <thing>...` | `mouse left` on the first, `mouse shift-left` on the rest |
| `order <action> <thing\|x y>` | `click action.<action>`, then `mouse left` on the target |
| `buy <template> [at <thing\|x y>]` | select the building, `click action.deploy`, `click action.recruit.<template>`, a place if it's delivered |
| `build <template> <x y>` | select the builder, `click action.build`, `click action.build.<template>`, `mouse left` |

An intent fails, with the reason, at the first press that can't be made, such as a button that
isn't there or is dimmed. That press is part of the test, so an intent never falls back to a
verb that skips the interface.

### Keeping track of what's made

What the map places has the same `@id` in every run. What's made in play doesn't, so the runner
keeps track of it, as a player does. A press that makes something, such as a buy or a build,
can be given a name, and the runner binds that name to the player's next new thing of that
template. From then on the model, the log and the playthrough use the name, and the runner
turns it into whatever id that run gave it. In a playthrough file:

```
click action.recruit.usa_truck_supply as truck
wait still $truck
mouse left $truck
```

The recorder writes the same `as` and `$name`, since it sees what each press made. A place on
the ground stays as metres.

### Where it's written

The runner is Python, in `tools/playtest/`, and `tools/play.py` becomes its mode for playing a
file with no model, since playing a file again needs the names bound the same way:

- What it has to know of the game is the names above, which the game gives it.
- The Python SDK has a tool runner, and Rust's doesn't.
- It changes without rebuilding the game.

The work in Rust is in the game, where it belongs: the names and the view below.

## 2. What the player knows

`objects` lists everything on the map, fog or not, and it's a developing verb. A playtester
should know only what a player would. A new verb, `look`, says it in one reply, in sections that
are always in the same order, one line per thing, so that two looks diff line by line. For
example, with made-up things:

```
time 212.5 paused
camera 140 96 zoom 0.4 sees 96..184 60..132
money 1240 oil +60/min ammo +45/min
objective take-city active: Take the city of Tobruk
objective hold-ridge completed: Hold the ridge
said 205.0 narrator: Use the engineers to build a bunker.
selected @4097 usa_hq_corps
buttons action.move action.deploy action.pack(dimmed: can't while under fire)
mine @4097 usa_hq_corps 132 88 health 100
mine @9120 usa_truck_supply 150 70 health 80 moving
seen @8140 ger_bunker_coastal 77 138 health 40 enemy
known @4349 ger_bunker_mg 120 126 last seen 180.0
```

- **mine**: what the player has, as the object display tells them: health, moving or not, and
  what it's doing.
- **seen**: what's in sight now, the same as `select` decides what can be selected.
- **known**: what the fog shows was there, with when.
- **said**: what the screen has said since the last look, such as subtitles, messages and
  objective changes.
- **buttons**: `ui` for the screen as it stands, with why each dimmed one is dimmed.

`look` gives ids, and the runner puts its own names beside them before the model sees it.
`look` isn't a developing verb, since it only says what the screen already shows. A
`look --dev` adds what the fog hides, so a run's log can show what the model didn't know.

### Notes on the game

Besides the briefing and the screen, the model is given notes, so it plays well enough to reach
the parts of a map worth testing:

- From the data, for the templates on the map: their names, what they cost, what they're for
  and what they can do.
- Written by hand, a file per game in `tools/playtest/notes/`: how the game is played, such as
  supply, what HQs do and how to take a city.

## 3. The runner

```
look → model → intents or presses → play on → look → …
```

- **Time**: to start with, the match is paused (`gamepause 1`) while the model thinks, and each
  turn it says how far to play on: a few seconds, or until something it names comes about, using
  the waits `tools/play.py` has. This needs `advance`, a developing verb. Pausing is a crutch,
  and the aim is to drop it and play in real time, as a person does (a later step).
- **Context**: the system prompt, notes and tools come first, so they're cached. Each turn adds
  a `look` and what was pressed. Old looks are cleared as new ones come, keeping the model's
  own notes, and a long mission is compacted.
- **Limits**: a run stops after a game time set for the map, so one that's lost its way ends.
- **Interface**: a run plays under ours or the original, and a map is played under both.
- **Where it runs**: from the command line, for runs with no one watching. The same tools as an
  MCP server would let a Claude Code session playtest while someone watches.

### Passing and failing

A run *passes* if the match ends with the player winning (`outcome`) within its game time.

A run *fails* on a loss, a crash, a stuck unit (as `tools/play.py` finds them), or running out
of time. A failure leaves what `tools/play.py` leaves: a screenshot, saves and the log.

Either way, a run reports *findings*: what a playtester would tell you, such as a press refused
for no reason it could see, an order not followed, or a mission waiting on something it never
said. The model writes these down with a `report` tool, each with the `look` and presses from
its moment. They go into the run's report for a person to sort, and don't fail the run.

### Recording and playing again

A run writes a log of JSON lines: each turn's look, what the model said it would do, the
intents and the console lines they became, their replies, the names it bound, and the match's
`record` hash.

From a passing run's log comes a **playthrough**: presses by name, with `as` and `$name` for
what's made, each waiting first on what came about, as the recorder does. It plays again with
no model, under either interface, so it's the regression test. When it fails, the model can take
over from the save at that step, play on, and write a new playthrough.

Two runs of the same playthrough can be compared by their hashes and the times their
objectives were completed. `record <file>` also keeps the run as a film that `tgserver` can
show.

## Playthroughs as they are

- `tools/play.py`'s file format and waits stay, with `as` and `$name` added, and it becomes the
  runner's mode for playing a file. Playthroughs are still the cheap test, and they come from
  runs by the model as well as by hand.
- The recorder stays, and writes names instead of slots and ids. A recording by hand then plays
  back as far as a run by the model does.
- The playthroughs in `tools/playthroughs/` are rewritten by name as their buttons are named.

## Steps

Each step is one pull request, in this order. The first four are useful without a model.

1. **Name the action grid's buttons** by what fills them, in `actions`, for both HUDs. `ui`
   lists the names, `click` takes them and the old numbers, and the recorder writes the names.
   Then the tutorials' playthroughs are rewritten by name.
2. **Name the other numbered buttons**: the object display's slots and queue, special
   operations and missions. Then the test that both HUDs list the same names.
3. **Name what's made in play**: `as` and `$name` in playthrough files, with `tools/play.py`
   binding them and the recorder writing them. Then a recording of `allies01_el_alamein` should
   play back past where it broke, under either interface.
4. **Add the `look` verb**, with *said* (subtitles, messages and objective changes) and why each
   button is dimmed.
5. **Make the runner**, `tools/playtest/`: `tools/play.py` moved into it as the mode for playing
   a file, and the intents as functions, with tests against a headless game.
6. **Add the model**: its tools, notes from the data, `report`, the run's report and its log.
   The first targets are AA's tutorials, which have playthroughs to compare against.
7. **Write a playthrough from a run's log**, and take over a failing playthrough from its save.
8. **Play AA's campaign missions** one by one, from `allies01_el_alamein`, under both
   interfaces, keeping each pass as a playthrough.
9. **Play in real time**, without pausing: the model leaves orders running and waits it can
   come back to, and takes the turns that can't wait quickly.
10. **Serve the tools over MCP**, for playtesting from a Claude Code session.
11. **K2**, once its own screens (designing companies, building) have names. Most of this
    comes for free, since names come from the data.

Once a model can play a map through, the same runs can do more, such as watching how fast the
game runs with `perf`. Checking how the original interface looks against the original's
screenshots is a job of its own.
