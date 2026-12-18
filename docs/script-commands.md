# Script commands

<!-- Written from the verbs in crates/tgclient/src/console/verbs.rs by the docs_list_the_verbs test; run it with UPDATE_DOCS=1 to rewrite. -->

The original games' script commands this project runs, from the files `--exec` and `exec` name. How lines are written is in [the console module](../crates/tgclient/src/console/mod.rs). Words in [brackets] are optional, and (a | b) means either. **Match** marks those only during a match. One that can't run is unknown, as [the original's](spec/script-commands.toml#refused-silently) are.

## Playing

| Command | What it does | Match |
|---|---|:-:|
| `help [verb]` | lists the verbs, or says how to use one; also ? |  |
| `echo text` | prints the text |  |
| `exec file` | runs the commands in a file, a line at a time |  |
| `quit` | ends the program |  |
| `screenshot file.png` | saves what the window shows to a file, answering once it's written |  |
| `wait seconds` | lets that long go by before the next command |  |
| `lookat [map x y \| object thing]` | points the camera at a place on the map, in metres, or at a thing, by id or template; without one, says where it points, and whether the map's script is moving it | ✓ |
| `camera x y [height] [pitch]` | points the camera at x y from a height above the ground in metres, looking a pitch in degrees down | ✓ |
| `zoom [0-1]` | zooms from 0, all the way out, to 1, all the way in; without a level, says it | ✓ |
| `yaw [degrees]` | turns the camera to look that far counter-clockwise from the map's x axis; without, back to the game's | ✓ |
| `pitch [degrees]` | tilts the camera that far down from level; without, back to the game's | ✓ |
| `defaultangles` | puts the camera back to the game's own view | ✓ |
| `gamespeed [speed]` | runs the game that many times as fast, 0.05 to 16; without, says how fast |  |
| `gamepause [1/0]` | pauses or resumes the game; without, switches |  |
| `set setting true\|false` | changes a user setting scripts can change, e.g. ViewShowSubtitles |  |
| `toggleuvar setting` | switches a user setting scripts can change, e.g. ViewShowSubtitles, from true to false or back |  |
| `toggleshowzonesupply` | shows or hides the supply border |  |

## Developer Only

These run only with --dev, in a match no other machine shares. A cheat's long name, such as `fog`, also needs what [the cheats](spec/script-commands.toml#cheats-allowed) need, which the game's own word for it runs with no `--dev`.

| Command | What it does | Match |
|---|---|:-:|
| `playerkingdom [kingdom]` | plays as a kingdom, by name or id; without one, lists them | ✓ |
| `ability thing ability target` | has a building or unit, by its id, or a lone unit's by its organization's, use an ability of its performer, by its definition's id, once on another thing, by its id, as a map's script can; refused silently where it couldn't fire on it now | ✓ |
| `fog` | lifts the fog of war from the screen, or lays it again | ✓ |
| `money [amount=100] [kingdom=user]` | adds the amount to the player's stockpile; a kingdom named, by name, is only checked | ✓ |
| `experience [amount=100] [kingdom=user]` | adds the amount to the player's general's experience; a kingdom named, by name, is only checked | ✓ |
| `win [kingdom=user]` | has the player's side win; a kingdom named, by name, is only checked | ✓ |
| `lose [kingdom=user]` | has the player's side lose; a kingdom named, by name, is only checked | ✓ |
| `nowait` | switches whether every side's queues and special operations go without waiting | ✓ |
