meta:
  id: rcs
  title: Axis & Allies (2004) campaign progress
  file-extension: rcs
  license: MIT
  endian: le
doc: |
  One campaign's progress: which of its missions are open, locked or
  complete, whether it's complete, and the difficulty it's played at. The
  game keeps one per campaign, as `CampaignSave/<campaign id>.rcs` in its
  user folder. Packed with no alignment.

  The number of missions isn't stored: it's the campaign's in the data, so
  this spec takes every 8 bytes between the flag and the last field as one.
  How the game reads a file that doesn't fit is in the campaigns spec.
doc-ref: ../spec/campaigns.toml
seq:
  - id: version
    type: u4
    valid: 0
  - id: campaign_id
    type: string
    doc: The campaign's id in the data, e.g. `campaign_aa_allies`.
  - id: incomplete
    type: u4
    doc: Non-zero while any mission isn't complete.
  - id: missions
    type: mission
    repeat: expr
    repeat-expr: (_io.size - _io.pos - 4) / 8
    doc: One per mission, in the campaign's mission order.
  - id: difficulty
    type: u4
    doc: |
      The difficulty level's position among those the data defines, in
      their order; in AA 0 is Easy, 1 Normal and 2 Hard.
types:
  string:
    seq:
      - id: length
        type: u2
        doc: In UTF-16 code units.
      - id: value
        type: str
        size: length * 2
        encoding: UTF-16LE
  mission:
    seq:
      - id: version
        type: u4
        valid: 0
      - id: state
        type: u4
        enum: mission_state
enums:
  mission_state:
    0: open
    1: locked
    2: complete
