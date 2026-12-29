---
id: SPEC-0032
title: Fog of war - what a unit reveals
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (test maps, memory of the running game)"]
---

## Behaviour

### The fog grid and its states

Visibility is kept per player on a grid of **fog cells** of 128 x 128,
the terrain tiles of `war3map.w3e`: cell `(i, j)` covers
`x0 + 128 i <= x < x0 + 128 (i + 1)` and likewise in y, with `(x0, y0)`
the lower left corner of the map (the offset in `war3map.w3e`; -12288,
-12288 on the 192 x 192 test maps). A point has the state of the cell it
lies in: `IsVisibleToPlayer`, `IsFoggedToPlayer` and `IsMaskedToPlayer`
sampled every 16 units changed only at multiples of 128.

A cell is in one of three states for a player:

- **masked** (black): never seen;
- **visible**: revealed at the last fog update;
- **fogged**: seen before, not visible now (cells left behind by a
  walking unit became fogged, test RWH).

### Updates

The fog is recomputed every **80 ticks** (0.4 s), in the ticks `k` with
`k - 1` a multiple of 80 (ticks 81, 161, 241, ...: the game time a
multiple of 0.4 s), for all units at once; at each update each unit
reveals the cells of its mask (below) placed on the cell it stands in
at that tick. Read in the running game: the reveals ran at the movement
clock 1.2, 1.6, 2.0, ... 16.8 s (ticks 241, 321, ..., 3361). A unit also
reveals at once when it is created (the units of the test, created in
tick 201, revealed in that tick). A script that reads the fog from a
0.005 s periodic timer sees the change in the tick after the update
(test RWG: counts `n` with `n mod 80 = 41`, the count being the tick
less 201, checked against the movement clock).

Late in a game the updates are no longer exactly at multiples of 0.4 s. They
come from a repeating timer of 0.4 s in the timed event queue: each due time is
the one before plus 0.4 in single precision, rounded towards zero (SPEC-0004).
From 0 this gives, exactly as read in `c-SEA-4`:

| Update | Queue time | World clock read in it |
|---|---|---|
| 423 | 169.198181 | 169.197189 |
| 424 | 169.598175 | 169.596359 |
| 425 | 169.998169 | 169.995529 |
| 426 | 170.398163 | 170.394699 |
| 427 | 170.798157 | 170.793869 |

So update 425 runs before the captains' checks of 170.000000 (queue time
170.000519).

### Dead units

A dead unit goes on revealing, from the place where it died and with the
radius it had, until its `death` time of `Units\UnitData.slk` has passed
(beetle `ucs1` 3.03, ghoul 1.67). The first fog update after that no longer
has its cells. Read in `c-SEA-4`:

| Unit | Dies | End of `death` | Last update with it | First without |
|---|---|---|---|---|
| beetle 39552 | 294.145111 | 297.175 | 296.791 | 297.189 |
| ghoul 42894 | 295.622498 | 297.293 | 297.189 | 297.587 |

The beetle was read as the unit that shows its cells at 295.996, 296.394
and 296.791; for the ghoul the rule fits the map of visible cells.

### Radius

A unit's radius in fog cells is its sight (`sight` of
`Units\UnitBalance.slk` by day, `nsight` at night) divided by 128 and
rounded to the nearest integer, halves up, and **at most 14**:

| Sight | Radius | Seen in |
|---|---|---|
| 350 | 3 | `ncrb` |
| 600 | 5 | `hpea` at night |
| 800 | 6 | `hpea` by day, `Hamg`, `hfoo` at night, `ehpr` at night |
| 900 | 7 | `Ekee` at night, `hgry` at night |
| 1000 | 8 | `espv` at night, `eden` by day |
| 1100 | 9 | `hgyr` at night |
| 1200 | 9 | `hmtm` at night |
| 1400 | 11 | `hfoo`, `hmtm` by day |
| 1600 | 13 | `nwad` |
| 1800 | 14 | `Hamg` by day |
| 1900 | 14 | `etrp`, `ushd`, `ncap` |
| 2200 | 14 | `now3` |

