# Playtesting with a model

A plan for a model to playtest a map as a person would: reading what the screen tells them,
deciding, and pressing buttons and clicking the map, with nothing done through verbs a player
doesn't have. It's for both games, on any map, and builds on [driving the game](driving.md).

## Why not recordings

A [recorded playthrough](driving.md#recording-one) presses what was pressed, where it was. That
breaks within minutes of a battle, for three reasons:

- `action.N` is a slot, and what's in a slot depends on what's selected.
- Things made in play take ids from one count shared by everything the map makes, so another run
  gives them other ids.
- A click on the ground is only right while the battle stands as it did.

A model doesn't have those problems, since it looks before each press. A model also has
problems of its own: it costs money, it's slow, and it doesn't play the same way twice. So the
plan has three parts. Stable names for what can be pressed or pointed at let anything press it
again. A view of the match tells a model what a player would know. A loop has the model decide,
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

### Names for things on the map

`@id` stays for what the map places, since every run gives those the same id. For what's made
in play, a selector, `~template:n`, means the player's nth of that template, in the order they
came, counting the dead so the number never shifts. It works anywhere a thing goes: `mouse`,
`pointer`, `lookat` and the waits. Without `:n` it's the first one still standing.

A place on the ground stays as metres. A model chooses places itself, and a replay needs a
place only where nothing on the map can stand in for it.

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

The harness is Python, in `tools/playtest/`, sharing a console client with `tools/play.py`:

- What it has to know of the game is the names above, which the game gives it.
- The Python SDK has a tool runner, and Rust's doesn't.
- It changes without rebuilding the game.

The work in Rust is in the game, where it belongs: the names, the selector and the view below.

## 2. What the player knows

`objects` lists everything on the map, fog or not, and it's a developing verb. A playtester
should know only what a player would. A new verb, `look`, says it in one reply, in sections that
are always in the same order, one line per thing, so that two looks diff line by line. For example, with made-up things:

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
mine ~usa_truck_supply:1 usa_truck_supply 150 70 health 80 moving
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

`look` isn't a developing verb, since it only says what the screen already shows, so
`tools/play.py` can use it too. A `look --dev` adds what the fog hides, so a run's log can
show what the model didn't know.

For a picture, the model can ask for `screenshot`. It costs more than text, so it's for
checking how things look, not for playing. Pressing by pixels on a screenshot, as computer use
does, would test the most and costs the most. It can wait until the rest works.

## 3. The loop

```
look → model → intents or presses → advance → look → …
```

- **Time**: the match is paused (`gamepause 1`) while the model thinks, and each turn it says
  how far to play on: a few seconds, or until something it names comes about, using the same
  waits `tools/play.py` has. This needs `advance`, which is a developing verb. A person can
  pause a game against the computer too, so this is fair, but scripted camera moves that last
  real seconds need checking.
- **Context**: the system prompt and tools come first, so they're cached. Each turn adds a
  `look` and what it pressed. Old looks are cleared as new ones come, keeping the model's own
  notes, and a long mission is compacted.
- **Models**: one model plays, at an effort set per run. A cheaper one can do the dull turns,
  such as waiting on a fight, if the logs show it's needed. A run has a budget in tokens and
  in game time, and stops when either runs out.
- **Where it runs**: the loop is a script in `tools/playtest/`, for runs with no one watching.
  The same tools as an MCP server would let a Claude Code session playtest while someone
  watches. That's a small step once the script works.

### Passing and failing

A run *passes* if the match ends with the player winning (`outcome`), within its budgets.

A run *fails* on a loss, a crash, a stuck unit (as `tools/play.py` finds them), or a budget
running out. A failure leaves what `tools/play.py` leaves: a screenshot, saves and the log.

Either way, a run reports *findings*. A finding is what a playtester would tell you: a press
that was refused for no reason it could see, an order that wasn't followed, or a mission that
waited on something it never said. The model writes these down with a `report` tool, and each
one keeps the `look` and presses from its moment. Findings are for a person to read, and don't
fail the run.

### Recording and playing again

A run writes a log of JSON lines: each turn's look, what the model said it would do, the
intents and the console lines they became, their replies, and the match's `record` hash.

From a passing run's log comes a **playthrough**, the same file `tools/play.py` plays. Its
lines are presses by name (`click action.recruit.usa_truck_supply`, `mouse left
~usa_truck_supply:1`), and before each press it waits on what came about, as the recorder
does. It plays again with no model and costs nothing, so it's the regression test. When it
fails, the model can take over from the save at that step, play on, and write a new
playthrough.

Two runs of the same playthrough can be compared by their hashes and the times their
objectives were completed. `record <file>` also keeps the run as a film that `tgserver` can
show.

## Playthroughs as they are

- `tools/play.py` and its waits stay. Playthroughs are still the cheap test that runs on every
  change, and they come from runs by the model as well as by hand.
- The recorder stays, and writes names instead of slots once there are names. A recording by
  hand then plays back as far as a run by the model does.
- `tools/playtest/` shares `tools/play.py`'s console client, waits and failure handling rather
  than copying them.
- The playthroughs in `tools/playthroughs/` are rewritten by name as their buttons are named.

## Steps

Each step is one pull request, in this order. The first four are useful without a model.

1. **Name the action grid's buttons** by what fills them, in `actions`, for both HUDs. `ui`
   lists the names, `click` takes them and the old numbers, and the recorder writes the names.
   Then the tutorials' playthroughs are rewritten by name.
2. **Name the other numbered buttons**: the object display's slots and queue, special
   operations and missions.
3. **Add the `~template:n` selector** everywhere a thing goes, with the recorder writing it for
   what's made in play. Then a recording of `allies01_el_alamein` should play back past the
   point where it broke.
4. **Add the `look` verb**, with *said* (subtitles, messages and objective changes) and why each
   button is dimmed.
5. **Build the harness**, `tools/playtest/`: the console client split from `tools/play.py`, and
   the intents and waits as functions, with tests against a headless game.
6. **Add the loop**: the model, its tools, budgets, `report`, and the run log. The first
   target is AA's tutorials, which have playthroughs to compare against.
7. **Write a playthrough from a run's log**, and take over a failing playthrough from its save.
8. **Play AA's campaign missions** one by one, from `allies01_el_alamein`, keeping each pass as
   a playthrough and filing its findings as issues.
9. **Serve the tools over MCP**, for playtesting from a Claude Code session.
10. **K2**, once its own screens (designing companies, building) have names. Most of this
    comes for free, since names come from the data.

## Open questions

- **Time**: is pausing while the model thinks, and `advance` to play on, fair enough? Or should
  some runs play in real time, as a person would, to catch what only shows then?
- **Which interface**: should runs use ours, the original, or both by turns? Both is twice the
  cost, and catches what one HUD does that the other doesn't.
- **What the model is told**: only what a player is told (the briefing and the screen), or
  also notes on the game, such as what a unit is for? Less is a truer playtest, and more gets
  further.
- **Cost**: what's an acceptable spend for a mission, and how often should runs happen? Every
  change, before a release, or only when a playthrough breaks?
- **`~template:n`**: does counting by order of appearance, the dead included, match how you'd
  name things? The other choice is order on the map, which shifts as things die.
- **Findings**: should they go straight into issues, or into the run's report for you to sort?
- **Screenshots**: should the model look at one now and then, to report what looks wrong in
  the original interface, or is that a separate job?
