---
id: SPEC-0021
title: Units as obstacles for path finding and following
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (static analysis of the binary, process memory, test maps)"]
---

## Behaviour

This spec extends SPEC-0020 (path finding around static obstacles) to
other ground units standing or walking in the way. Terms (cells, size
classes, footprints, local search, look-ahead check, seeing a point,
updates, segment goal) are those of SPEC-0020 and SPEC-0018.

### Occupied cells

Every ground unit occupies the cells of its footprint (the table of
SPEC-0020, by the size class of its own `collision`) placed at the cell
of its position. This was read from the pathing grid in memory for
units of collision 0, 8, 16, 24, 31, 32, 40, 48 and 64, each at six
positions with different fractions of a cell: in all 54 cases the
occupied cells were exactly the footprint at the cell of the position.

For a walking unit the cells that count are the footprint at its
position at the last moment its cells were moved, which is:

- for a unit alone in its cluster (SPEC-0021, "Searches of many units in
  the same tick"; a single unit's `move`, attack or gathering walk), right
  after its own update: in the rest of that tick and until its next
  update it occupies the footprint at its new position;
- for a member of a group cluster (SPEC-0025), only after the updates of
  all members of the cluster: during those updates every member still
  occupies the footprint of its previous update, also the members that
  have already had their update in this tick, and it also still counts
  as moving or standing by its velocity of its previous update (replay
  `c-RTW-3` tick 5473: footman 918 started to walk at its update, which
  came before 900's in the same cluster; at 900's check 918 still had
  velocity 0, counted as standing, and 900 was blocked instead of
  waiting).

The grid also lists a moved unit on cells it has left, for up to about
0.1 s, but no check of this spec sees it there.

**The entries of a unit in the cells.** Corrected from the earlier
"a check visits each unit at most once", which wrongly let a cell hide a
unit that still covers it. When the footprint of a unit changes:
- a cell it left gets a "gone" entry of the unit at the head of its list;
  the unit's older "present" entry stays behind it for now;
- a cell it newly covers gets a "present" entry at the head;
- a cell covered before and after is not touched: it keeps its one
  "present" entry, however long ago that was made.

In each cell the first entry of a unit decides, and the unit's later
entries in that cell are skipped. This is decided anew for each cell, not
once per check. So a cell that lists the "gone" entry first is a cell the
unit has left, and the unit is not there; every cell of the current
footprint shows it. A unit that comes back to a cell before the clean-up
puts a new "present" entry at the head and is seen (this follows from the
rule; no such case was read).

The clean-up is one pass for all units, about every 0.1 s of game time (20
ticks apart, sometimes 21), not tied to the updates of a unit. It takes out
every "gone" entry and the older entries of that unit behind it. In a tick
with movement updates it was read before them (170.898651). Times read in
`c-SEA-4`: 170.699066, 170.798859, 170.898651; 171.297821 .. 171.796783;
182.993500 .. 183.297867; 199.194809, 199.294601, 199.394394, 199.494186,
199.593979, 199.693771. So a left-over pair lives one to four updates,
depending only on where the unit's step falls between two passes.

For a rebuild, the current footprints with their kinds are enough: neither
the left-over pairs nor the clean-up change a result. In the windows
read, 1904 of 1904 entries in cells the unit covers were a single "present"
one, and all 75 cells with a "gone" entry first were outside its footprint.

Which kinds the present entry carries decides whether it closes the cell.
`c-SEA-4` 199.369446: ghoul 42894, returning with a load, covers both cells
that ghoul 42460's look-ahead tests, and 42460 walks on, because the cells
of a worker in the gathering cycle carry only the kind for placing
buildings (SPEC-0029, "Which cells a gathering worker's checks meet").
Controls, where the blocker has ordinary cells and one present entry, also
in cells it covered before its last step: 170.868713 (42460 waits for
42830), 171.502396 (43213 for 42830), 171.682022 (42460 for 43213),
183.168137 (33702 for 42830). Vector
`c-SEA-4.lookahead-entries-170-199.tsv`.

Earlier cases with a "gone" entry first, explained by this rule (their
cells were read before it was known, and were not read again):
- 166.163498: the Undead captain's agent walks on through (693, 541),
  which ghoul 33702 has left.
- 168.982635: the Crypt Lord passes (709, 554), which the captain's agent
  has left. 169.102386: the agent is in (710, 556); the Crypt Lord is
  blocked (SPEC-0025, "Blocked units").
- 162.141861 / 162.291550: footman 42667 waits for 41519 at (605, 104),
  (605, 105), and later walks through cells 41519 has left.
- 188.961090 .. 189.050903: the Undead captain's agent (500 per second)
  comes up behind ghoul 33702 (270, moving). It walks on over (721, 572),
  (722, 572), (720, 572), which the ghoul has left; (720, 571) is still
  covered: blocked. The ghoul is slower, so it is made to wait 20 updates,
  and the agent draws its patience counter (vector
  `c-SEA-4.undead-home-agents-188.51-190.19.tsv`).

The local path search reads the cells the same way. `c-SEA-4` 178.038803:
ghoul 33702 (2 x 2 footprint, start node (721, 570)) steps north into
(721, 571), which newly covers (720, 571). Ghoul 43329 had left that cell
at 178.023834, when it was placed at (10736, 6032). So the cell is open,
and the path goes straight east along row 571.

At 177.919052 the same cell listed only 43329's current entry
(standing): the step was closed. With the step east closed by 42894 at
(722, 569), that search went round by the west and north, 48 nodes
instead of 6 (vector `c-SEA-4.ghoul33702-searches-177.92-178.04.tsv`).

**A unit whose cells are taken is moved at the start of its walk.**
When a unit gets a new order that starts a walk, its path agent first
tests whether its footprint at its place is free. The test is the one of
SPEC-0029, "Where a worker comes out": cells passable and not covered
by another unit's footprint. If it is not free, the agent is moved to
the centre of the first free cell of that rings search, around the
unit's own cell. This happens inside the order's start, after the
order target record and before the order record and the walk records.

Read in the game, `c-SEA-4` 178.023834: ghoul 43329, standing at
(10768.09, 5999.21), cell (720, 571), footprint (719..720, 570..571),
got its move away from troll 40672 (SPEC-0027).

- Cell (720, 570) also held ghoul 33702's footprint, so the place was
  not free.
- Ring 1 in order: (720, 570), (721, 570), (721, 571) meet 33702;
  (721, 572) and (720, 572) meet ghoul 42830 (walking; its cells were
  (720..721, 572..573) at 178.038803, most likely the same here);
  (719, 572) is free. The ring order was not stepped in the game; it is
  inferred from the cells and matches the result.
- The agent went to (10736, 6032), the centre of (719, 572). Its new
  footprint is (718..719, 571..572).
- Afterwards the cells (719, 570), (720, 570) and (720, 571) of the old
  footprint list 43329 as gone (see the rule of the entries above) until
  the next clean-up.
- Whether the test runs for every
  new walk or only for some orders was not read: the Crypt Lord's
  orders of 178.0 and 178.038803 (free footprint) did not move it.
Vector: `game-data/1.27b/replays/c-SEA-4.lookahead-visits-166-169.tsv`.

Read in the game, the pathing grid at every
look-ahead check: `c-RXI-1` tick 853, peasant 2 (alone in its cluster)
moved from cell (346, 385) to (347, 385) at its update; at the next
unit's check of that tick the grid listed it on x 345..347, and at
peasant 3's check in 859 the cell (345, 385) tested by that check was
not counted (no wait, as in the game), while x 346..347 counted.
Replay `c-RTW-3` tick 4885, a group of seven footmen: footman 900 had
its update before footman 918, and at 918's check and at every later
check of the group in that tick 900 still occupied x 376..377,
y 376..377 (its footprint of 4879), so 918 waited 5 updates for it as
in the game.

A unit with a nonzero velocity counts as **moving**. A unit that stands
still, also one that waits during a walk, has velocity 0 and counts as
standing.

### What each check sees

- The **high-level search** ignores units.
- The **local search** and **seeing a point** (string pulling) treat the
  occupied cells of standing units as not passable and ignore moving
  units.
- The **look-ahead check** (SPEC-0020, step 3) treats the occupied cells
  of all other units, moving or not, as not passable.
- A unit never blocks itself.

A local search that met an occupied cell counts as having met an
unpassable cell (SPEC-0020, step 2).

### Buildings in the occupied cells

Every building (any owner, finished or under construction, placed on the
map or built later) and every gold mine also occupies cells in the same
way as a standing unit. It holds standing entries on the square of its
pathing texture (side in cells: town hall and gold mine 16, also the
haunted and entangled mines; barracks, crypt, Tree of Life, Ancient of
War 12; altar 10; ziggurat, burrow and moon well 6; farm 4), round its
centre. For a side of 2m cells the square covers cells (cx - m) ..
(cx + m - 1) in x and in y, with (cx, cy) the cell of the building's
centre.
- On the texture's closed cells: three entries, a building-only, a
  gathering-only and a ground entry.
- On the texture's open cells of the square: a building-only entry only.
- The waygate holds building-only entries only.

So a walk with the ground or the gathering kind (SPEC-0029, "Which cells
a gathering worker's checks meet") meets the building exactly on its
closed cells, and the open margin of the square stays open for it.
Read in the game, `c-SEA-4` at 89.27 (closed square / texture square):
- town hall 43438 at (8576, -9664): 646 .. 657 x 76 .. 87 of
  644 .. 659 x 74 .. 89;
- gold mine 32043: 668 .. 675 x 64 .. 71 of 664 .. 679 x 60 .. 75; the
  haunted and entangled mines likewise 8 x 8 of 16 x 16;
- barracks 33409, Tree of Life 43000: 8 x 8 of 12 x 12; altar 43891:
  6 x 6 of 10 x 10;
- farm 43607 (4 x 4) and ziggurat 42128 (6 x 6): all cells closed.
The table of all 66 structures (texture squares) is in
`game-data/1.27b/replays/c-SEA-4.building-occupancy-89.27.tsv`.
Ghoul 42830 (to a tree) is blocked at 89.274147 at cell (672, 524), a
closed cell of ziggurat 42128, which is closed only by the building's
entries (its static flags are those of the ground round it); the block
counts like any other (SPEC-0025, "Blocked units"). The starting workers' look-ahead tests at the town hall
and mine edges (0.12 s) meet only building-only entries there and pass.
When the entries are added during construction was not read.

### Town markers of the melee AI

When a computer player's melee AI starts (`StartMeleeAI`, during map
initialization, before the first tick), the game places two standing
markers for that player's town. They are not units, items or
destructables, have no owner visible to scripts and no table record,
and nothing else in the game refers to them. With H the centre of the
player's starting town hall and M the centre of its gold mine:

- the **mine marker** at the midpoint (H + M) / 2;
- the **back marker** 300 from H on the side away from the mine,
  H + 300 * (H - M) / |H - M|.

Each marker is put on its point by the occupied-ground placement of
SPEC-0013 ("Position"), as a unit of size class 0 (one cell). If the
cell of the point lies in the footprint of a unit standing there at
that moment, the marker goes to the centre of the first free cell of
the ring search around that cell. Otherwise it stays on the point.
`c-SEA-2` (a fifth player, Human, at start location 4): H (8576, -9664),
M (9216, -10112). The mine marker's point (8896, -9888) is in cell (662,
75), inside the footprint of peasant 12064 (class 1, standing at its
start place (8953.75, -9864.50), cells 662..663 x 74..75). Ring 1 gives
(662, 74), (663, 74) and (663, 75) in that footprint, and (663, 76) free,
so the marker stands at (8944, -9840). Its back marker (8330.23,
-9491.97) and the six markers of players 1 to 3 (the same values as in
`c-SEA-1`) stay on their points.

