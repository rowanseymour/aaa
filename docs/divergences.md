# Intentional divergences

Where this project deliberately looks or behaves differently from the original game. Anything
not listed here that differs is a bug.

Rules stay the original's: a divergence here may change how the game is shown or
controlled, never what a match plays out to.

When adding one, say what differs and why, and link the code that does it rather than
restating its numbers.

## Interface

The interface is our own: it offers the same screens, information and controls as the
original's, laid out much the same, but drawn in its own style rather than with the
original's bitmaps and window chrome. Differences in look alone aren't listed here;
differences in what you can see or do are.

- **Card buttons.** The button under a regiment's card shows the icon of the order it
  gives, Run or Rout, where the original's shows the same picture for both. See
  [object_display.rs](../crates/tgclient/src/hud/modern/object_display.rs).
- **Experience.** Ours shows the side's experience without its ceiling, which is the
  same for every shipped general, and blinks it once it's reached, since what's
  earned past it is lost. See
  [special_ops.rs](../crates/tgclient/src/hud/modern/special_ops.rs).
- **Formation keys.** Alt with a digit puts the selection in that formation. The digits
  alone save and select control groups, as in the original.
- **Formation picker.** Ours shows the selection's formation as one icon on the object
  display's title, which opens the formations to choose from. Where the selection is in
  different formations, it marks the ones they're in rather than lighting none. See
  [object_display.rs](../crates/tgclient/src/hud/modern/object_display.rs).
- **Group strip.** Ours is always open, with no button to close it, and an empty
  group's slot shows the key that selects it. See
  [groups.rs](../crates/tgclient/src/hud/modern/groups.rs).
- **Idle buttons.** In both interfaces they show or hide as soon as there's something
  for them to step through, rather than up to a second late. See
  [idle.rs](../crates/tgclient/src/idle.rs).
- **Order facing.** A move or guard dragged out to face a way turns to it as in the
  original, but nothing is drawn along the drag while it's held. See
  [facing.rs](../crates/tgclient/src/facing.rs).
- **Politics button.** In both interfaces the button is lit exactly while the politics
  panel is open. The original's flips with each press whatever closed the panel, so
  closing it with Backspace leaves the button lit. See
  [politics.rs](../crates/tgclient/src/politics.rs).
- **Politics window.** Politics opens in a window like the objectives', which holds
  the match still and takes another's place, rather than a panel left open
  beside the others, to keep it off the screen while playing. See
  [hud/modern/politics.rs](../crates/tgclient/src/hud/modern/politics.rs).
- **Save times.** A save's preview gives the time it was saved as year, month, day
  and 24-hour time in the system's time zone, rather than in the system's own date
  and time format. See [load.rs](../crates/tgclient/src/campaigns/load.rs).
