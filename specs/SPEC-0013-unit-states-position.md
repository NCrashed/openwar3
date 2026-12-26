---
id: SPEC-0013
title: Unit life and mana, regeneration, facing and position
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (test maps)"]
---

## Behaviour

### Starting values

A new unit has full life. Max life follows SPEC-0009.

- Max mana: `manaN` of `Units\UnitBalance.slk` (or the map's value); for
  heroes plus 15 per point of intelligence (paladin, intelligence 17:
  255; demon hunter, 16: 240).
- Starting mana: `mana0` for non-heroes (sorceress: 75 of 200); heroes
  start with full mana.
- Units without mana read 0 for both.

### SetUnitState and SetWidgetLife

- `UNIT_STATE_LIFE`: values above max life are clamped to max life.
  A value of **0.405 or less kills the unit** (0.406 does not), also
  negative values. The death happens inside the call: death event
  triggers run before `SetUnitState` returns. A dead unit reads life 0
  and `IsUnitType(u, UNIT_TYPE_DEAD)` is true.
- `SetWidgetLife(u, x)` behaves the same for units.
- `UNIT_STATE_MANA`: clamped to 0..max mana. Units without mana stay at 0.
- `UNIT_STATE_MAX_LIFE` and `UNIT_STATE_MAX_MANA` cannot be set: the call
  does nothing (max life 420 stayed 420 after setting 500, and life 480
  was then clamped to 420).

### Regeneration

Life and mana regenerate continuously, every game tick (0.005 s of game
time, SPEC-0002), at a constant rate per second:

- Life of non-heroes: `regenHP`, when `regenType` allows it: `always`;
  `night` only at night (a demon hunter regenerated only its strength
  part at 12:00); `blight` only on blight (a ghoul off blight: 0).
- Life of heroes: `regenHP` (under the same `regenType` condition) plus
  0.05 per point of strength (paladin: 0.25 + 22 * 0.05 = 1.35 per s).
- Records of the `blight` regeneration (read in `c-SEA-4`): a unit with
  `regenType` `blight` holds one rate record for it while the
  regeneration applies (ghoul: rate 2.0 per s, no end time; the four
  Undead start units take theirs at 2.0, a trained unit at its
  training). The condition is tested every 2.0 s from the record's
  creation; when it no longer holds, the record is freed (deferred, at
  the start of the next tick, before the timers), with no other record
  taken. The seven Undead attack members lost theirs at 169.426804
  (three ghouls), 169.995621, 170.429718 (Crypt Lord, record taken at
  154.428558), 171.427643 and 171.432632, always an even number of
  seconds after the creation, while walking away from their base
  (vector `c-SEA-4.blight-regen-frees-167-172.tsv`). The condition is
  the blight flag of the pathing cell under the unit's place (the
  cell floor(place / 32), the blight that `IsPointBlighted` reports; one
  point only). It fits all seven: each record went at the first 2 s
  test after the unit's cell lost the flag (Crypt Lord: cell clear
  from 168.588455, test at 168.43 still on blight, freed at the test
  of 170.43).
- The blight of the cells is set in whole terrain tiles (4 x 4 cells,
  128 x 128). In `c-SEA-4` the Altar of Darkness at (9312, 5152) added
  22 tiles between 95.0 and 100.0 (most likely at its completion, not
  read), and nothing
  changed from 100.0 to 170.43 there: no growth. Its edge lies 882 to
  968 from the altar's centre (east edge at x 10240), farther than
  its `Abli` area of 768. The rule that picks the tiles was not found:
  "all four corners of the tile within 992.5 .. 996.6 of the centre"
  fits these 22 tiles, but no data value gives that radius (vector
  `c-SEA-4.blight-cells-2.5-170.43.tsv`).
- Mana of non-heroes: `regenMana` (sorceress: 0.6667 per s).
- Mana of heroes: 0.05 per point of intelligence only; the `regenMana`
  value of the hero's data is not added (paladin: 0.85 per s, demon
  hunter 0.80, keeper of the grove 0.90).

The per-strength and per-intelligence constants are the game's gameplay
constants (0.05); the 25 life and 15 mana per point are likewise.