Each occupies one cell, the cell that contains its point (a point on a
cell corner gives the cell above and to the right of it). Its kind is
the ground kind only, so it closes that cell for searches whose set
contains the ground kind (a unit's ordinary walk, a wisp's walk, the
placement of a produced unit). It does not close the cell for a search
of the gathering kind only (a worker returning to its tree or mine,
SPEC-0020). After its placement it never moves, so the local search, seeing a point and
the look-ahead check all see it.

Read in the game (`c-SEA-1`). The three computer players got their
markers in slot order, each pair inside its own `StartMeleeAI`:

| player | hall, mine | back marker, cell | mine marker, cell |
|---|---|---|---|
| 1 (Orc) | (8768, 8640), (9280, 9216) | (8568.69, 8415.78), (651, 646) | (9024, 8928), (666, 663) |
| 2 (Undead) | (8768, 4800), (9088, 4096) | (8643.86, 5073.11), (654, 542) | (8928, 4448), (663, 523) |
| 3 (Night Elf) | (8640, -6208), (8960, -5760) | (8465.63, -6452.12), (648, 182) | (8800, -5984), (659, 197) |

These six are the only markers on the map. They stay unchanged from
0.035 through at least 61.1. The Undead AI's first ghoul order (AI
move at 1.0) goes to its mine marker. Two Night Elf marker cells
matter in `c-SEA-1`:

