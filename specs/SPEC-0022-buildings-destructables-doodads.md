---
id: SPEC-0022
title: Buildings, destructables and doodads as obstacles
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (process memory, test maps)"]
---

## Behaviour

Path finding (SPEC-0020, SPEC-0021) sees, besides the cells of the
pathing map and the units, the footprints of buildings and of
destructables (trees, gates, rocks, ...). Doodads need nothing at run
time: their footprints are already part of the map's `.wpm`.

### Doodads

The game does not stamp doodads (objects of `Doodads\Doodads.slk` in
`war3map.doo`) into the pathing grid. The map's `war3map.wpm` already
contains them: in `(12)IceCrown`, of the 1484 doodads whose type has a
pathing texture, 1482 lie on `.wpm` cells that are marked not walkable
under every red pixel of their texture. A doodad placed in a test map's
`war3map.doo` without a matching `.wpm` changed no cell.

Destructables in the same file are not part of the `.wpm` (4431 of the
4471 trees and other destructables of `(12)IceCrown` stand on free
`.wpm` cells; the others overlap doodads or cliffs) and are added at
run time as described below.

### Pathing textures

Buildings take their texture from the field `pathTex` of their unit
type (`Units\UnitData.slk`), destructables from `pathTex` and, after
death, `pathTexDeath` of `Units\DestructableData.slk` (`_` or `none`
for no texture). A texture is an uncompressed TGA image in the game
archives (`PathTextures\...`), one pixel per cell of 32 x 32; the
bottom row of the image is the row of smallest y. A pixel blocks:

- **red** (red channel 255): ground units, in every check of SPEC-0020
  and SPEC-0021 (high-level search, local search, seeing a point,
  look-ahead check);
- **green**: flying, and for ground units only the high-level search
  (the same as `.wpm` flag 0x04, SPEC-0020);
- **blue**: building (not studied further).

Only the values 0 and 255 occur in the textures of buildings and
destructables. All their widths and heights are even.

The cells are those of the texture, possibly rotated, placed at the
object's position:

1. **Rotation.** The angle used is the object's facing in degrees; for
   a destructable whose type has `fixedRot` 0 or more, `fixedRot`
   instead (`-1`: the facing given at creation). Only the exact values
   0, 90 and 180 rotate the texture (the facing as stored, so 89.99999
   from a facing of 90 counts as 90): by 90 degrees counter-clockwise,
   by 180 degrees, and by 90 degrees clockwise. Any other angle
   (270, 360, 0.5, 45, 89.5, ...) leaves the texture as it is. In
   `war3map.doo` the angle is stored in radians: written as the floats
   of 0, pi / 2, pi and 3 pi / 2 (`0`, `0x3FC90FDB`, `0x40490FDB`,
   `0x4096CBE4`) it gave the same cells as `CreateDestructable` with 0,
   90, 180 and 270 degrees (bridge `DTsb`, whose texture tells all four
   turns apart), so those values count as 0, 90, 180 and 270. For a
   cell `(i, j)` relative to the texture centre (`i`, `j` from `-w/2`
   to `w/2 - 1`), 90 degrees counter-clockwise gives `(-j - 1, i)`,
   180 degrees `(-i - 1, -j - 1)`, 90 degrees clockwise
   `(j, -i - 1)`. The scale of a destructable does not matter.
2. **Snapping.** The object itself is moved to the grid, each world
   coordinate `p` separately, with `w` the size of the (rotated)
   texture along that axis in cells: if `w / 2` is even,
   `p' = 64 * trunc(p / 64)`; if `w / 2` is odd,
   `p' = 64 * trunc(p / 64) + 32` for `p > 0` and `- 32` for `p < 0`
   (`trunc` towards zero, world coordinates). `GetUnitX` /
   `GetDestructableX` return the moved position. This applies to
   `CreateUnit` with a building type, to `CreateDestructable` and to
   destructables of `war3map.doo`.