**Arithmetic.** For a footman the life read after `n` ticks since
`SetUnitState(LIFE, v0)` is `add(v0, mul(rate, e))` with
`e = mul(i2r(n), dt)` (or `dt` added `n` times; both give the same
values here), `rate = 0.25`, `dt = 0x3BA3D70A`: the value is computed
from the starting value and the elapsed time, not by adding a portion
All 60 measured ticks match; `SPEC-0013-regen-samples.tsv` lists the
measured values.

**Heroes: restart after an attribute change.** When a hero is created, and
whenever its strength changes (`SetHeroStr`), its life regeneration is
restarted 0.0001 s later (the shortest timer delay of SPEC-0002) at the
new rate; in between it does not regenerate. At creation the same holds
for mana. So the first step after creation, or after a strength change,
covers 0.0049 s instead of 0.005 s: paladin life +867 units of the last
place instead of 884 or 885, footman-based hero `'Hf00'` 160 instead of
163 or 164, paladin mana 4367 instead of 4456; after `SetHeroStr(30)` the
paladin's life step was 1123 instead of 1147, while its mana step was
normal. Non-heroes (footman, sorceress) and heroes whose state is set
0.5 s after creation show full first steps. That intelligence changes
restart mana regeneration in the same way is an inference, not tested.

**The stored record.** Read in the game for the heroes of `c-SAK-1`.
Mana (and life) is kept as a value `v`, a rate `r` per second and a
stamp `s` on the world clock (SPEC-0018). It reads as `v + r * (clock -
s)`, clamped to 0 .. max. A change re-bases it: the current value goes
into `v`, the clock into `s`, then the change is applied. The rate is
a running float sum of parts. A change of the regeneration (a level-up
or an attribute change) adds the new part at once (mountain king: 0.9
+ 1.0 = 1.9) and removes the old part 0.0001 s later on the world clock
(1.9 - 0.9 = `0x3F7FFFFE`, not 1.0). That removal sets the stamp
without folding in the elapsed 0.0001 s, which is why no regeneration
is seen in between (above). A cost is taken from the re-based value. A
hero hidden by Mirror Image has his mana rate set to 0 (no fold of the
0.0001 s either) and his life rate dropped to 0.25 while hidden. At his
return his level's parts are added again (mana rate exactly 1.0 for the
blademaster).