- cell (648, 182) shifts where the Tree of Life places wisp 2219;
- cell (659, 197) shapes wisp 10114's search from the mine.

In `c-SEA-4` the Undead mine marker, cell (663, 523), still stands at
276.108063 and shapes acolyte 33563's search from (8784, 5168) to its
mine: together with crypt fiend 39515 beside it, it shuts the straight
way down x 8944 and x 8976, and the path goes down x 9008.

### Blocked by a unit

When the look-ahead check of a unit `A` fails, the units occupying the
failing cells are examined in turn. Units that stand are skipped here
(they only make the check fail), and so are units that are themselves
waiting for another unit at that moment. For a moving unit `B`:

- if `B` is in the same cluster as `A` (SPEC-0025), **`A` waits** as
  below, whatever the speeds and classes (replay `c-RTW-3`, ticks 4855
  to 5317: eleven such cases in a group of footmen, `A` waited in all,
  also when `A` was faster by the last digit, 71.1893 against 71.1892
  per update in cell units at 4885). A flag of the cluster turns this
  off, then the rules below apply to members as well; when it is set
  is open (it was clear in all cases measured);
- if `B`'s squared speed is at least `A`'s (both as
  `add(mul(vy, vy), mul(vx, vx))` of the velocities in cells per second,
  in single precision (SPEC-0004), as stored at the moment of the check:
  a unit that has had its update earlier in the tick counts with its new
  velocity; `c-SEA-4` 168.563507, peasant 43271 meets peasant 41372
  walking off after its update: both give `0x420D03FA`, so 43271 waits),
  or `B`'s owner field differs from `A`'s (below), then **`A`
  waits**: it stands still at this update and the next 4 updates
  (5 updates in all), keeping its path, and then goes on;
- otherwise (`B` is slower and of the same class) **`B` is made to
  wait**: `B` stands still for its next 20 updates, keeping its path;
  the examination goes on with the next unit.

  Replay `c-SEA-4` 279.197144: ghoul 43414 (`0x428E60E6`) meets beetle
  39552 (`0x428E60E4`) at cell (666, 640). Both have speed 270, but the
  beetle is two last digits slower, so the beetle is made to wait and the
  ghoul is blocked and searches at 279.226990.

If no unit made `A` wait, `A` is blocked as by a static obstacle: it
stands still at this update and searches again at the next one
(SPEC-0020), now seeing the units that stand. A counter of such
consecutive blocks decides when the unit reacts differently; it draws
the script generator (SPEC-0025, "Blocked units: the patience
counter").

During every waiting update the heading still turns as in SPEC-0018
(at most `turnRate`, the angle function of SPEC-0018 from the committed
position): at the update that starts the wait towards the local path
point it was about to step to, on the later waiting updates towards the
member's place (the cluster's waypoint plus the member's offset,
SPEC-0025). Read in the game: `c-RXR-1` unit 8 at 307 (wait start) turned
from 0 to 0.6, a full step towards its path point (366.5, 386.5)
(direction 0.6435; its place (386.5, 386.5) lies at 0.0443), and at 313
to 0.044278, the place's direction; `c-RXD-1` creep 7 at 4603 (wait
start) a full 0.5 step to 2.753035, at 4609 to the direction of its
place (399.5, 401.5), 2.7184253, not to that of its path point (415.5,
401.5), 2.4266458.