**Computer players and neutrals see less.** For a unit of a computer
player or of a neutral player whose type has an acquisition range
(`acquire` of `Units\UnitWeapons.slk` above 0), the sight used here is
the smaller of its sight and `acquire` + 50. The usual `acquire` of 500
gives 550, radius 4, by day and at night. Units and buildings without an
`acquire` keep their full sight, and so do all units of a human player.
Read in `c-SEA-4` at 5.0 s (every unit on the map) and in the fog of the
Undead computer player from 260.0 to 268.8 s:

| Type | Owner | Sight | `acquire` | Radius |
|---|---|---|---|---|
| `hpea` | human player | 800 | 500 | 6 |
| `hpea`, `opeo`, `uaco` | computer | 800 | 500 | 4 |
| `ugho` | computer | 1400 | 500 | 4 |
| `ngh1`, `nmrl`, `nwen` | neutral hostile | 1400 | 500 | 4 |
| `nitr` | neutral hostile | 1400 | 600 | 5 |
| `nnwl`, `nnwq` | neutral hostile | 1400 | 700 | 6 |
| `etol`, `ugol` | computer | 900 | 500 | 4 |
| `htow`, `halt`, `ogre`, `eate` | computer | 900 | none | 7 |
| `ewsp` | computer | 1000 | none | 8 |

The sight value itself is not changed (800 at night for the Undead
heroes, ghouls and beetles); only the cells revealed are fewer. The
visible cells are the mask of radius 4 of each unit, apart from cells
hidden by heights. Not tested: a change of owner during the game.

(1200 / 128 = 9.375 gives 9.) The radius does not depend on where the
unit stands inside its cell (six positions tried). Buildings reveal
around the cell of their centre after placement (an `eden` created at
(-6040, -1964) revealed around the cell one up and one right of the cell
of that point).

### The circle

`S(d)`, the half width of the circle of radius `r` at row distance
`d = 0 .. r`, comes from Bresenham's midpoint circle. Starting with
`x = 0`, `y = r` and the decision value `e = 3 - 2r`, take the point
`(x, y)`; then, if `e < 0`, add `4x + 6` to `e`, else add
`4(x - y) + 10` and decrease `y` by one; increase `x` by one; repeat
while `x <= y`. The circle's points are these points and their mirror
images `(y, x)`; `S(d)` is the largest first coordinate among the
points whose second coordinate is `d`. From `S(0)` up to `S(r)`:

| r | S(0), S(1), ..., S(r) |
|---|---|
| 3 | 3, 3, 2, 1 |
| 6 | 6, 6, 6, 5, 4, 3, 2 |
| 8 | 8, 8, 8, 7, 7, 6, 5, 4, 2 |
| 11 | 11, 11, 11, 11, 10, 10, 9, 8, 8, 6, 5, 3 |
| 14 | 14, 14, 14, 14, 13, 13, 13, 12, 11, 11, 10, 9, 7, 6, 3 |

**Flying units** (seen: `hgyr`, `hgry`, `ehpr`, `now3`) reveal the whole
circle: every cell `(dx, dy)` with `|dy| <= r` and `|dx| <= S(|dy|)`
around their cell, with no blocking.

### The mask of a ground unit

A ground unit (and a hovering one, `ushd`) reveals only the cells of its
**mask**, a subset of the circle that is not mirror symmetric, and only
those not hidden by higher ground or trees (next section). For
`r >= 3` the mask is:

- the 3 x 3 cells around the unit's cell (`|dx| <= 1`, `|dy| <= 1`);
- for every ring `k = 1 .. r`, with `L = min(k, S(k))`: the cells
  `(k, b)` for `b = 0 .. L` and `(k, -b)` for `b = 1 .. L - 1`, and the
  same two sets turned by 90, 180 and 270 degrees about the unit's cell
  (a turn by 90 degrees maps `(dx, dy)` to `(-dy, dx)`).

So the mask is unchanged by a turn of 90 degrees but is not mirror
symmetric. For `r = 6` the mask
has 121 cells, rows from `dy = 6` down to `dy = -6`:
`dx` -2..1, -3..2, -4..4, -4..5, -5..6, -6..6, -6..6, -6..6, -6..5,
-5..4, -4..4, -2..3, -1..2. `SPEC-0032-masks.tsv` lists the mask for
every radius 1 to 14 (radius 1: the 3 x 3 cells; radius 2: the 3 x 3
cells and the four cells two away on the axes; these two were read
from the code and not measured).