**Cost watches.** Each ability with a mana cost keeps a watch on the
mana at its cost. A watch is checked on a schedule of the world clock
(at the start of a tick's processing): every 4.0 s, re-set to re-base
+ 4.0 at every re-base of the record (a rate change, a cost). When the
crossing is nearer, the next check comes where the value reaches cost +
0.1: interval `(cost + 0.1 - value) / rate` if that is below 4.0. A
check that finds the cost passed fires: the ability makes a new watch
(for the other direction) and the old one is freed (SPEC-0024). A cast
that takes the mana below a cost makes the watch anew at once. Read in
`c-SAK-1`: the mountain king's Storm Bolt watch, made at 22.397242, was
checked at 26.397 and set anew at the level-up's re-base 30.256021 to
34.256020. At 38.256020 the value was 73.972742 at rate 0.8999999, so
the interval was (75.1 - 73.972742) / 0.8999999 = 1.252509. It fired at
39.508526, about 0.1 s after the mana passed 75. The blademaster's,
checked at 52.478168 (71.972824, rate 1.0), got 3.127174 and fired at
55.605343.

**Cost watches: the two limits, and a re-base near the crossing.** Read in
`c-SEA-4` for Blood Mage 42608 (vector
`c-SEA-4.bloodmage42608-mana-180-251.35.tsv`). A watch looks in one
direction: while the mana is below the cost it waits for cost + 0.1
(Flame Strike: 135.1), while it is above for a fall below cost - 0.1
(134.9; Siphon Mana, cost 10: 9.9).

The test for a nearer crossing is made at a re-base too, with the value and
rate after it: the next check is `min(4.0, (cost + 0.1 - value) / rate)`
after the re-base. The watch for 135.1, made by the cast at 191.959854, is
re-based by the level gain (the last time at 249.939377: value 133.712418,
rate 1.2). (135.1 - 133.712418) / 1.2 = 1.156318, so it is due at 251.095695
and fired at 251.095688. A full step of 4.0 s would give 253.939.

**A level gain, in order.** Same hero, level 2 -> 3 at 249.939285, inside
the event of the kill:

1. Life: maximum and value up, its new regeneration part.
2. Mana: re-base (88.712425), maximum + 15 per point of intelligence (21 ->
   24: 315 -> 360), value + the same 45 (133.712418, not rounded, no
   fraction kept), the new part (0.05 x 24 = 1.2) added: rate 2.25.
3. The computer player spends the skill point (Siphon Mana): the ability and
   its watch at 9.9.
4. 0.0001 s later, 249.939377: the old part is removed, rate 1.2.

**Night.** For `regenType` `night` it counts as night while the
clock runs from 18.01 to 6.01 hours (not from 18 to 6). With the clock
running (`GAME_STATE_TIME_OF_DAY` advancing, at time-of-day scale 0.5, 1
and 2), an archer (`earc`, `regenHP` 0.5) started to regenerate at the
first tick whose hour was above 18.01 (18.0101 to 18.0105, the tick
before at 18.00995 or 18.00999 had no gain) and stopped one tick after
the hour passed 6.01 (last tick with a gain at 6.0102 to 6.0105).
When the script jumps the hour with `SetFloatGameState` while the clock
is suspended (`SuspendTimeOfDay(true)`), the result is not a function
of the new hour alone: hours up to 6.001 and from 18.001 on always gave
night after a night hour, and 6.01 to 17.9 day after a day hour, but
for example 18.0 gave day after 12 and night after 0, 17.999 night after
18.001 and day after 0, and 18.001 day after 17.999 (open question 4).
In every such case the unit kept the same state for the whole second
measured.

**Hero attributes.** `SetHeroStr`, `SetHeroAgi` and `SetHeroInt` take
effect at once. `permanent` decides how life and mana follow. With
`true` they change by the difference, as below. With `false` they keep
their fraction of the maximum, rounded to a whole number, as with an
item (SPEC-0034): life 300 of 650, strength 22 -> 30, `false`: 392 of
850; mana 100.17 of 255, intelligence 17 -> 30, `false`: 177 of 450.
The attribute natives return the new value either way.

- Max life is `100 + 25 * strength` and max mana `15 * intelligence` for
  the paladin (base 22 strength: 650; 17 intelligence: 255), with the
  strength and intelligence including item bonuses. Agility changes
  neither.
- Life changes by the same amount as max life: from 325 of 650, strength
  22 -> 30 gave 525 of 850; a full hero stays full. If that would leave
  less than 1, the life becomes 1 (300 of 650 and strength 10: life 1 of
  350; also from 299, 301, 10 and 1 life). Mana changes in the same way
  but stops at 0 (100 of 255 and intelligence 2: 0 of 30; then
  intelligence 40: 570 of 600).
- Strength may go to 0 (max life 100) and below: at -5 the max life and
  the life become -25 and the hero dies inside the call (its death event
  runs before `SetHeroStr` returns; later reads give life 0).
- Setting the same value again changes nothing.
- Items with attribute bonuses (`rst1` +3 strength, `rin1` +3
  intelligence, `rag1` +3 agility) count at once when added with
  `UnitAddItemById`: `GetHeroStr(h, true)` 25 and `GetHeroStr(h, false)`
  22, max life 725, max mana 300. A dead hero takes no items.

### Facing

- `CreateUnit` takes the facing in degrees modulo 360 into 0..360:
  400 -> 40, -90 -> 270, 720.5 -> 0.5.
- The facing is stored in radians. Setting a facing `a` (degrees) stores
  `r = mul(a, 0x3C8EFA35)` (pi/180); if `|r| >= 2 pi` (`0x40C90FDB`),
  `r = mul(frac(mul(r, recip(2 pi))), 2 pi)` (`frac` keeps the sign,
  SPEC-0004); then, if `r < 0`, `r = add(r, 2 pi)`. `GetUnitFacing`
  returns `mul(r, 0x42652EE1)` (180/pi). This reproduces all 30 tested
  values bit for bit: 33.3 -> 33.299995 (`0x42053332`), 40 -> 39.999996,
  360 -> 359.99997 (not reduced: `mul(360, pi/180)` is just below 2 pi),
  400 -> 40.000019, -90 -> 270.0, -0.001 -> 359.99899, -1000.25 ->
  79.749939, 10000.7 -> 280.70065.
- `SetUnitFacing` sets the unit's heading (SPEC-0018) at once; the
  facing that `GetUnitFacing` returns then turns towards it over time.
  `GetUnitFacing` changes only at the unit's updates, every 6 ticks
  (0.03 s); the first change came 3 to 6 ticks after the call, depending
  on the phase of the update cycle. The turn speed is set by the
  `orientInterp` column of `Units\UnitData.slk` (field `uori`), not by
  `turnRate` (custom types with `turnRate` 0.1 to 3.0 turned exactly
  like the footman; `uloc` with `turnRate` 0.2 turns like the footman,
  which has 0.6, because both have `orientInterp` 0).
- `SetUnitFacing` on a unit walking a `move` order has no effect at all:
  footmen given `SetUnitFacing` 90, 200 and 0 (and 30 for another one)
  at ticks 100, 400 and 700 of their walk had bit for bit the same
  positions and facings at every tick as without the calls.

### Facing turn rule

The facing `F` (radians, in `[0, 2 pi)`) turns towards a target angle
`H`: the unit's stored heading, which `SetUnitFacing` sets and which a
walking unit sets at every update to the direction of its velocity
(SPEC-0018, "Movement arithmetic"). The unit also keeps the facing step
`w` of the previous update (signed, 0 when the facing is at rest). All
operations are those of SPEC-0004 and SPEC-0011; `2 pi = 0x40C90FDB`.
At every update:

1. `d` = the signed difference from `F` to `H`, taken the shorter way,
   computed exactly as the heading difference of SPEC-0018 ("Angle
   difference") with `H` as the target angle and `F` as the current
   angle. `r = |d|`.
2. If `r < 0.001` (`0x3A83126F`): `F = H`, `w = 0`, done.
3. `w = add(w, s)` if `d >= 0`, else `add(w, -s)`.
4. The limit `c = min(m, r)`; if `r < R` (strict), then
   `q = div(r, R)` and `c = mul(c, pow(q, P))` (`pow` of SPEC-0011).
5. If `|w| > c`, `w` is set to `c` with the sign of `w`.
6. `F = add(F, w)`. If `|F| >= 2 pi`, `F` is replaced by
   `mul(frac(mul(|F|, div(1.0, 2 pi))), 2 pi)` with the sign of `F`,
   where `frac` is the fractional part (for the values that occur, `F`
   between `2 pi` and `2 pi + 0.3`, this is
   `mul(sub(mul(F, div(1.0, 2 pi)), 1.0), 2 pi)`, which is not the same as
   `sub(F, 2 pi)`). Then, if `F < 0`, `F = add(F, 2 pi)`.

`GetUnitFacing` returns `mul(F, RAD)` with `RAD = 0x42652EE1`
(SPEC-0011).

The constants by `orientInterp` (column `orientInterp` of
`Units\UnitData.slk`, field `uori`; values 9 to 15 behave as 0):

| `orientInterp` | `s` | `m` | `R` | `P` | Example units |
|---|---|---|---|---|---|
| 0 | `0x3D8F5C29` (0.07) | `0x3E4CCCCE` (0.2) | `0x3E4CCCCE` (0.2) | 0.25 | `hfoo`, `hpea`, `hmil` |
| 1 | `0x3CF5C290` (0.03) | `0x3DCCCCCE` (0.1) | `0x3E4CCCCE` (0.2) | 0.25 | `hmtt`, `hgry`, `hmtm` |
| 2 | `0x3C75C290` (0.015) | `0x3ECCCCCE` (0.4) | `0x3F4CCCCE` (0.8) | 0.25 | `hgyr`, `hsor` |
| 3 | `0x3BA3D70A` (0.005) | `0x3DCCCCCE` (0.1) | `0x3F99999A` (1.2) | 0.5 | ships (`hbot`, `hdes`), `nadk` |
| 4 | `0x3D23D70B` (0.04) | `0x3E19999A` (0.15) | `0x3F99999A` (1.2) | 0.6 | `hkni`, `Hamg` |
| 5 | `0x3D4CCCCD` (0.05) | `0x3E3851EC` (0.18) | `0x3F99999A` (1.2) | 0.6 | `ogru`, `Hpal` |
| 6 | `0x3DCCCCCE` (0.1) | `0x3E99999A` (0.3) | `0x3F4CCCCE` (0.8) | 0.4 | - |
| 7 | `0x3B449BA6` (0.003) | `0x3DA3D70B` (0.08) | `0x3F99999A` (1.2) | 0.5 | - |
| 8 | `0x3A83126F` (0.001) | `0x3D4CCCCD` (0.05) | `0x3FB33334` (1.4) | 0.5 | - |

`P` is `0x3E800000` (0.25), `0x3F000000` (0.5), `0x3F19999A` (0.6) or
`0x3ECCCCCE` (0.4). Several constants are not the nearest float to the
decimal value (0.2 is `0x3E4CCCCE`, not `0x3E4CCCCD`); use the bit
patterns. Read from the memory of the running game.

So the brake of step 4 is `min(m, r) * (r / R)^P`: for `orientInterp`
3, 7 and 8 this is the closed form found earlier from measurements
(`sqrt(m^2 r / R)` for `r >= m`). The measured table
`SPEC-0013-facing-brake.tsv` agrees with it and is kept only as data;
the formula replaces it.

The rule reproduced bit for bit the facing of a walking footman at every
update of its first turn (target 20.56 degrees: facings 0.07, 0.21,
0.3482... radians, then the snap; see SPEC-0018, Verification 5), read
from the game's memory.

Footman, 0 -> 180 degrees: steps of 0.07, 0.14, then 0.2 radians, the
brake from about 11.5 degrees (0.2 radians) before the end, last values
179.954, then 180.0 after 0.705 s.

### Position

- `CreateUnit` places the unit at `floor(4x) / 4`, `floor(4y) / 4` on open
  ground (-1000.3 -> -1000.5, 100.37 -> 100.25, -2999.9 -> -3000).
- **Occupied ground.** The new unit is compared with the units that
  already stand (also paused ones). Each unit covers the footprint of
  its size class (SPEC-0020, "Size classes and footprints") around its
  path cell `(floor(x / 32), floor(y / 32))` in path cells. If the
  footprint of the new unit at the snapped point overlaps no other
  unit's footprint, the unit stays at the snapped point. Otherwise it is
  moved to the first free cell of a search in rings around its own cell
  `(cx, cy)`:
  1. Ring `n` (`n = 1, 2, ...`) is the border of the square
     `L = cx - n`, `R = cx + n`, `B = cy - n`, `T = cy + n`.
  2. Its cells are tried in the order bottom `(L + 1, B)` .. `(R, B)`,
     right `(R, B + 1)` .. `(R, T)`, top `(R - 1, T)` .. `(L, T)`,
     left `(L, T - 1)` .. `(L, B)`. This is the order of SPEC-0027
     ("Where the new unit appears") with the bottom side first.
  3. A cell is free when the new unit's footprint at that cell overlaps
     no other unit's footprint. The unit is placed at the centre of the
     first free cell, `((c + 0.5) * 32)` in each axis, in world units
     relative to the path grid.
  The facing has no effect on the search.
  Example (c-RZJ-1): an Ogre Lord (class 3) stands at (450, 0), path cell
  (14, 0), footprint x 12..15, y -2..1. `CreateUnit` of an ogre (class 3)
  at (550, 120), cell (17, 3), footprint x 15..18, y 1..4, overlaps it.
  Ring 1: (17, 2) and its predecessor (16, 2) overlap. (18, 2) is free,
  so the ogre stands at (592, 80). An ogre at (550, -120), cell (17, -4),
  footprint y -6..-3, does not overlap and stays there.
- `SetUnitX`, `SetUnitY` and `SetUnitPosition` store coordinates relative
  to the world's lower left corner (`GetWorldBounds`, SPEC-0008) in the
  engine arithmetic: `x' = sub(add(x, -minX), -minX)` with truncation, so
  -1000.3 reads back as -1000.30078 and -1200.7 as -1200.70020 on a map
  with `minX = minY = -12288`.
- `SetUnitPosition` keeps the unit inside the world shrunk by 32 on each
  side: (50000, 50000) gave (12256, 12256).
- `SetUnitX` and `SetUnitY` do not clamp. `X` values from -30000 to
  50000 and `Y` values up to 50000 kept the unit alive and readable.
  **A `Y` of `minY - 32` or less (-12320 here) hangs the game** (-12319
  works). `CreateUnit` at (50000, 50000) also hung the game.
  An implementation should not hang; maps cannot rely on these cases.

## Edge cases

- Death through `SetUnitState` runs the unit's death triggers
  synchronously (see SPEC-0009 for the order).

## Open questions

1. (Resolved: the brake is given by the formula of "Facing turn rule".)
2. A thread resumed after `TriggerSleepAction` that sets life and starts
   a 0.005 s periodic timer reads no regeneration at the first expiry
   (all unit types), unlike a thread run from a timer trigger.
3. (Resolved for other units: see "Position", occupied ground.) Placement
   on unpassable terrain and near buildings was not tested; it is
   expected to use the same free-cell test with the pathing map.
4. How jumps of the hour with a suspended clock decide between night
   and day (above), and the regeneration types `day` and `blight`.
5. Whether `permanent` of `SetHeroStr` and its kind changes more than
   the rule for life and mana (for example at a later level-up).

## Sources

- Test maps on 1.27b under Wine, single player, 2026-10-17, in the
  analyst workspace. Values printed with `R2SW` and as bit patterns.

## Verification

1. Starting values and the `SetUnitState` cases above, with footman,
   sorceress, paladin, demon hunter and peasant.
2. Regeneration sampled every 0.005 s for 60 ticks:
   `SPEC-0013-regen-samples.tsv`; every 0.05 s for 2.5 s for six types
   (rates as listed).
3. Positions and facings as listed; `SetUnitY(u, -12319)` works,
   `SetUnitY(u, -12320)` hangs.
4. **Night.** Archer at 50 life, the hour set every second (clock
   suspended) to 12, 0, 5.99, 6.0, 6.01, 17.99, 18.0, 18.01, 23.99, 3,
   9, 21: gain 0 at 12, 6.01, 17.99, 18.0, 9; 0.4975 in the other
   seconds. Clock running from 17.95 and from 5.95: as above.
5. **Hero attributes.** Fresh paladins at the life given, then
   `SetHeroStr` to the value given: 300 / 10 -> 1 of 350; 650 / 10 ->
   350 of 350; 650 / 0 -> 100 of 100; 650 / -5 and 100 / -5 -> dies;
   10 / 21 -> 1 of 625; 0.5 / 22 -> unchanged; 650 / 23 -> 675 of 675;
   325 / 30 -> 525 of 850.
6. **Occupied ground.** A paused blocker at a cell-aligned point (and
   at offsets (16, 16) and (8, 24) inside the same cell), then units
   created at offsets in steps of 4 along x and y, each removed after
   its position is read. Pairs: ogre/ogre, footman/footman, ogre and
   footman both ways, peasant/peasant, knight/knight, nwlg (collision
   47), noga (collision 64), and mixed pairs with footman
   and peasant. The moved range is the footprint overlap of the
   classes, the same for all offsets of the blocker inside its cell
   (ogre/ogre: new unit cells -3 .. 3 from the blocker's; knight
   blocker and footman: -1 .. 2). Landings: footman next to footman at
   cells (-1, 0) -> (-48, 48), (0, 0) -> (-16, -48), (1, 0) -> (80, -16),
   (0, -1) -> (16, -48), (0, 1) -> (48, 80) for a blocker at (0, 0); the
   same for facings 0, 90, 180 and 270. c-RZJ-1: the ogre at (550, 120)
   stands at (592, 80).