**When the other unit's cells and velocity count.** Two members of one
cluster, `c-SEA-4` 268.60 (vector
`c-SEA-4.human-pair-41519-42608-268.03-268.79.tsv`): footman 41519 is handled
first, Blood Mage 42608 after it in the same update. At 268.576874 the
footman gets the velocity for a step that ends at y = -9094.3188; its place
is there, and cell (667, 98) covered, only after the update of 268.606720. In
that update the footman, tested first, is blocked by the Blood Mage (cell
(667, 97)) and its velocity becomes 0. The Blood Mage, tested next, still finds
(667, 98) free: no wait. At 268.636566 the footman covers (667, 98) and has
velocity 0, so it is a standing unit: the Blood Mage is blocked and draws its
patience value. So a step is seen in the cells one update after its velocity,
and a unit that stopped in between is met as a standing one. A wait needs the
other unit to cover the cell and to have a velocity in the same check, as at
268.159027 (the Blood Mage waits for the walking footman).

**A new goal during a wait.** When a member's place has changed (a new
goal of its group, SPEC-0025) and it has not searched to it yet, the
search is tried at every update, also while the member waits. The first
update at which the search throttle (SPEC-0020, step 4) allows it ends
the wait, of either kind: the member searches and walks in that update,
whatever is left of the 5 or 20 updates. While the throttle refuses it,
the wait runs on as usual (the member stands and turns to its new
place), and if the wait runs out first, the member walks on along its
**old** path until the search is allowed. Read in `c-SEA-4` (vector
`c-SEA-4.undead-ghouls-waits-204.46-205.80.tsv`; the last local search
is the one that left its stamp):

| Ghoul | Wait set | New goal | Last search | New search | Standing updates |
|---|---|---|---|---|---|
| 42460 | 204.468842 (5) | 204.558655 | before 204.10 | 204.558655 | 3 |
| 43414 | 204.678406 (20, made to wait) | 205.067596 | 204.648468 | 205.067596 | 12 |
| 42460 | 205.247223 (5) | 205.067596 | 205.007721 | 205.312088, 10 cycles after | 2 |
| 33702 | 205.551590 (5) | 205.581528 | 205.431839 | 205.731216, 10 cycles after | 5; walks on the old path at 205.701279 |

33702 at 205.097534 waits its full 5 updates, with no new goal.

Speeds that are equal by `spd` differ slightly through the movement
arithmetic of SPEC-0018. In a head-on meeting of two footmen on an
east-west line, the one walking west had the larger squared speed
(72899.961 against 72899.930) and made the eastward one wait 20
updates.

### Path to a point that a unit stands on

If the goal cell of a local search is occupied by a standing unit, the
search cannot reach it and gives the path to the closest node
(SPEC-0020). At the end of such a path the unit stands for one update
and searches again (SPEC-0020, partial path end); by then the other
unit may have left.

### Searches of many units in the same tick

Units whose updates fall in the same tick are handled cluster by
cluster, the newest cluster first, and the members of a group cluster
one after the other in the cluster's order. A unit gets a new cluster,
and so moves to the front, each time it **takes a new goal**:

- when it is given an order: a `move` of a single unit, a group order
  (SPEC-0025), by the player or a script, and also the orders the game
  gives itself, such as the `move` home at the end of
  `GuardReturnTime` (SPEC-0030);
- when an attack after an acquisition or a call for help (SPEC-0019)
  starts, which is at the **end of the unit's reaction delay**, not at
  the acquisition;
- when a unit that is already attacking acquires another target: in
  the tick of that acquisition;
- after each swing of a chase (SPEC-0019, "After the swing"): one tick
  after the end of the backswing, and again at the 12th update counted
  from the first update after it (the update at which the attacker
  takes a new goal and stands).

A new cluster made before the updates of the tick (an order, or an
engine timer: end of the reaction delay, end of the backswing, the
guard return, an acquisition check) counts in that tick already: the
unit is handled first in it. A cluster made during the unit's own
update (the goal at the 12th update) counts from the next tick. When
several units take new goals in the same tick, the last one is first;
engine timers that expire in the same tick fire in the order they were
started.

Measured (test RTK): footmen `A`, `B`, `C` created in this order,
`move` given to `B`, 0.3 s later to `A`, 0.3 s later to `C`: order of
handling `B`, then `A B`, then `C A B`; a new `move` to `B` 0.9 s later
gave `B C A`. In test RTJ a group of four ordered with the mouse after
two single walkers had their orders was handled before both, its
members in cluster order, then the single walkers newest first.