### Blocking: heights and parents

Each fog cell has a **height**: `128 x` the highest cliff level (layer)
of the four corners of its tile in `war3map.w3e` (the layer height in the
low four bits of each corner's last byte), plus the occlusion
height `occH` of a destructable standing in the cell (`LTlt` trees:
230, so 486 on ground of level 2). Read from memory on the IceCrown
terrain: 128, 256, 384 and 512 by cliff level, 486 in the ten cells
with a tree.

The **eye** of a ground unit is the height of the cell it stands in.
A cell **blocks** when its height is larger than the eye.

Each cell of the mask outside the 3 x 3 centre has two **parents** one
ring closer to the unit:

- on an axis (`dy = 0` or `dx = 0`): the next cell on the axis towards
  the unit, twice;
- on a diagonal (`|dx| = |dy|`): the next cell on the diagonal, twice;
- otherwise, with `|dx| > |dy|`: `(dx - sx, dy)` and `(dx - sx, dy - sy)`
  (`sx`, `sy` the signs of `dx`, `dy`); with `|dy| > |dx|`:
  `(dx, dy - sy)` and `(dx - sx, dy - sy)`.

A cell is **hidden** when one of its parents is hidden or blocks; the
cells of the 3 x 3 centre are never hidden. A cell that is not hidden is
revealed, also when it blocks itself: the edge of a cliff and a tree are
seen, the cells behind them are not.

Measured: a peasant on flat ground of level 2 with a wall of five trees
3 cells east of it, a tree 4 cells north and one 3 cells south-west
(test RWD): the 93 cells revealed are exactly those of this rule. A
peasant west of a block raised by one cliff level (test RWE) saw the
block's edge cells and nothing behind them (111 cells); one on top of the
block (test RWF) saw all 121 cells of its mask, the low ground included.

### Fog modifiers and fog states from scripts

`CreateFogModifierRadius` (started with `FogModifierStart`) and
`SetFogStateRadius` set the cells around a point without masks,
heights or parents. With `(i, j)` the fog cell that contains the point
and `r = floor(radius / 128)` (no rounding: 192 gives 1, 1100 gives 8):

- `r = 0`: no cell;
- `r = 1`: the 2 x 2 cells `i - 1 .. i`, `j - 1 .. j`;
- `r = 2`: those 2 x 2 cells and the four cells `(i - 2, j)`, `(i + 2, j)`,
  `(i, j - 2)`, `(i, j + 2)`;
- `r >= 3`: the rows `j + dy` for `dy = -r .. r - 1` (the top row of the
  circle, `dy = r`, is left out), each from `i - S(|dy|)` to
  `i + S(|dy|)` with `S` of the circle above.

So a modifier is not centred on its point: for a radius of 800 the
cells are 6 rows below the point's cell and 5 above it. Measured with
30 modifiers of radius 64 to 1536 at cell centres (test RVV): every one
gave exactly these cells. A modifier that is running keeps its cells
visible at every update; `SetFogStateRadius` and `SetFogStateRect` set
the state once, and at the next update cells that no unit or modifier
keeps visible become fogged.

### Allied vision

A player sees with the units of another player only when that player
gives him `ALLIANCE_SHARED_VISION`: with it, a peasant of player 1 made
121 cells visible for player 0, its full mask; a peasant of an ally
(both players `ALLIANCE_PASSIVE`) without shared vision made no cell
visible for player 0, and `IsUnitVisible` of that peasant for player 0
was false, as for an enemy (test RWQ).

### Buildings under fog

Another player's building that the player has seen stays drawn, as it
was last seen, while its cells are fogged (test RWR, an enemy town hall
and farm seen by a footman that then walked away):

- a farm killed while under fog was still drawn, whole;
- the town hall, brought to 300 life under fog, was drawn without the
  fire of a damaged building;
- a farm created under fog was not drawn;
- when the footman came back (the cells visible again), the killed farm
  was gone (its rubble shown), the town hall burned and the new farm
  appeared.

The minimap kept the mark of the fogged building as well. Units under
fog were not drawn on the minimap (test RWM); in the world not tested.

### The world under fog

In the 3D view the terrain and the models under fog are darker and
slightly blue, and the masked parts darker still or black. Per colour
channel, the pixel values of the same view with the whole map in each
state (IceCrown at 12:00, tests RWJ, RWK, RWN) fit:

| State | Red | Green | Blue |
|---|---|---|---|
| fogged | 0.340 v + 9.3 | 0.337 v + 9.2 | 0.338 v + 18.9 |
| masked, map flag `0x0010` set | 0.098 v | 0.097 v | 0.096 v |
| masked, flag clear | 0 | 0 | 0 |

with `v` the value of the same pixel when visible (0 to 255). The edges
between states are smooth (test RVY).

### The minimap

The minimap shows the map's picture `war3mapMap.blp` (256 x 256), not a
picture made from the terrain: on a map whose terrain was replaced, the
minimap still showed the old map's picture. The picture covers the
playable area (SPEC-0028, "Minimap").

The fog darkens it per cell state of the local player (screen over
picture, mean of all pixels, the whole map in one state):

| State | Brightness |
|---|---|
| visible | 1.006, the picture itself |
| fogged | 0.738 |
| masked, map flag `0x0010` set | 0.404 |
| masked, map flag `0x0010` clear | 0.003 (black) |

The three channels were darkened alike (fogged 0.738 / 0.738 / 0.735,
masked 0.404 / 0.404 / 0.402 for red, green, blue). Flag `0x0010` is a
bit of the flags field of `war3map.w3i` (the editor option that leaves
masked areas partly visible); IceCrown has it set (flags `0xd472`).
Between cells of different states the edges are soft.

The states were set for the whole map: masked at the start (no units),
fogged by `SetFogStateRect(..., FOG_OF_WAR_FOGGED, GetWorldBounds(), ...)`,
visible by a started `CreateFogModifierRect` of the world bounds (tests
RWJ, RWK, RWN). `SetFogStateRect` with `FOG_OF_WAR_VISIBLE` lasts only
until the next update: the cells no unit sees become fogged again.

## Edge cases

- Near the map's edge, mask cells outside the map are skipped, and so
  are the cells behind them (their parents chain through the skipped
  cell); read from the code, not measured.

## Open questions

1. The cells of `CreateFogModifierRect` and `SetFogStateRect` for a
   rectangle smaller than the map; the fogged and masked kinds of
   modifiers.
2. Units inside buildings or transports; what of a building
   under fog is kept (its upgrades, the construction progress).
3. Doodads that block sight, destructables other than trees, and what
   a unit on a destructable bridge sees.
4. The exact blending of the fog edges in the world and on the minimap
   (soft edges), whether the fog colour depends on the time of day or the
   map's settings; how often the minimap's fog is redrawn.

## Sources

- Test maps RVQ to RWR on 1.27b under Wine, 2026-10-20: units of 20
  types alone in separate parts of a flat map and of IceCrown, by day and
  at night, trees, a block raised by one cliff level; the state of every
  fog cell for player 0 read with `IsVisibleToPlayer`,
  `IsFoggedToPlayer` and `IsMaskedToPlayer`; a walking peasant with the
  cells ahead of it read at every tick.
- The masks, the parents and the cell heights read from the memory of
  the running game.
- `Units\UnitBalance.slk`, `Units\DestructableData.slk`.

## Verification

1. **Mask** (RVV): a peasant by day (sight 800, radius 6) at a cell
   centre plus (40, 20) on flat ground: the 121 cells of the radius 6
   mask above, and no others.
2. **Radii** (RVZ, RWA, RWB): the units of the radius table each reveal
   exactly the mask of that radius (ground) or circle (flying).
3. **Trees** (RWD): 93 cells; the 5 tree cells of the wall visible, the
   cells east of them hidden.
4. **Update** (RWG): a peasant walking east at 190: the first cell 6
   ahead of its cell becomes visible at an update, 80 ticks after the
   previous change or a multiple of it.
