# Driving the game

A script or an agent can play a match through the game's driving port, from start to finish,
with no window open, doing only what a person playing can: pressing buttons, clicking the map,
pressing keys and looking at the screen. The way is the same for both games and for any map.

A run like that is a pure test: it proves a map can be played through fairly. Feature work and
bug fixing often need a scenario set up first instead, so with `--dev` the port also takes
cheats, such as raising things for any side or seeing through the fog. Without `--dev` each is
refused as a cheat, so a test can't lean on one by mistake.

## Starting a match to drive

Start the game with no window or sound and a port to drive it on, and keep its options in a
file of their own so the run leaves your settings and campaign progress alone:

```sh
./run.sh aa tutorial02 --headless --drive 4517 --options /tmp/drive/options.toml
```

Add `--dev` for the cheats, on the port and over MCP alike. `run.sh` builds the game and hands it the map and options, with the game folder from
`AA_INSTALL` (or `K2_INSTALL`) or `--data`. Run the built program (`target/release/aa`) with no
arguments for every option it takes. Requests can be sent as soon as the port accepts a
connection. The port isn't offered in a match another machine shares.

## Sending requests

Each line sent to the port is a request, a JSON object, answered with a line once what it did
shows on the screen; between answers come lines of what the screen says as it says it, such as
messages. [The driving module](../crates/tgclient/src/drive/requests.rs) says what can be
asked, which requests are cheats, and what comes back. Anything that can open a socket can drive the game, `nc` included:

```sh
printf '{"request":"pause","paused":true}\n{"request":"advance","seconds":30}\n{"request":"outcome"}\n' | nc 127.0.0.1 4517
```

Some builds of `nc` need `-N` to finish once their input ends. A connection can stay open for
many requests. They're run in the order they arrive, each once the one before has finished, so
a client that reads every answer before sending its next request always knows where the match
stands.

## Driving it over MCP

The game also takes the same requests as [MCP](https://modelcontextprotocol.io) tools, one for
each request, so an MCP client, such as a model's, can drive it. With `--mcp` alone it serves
the client that started it on stdin and stdout, and ends when that client goes:

```json
{"mcpServers": {"aa": {"command": "target/release/aa",
  "args": ["/path/to/Axis and Allies", "tutorial02", "--headless", "--mcp"]}}}
```

With a port, `--mcp 4518`, it serves a client attaching to it running, over HTTP at
`http://127.0.0.1:4518/mcp`. [The MCP module](../crates/tgclient/src/drive/mcp.rs) says what
a result holds, such as what the screen said since the call before, which the port sends as
lines between replies.

## Finding your way

`look` says what the person playing can see: the time, what they have, what's selected, the
buttons on screen, and the things they know of, with their ids, which clicks take. `ui` lists
the buttons alone, with why any dimmed one is dimmed.

To work out what a campaign mission waits for before playing it, print its triggers from the
map file with `tgck`, which the workspace builds alongside the game, taking the map out of the
game's `Data.rwd` first:

```sh
tgck extract "$AA_INSTALL/Data.rwd" /tmp/drive tutorial02.rmp
tgck triggers /tmp/drive/Maps/Campaign/tutorial02.RMP
```

## Playing it out

- **Time**: `advance` plays game time at once, however long, so a script needn't wait for it,
  and says the game time it got to.
- **Pausing**: the game plays on in real time between requests too, so something can happen
  after one and before the next. Pause it first, and the match moves only when `advance` plays
  it on.
- **Pressing what a player presses**: a mission's triggers often wait for the player to press a
  button, and the presses are heard as a player's. Playtesting a mission means pressing every
  step as a player would, on the buttons, then on what's on the map or a place there.
- **Setting up a test**: with `--dev`, cheats such as `create` raise things and change who plays
  whom. They get to a situation quickly but skip whatever a mission's triggers would have done
  on the way there, so use them to test a game rule, not a mission's flow.
- **Seeing it**: `screenshot` saves what the window would show, even with no window open.

## Playing a map from a script

[`tools/play.py`](../tools/play.py) plays a map until its mission ends, taking requests of what a
player does, such as selecting and moving, and of what they can see. Each request makes the
presses a player would, and answers once it's done. A script can use it as a Python module, or
anything can over stdin and stdout; its own help says how. It's how a model
[playtests a map](playtesting.md).