- **Teams dropdown.** A team setup worked out more than one way is listed once,
  where the original can list it twice (`7` on AA's random maps). See
  [presets.rs](../crates/tghost/src/presets.rs).

The original's own in-match interface can be chosen instead (see [New options](#new-options)),
drawn from its layouts and its nations' skins. It and the view under it are kept at
the layouts' 4:3 shape, as large as fits the window and centred between black bars,
where the original stretches them to fill the screen. See
[hud/original](../crates/tgclient/src/hud/original/mod.rs). Text in a Windows face the
data names but doesn't hold, such as Arial, is drawn in a stand-in of the same
metrics from this project's [data](../data/common/Fonts/system.tgi), so its glyphs
differ a little in shape and hinting.

## View

- **First frame.** The loading screen stays up until the match's first tick has
  played, so the map is first seen after its start-up triggers have run. The original
  shows the map as play begins, so depending on timing it can flash a frame of how
  it stood before play began (Berlin's daylight before its trigger turns it to
  night). See [loading.rs](../crates/tgclient/src/loading.rs).
- **Loading pictures.** The loading screen's pictures keep their shape, centred
  between the black bars above and below, where the original stretches them across
  a wider window. The space either side takes a very dark shade of the picture beside
  it. See [loading.rs](../crates/tgclient/src/loading.rs).
- **Videos.** A video keeps its shape, as large as fits and centred between black
  bars, where the original stretches it across a wider window. See
  [video.rs](../crates/tgclient/src/video.rs).
- **Widescreen.** The original always renders a 4:3 view, stretched to fill wider
  screens. With our own interface, we keep the window's true aspect, with the same vertical view as the
  original, so a wider window sees more of the map to each side rather than stretching
  it. At the same zoom this reads as being zoomed out further. See
  [camera.rs](../crates/tgrender/src/camera.rs).
- **Shadows.** Every model casts a shadow from the sun onto everything, by shadow
  mapping, which needn't match what the original shades or the shapes it gives. A
  shadow takes away the share of the sun's light the data's `DynamicShadowSunModulate`
  gives, as the original's do. See [lib.rs](../crates/tgrender/src/lib.rs).
- **Portrait lighting.** The original lights a portrait's skinned shapes by the map's sun
  and its other shapes by a white light of the portrait's own. Here a face's portrait is
  lit wholly by the sun, and a fitted model wholly by the white light, since one view's
  light can't be kept to some of its shapes. So an officer's breath and snow take the
  night's colours too. See [portrait.rs](../crates/tgrender/src/portrait.rs).
- **Dimming.** The sun's dimmer, and the darkening while paused, dim skinned units
  as they do everything else, where the original leaves skinned units at full light:
  the sun is one light here, which can't be kept from some models. See
  [sunlight.rs](../crates/tgclient/src/sunlight.rs).
- **Fidgets.** Idle men always fidget. The original lets the `CharacterFidget` game
  variable turn them off, which the stock data never does. See
  [stances.rs](../crates/tgsim/src/stances.rs).
- **Plane attitude.** Planes always turn their noses smoothly between steps and bank
  into their turns, as the original does with its `ViewInterpolation` setting on, the
  shipped default; there's no setting to turn that off. See
  [deliveries.rs](../crates/tgclient/src/deliveries.rs).

## New options

Options the original doesn't offer, all in the Video tab's Basic section:

- **Window:** windowed, borderless or fullscreen.
- **Anti-aliasing:** how the map's edges are smoothed.
- **Interface Scale:** draws the interface larger or smaller, for high-resolution
  screens.
- **Interface:** our own in-match interface, or the original's.

The options chosen are kept in a TOML file of this project's own, in the platform's
usual folder for a program's settings, rather than in the original's files in the
game's folder: the original, installed alongside, keeps its own options, which ours
needn't match. The file can also turn subtitles on or off, which the original
leaves to a data file's variable. See [saved.rs](../crates/tgclient/src/saved.rs).

An option takes effect as soon as it's changed, and the options have no Cancel,
where the original applies the whole page when its Ok is pressed.

The Game Speed slider sets the match's speed, as the speed keys do, where the
original's only shows it and moving it changes nothing. See
[options.rs](../crates/tgclient/src/options.rs).

The Camera Scroll Speed slider's setting is kept with the other options. The original
keeps only the starting speed it gives, so after a restart its slider is back at the
data's top speed while scrolls still start at the speed last chosen. See
[saved.rs](../crates/tgclient/src/saved.rs).

## Campaigns

- **Reorganization by trigger.** A trigger using an operation that can be summoned
  only once at a time, such as Reorganization, does nothing, where the original
  crashes. See `operate_by_trigger` in
  [experience.rs](../crates/tgsim/src/experience.rs).
- **Subtitles without sound.** A spoken line's subtitle lasts as long as its sound
  file, measured from the file itself, so subtitles show with no sound device too,
  `--headless` included. The original measures through its sound output, so with no
  device every such line measures nothing and shows no subtitle. See
  [subtitles.rs](../crates/tgclient/src/subtitles.rs).
- **The last mission.** Winning a campaign's last mission goes to its debriefing,
  where the original cuts to the credits.
- **Progress.** Kept in the original's progress files, but in a `CampaignSave` folder
  beside the options file rather than the game's user folder, for the same reason
  as the options. The campaign last chosen and the dismissed suggestion to play
  the campaign before are kept with the options, where the original keeps them in
  its preferences and user settings files.

See [campaigns.rs](../crates/tgclient/src/campaigns.rs).

## Data

- **Refused blocks.** A block that doesn't read is skipped on its own, where the
  original also skips the rest of its file. Here, a block that doesn't read is most
  often one this project's types don't read yet, not a fault in the data, so ending
  its file would drop stock content. Only data the original refuses plays out
  differently. See `logged` in [lib.rs](../crates/tgdata/src/lib.rs).
- **The user's documents data folder.** A source in the Windows documents folder
  (`%USERDATA%/data/`) isn't read, as other systems have no folder to match it.
  Loose files go in the install's `data/` or `Userdata/` instead. See `sources` in
  [lib.rs](../crates/tgdata/src/lib.rs).
- **Random map picks past the end.** Where rounding leaves a weighted pick past the
  end of its list, which some of AA's scenery lists can do on rare draws, the original
  quits with a fatal error; here nothing is picked and generation carries on. See
  `pick` in [placement.rs](../crates/tgmap/src/generator/placement.rs).
- **Learning's scale-over-duration settings.** A computer player weighs its notes by
  its current mood's `recruit_scale_over_duration` and `cv_scale_over_duration`. The
  original reads them once from the first mood that needs them and keeps those values
  for every computer player until the program closes. Every shipped mood has the same
  values, so stock data plays out the same either way. See
  [learning.rs](../crates/tgsim/src/computer/learning.rs).

## Multiplayer

Matches between machines work as the original's do: every machine plays its own copy
of the match, and a host decides what the match is given and when. How the machines
talk is our own, so this project and the original can't join each other's matches.

- **Protocol.** The messages are ours, not the original's. See
  [protocol.rs](../crates/tghost/src/protocol.rs).
- **Transport.** Machines connect over QUIC, which is encrypted, rather than the
  original's networking. See [quic.rs](../crates/tgnet/src/quic.rs).
- **Recorded matches (films).** A match can be recorded and played again, as in the
  original, which calls a recording a film. Ours are kept in a format of our own, and
  the original's aren't read. See [film.rs](../crates/tghost/src/film.rs).
- **No Internet games.** The original found and joined Internet games through an
  online service that no longer runs, and there are no plans to support them.
  The Multiplayer menu keeps its Internet button, greyed out. See
  [menu.rs](../crates/tgclient/src/menu.rs).
- **A server with no window.** `tgserver` hosts a match without playing in it;
  the original's host is always one of the players.
- **Nickname.** Set in the Gameplay tab rather than a Network tab of its own, or
  with `--name`. See [options.rs](../crates/tgclient/src/options.rs).
- **Pausing.** The host alone decides who may pause and unpause, timing the
  minutes after a vote by its own clock, where the original has each machine time
  them and so can split right at the mark. See
  [pausing.rs](../crates/tghost/src/pausing.rs).

## Tools

- **Console.** A command console, also reachable over a local port, for testing and
  scripting; the original has none. See [its commands](console.md).
- **Telling a thing to use an ability.** The original's script command for it is a
  developer's one; here it's the console's `ability`, one of its aids for developing the
  game. See [its commands](console.md).
- **Fog of war override.** `--fog` sets how much the fog hides, for testing.
- **Watching computer players.** `--side 0` gives every side to a computer player,
  for testing them. See [lobby.rs](../crates/tgclient/src/lobby.rs).