In `c-RXD-1` (units 6, 7, 8 `nkob`, 9 `nkot`) the four creeps acquired
or were called in tick 1557 in the order 7, 8, 6, 9 (SPEC-0019, "Order
of the responders"). Their reaction delays ended in ticks 1565 (9),
1569 (8), 1581 (7) and 1607 (6), so from tick 1607 they were handled
in the order 6, 7, 8, 9. Other new goals of that game: acquisitions of
another target in ticks 1836, 1857, 2007, 2031 and 2207; ends of
backswing (damage tick + 120, `backSw1` 0.6 s) in ticks 2033, 2075,
2081, 2087, 2321, 2405 and 2693; the goal at the 12th update in ticks
2107, 2149, 2155, 2161, 2395 and 2479 (front from the next tick). The
guard checks of the four ran in the order they entered the fight (7, 8,
6, 9); all four were outside at the check of tick 3557, and the `move`
orders home of tick 4557 came in that order, so from tick 4560 they
were handled 9, 6, 8, 7. These rules give the order of every tick in
which two or more creeps updated from tick 1557 to their return home
(tick 5918).

Local searches share a budget of 1100 iterations (heap removals,
SPEC-0020) per window of game ticks. A search may run only when the
iterations already used in the window are at most 1100; a path that
asks for a search while the budget is used up is put at the end of a
queue and its unit stands for that update (turning towards its segment
goal). When the budget is free again the paths of the queue get their
searches in queue order. A path that had to queue also loses the
search-throttle wait of SPEC-0020.

**The queue holds back new searches too.** While the queue is not empty only
its first path may search, also in a new window with a count of 0. Any other
path that asks is refused, stands and, if it is not in the queue yet, is put at
its end. The queue is not served on its own: each path asks at its unit's
update. So when the first of the queue belongs to a unit that is handled later
in the update, a unit handled before it is refused and searches one update
later at the earliest. Read in `c-SEA-4`, Undead player (vector
`c-SEA-4.orc-base-fight-tracks-296.00-300.00.tsv`), local table before -> after,
in the order of handling:

| Update | Unit | Local search | Table |
|---|---|---|---|
| 298.547424 (2nd of its window) | 43213, 43329, 39515, 33702 | 295, 230, 219, 467 | 0 -> 1211 |
| | 43414 | refused: used up; first in the queue | 1211 |
| 298.577271 (new window) | 41748 | refused: 43414 is before it; second in the queue | 0 |
| | 43414 | 41 | 0 -> 41 |
| 298.607117 | 41748 | 514 | 41 -> 555 |
| 299.054810 (new window) | 43213, 43329, 39515, 33702 | 357, 36, 252, 571 | 0 -> 1216 |
| | 43414 | refused: used up; first in the queue | 1216 |
| 299.084656 | 41748 | refused: used up; second in the queue | 1216 |
| | 43414 | refused: used up | 1216 |
| 299.114502 (new window) | 41748 | refused: 43414 is before it | 0 |
| | 43414 | 13 | 0 -> 13 |
| 299.144348 | 41748 | 662 | 13 -> 675 |

The high-level search of 41748 to its new goal ran at 298.577271 and at
299.084656, in the first update of each new goal, and is not repeated for the
later attempts. A new goal ends a running wait in that first update even though
the local search is refused: 41748 had a wait of 5 updates since 298.547424, is
refused at 298.577271 (stands, turned to its goal), searches at 298.607117, and
its look-ahead then sets a new wait of 5 updates for 33702.

Captains' movement agents ask and queue like units of their player. They are
handled by the age of their walk like any other walk, not after the units. A
second case, Orc player of `c-SEA-4` after the group order of 295.622498, in
the order of handling (newest walk first), local table before -> after:

| Update | Path | Local search | Table |
|---|---|---|---|
| 295.637421 (2nd of its window) | 40122 | 701 | 0 -> 701 |
| | defense captain's agent | none: its goal is the place where it stands | 701 |
| | 37960, 38423, 43593, 43590, 38455 | 24, 136, 169, 53, 27 | 701 -> 1110 |
| | 43647 | refused: used up; first in the queue | 1110 |
| | attack captain's agent | refused; second | 1110 |
| | peon 43261 (walk of 293.896393) | none: blocked in this update | 1110 |
| 295.667267 | 43647, attack captain's agent | refused, keep their places | 1110 |
| | 43261 | refused; third | 1110 |
| 295.697113 (new window) | 43647, attack captain's agent, 43261 | 56, 52, 5 | 0 -> 113 |

What takes a path out of the queue (read in the game's rules; only the first
was seen in the recordings):

- its search is served;
- its walk ends or is replaced: a new order, a stop, the end of the walk;
- its unit is found to stand at its place;
- it starts a high-level search of its own, as at a new goal. If its local
  search is then refused, it goes to the end of the queue.

A refused path that asks again keeps its place. A wait does not take a path out
either. A waiting path does not ask, so while it is the first of the queue no
other path of the player can search.

**The window is two update cycles.** The count of used iterations is
set to 0 before every second update cycle: before the cycles with an
odd number `m` (the update cycle `m` of SPEC-0018, ticks `6 m + 1` while
the updates have not drifted), so a window holds the updates of cycles
`m` and `m + 1` for odd `m`. A search that hits the iteration limit
costs 701 (the limit 700 plus the last removal). Read in the game (the
budget table at every search, `c-RXR-1`: ten units given attack-move in
tick 301, all searching first in tick 307, cycle 51): the counts went
0, 87, 228, 400, 542, 1243 in 307, the next five paths were refused
there and again in 313 (still 1243), the count was 0 in 319 (two of
them searched, 701 each, 1402, three refused), 1402 in 325, 0 in 331
(two more), 1402 in 337, 0 in 343 (the last one). So the units started
in pairs two updates apart (first motion 308, 320, 332, 344), the order
of the queue being the order of their first refusals.

Six Orc searches in one update of `c-SEA-4` (284.146637, the second cycle
of its window; no Orc search in the first), walks served newest first.
Local table before -> after, limit 700, budget 1100:

| Unit | Searches from | Cost | Table |
|---|---|---|---|
| attack captain's agent | (9067.80, 7973.46) | 701 | 0 -> 701 |
| 38455 | (7555.65, 7354.44) | 23 | 701 -> 724 |
| 43590 | (7654.54, 7500.24) | 115 | 724 -> 839 |
| 43593 | (7329.18, 7499.50) | 140 | 839 -> 979 |
| image 37960 | (9098.86, 7846.19) | 8 | 979 -> 987 |
| defense captain's agent | (9111.78, 8755.81) | 701 | 987 -> 1688 |

Nobody is refused. With the defense captain's agent before the image, or
more than 121 iterations more in the searches before it, the image would
be. The order of the walks: the defense captain's group order came first
at 284.116791, then the targets the units took, then the attack captain's
group order.

The throttle of SPEC-0020 compares the iterations of the whole window
(not only the unit's own search) with 64.

**High-level budgets.** The high-level searches of SPEC-0020 have
budget tables of their own, kept the same way (iterations used, a
budget, an iteration limit): limit 5000 / budget 800, 2000 / 300 and
400 / 900. A path whose high-level search finds the budget used up is
refused like a local one, for the whole tick. Read in replay
`c-RYP-1` (six peasants ordered to harvest, first searches in tick 307,
cycle 51): the 2000 / 300 table went 0 -> 5 -> 16 -> 2532 for peasants
5, 4 and 3 (peasant 3's high-level search cost 2516) and the other
three peasants were refused although the local table stood at 299 of
1100; the 400 / 900 table took 3 per search. In tick 313 (cycle 52)
the 2000 / 300 table was back at 0 and the other three searched (6,
13, 16), while the local table was not reset (299 -> 689), as above.

**Windows of the high-level tables.** The 5000 / 800 table is set to 0
every fourth update cycle, the 2000 / 300 and 400 / 900 tables every
third, the local 700 / 1100 table every second. Read in the game for the
Human player of `c-SEA-4`, 193.28 .. 194.36
(`c-SEA-4.human-path-budgets-193.28-194.36.tsv`): 5000 / 800 at
193.341980, 193.461731, 193.581482, 193.701233, ... 194.060486 (the game's
cycle counter is 1 modulo 4 there); 2000 / 300 and 400 / 900 at
193.341980, 193.431793, ... 193.611420, 193.701233 (2 modulo 3); local at
the odd counts. The reset comes at the start of the cycle, before its
searches. (`c-RYP-1` had its 2000 / 300 reset at cycle 52, 1 modulo 3, so
do not take the phase of the threes from the cycle number alone.)

A unit whose high-level search is refused stands: no local search, no
turn, its heading stays as it was. It is tried again at every update,
and the first update with a reset table serves it. A failed search costs
5001 in this table, so one unit with an unreachable goal can stop the
next one of the same player for up to three updates. `c-SEA-4`:
- 193.641357: Blood Mage 42608 costs 2, footman 43219 costs 5001,
  footman 42667 is refused there and at 193.671295; it searches at
  193.701233.
- 193.970673: 42667 costs 5001, 42608 is refused there, at 194.000610 and
  at 194.030548; it searches at 194.060486.
- 194.299988: 42608 is first and costs 2, then 42667 costs 5001; nobody is
  refused.

**Searches that need no high-level search.** A high-level search
first maps its start and its goal to high-level blocks and nodes.
- Start and goal in the same block, or in the same node: the call ends
  at once with a direct result. It runs no search, charges nothing and
  is not refused even when the table is used up.
- A goal block without a node does not end the call: the search runs
  to its iteration limit (no path) and is charged that much.

Read in `c-SEA-4` at 178.038803 (cycle 6959, Undead player):
- Ghoul 43329's move away goes from block (359, 286) to block
  (350, 285), which has no node. Its cluster's search (limit 5000)
  removed 5000 nodes without reaching the goal: the 5000 / 800 table
  went 0 -> 5001. Its own search (limit 400) removed 400: the 400 / 900
  table went 0 -> 401.
- Right after, ghoul 33702's two high-level searches (blocks (360, 285)
  to (363, 286), one node) returned at once with nothing charged, and
  its local search ran in the same cycle, although the 5000 / 800 table
  stood at 5001.

**One set of tables per player.** Every budget table, the local one
and the three high-level ones, is kept once for each player: a search
counts against the tables of the player who owns the searching unit,
and never refuses another player's units. In `c-SEA-1`, in the update
batch of 0.119999938, each unit visited at its first update after an
order made two high-level searches and one local search, all counted
in its own player's tables (values before -> after):
- Night Elf (player 3): wisp 11938/11957 5000 / 800 table 0 -> 3,
  400 / 900 table 0 -> 3, local 0 -> 35; wisps 11812, 11851, 11893:
  2000 / 300 table 0 -> 2 -> 5 -> 8, 400 / 900 table 3 -> 5 -> 8 -> 11,
  local 35 -> 38 -> 48 -> 55;
- Undead (player 2): acolyte 11618/11634 5000 / 800 table 0 -> 2,
  400 / 900 table 0 -> 2, local 0 -> 31; acolytes 11537 and 11576:
  no high-level cost, local 31 -> 42 -> 48;
- Orc (player 1): peon 11299/11309 5000 / 800 table 0 -> 2, 400 / 900
  table 0 -> 2, local 0 -> 22; peons 11021, 11089, 11159, 11229:
  2000 / 300 table 0 -> 2 -> 4 -> 6 -> 9, 400 / 900 table 2 -> 4 ->
  6 -> 8 -> 11, local 22 -> 26 -> 33 -> 41 -> 56.
The Orc 2000 / 300 and 400 / 900 tables stood at 12 before this batch
and were set to 0 at its start. In each player, the first high-level
search of the batch went to the 5000 / 800 table and the later ones to
the 2000 / 300 table; why was not read.

### Groups

Members of a group that are neither held nor already walking are
marked while the group moves, and marked units are ignored by local
searches and seeing a point (SPEC-0025, "Members in each other's
searches"). Held members are standing obstacles. The look-ahead check
treats members of the walker's own cluster like any other unit; the
cells it tests are only those of SPEC-0020, step 3. Example
(`c-RSM-2.w3g`, update at movement clock 5.309854): member 1 is at
(383.052, 381.806) cells, its cell is (383, 381), the cell one cell
length ahead towards its target is (383, 380), so the step is to the
south only and the tested cells are (382, 379) and (383, 379). Member
2, at (384.865, 381.832), occupies x 383..384, y 380..381, which is not
tested: the check is free and nobody waits.

## Edge cases

- A unit that is itself waiting for another unit is never made to wait
  by a third one, and does not make it wait either: it is skipped as a
  blocker.
- A faster unit that catches up with a slower one of the same class
  walking in front makes the slower one stand for 20 updates and walks
  round it (footman behind a peasant).
- A unit with another value of the field below is never made to wait;
  the unit that detects it waits instead (footman meeting a knight
  head-on waited twice for 5 updates, the knight walked round it). The
  value compared is a 4-bit field of each unit's path state, NOT the
  size class of SPEC-0020. In `c-RZH-1` it was the same for all the units
  read, foot units of size classes 1 and 2 alike. At tick 343 of
  `c-RZH-1`, footman 4 (collision 31, class 1) caught up with the
  Mountain King (collision 32, class 2), which walked in front, slower
  by one unit of the last place in squared speed. The field was equal
  for both, so the hero was made to wait 20 updates and footman 4 was
  blocked. The field reads as the unit's owning player. In `c-SBJ-1` it
  was 0 for all four heroes of player 0 (death knight `foot`, lich
  `hover`, crypt lord, dreadlord) and 0xC for the ogre and all
  kobolds, which belong to Neutral Hostile (player 12), whatever
  their size. So `foot` and `hover` are not told apart. That the knight of
  the head-on case had another owner than the footman was not
  checked, and no replay yet has units of two players blocking each
  other.
- A unit that dies stops occupying its cells in the tick of its death:
  from that moment no check counts it, and its cells leave the grid in
  the next tick (replay `c-RXR-1`, footman 4 killed by a troll's hit in
  tick 2360 of the log: its cells were marked as not counting at the
  start of the next tick handler and gone one tick later).

## Open questions

1. The high-level budgets: which search uses which table, the phase of
   the resets (the period is known, see "Windows of the high-level
   tables"; the 2000 / 300 one was reset between cycles 51 and 52),
   and how one high-level search can cost 2516 with a limit of 2000.
2. When exactly a group cluster moves its members' cells (after its
   last member's update, or later in the tick), and the cells of a unit
   that starts or stops walking.
3. A unit blocked again soon after a block (the counter of SPEC-0020,
   open question 3), and units that keep blocking each other.
4. Units of other players, air units, buildings, and units that are
   pushed aside.
5. When the cluster flag that makes members of one cluster compare
   speeds (instead of the examining member always waiting) is set.
6. The town markers of the melee AI: which mine is used when several
   are near the hall, whether markers are added, moved or removed later
   (an expansion, a lost hall), and whether their creation takes table
   records of its own (`c-SEA-1` already matches the map-start records
   without modelling them).

## Sources

- Static analysis of the 1.27b game library and the pathing grid,
  agent records and path objects read from the memory of the running
  game.
- Test maps on 1.27b under Wine, 2026-10-18: flat map without
  obstacles; walkers with `move` orders and units of `Player(15)` or
  `Player(0)` standing or walking in the way; positions logged every
  tick.
- Replay `c-RXD-1.w3g` (creeps chasing harvesting peasants), 2026-10-20:
  creation of the movement clusters, the order of the updates and the
  local paths read in the running game during playback.
- Replay `c-SEA-1.w3g`, 2026-11-26: the town markers, read from the
  pathing state of the running game during map initialization and at
  0.035, 0.11, 1.0 and 61.1.

## Verification

Units face 0 when created; the orders are given at tick 0, the first
update of every unit is at tick 4 (tick 10 when its search had to
queue). Positions are world coordinates.

**Standing units in the way.** Footman walkers from (-2500, y) to
(-1500, y), a standing unit at (-2000, y + d):

| Standing unit | d | Walker |
|---|---|---|
| footman, `Player(15)` | 0 | detours north, aiming at (-1968, -5936) from tick 10 (y = -6000 row), rests at (-1511.64, -5998.47), last move tick 743 |
| footman, `Player(0)` | 0 | the same; the standing unit does not give way |
| collision 48 copy | 0 | blocked at tick 298 at (-2110.18, -132.36) (row y = -200), heading turns to the order point at that update, next update turn only, moves again from tick 311 |

**Shared budget (test UO2).** 24 units created in this order, in
pairs: for `k = 0 .. 11` first a footman walker at (-2500, `y_k`) with
`move` to (-1500, `y_k`), then a standing unit of `Player(15)` at
(-2000, `y_k + d_k`), with `y_k = 1800 k - 11000`, `d_k` = 0 for even
`k` and 37 for odd `k`. The standing units are footman copies that
differ only in `collision`: 8 (`k` = 0, 1), 16 (2, 3), 32 (4, 5),
48 (6, 7), 64 (8, 9) and 0 (10, 11). All orders at tick 0, flat open
map. Handled from the last created, the first local searches of the
walkers `k = 11, 10, ..., 4` take 33, 63, 143, 256, 143, 256, 61, 156
iterations, 1111 together after the walker `k = 4`; the walkers
`k = 3, 2, 1, 0` queue and start moving at tick 11 instead of 5. Their
trajectories then agree with the single-walker results (largest
difference 0.14 world units for `k` = 0 to 3 when started at tick 10).

**Walking units (one test, four pairs, rows 3000 apart).**

| Pair | What happens |
|---|---|
| footman east from (-2500, -6000) and footman west from (-1500, -6000) | the westward one (handled first, faster by the arithmetic) makes the eastward one wait: it stands from tick 364 to 484 at (-2022.15, -6000.01); the westward one stands from 364, searches again, walks round north |
| footman east from (-2500, -3000), footman north from (-2000, -3500) to (-2000, -2500) | the northward one makes the eastward one wait from tick 352 to 472 at (-2038.34, -3000.03) |
| footman east from (-2500, 0), peasant east from (-2300, 0) to (-1300, 0) | the footman catches up, makes the peasant wait from tick 280 to 400 at (-2043.54, 0), walks round north |
| footman east from (-2500, 3000), knight west from (-1500, 3000) | the footman waits twice for 5 updates (ticks 316 to 376 at (-2079.42, 2994.36)), the knight walks round |

Ticks during which each unit of this test stood still in the game
(first tick without motion .. first tick with motion again; the first
interval is the start, the last one the end of the walk):

| Pair | Unit | Standing intervals |
|---|---|---|
| 1 | eastward footman | 1..11, 364..485, from 869 |
| 1 | westward footman | 1..29 (turning), 364..377, 394..437, 460..467, from 863 |
| 2 | eastward footman | 1..11, 352..473, from 863 |
| 2 | northward footman | 1..11, 352..365 |
| 3 | footman | 1..11, 274..281, from 760 |
| 3 | peasant | 1..11, 280..401, 406..467 |
| 4 | footman | 1..5, 316..377, 760..767, from 803 |
| 4 | knight | 1..29 (turning), 322..341, 352..359, 376..389, from 676 |

The westward footman's stand 394..437 is a block followed by the search
throttle of SPEC-0020 (its previous search took 79 iterations), and
460..467 a turn without motion by `propWin` (SPEC-0018); the knight's
stands after its blocks are such turns as well.

With the movement arithmetic of SPEC-0018 a model following this spec
reproduced the trajectories of the first and fourth pairs within 1.2
world units at every tick (the knight exactly). In the other pairs the
decision between "wait" and "make wait" came down to one unit of the
last place of the squared speeds, which needs the occasional extra
position commits of SPEC-0018 (open there) to be reproduced.

**Crowd chase (`c-RXD-1`).** Six peasants harvesting a mine 4096 from
their town hall, four creeps (three `nkob`, one `nkot`, all speed 270,
collision 31) attacking them; no input, 45 s. `c-RXD-1.events.tsv`
lists, by game tick, every update of every unit with its position and
every wait, made-to-wait and block that the game decided; a model of
this spec, SPEC-0019 and SPEC-0029 run on the replay should give the
same events at the same ticks. Counts up to tick 9200: 59 waits of 5
updates, 17 made-to-wait of 20 updates, 54 blocks. Most of them are
between the creeps themselves (41 of the 5-update waits and 13 of the
20-update waits are a creep waiting for another creep); a creep waited
for a peasant only twice. Of the creeps' time standing after their
first hit, 8007 ticks were swings (31 swings of about 200 ticks:
`dmgpt1` 0.38 s, then `backSw1` 0.6 s) and 6390 ticks other stands,
mostly single updates (57 of 6 ticks) and 5-update waits (14 of 30
ticks); the creeps hit 37 times in 45 s.

**Seeing past a standing unit (`c-RXD-1`, tick 1585).** Creep 8 has
the local path of its search at its first update (tick 1573), made
towards the position peasant 5 had when the creep's reaction delay
ended (tick 1569, SPEC-0019), from its start (260, 520) through (240, 496), (208, 464),
(176, 432), (176, 400), (144, 400), (112, 400), (80, 368), ... (world
units, start first). The search met the cells of kobold 6, which stands
at (100, 450) until its own delay ends (tick 1607) and occupies cells
x 386..387, y 397..398. So the target is (240, 496) (SPEC-0020, step
2). At tick 1585 the creep is at (250.528, 507.040), within 0.49 cells
of it, and the farthest-point rule runs: (208, 464), (176, 432),
(176, 400) and (144, 400) can be seen; (112, 400) cannot (the fourth
sample enters cell (388, 397) with a step to the lower left, and the
corner rule of size class 1 needs cell (387, 397), occupied by kobold
6). The new target is (144, 400), which lies on the same diagonal as
(208, 464) and (176, 432), so the creep walks straight down the
diagonal. Read in the game: the target was the first point after the
start at tick 1573 and the fifth from tick 1585. Without kobold 6 every
point of the path could be seen and the target would have been the
last point of the list.
