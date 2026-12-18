# Script commands

<!-- Written from the verbs in crates/tgclient/src/console/verbs.rs by the docs_list_the_verbs test; run it with UPDATE_DOCS=1 to rewrite. -->

The original games' script commands this project runs, from the files `--exec` and `exec` name. How lines are written is in [the console module](../crates/tgclient/src/console/mod.rs). Words in [brackets] are optional, and (a | b) means either. **Match** marks those only during a match.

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
| `ability thing ability target` | has a building or unit, by its id, or a lone unit's by its organization's, use an ability of its performer, by its definition's id, once on another thing, by its id, as a map's script can; refused silently where it couldn't fire on it now; only with the game's DevMode setting on, and in a multiplayer match only for a player whose name starts with % | ✓ |
| `gamespeed [speed]` | runs the game that many times as fast, 0.05 to 16; without, says how fast |  |
| `gamepause [1/0]` | pauses or resumes the game; without, switches |  |
| `set setting true\|false` | changes a user setting scripts can change, e.g. ViewShowSubtitles |  |
| `toggleuvar setting` | switches a user setting scripts can change, e.g. ViewShowSubtitles, from true to false or back |  |
| `toggleshowzonesupply` | shows or hides the supply border |  |

## Developer Only

These run only with --dev, in a match no other machine shares.

| Command | What it does | Match |
|---|---|:-:|
| `create template [x y]` | raises an organization for the placement kingdom where the camera points, or at x y, and says its id | ✓ |
| `placementkingdom [kingdom]` | sets, by name or id, who owns what create raises; without one, lists the kingdoms | ✓ |
| `playerkingdom [kingdom]` | plays as a kingdom, by name or id; without one, lists them | ✓ |
| `destroyselected` | destroys the selected organizations | ✓ |
| `fog` | lifts the fog of war from the screen, or lays it again | ✓ |