3. **Placement.** With `C` the moved position in cells (relative to
   the map's lower left corner), the texture covers the cells
   `C - w/2 .. C + w/2 - 1` along each axis.

A building also occupies the cells of its own `collision` as a unit
(SPEC-0021); in the tests these lay inside its texture.
**Buildings in the cell occupancy (`c-SEA-1`, read in the running
game).** In the running game the cells of a building are not written
into the pathing map: around every building read (Crypt, Necropolis,
Ziggurat, haunted and entangled gold mines, Great Hall, Orc Burrow,
Altar of Storms, Tree of Life, Moon Well, Altar of Elders, gold mine)
every cell of the map's pathing stayed walkable. Instead the building
is entered in the cell occupancy of SPEC-0021, as units are, with four
entries, each over a square of cells placed by the rule of
"Placement" above around the building's centre cell:

| Entry | Cells | Blocks a ground walker |
|---|---|---|
| the whole pathing texture | e.g. Crypt 12 x 12 | no |
| the texture's red part | e.g. Crypt 8 x 8 | no |
| the texture's red part, a second time | the same cells | **yes** |
| the collision square (4 x 4 for these buildings) | | no |

The Crypt at (8576, 4224) (centre cell (652, 516), `12x12Simple`):
whole texture 646 .. 657 by 510 .. 521, red part 648 .. 655 by
512 .. 519, collision 650 .. 653 by 514 .. 517. Red parts read:
Crypt, haunted and both gold mines, Tree of Life 8 x 8; Necropolis
8 x 10; Great Hall 12 x 12; Ziggurat, Orc Burrow, Altar of Storms,
Moon Well, Altar of Elders 6 x 6. A unit's own entry (2 x 2 for
collision 16) also blocks a ground walker.

So a ground unit is blocked by a building's red part only through
this entry: the look-ahead check and the local search see it as they
see a standing unit (SPEC-0021), and a blocked look-ahead counts as a
block by units, with the patience counter of SPEC-0025 (`c-SEA-1`
acolyte 10076 at 35.218861, blocked at cell (655, 519) of the Crypt's
red part, drew its patience; `c-SEA-1.acolyte10076-block-report.md`).
The test of the cells ahead against the pathing map (SPEC-0025) finds
nothing there. The cells of the whole texture outside the red part do
not block a ground walker (the acolyte's look-ahead at (657, 520) and
(657, 521) was free). The same for the edges of a Tree of Ages, an Altar
of Elders, a gold mine and an entangled gold mine in `c-SEA-4`, 295.96
.. 310.03: 663 look-ahead checks that met such edge cells and no unit
were all free. A unit standing on an edge cell stops a walker as on open
ground. Whether the high-level search sees the red parts was not read
here; the earlier tests of this section found it routing round buildings.

