# Driving the game

A script or an agent can play a match through the game's console, from start to finish, with no
window open. The way is the same for both games and for any map.

## Starting a match to drive

Start the game with no window or sound, a port for console lines and the console's developing
verbs, and keep its options in a file of their own so the run leaves your settings and campaign
progress alone:

```sh
./run.sh aa tutorial02 --headless --dev --console 4517 --options /tmp/drive/options.toml
```

`run.sh` builds the game and hands it the map and options, with the game folder from
`AA_INSTALL` (or `K2_INSTALL`) or `--data`. Run the built program (`target/release/aa`) with no
arguments for every option it takes. Lines can be sent as soon as the port accepts a
connection.

## Sending commands

Each line sent to the port is a console line, answered once it has run, with what the console
says and then an empty line ([the console module](../crates/tgclient/src/console/mod.rs) says how
lines are written). Anything that can open a socket can drive the game, `nc` included:

```sh
printf 'objects kingdom_0\nadvance 30\noutcome\n' | nc 127.0.0.1 4517
```

Some builds of `nc` need `-N` to finish once their input ends. A connection can stay open for
many lines, or open for each batch. Lines are run in the order they arrive, each once the one
before has finished, so a client that reads every answer before sending its next line always
knows where the match stands. For a sequence that never changes,
`--exec` runs a file of the same lines once the match starts.

## Finding your way

[docs/console.md](console.md) lists every verb. Some only report: what's on the map and its ids
(`objects`), what the person playing can see of it (`look`), the buttons on screen (`ui`), where
a map's triggers stand (`triggers`), and whether the match is over (`outcome`). Ids from these are what the ordering verbs take.

To work out what a campaign mission waits for before playing it, print its triggers from the
map file with `tgck`, which the workspace builds alongside the game, taking the map out of the
game's `Data.rwd` first:

```sh
tgck extract "$AA_INSTALL/Data.rwd" /tmp/drive tutorial02.rmp
tgck triggers /tmp/drive/Maps/Campaign/tutorial02.RMP
```

## Playing it out

- **Time**: `advance` plays game time at once, however long, so a script needn't wait for it,
  and says the game time it got to. To wait for something a mission does, play on a little at
  a time and ask again, with `triggers` or `objectives`.
- **Pausing**: the game plays on in real time between lines too, so something can happen after
  one line and before the next. Send `gamepause 1` first, and the match moves only when
  `advance` plays it on.
- **Pressing what a player presses**: a mission's triggers often wait for the player to press a
  button. `mouse` on a button, by its id from `ui`, and `ask`, with the command a hotkey would run,
  are heard as a player's presses. Verbs that give an order directly, such as `commission`, are
  not, so a trigger waiting on the button won't run. They also skip the interface itself, so
  playtesting a mission means pressing every step as a player would, with `mouse` on the
  buttons, then on what's on the map or a place there.
- **Shortcuts**: developing verbs such as `create` and `playerkingdom` make things and change who
  plays whom, which gets to a situation quickly but skips whatever a mission's triggers would have
  done on the way there. Use them to test a game rule, not a mission's flow.
- **Seeing it**: `screenshot` saves what the window would show, even with no window open.

## Playing a map from a script

[`tools/play.py`](../tools/play.py) plays a map until its mission ends, taking requests of what a
player does, such as selecting and moving, and of what they can see. Each request makes the
presses a player would, and answers once it's done. A script can use it as a Python module, or
anything can over stdin and stdout; its own help says how. It's how a model
[playtests a map](playtesting.md).
