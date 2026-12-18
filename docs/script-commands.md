# Script commands

<!-- Written from the verbs in crates/tgclient/src/console/verbs.rs by the docs_list_the_verbs test; run it with UPDATE_DOCS=1 to rewrite. -->

The commands `--exec` scripts can run. How lines are written is in [the console module](../crates/tgclient/src/console/mod.rs). Words in [brackets] are optional, and (a | b) means either.

- **Original**: the original games have a command of that name, though not always taking the same words.
- **Match**: only during a match.

## Playing

| Command | What it does | Original | Match |
|---|---|:-:|:-:|
| `help [verb]` | lists the verbs, or says how to use one; also ? | ✓ |  |
| `echo text` | prints the text | ✓ |  |
| `exec file` | runs the commands in a file, a line at a time | ✓ |  |
| `quit` | ends the program | ✓ |  |
| `screenshot file.png` | saves what the window shows to a file, answering once it's written | ✓ |  |
| `ui` | lists the ids of the buttons on screen that can be pressed, which are chosen, and why any dimmed are |  |  |
| `drag from to` | drags a part of the interface onto another, by their ids, e.g. lobby.side1 (a lobby's first slot) onto lobby.team.team-2 (a team's header) |  |  |
| `slide slider share` | moves a slider, by its id, e.g. random.terrain.1 (a random map's first terrain), from 0 at its start to 1 at its end |  |  |
| `hover [button]` | holds the pointer over a button, or a part that says something when hovered, by its id, as the mouse would be; without one, takes it off |  |  |
| `pointer [map x y \| object thing \| off]` | puts the cursor on the map at x y, in metres, or on a thing, by id or template (one of the player's first), in place of the window's; off gives it back; without, says where it is |  | ✓ |
| `mouse [shift-\|ctrl-\|alt-]left \| right [map x y \| object thing \| ui button]` | clicks a mouse button, with those keys held, where the cursor is, or on the map at x y or a thing, by id or template, looking at it if it's out of view, or on a button of the interface, by its id, as ui lists them; refuses a place something stands on, and a thing something else is over |  |  |
| `press key` | presses a key as a hotkey file writes it, e.g. esc, f1 or ctrl-s |  |  |
| `ask intent` | asks for what a hotkey file names, as its key would, e.g. ActorCommand stop |  |  |
| `wait seconds` | lets that long go by before the next command | ✓ |  |
| `skipcutscene` | hurries on the scripted scene playing, as Escape does, and lets it end before the next command |  | ✓ |
| `lookat [map x y \| object thing]` | points the camera at a place on the map, in metres, or at a thing, by id or template; without one, says where it points, and whether the map's script is moving it | ✓ | ✓ |
| `camera x y [height] [pitch]` | points the camera at x y from a height above the ground in metres, looking a pitch in degrees down | ✓ | ✓ |
| `zoom [0-1]` | zooms from 0, all the way out, to 1, all the way in; without a level, says it | ✓ | ✓ |
| `yaw [degrees]` | turns the camera to look that far counter-clockwise from the map's x axis; without, back to the game's | ✓ | ✓ |
| `pitch [degrees]` | tilts the camera that far down from level; without, back to the game's | ✓ | ✓ |
| `defaultangles` | puts the camera back to the game's own view | ✓ | ✓ |
| `outcome` | says whether the match is over, and how it's come out for each kingdom |  | ✓ |
| `heroes [kingdom]` | lists the heroes a kingdom, by name or id, holds, and what each is doing; without one, the kingdom played |  | ✓ |
| `save file` | saves the match as a saved game to the file named, as given, as the game menu's Save would |  | ✓ |
| `objectives [kingdom]` | lists the objectives a kingdom, by name or id, holds, in the order they show, each with where it stands; without one, the kingdom played |  | ✓ |
| `resources [kingdom]` | says how much money a kingdom, by name or id, has, and experience for special operations, then each resource's net a minute; without one, the kingdom played, and the same after what the button hovered buys |  | ✓ |
| `settlements` | lists the settlements, with each one's side and the id of its centre |  | ✓ |
| `ability thing ability target` | has a building or unit, by its id, or a lone unit's by its organization's, use an ability of its performer, by its definition's id, once on another thing, by its id, as a map's script can; refused silently where it couldn't fire on it now; only with the game's DevMode setting on, and in a multiplayer match only for a player whose name starts with % | ✓ | ✓ |
| `look` | says what the screen tells the person playing, in sections always in the same order: the time, the kingdom played, the camera, resources, objectives, what's been said since the last look, what's selected, the buttons, then the player's things, others' in sight and the buildings the fog shows as last seen |  | ✓ |
| `time` | says how far into the match it is, in seconds of game time |  | ✓ |
| `record [file]` | says how many steps the match has played, how many orders it's carried out and its hash, which copies of a match share while they've played out the same way; given a file, keeps the match so far there as a film, for tgserver to play again |  | ✓ |
| `gamespeed [speed]` | runs the game that many times as fast, 0.05 to 16; without, says how fast | ✓ |  |
| `gamepause [1/0]` | pauses or resumes the game; without, switches | ✓ |  |
| `set setting true\|false` | changes a user setting scripts can change, e.g. ViewShowSubtitles | ✓ |  |
| `toggleuvar setting` | switches a user setting scripts can change, e.g. ViewShowSubtitles, from true to false or back | ✓ |  |
| `toggleshowzonesupply` | shows or hides the supply border | ✓ |  |
| `uiscale [scale]` | draws the interface that many times as big, 0.5 to 2, though smaller if the window's too narrow for it; without, says how big it's asked to be and is |  |  |
| `uitint [r g b [r g b]]` | shades the interface's backgrounds, borders and text from a dark colour toward a light one, each part 0 to 1; without, says them |  |  |
| `resolution [width height]` | resizes the window; without, says its size |  |  |
| `worldwar [status \| territories [side] \| armies [territory] \| move army territory \| buy army\|tech id \| upgrade army [division \| all] \| endturn \| select [territory \| army] \| shop]` | plays World War II's map as its player: says how it stands, lists territories or armies, orders an army, buys, upgrades, ends the turn, selects on the map or opens the shop |  |  |

## Developer Only

These run only with --dev, in a match no other machine shares.

| Command | What it does | Original | Match |
|---|---|:-:|:-:|
| `create template [x y]` | raises an organization for the placement kingdom where the camera points, or at x y, and says its id | ✓ | ✓ |
| `placementkingdom [kingdom]` | sets, by name or id, who owns what create raises; without one, lists the kingdoms | ✓ | ✓ |
| `playerkingdom [kingdom]` | plays as a kingdom, by name or id; without one, lists them | ✓ | ✓ |
| `stranded` | lists the units standing where they'd have no room if the match were saved and loaded: off the map or on ground they can't cross |  | ✓ |
| `trace [id \| off]` | logs a line each tick on a unit, by its id, or on each member of an organization, by its id: where it is, whether it's moving or why not, its route and what it's driving through; off stops; without, says what's traced |  | ✓ |
| `destroyselected` | destroys the selected organizations | ✓ | ✓ |
| `advance seconds` | plays that much of the game at once, paused or not, and says the game time it's reached |  | ✓ |
| `perf [clear]` | says how long the match's frames have taken and how many ticks each played, then how long ticks have taken and their slowest parts, in the game's copy of the match and any host's here, since the match began; clear starts again |  | ✓ |
| `fog` | lifts the fog of war from the screen, or lays it again | ✓ | ✓ |
| `sun [preset]` | lights the map with a lighting preset's colours at once, by its id, e.g. sun_dusk, as a trigger setting the sun's colours would; without one, lists them |  | ✓ |