**Order of the entries in a cell.** In each cell of a building the four
entries come in the order of the table above (whole texture, red part,
red part again, collision square). A unit standing in such a cell later
puts its own entry in front of them (entries are added at the front,
SPEC-0020 "Trees in the local search"). For a gold mine (texture 16 x 16,
red part 8 x 8, collision 4 x 4) with centre cell `C` (the cell whose
lower left corner is the mine's position), the entries cover:

| Entry | Cells along each axis |
|---|---|
| whole texture | `C - 8 .. C + 7` |
| red part (twice) | `C - 4 .. C + 3` |
| collision square, the mine's own entry | `C - 2 .. C + 1` |

Read in the game (`c-SEA-2`, cell lists at the searches below):

- mine 700 at (9280, 9216), `C` = (674, 672): texture x 666 .. 681,
  y 664 .. 679; red part x 670 .. 677, y 668 .. 675; collision x 672 .. 675,
  y 670 .. 673;
- mine 746 at (9216, -10112), `C` = (672, 68): texture x 664 .. 679,
  y 60 .. 75; red part x 668 .. 675, y 64 .. 71; collision x 670 .. 673,
  y 66 .. 69.

**A worker's search to a gold mine.** The local search tests cells as for
trees (SPEC-0020, "Trees in the local search"):

1. the cell's static flags first;
2. then its list of entries from the front;
3. the first entry that closes the cell for the search ends the test, the cell is not passable;
4. if the search's target entry is reached before any closing entry, the target is touched.

A touch ends the search at once: its end is the node being expanded
(the node whose neighbour test reached the cell). Without a touch the
search runs until the goal is found, the heap is empty or the iteration
limit is reached, and then ends at the closest node of SPEC-0020 (the
smallest whole-cell squared distance to the goal cell, strictly smaller
to replace).

- With the mine as target, the target entry is in the red part. The
  texture entry in front of it does not close, so the first red cell
  that a neighbour test reaches gives the touch. `c-SEA-2` peasant 10268's
  search at 112.191551, from (659.95, 75.49) to the mine's point
  (672, 68): touched in cell (668, 71), the red part's upper left cell,
  after 31 iterations.
- A search without a target entry (a worker given a new walk after it
  was pushed from its place at the mine, SPEC-0029) sees the red part
  as closing cells, like any building, and cannot touch. `c-SEA-2` peon
  11119's search at 115.944489 from (672.5, 665.5) to (674, 672): no
  touch; the 700-iteration limit was reached (701 removals) and the
  path ended at the closest node (679, 672), squared distance 25 (node
  (675, 667), whose 2 x 2 is free, has 26).

Other buildings read have the same four entries (the table above); a
unit has one entry, its footprint (SPEC-0021). Whether the target entry
is the same red entry for town halls (deliveries) was not read.

### Records of a destructable

Every destructable takes 7 records of the object table (SPEC-0024) when
it is created:

- one record of a kind that comes first;
- the destructable itself;
- two parts;
- three pathing parts.

It keeps them while it lives. This is the same for a destructable
placed in the map's `war3map.doo` and for one created by a script, and
the same for every type read. The doodads of `war3map.doo` that are
not destructables (ice, rocks, wrecks) take none.

- Placed ones take their records at map load, in the order of the
  file, in one block. The block comes after the first ~670 records of
  the load, before the records of the map script's units and of the
  players' start.
- Script-created ones take their records at the call.

Read in the game:

- `c-SEA-4` (the full (12)IceCrown): 4471 WTst trees, the only
  destructables among its 5957 doodads. 31297 = 7 x 4471 records at
  load. Every later record of the load is the same as in `c-SEA-2`
  (the same map without doodads), with its creation number + 31297.
- `c-SCA-1`: an empty `war3map.doo`. The script creates 17 LTlt at
  world 1.0 s, records 832 .. 950: per tree the first kind, the object,
  two parts, three pathing parts, one tree after another.

### Death of a destructable

When a destructable dies its texture stops blocking at once, and its
`pathTexDeath`, if any, is placed in the same way instead (a gate
leaves only its posts). A killed tree blocks nothing.

### What the walker sees

All these cells are static obstacles: the high-level search, the local
search, seeing a point and the look-ahead check treat them like
unwalkable `.wpm` cells (blocks containing them are not free in the
quadtree). Footmen walking past buildings followed the same paths as a
model in which the red cells of the buildings were written into the
`.wpm`. The exception is the walk whose target is the building itself
(a worker going to a mine or town hall, SPEC-0029; attacks on
buildings were not tested): for its
searches the building's cells are not obstacles, and the local search
ends when it touches them. This holds only while the search has the
building as its target entry. A worker's walk made without that
target (after a push at a mine) sees the red part as closed and cannot
touch ("A worker's search to a gold mine" above).

## Edge cases

- `fixedRot` 225 (some ramps) is not one of the rotating angles: such
  textures are used as they are.
- A destructable created with a facing near but not equal to 0, 90 or
  180 is not rotated (`XTmx`, an 8 x 2 texture: horizontal at 30, 45,
  60, 135 and 270 degrees, vertical at 0 and 180).

## Open questions

1. Whether the snapping is relative to world coordinates or to the map
   corner (the test maps had their corner at -12288, a multiple of 64).
2. Preplaced buildings from `war3mapUnits.doo`, buildings built by
   workers, and the removal of a building's footprint when it dies.
3. Red values other than 0 and 255 (only found in doodad textures,
   which the game does not use at run time).
4. When exactly the texture of a dying destructable changes (it had
   changed at the first reading, 30 ticks after a `KillDestructable` at
   map initialisation).

## Sources

- Reading the pathing grid and its obstacle records from the memory of
  the running game, test maps on 1.27b under Wine, 2026-10-18.
- `PathTextures\*.tga`, `Units\UnitData.slk`,
  `Units\DestructableData.slk`, `Doodads\Doodads.slk` of the game
  archives; `(12)IceCrown.w3m`.

## Verification

Flat test map, `.wpm` without obstacles, map corner at (-12288, -12288).

1. **Snapping and placement of buildings** (`CreateUnit`, `Player(0)`),
   given position -> `GetUnitX/Y` -> cells of the red area:

   | Type (texture) | Given | Moved to | Red cells x, y |
   |---|---|---|---|
   | `hhou` (4x4SimpleSolid) | (-8000, -8000), facing 0 | (-8000, -8000) | 132..135, 132..135 |
   | `hhou` | (-7999.5, -5000.5) | (-7936, -4992) | 134..137, 226..229 |
   | `hhou` | (465, -5065) | (448, -5056) | 396..399, 224..227 |
   | `htow` (16x16Simple) | (-5552, -4352) | (-5504, -4352) | 206..217, 242..253 |
   | `unpl` (UndeadNecropolis), facing 270 | (-4400, -8000) | (-4352, -8000) | 244..251, 130..139 |
   | `unpl`, facing 0 | (-8000, -8000) | same | 128..137, 130..137 |
   | `unpl`, facing 90 | (-6800, -8000) | (-6784, -8000) | 168..175, 128..137 |
   | `unpl`, facing 180 | (-5600, -8000) | (-5568, -8000) | 206..215, 130..137 |
   | `unpl`, facing 45, 135, 225, 315, 300, 360, 0.5 | | | as facing 270 |

2. **Destructables** (`CreateDestructable`):

   | Type (texture, `fixedRot`) | Given, facing | Moved to | Red cells x, y |
   |---|---|---|---|
   | `LTlt` (4x4Default, 270) | (-4975, -7990), 270 | (-4928, -7936) | 228..231, 134..137 |
   | `XTmx` (8x2Default, -1) | (-8000, -6000), 0 | (-8032, -5952) | 132..133, 194..201 |
   | `XTmx` | (-6800, -6000), 30 | (-6784, -5984) | 168..175, 196..197 |
   | `XTmx` | (400, -6000), 0, scale 0.5 | (416, -5952) | 396..397, 194..201 |
   | `LTg1` (Gate1Path, 270) | (-6400, -4000), 0 | (-6400, -3968) | 174..193, 258..261 |
   | `LTg3` (Gate1Path, 0) | (-1600, -4000), 270 | (-1600, -3968) | 332..335, 250..269 |

   Destructables of the same types placed through `war3map.doo` gave
   the same results (17 of 17).
3. **Death.** `LTg1` at (2000, 2000) killed at creation: from then on
   only the 16 red cells of `Gate1PathDeath` block (x 436..455,
   y 444..447 as the texture shows them); a killed `LTlt` blocks
   nothing.
4. **Walkers past buildings.** Footmen ordered at tick 0 from
   (-2700, y) to (-1300, y), first update at tick 4, a building of
   `Player(0)` created at (-2000, y + d) at the same time:

   | y | Building, facing | d | Position at tick 292 | Order ends (tick) | Rest |
   |---|---|---|---|---|---|
   | -8000 | `htow`, 0 | 0 | (-2358.3994, -7836.1240) | 1127 | (-1311.9971, -7993.6968) |
   | -6000 | `hbar`, 0 | 40 | (-2315.6211, -6057.0381) | 1061 | (-1307.7354, -6004.7988) |
   | -4000 | `unpl`, 0 | -60 | (-2324.4551, -3903.0527) | 1085 | (-1310.3691, -3997.1836) |
   | -2000 | `unpl`, 270 | 100 | (-2311.2285, -1999.9893) | 1037 | (-1315.0820, -2000.0352) |
   | 0 | `hhou`, 0 | 30 | (-2318.3320, 65.1357) | 1055 | (-1310.5762, 1.8174) |
   | 2000 | `htow`, 0 | -150 | (-2311.6348, 2017.4600) | 1043 | (-1308.6797, 2000.5273) |

   A model following SPEC-0018, SPEC-0020 and this spec reproduced all
   six trajectories within 0.07 world units at every tick.
5. **Green only.** Footmen ordered at tick 0 from (-2500, y) to
   (-1500, y); destructables `YTac` (4x4Cyan: blue and green, no red)
   at (-2000, -6000) and `YTab` (2x2Cyan) at (-2000, -3000), and a tree
   `LTlt` at (-2000, 0) for comparison (test BC1):

   | y | Obstacle | Position at tick 292 | Order ends (tick) | Rest |
   |---|---|---|---|---|
   | -6000 | `YTac` | (-2111.5938, -6016.5000) | 742 | (-1514.4121, -6001.7783) |
   | -3000 | `YTab` | (-2114.8750, -2947.0303) | 760 | (-1513.5557, -2994.5225) |
   | 0 | `LTlt` | (-2122.5381, 86.3047) | 767 | (-1510.2676, 3.2852) |

   The cyan walkers took a high-level detour but crossed the cyan cells
   in their local paths. With the two cyan destructables replaced by
   `.wpm` cells of byte 0x44 on the same cells (x 320..323, y 196..199
   and x 320..321, y 290..291, in units of 32) the two walkers had
   exactly the same positions at every logged tick (test BC2). A model
   with the rule of SPEC-0020 (0x04 only for the high-level search)
   reproduced both within 0.01 world units; one that blocked the cells in
   every check missed by up to 34.
