# Console commands

<!-- Written from the verbs in crates/tgclient/src/console/verbs.rs by the docs_list_the_verbs test; run it with UPDATE_DOCS=1 to rewrite. -->

How lines are written, and how scripts feed them in, is in [the console module](../crates/tgclient/src/console/mod.rs). Words in [brackets] are optional, and (a | b) means either.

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
| `move organization (map x y \| object other)` | sends an organization, by its id, to x y, or to keep near another organization, by its id | ✓ | ✓ |
| `attack organization (map x y \| object enemy)` | sends an organization, by its id, to x y in its combat formation, taking on enemies that come near on the way, or after an enemy organization, by its id | ✓ | ✓ |
| `bombard organization (map x y \| object enemy)` | has an organization, by its id, shell x y or an enemy organization, by its id, with its bombarding weapons | ✓ | ✓ |
| `guard organization (map x y \| object other)` | posts an organization, by its id, at x y or beside another organization, by its id, to come back to after every fight | ✓ | ✓ |
| `explore organization x y` | has an organization, by its id, explore around x y | ✓ | ✓ |
| `heroes [kingdom]` | lists the heroes a kingdom, by name or id, holds, and what each is doing; without one, the kingdom played |  | ✓ |
| `save file` | saves the match as a saved game to the file named, as given, as the game menu's Save would |  | ✓ |
| `objectives [kingdom]` | lists the objectives a kingdom, by name or id, holds, in the order they show, each with where it stands; without one, the kingdom played |  | ✓ |
| `resources [kingdom]` | says how much money a kingdom, by name or id, has, and experience for special operations, then each resource's net a minute; without one, the kingdom played, and the same after what the button hovered buys |  | ✓ |
| `settlements` | lists the settlements, with each one's side and the id of its centre |  | ✓ |
| `ability thing ability target` | has a building or unit, by its id, or a lone unit's by its organization's, use an ability of its performer, by its definition's id, once on another thing, by its id, as a map's script can; refused silently where it couldn't fire on it now; only with the game's DevMode setting on, and in a multiplayer match only for a player whose name starts with % |  | ✓ |
| `select [id ...]` | selects organizations, or one building or flare, of any side by their ids; without any, says what's selected |  | ✓ |
| `commission template [x y \| hero]` | asks the selected building to commission a template it lists, or with x y, one that's flown or shipped in, to deliver it there, as the selected units that recruit, such as battleships, do; a settlement's company can be led by a hero from the pool |  | ✓ |
| `research technology` | asks the selected building to research a technology it lists |  | ✓ |
| `usefactionability n x y` | uses the nth of the faction's special operations, from 0 as the panel lists them, on the ground at x y | ✓ | ✓ |
| `pack` | packs up the selected building |  | ✓ |
| `airattack (map x y \| object id)` | sends the selected airfield's or carrier's air attack at x y, or on a building or organization by its id |  | ✓ |
| `airrecon x y` | sends the selected airfield's or carrier's air recon to x y |  | ✓ |
| `escort on \| off` | switches the selected airfield's or carrier's escort for its air attacks on or off |  | ✓ |
| `sell` | sells the selected building |  | ✓ |
| `disband organization` | disbands an organization, by its id |  | ✓ |
| `attach organization` | attaches an organization, by its id, to an HQ with a place for it, or moves it on to the next |  | ✓ |
| `detach organization` | detaches an organization, by its id, from its HQ |  | ✓ |
| `attachhero organization hero` | puts a hero from its side's pool at the head of a company, by the company's id |  | ✓ |
| `detachhero organization` | sends the hero leading a company, by its id, back to its side's pool |  | ✓ |
| `unpack x y [degrees]` | sends the selected packed building to unpack at x y, facing that far counter-clockwise from the map's x axis |  | ✓ |
| `build organization template x y [degrees]` | sends an organization, by its id, to put up a building of template at x y, facing that far counter-clockwise from the map's x axis |  | ✓ |
| `repair organization building` | sends an organization, by its id, to repair a building, by its id |  | ✓ |
| `cancelsite` | calls off the selected building site |  | ✓ |
| `look [hidden]` | says what the screen tells the person playing, in sections always in the same order: the time, the kingdom played, the camera, resources, objectives, what's been said since the last look, what's selected, the buttons, then the player's things, others' in sight and the buildings the fog shows as last seen; hidden, for developing, adds what the fog hides |  | ✓ |
| `time` | says how far into the match it is, in seconds of game time |  | ✓ |
| `record [file]` | says how many steps the match has played, how many orders it's carried out and its hash, which copies of a match share while they've played out the same way; given a file, keeps the match so far there as a film, for tgserver to play again |  | ✓ |
| `gamespeed [speed]` | runs the game that many times as fast, 0.05 to 16; without, says how fast | ✓ |  |
| `gamepause [1/0]` | pauses or resumes the game; without, switches | ✓ |  |
| `set setting true\|false` | changes a user setting the console can, e.g. ViewShowSubtitles | ✓ |  |
| `toggleuvar setting` | switches a user setting the console can, e.g. ViewShowSubtitles, from true to false or back | ✓ |  |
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
| `missionwon kingdom` | has a kingdom, by name or id, win the match |  | ✓ |
| `missionlost kingdom` | has a kingdom, by name or id, lose the match |  | ✓ |
| `objects [kingdom \| template ...]` | lists the buildings, organizations and flares on the map, each with its template, id, kingdom and place, and whether it's moving; given kingdoms, by name or id, or templates, only those, a word that names a kingdom taken as one |  | ✓ |
| `triggers [id]` | lists the map's triggers, each with its id, its name, whether it's active or repeats and when it last ran; given an id, that one with its events, conditions and effects |  | ✓ |
| `stranded` | lists the units standing where they'd have no room if the match were saved and loaded: off the map or on ground they can't cross |  | ✓ |
| `trace [id \| off]` | logs a line each tick on a unit, by its id, or on each member of an organization, by its id: where it is, whether it's moving or why not, its route and what it's driving through; off stops; without, says what's traced |  | ✓ |
| `stuck [id]` | lists the units that have had a route for a while without leaving where they stand, each logged as a warning as it's found, with why; given a unit's or an organization's id, says how its move, or each member's, stands |  | ✓ |
| `destroyselected` | destroys the selected organizations | ✓ | ✓ |
| `advance seconds` | plays that much of the game at once, paused or not, and says the game time it's reached |  | ✓ |
| `perf [clear]` | says how long the match's frames have taken and how many ticks each played, then how long ticks have taken and their slowest parts, in the game's copy of the match and any host's here, since the match began; clear starts again |  | ✓ |
| `fog` | lifts the fog of war from the screen, or lays it again | ✓ | ✓ |
| `sun [preset]` | lights the map with a lighting preset's colours at once, by its id, e.g. sun_dusk, as a trigger setting the sun's colours would; without one, lists them |  | ✓ |
