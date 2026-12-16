# CLAUDE.md

@README.md
@CONTRIBUTING.md

## Clean room

- Work from the game's behaviour and data files, never its code: nothing from
  disassembly or decompilation, and nothing that mirrors its structure.
- Never commit game files, extracted assets or anything derived from the
  executables.

## Engine

- Keep the engine data-driven: game-specific behaviour comes from the data
  files, not from code that checks which game it is.
- Name things by the data files' own terms (organization, faction, kingdom),
  not the game UI's.
- File formats are documented once: as Kaitai specs in `docs/formats/`, or in
  the reading crate's module docs. Elsewhere, link to them.
- Intentional differences from the original go in `docs/divergences.toml`.
- Before giving behaviour a number or switch, check whether the data has a
  key for it: `tgdata coverage` lists the keys nothing reads yet.

## UI

- When playing in original interface mode, the goal is a pixel perfect copy
  as much as is feasible.

## Specs

- Look rules up in [docs/spec](docs/spec/README.md) with `tools/spec.py`
  rather than reading whole specs.

## Running

- Run the game with `--headless` when driving it from the console, so it
  opens no window and plays no sound. [docs/driving.md](docs/driving.md)
  says how to drive a match.

## Docs

- Say "this project" rather than its name, so a rename stays cheap.

## Commits and PRs

- Subjects are one imperative line saying what changes in play, e.g.
  "Recruit K2 companies at settlements".
- Call the games `AA` and `K2`, not Axis & Allies and Kohan II.
