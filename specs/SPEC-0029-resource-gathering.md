---
id: SPEC-0029
title: Gathering gold and lumber (Human peasant)
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (test maps logged every tick)"]
---

## Behaviour

This spec covers a Human peasant (`hpea`) gathering gold from a gold
mine (`ngol`) and lumber from trees (summer tree wall `LTlt`), and
bringing it to a town hall (`htow`) or a lumber mill (`hlum`). Ticks
and the update cycle are those of SPEC-0018. It is a first version: the
cycle, its timing and the numbers are given; the exact geometry of the
approach is given by measured examples (open questions).

### Data

| Value | Field | Peasant |
|---|---|---|
| gold carried per trip | `DataC` of the harvest ability `Ahar` | 10 |
| lumber per hit and per trip | `DataA`, `DataB` of `Ahar` | 1 and 10 |
| time between two hits on a tree | `Dur` of `Ahar` | 1.1 s |
| reach to a tree | `Rng` of `Ahar` | 116 |
| radius to look for another tree | `Area` of `Ahar` | 900 |
| gold of a new mine | `DataA` of the mine's ability `Agld` | 12500 |
| units inside a mine at a time | (measured) | 1 |
| time inside the mine | (measured) | 1.0 s |

A building can take resources back when it has a return ability: the
town hall `Argl` (gold and lumber), the lumber mill `Arlm` (lumber
only). A tree is a destructable with 50 life; its life is the lumber
left in it.

### Orders

- `harvest` (852018) on a gold mine or a tree: from a script
  `IssueTargetOrder(u, "harvest", target)`; from the interface the
  gather button (`Ahar`, at (3,1)) or a right click on a mine or tree.
- While the peasant carries resources back, its current order is
  `resumeharvesting` (852017); when the resources are delivered it
  becomes `harvest` (852018) again and the peasant goes back to the same
  mine or tree.
- `returnresources` (852020) is the order of the interface's return
  button (not studied).

### Reaching a building or a tree

- **A building** (gold mine, town hall, lumber mill) is reached through
  the end of the worker's path (below, "The path to a building"): that
  path ends where its search touched the building's red cells, short of
  its goal, so at the update at which the worker arrives at its last
  point (within 0.49 cells, SPEC-0020, step 3) it stands still for that
  update as at the end of a local path that did not reach its goal, and
  at its next update it enters the mine or gives its gold. In `c-RXI-1`
  each of the 47 entries and deliveries after a walk had this stand
  6 to 9 ticks before the change of order the script read (the stands
  are the `blocked` events of `c-RXI-1.events.tsv`; the script reads
  the order up to a few ticks late). Peasant 5
  was 0.496 cells from the end of its path at its update of tick 859
  (not arrived; it walked on), 0.318 at 865 (arrived: stand) and
  entered at 871, although its footprint was already next to a red cell
  at 859. A worker that arrives while another is in the mine stands
  there with no further update of its path and no search until the
  mine is free (peasant 4: arrived at 865, entered at 1071, in the tick
  peasant 5 left).
  The step after the stand needs the walk's heading (SPEC-0018) turned
  to the building's point. At the update of the stand the heading turns
  towards the direction from the worker to the building's point by at
  most `turnRate` (0.6). At each following update the remaining angle is
  tested: within a small tolerance `T` the worker has arrived (it goes
  in, starts to wait or delivers); otherwise it turns again and stands
  for that update. Never in the update of the stand itself. Read in the
  game: `c-RXI-1` peasant 5, 0.2748 rad off at the stand (q 4.319925),
  0 at the next update (4.349923), went in; peasant 4, 0.0202 off at
  the same stand, arrived at the next update; peasant 0, 0.6596 off at
  the stand of 5.339851, 0.0596 left at 5.369849 and arrived there;
  `c-RXD-1` peasant (950, 953) at the mine, 0.971 off at the stand of
  21.749657, 0.371 at 21.779655 (not arrived, turned again), 0 at
  21.809654 (arrived, started to wait). So `T` lies in [0.0596, 0.371)
  (its value not read). The visible facing is not tested.
  The red cells are the inner 8 x 8 of the gold
  mine's `16x16Goldmine` (the outer ring blocks building only), the
  inner 12 x 12 of the town hall's `16x16Simple` and the whole 10 x 10
  of the lumber mill's `10x10SimpleSolid`, placed by SPEC-0022
  (snapping and placement). Distances from the building's centre at
  which the peasant entered or delivered in the tests of this spec:
  for a mine at (cx, cy) 190.9 from the east and 190.4 from the north,
  156.8 from the west and 156.4 from the south, 263.3 from the
  north-east and about 218 from the other diagonals; at a town hall
  218.8 / 219.3 coming from the west / south and 252.9 / 253.3 from the
  east / north.
- **The path to a building.** The worker's walk to a mine or a town
  hall searches its path as a chase searches towards its target
  (SPEC-0019, "touches the target"): the goal is the building's
  (snapped) position, and the local search stops at the first expanded
  cell whose neighbour steps test a cell of the building's red
  footprint (for the class-1 worker: the square `x - 2 .. x + 1`,
  `y - 2 .. y + 1` around the expanded cell `(x, y)` shares a cell with
  the red cells). That cell's centre ends the path. The building's own
  red cells do not count as an unpassable cell met by the search, so
  with nothing else in the way the worker walks straight to the end of
  the path from its first update (SPEC-0020, step 2). Measured in
  `c-RXI-1` (mine at (-896, 0), red cells x 352..359, y 380..387; read
  in the running game): the six first searches in tick 307 stopped at
  the expanded cells (351, 385) or (351, 383), world (-1040, 48) and
  (-1040, -16); five met no unpassable cell and their workers walked
  straight east from their updates of tick 307; the sixth (peasant 3)
  met the cells of the standing peasant beside it at the start and
  walked to the first point of its path. The high-level search of such a walk
  (SPEC-0020) does not see the building it goes to either: its
  footprint is free for that search, so on open ground the high-level
  path runs straight to the building's centre and the first local
  search is already the one that touches the building (`c-RXI-1`: the
  high-level paths of the six were the start, a point 1.4 to 3.4 blocks
  from it and the mine's centre). For every other walk the building is
  an obstacle of both searches (SPEC-0022): a footman ordered to `move`
  from (-1500, 0) to (-300, 0) through the same mine (test RXK) got a
  high-level path to the north side of the mine and a local path along
  it that met the red cells.
- **Lumber to a War Mill: by distance.** The walk ends at the first
  update at which the place before the update is within the building's
  `collision` plus the worker's of its centre (144 + 16 = 160 for the
  Orc War Mill and a peon) and the direction to the centre is within 0.2
  of the heading. The worker is then still walking: it does not go to the
  end of its path and makes no stand. In the same event it gives its load
  and gets its next harvest order. `c-SEA-4` peon 43345, War Mill 43266
  at (8672, 8096), 221.358719: 158.724 away (164.370 one update before),
  0.1246 off; the end of its path, (8560, 8144), was still 37 away
  (vector `c-SEA-4.peon43345-return-218.30-221.39.tsv`). Whether the same
  distance test ends a walk to a mine or a town hall before its stand was
  not read here.
- **A tree** is reached at the first update at which the distance
  between the peasant's position and the tree's is at most
  `Rng + 16` = 132 (the reach of `Ahar` plus the peasant's collision
  size 16): in 16 approaches from 8 directions the distance at the
  first hit was between 128.0 and 132.0.

### Gold

1. The peasant walks to the mine (SPEC-0018, SPEC-0020). When it
   reaches it and the mine is free, it enters: it is hidden
   (`IsUnitHidden` true) and stays where it stood. In test RUF (mine at
   (-4096, -5120), the peasant coming from the north) it entered at
   (-4080.40, -4932.93), 187.7 from the mine's centre.
2. It stays inside for 1.0 s: a timer of the main queue (SPEC-0002) is
   started at the moment of the entry (its own update when it walks
   in; for a worker taken from the queue of a busy mine, the moment the
   leaving worker's timer fires), and it comes out in the tick in which
   the queue reaches that time plus 1.0, so 200 or 201 ticks (in
   `c-RXI-1` peasant 4 was taken in at q 53.8084335, in tick 10765, and
   came out in tick 10966), then appears again at the
   same position, carrying 10 gold, with order 852017; at that moment
   the mine's gold (`GetResourceAmount`) drops by 10.
3. It walks to the nearest building that takes gold and delivers when
   it reaches it: the player's gold grows by 10 and its order becomes
   852018 (in RUF at (-4080.02, -4317.42), 221.4 from the centre of the
   town hall at (-4096, -4096)). Then it walks back to the mine.

The cycles of one peasant on that layout repeated with the same
numbers: entering the mine in ticks 568, 2135, 3485, 4835, 6185, 7536
(after the first, every 1350 or 1351 ticks), leaving 200 ticks after
each entry, delivering 682 or 574 ticks after leaving.

**Several peasants on one mine.** Only one peasant is inside at a
time. The others wait where they reached the mine (order 852018, not
hidden); when the one inside leaves, the next one enters in the same
tick, in the order in which they reached the mine (test RUJ: three
peasants from the west, north and east entered in the order of their
arrival, ticks 430, 630, 831). With five peasants ordered in the same
tick (test RUF) the mine lost 10 gold every 200 ticks.

**Where a worker comes out.** With `(cx, cy)` the cell of the point
where the worker entered:

1. If its footprint (SPEC-0020, class 1: cells `cx-1 .. cx`,
   `cy-1 .. cy`) at that cell is free, it comes out exactly at the
   point where it entered.
2. Otherwise rings `n = 1, 2, ...` (up to 32) around that cell are
   tried, with `L = cx - n`, `R = cx + n`, `B = cy - n`, `T = cy + n`,
   in this order: the bottom row `(L + 1, B)` to `(R, B)`, the right
   column `(R, B + 1)` to `(R, T)`, the top row `(R - 1, T)` down to
   `(L, T)`, the left column `(L, T - 1)` down to `(L, B)` (the order
   of SPEC-0027 that starts with the bottom side). The first cell whose
   footprint is free is taken, and the worker comes out at its centre.

A footprint is free when its cells are passable (the mine's red cells
are not) and not covered by the footprint of a unit standing there; a
worker waiting at the mine and the worker inside it (at the place where
it entered) both count. Read in the game (`c-RXI-1`: the searched point,
the order of the sides and the result of the search): peasant 4 entered
at (-1052.06, -17.07) (cell (351, 383)), and when it came out in tick
1271 peasant 1 stood on that cell, peasant 2 on (351, 385) and peasant 0
was inside the mine at (351, 381); ring 1 has no free cell, ring 2
gives (349, 385), and it came out at (-1104, 48). Peasants 5 (tick 2866)
and 3 (tick 5380) entered at cell (351, 385) where the worker that had
just entered the mine stood; ring 1 has no free cell, ring 2 gives
(350, 383) first, and both came out at (-1072, -16). (Test RUF: entered
at (-6162.17, -5957.45), came out at (-6192, -5936).) The units that
make a footprint not free here are those that would close the cells for
a local path search of a ground unit (SPEC-0021): standing and walking
units, a worker on its first walk to the mine and any waiting worker;
not a worker of the gathering cycle that walks (it blocks no local
search, below) and not a worker hidden in the mine. `c-RXD-1` tick
4191: worker 4 came out from its entry cell (443, 385) while worker 2
waited on that cell and worker 0, on its first walk to the mine,
walked past with its cells at (440..441, 381..382): ring 1 had no free
footprint, in ring 2 (442, 383) met worker 0's cell (441, 382) and
(443, 383) was taken: out at (1904, -16). `c-RXI-1` tick 3497: peasant 3
came out on its entry point (351.1182, 385.5313) although peasant 2, in
the gathering cycle and walking to the mine, had its cells in that
footprint.

The footprint is tested cell by cell, rows from the bottom, each row
from the left; the first closed cell ends the test. A unit's cells are
the 2 x 2 cells from `floor(x - 1)` to `floor(x + 1) - 1` (and the same
in y) for its position `(x, y)` at its last commit.

Which units close a footprint depends on the coming-out worker's
closing kinds at that moment, as for its searches (SPEC-0021, "Which
cells a gathering worker's checks meet" above): a cell is closed when
one of its entries carries a kind of that set. A worker in the
gathering cycle tests the gathering kind only; a worker not (yet) in
the cycle tests the ordinary unit kind. Read in the game, every cell
test of the search with its result, `c-SEA-4` mine 31997, entry cell
(671, 667) for both:

- 183.138199, peon 42486, in the cycle (its own cells building-only
  before the search): gathering kind. Ring 1 is closed by the cells of
  42556 (inside the mine, ordinary kinds incl. the gathering kind).
  Ring 2's first cell (670, 665) passes all four cells, although the
  Orc Blademaster's entry is on (669, 664) (its kinds have no gathering
  kind). Out at (670.5, 665.5) cells.
- 185.129059, peon 42416: its own cells carry the ordinary kinds during
  the search and are building-only from 185.134, so it is not in the
  cycle at that moment: ordinary unit kind. (670, 665) fails on
  (669, 664), the Blademaster's entry; (671, 665) passes all four cells.
  Out at (671.5, 665.5) cells.
- `c-RXI-1` tick 3497: peasant 2, walking in the cycle, has building-only
  entries on all four cells of peasant 3's entry footprint; they close
  for neither set, and peasant 3 comes out on its entry point.

Why 42416 was not in the cycle at its exit (it had building-only cells
while waiting at 183.12) was not read.

**An empty mine.** When the last gold is taken (the mine had 30 in
test RUJ: three trips), the mine's gold is 0 as the peasant leaves it
and the mine is gone; the peasant delivers its 10 gold and then stands
with order 0.

**Arriving at the tree.** Each time a lumber worker's walk to its tree
ends (the arrival test of SPEC-0019, by reach, by touching the tree or
by the give-up mark of SPEC-0025), the harvest checks the place. The
check passes when either of two tests passes:
- the range test: the distance from the worker to the tree's point
  against `Rng1` of `Ahar` / 32 plus the worker's collision in cells
  (116 / 32 + 0.5 = 4.125 cells; the tree's size does not count);
- the touch test of the path code (SPEC-0025, "Blocked units"): the
  ring of cells around the worker's cell meets a cell of the tree.
The harvest also keeps a "ready" mark, which is clear at every arrival
at a tree (it was clear at each one read: first walks, walks to
another tree, walks back from a delivery). Then:
- passes, mark clear: the retry counter is set to 3, the worker gets
  the walk to the same tree again (this is where its search set changes,
  "Entering the gathering cycle"), the mark is set at once and the
  counter drops to 2. A worker already at its place arrives again at
  its next update (6 ticks later), the check passes again and the work
  starts. So a worker that arrives within range starts the work one
  update after its arrival, never in the arrival update;
- passes, mark set: the work starts. The swing starts at the queue time
  of that update; the first hit (swing point) is 0.433 s later, the
  backswing ends 0.567 s after the hit, the next swing starts 0.1 s
  later, i.e. one hit every 1.1 s (220 ticks) on queue times;
- fails, counter 0: the worker drops the tree, and 0.5 s later it takes
  another tree ("Another tree" below). A computer player's worker without
  lumber does neither: its order ends in that same update and it is idle.
  Its AI gives it a new job at once only when it is marked ("A marked
  worker that becomes idle"); without the mark it stands until the next
  order;
- fails, counter above 0 (not seen in the replays read): the walk to
  the tree is given again and the counter drops by one.
Read in the game, `c-RYP-1` (ticks of queue times, Q(k) < e <= Q(k + 1)):
- peasant 0, first walk: arrives at 997 (range passes), walks again,
  check at 1003 (q 5.0099878) passes, the swing starts; hits at q
  5.4429874 = tick 1089, then 1309, 1529, ..., 3069 (ten hits, every
  220 ticks); the tenth hit's backswing ends at q 15.9099751 = tick
  3183, where the walk back is ordered. Second load: arrives at 4789,
  starts at 4795 (q 23.9695663), hits from 4882, walk back at 6976;
- peasant 5: arrives at tree 27 at 1309 by touch, 4.4925 cells from
  the tree's point (range fails, touch passes): walks again (a new
  search at 1315), arrives within range at 1351 and starts there (its
  mark was set at 1309);
- `c-SEA-4` peon 43345, tree 4064 at (7808, 8128), order of 223.095108:
  its local path ends at (7920, 8176), where the search touched the
  tree. At 226.038986 the step ends 13.3 from that point (arrival test
  of a path point: 0.49 cells = 15.68): end of the path, the tree is
  touched, so it is marked as arrived without a patience count or draw,
  stands at (7933.314, 8177.055), 134.57 from the tree's point (outside
  the reach of 132) and turns the last 0.294. At 226.068924 it arrives
  by the mark (records 94833 .. 94838); range fails, touch passes, so
  it walks again (search 226.098862), is 129.92 away at 226.128799 with
  0.6247 left to turn, and starts the work at 226.158737. Vectors:
  `c-SEA-4.peon43345-walk-221.87-226.29.tsv`,
  `c-SEA-4.peon43345-searches-221.87-226.29.tsv`;
- `c-SEA-4` peasant 41459, tree 9727 at (8064, -10560), order of
  288.315155: its path ends at (8176, -10480). At 288.917053 the step
  ends 14.66 from that point: end of the path, marked as arrived; it
  turns by its 0.6 of the 0.6658 to go. At 288.946899 it arrives by the
  mark with 0.0658 still to turn: the angle limit is 0.2, the turn need
  not be finished. It is 148.87 from the tree, so range fails, touch
  passes, and it walks again (search 288.976746). At 289.096130 it is
  130.29 away and turns 0.6 of 0.6697; the work starts at 289.125977.
  Vector: `c-SEA-4.peasants-41459-43733-tracks-288.30-290.70.tsv`;
- peasant 4: arrives at tree 22 at 1243 by the give-up mark, 4.4871
  cells from the point, both tests fail: drops the tree; 0.5 s later
  it takes tree 14, arrives at 1351 (range passes), starts at 1357;
- peasant 1 as peasant 0: arrives at 1231, starts at 1237;
- peasants 2 and 3 as peasant 4: both tests fail at 1471 and 1807,
  another tree 0.5 s later, arrivals there at 1579 and 1915, starts at
  1585 and 1921.

**Another tree.** When the arrival check fails with the retry
counter at 0 (above), the harvest takes another tree 0.5 s later: among the trees within `Area1` of
`Ahar` (900) of the current tree's point, the current one excluded and
only harvestable ones, the one with the smallest high-level path cost
from the worker. The cost of a candidate is a high-level search
(SPEC-0020) from the worker to it, with the candidate's own cells and
the worker's counted as free and an iteration limit (32 at first, then
after each success the smaller of the limit and that search's removal
count plus 16; a search that fails or hits the limit drops the
candidate); the cost is the length of the found path, the sum over its
legs of `isqrt(4 * (dx^2 + dy^2))` with `dx`, `dy` the difference of
the two nodes' coordinates in the high-level grid, i.e. the integer
square root of the squared leg length in cells (a leg ending at a node
of a special kind counts 2 instead; none occurred in the cases read),
or the same for the start-goal distance when both lie in one node. The
candidates are visited through the grid of 256 x 256 cells of
SPEC-0019 ("Order of the responders"): rows from the bottom, each row
from the left, and in each cell the tree created last first. The first
candidate with the smallest cost is kept (later equal costs do not
replace it), and the worker gets a harvest order on it. `c-RYP-1` peasant 4 (read in the game): arrived at
tree 22 in 1243 out of reach, at 1343 about 30 candidates with costs 4
to 32, the first with cost 4 was the tree at (358, 378); it turned to
it at 1351 and started chopping it at 1357.
Each search runs to the candidate's own point, its cells and the
worker's counted as free. The path can have several legs, so the search
has to be made: the straight-run cost is not enough (`c-SEA-4` below).
In `c-RYP-1` every search found the point in one straight leg, and
the cost was the straight-run cost from the start
to the tree's point, `isqrt(4 * (dx^2 + dy^2))` with `dx`, `dy` in
high-level grid units (2 cells). `c-RYP-1` peasant 0 after its delivery
at 11578 (search from the felled tree 2's point, high-level (177, 191)):
all 34 candidates had exactly that cost, from tree 1 (177, 190) and
tree 9 (178, 191) with 2 to tree 34 (181, 195) with 11; tree 14 (179,
189) had 5, so tree 9, the first of cost 2 in the visiting order (after
trees 16, 15 and 14), was kept.

**When the tree is gone.** A tree felled while a worker works at it
(by that worker's hit or another's) ends the work of every worker at
it at the end of that worker's own backswing (the hit's backswing,
0.567 s after its hit; the hit itself lands on the tree as usual). At
that moment the worker takes another tree by the rule above, the
search starting from the worker, and gets a harvest order on it: a
walk, ended by the arrival test, then the arrival check with its ready
step as always ("Arriving at the tree"). The swing cycle's 0.1 s pause
started at that backswing end goes on: a worker that has started the
work on the new tree by then (both checks passed at its next updates,
the worker not having to move) swings at the end of the pause as in the
cycle; one that has to walk starts its swing when its work starts (the
swing point 0.433 s later). The load carried so far stays. The tree the
worker returns to after a delivery is not changed by this switch: it is
still the felled one, so after the delivery the worker takes another
tree by the rule above with the search starting from the felled tree's
point (the worker is at the hall), and walks there.
This search is made anew at every delivery for as long as the
remembered tree is the felled one: the tree chosen after the delivery
does not become the remembered tree, so the next delivery can send the
worker to another tree although the last one still stands. Read in the
game, `c-SEA-4` peasant 33135 (a computer player's; vector
`c-SEA-4.peasant33135-tree-picks-174.38-190.97.tsv`): its tree
(8000, -10176) fell at 171.786804. Both later deliveries searched from
that point:

| delivery | candidates | cost of (8064, -10304), 32nd | cost of (7936, -10304), 34th | taken |
|---|---|---|---|---|
| 174.381409 | 48 | 6 (straight run 4) | 4 | (7936, -10304) |
| 190.971909 | 47 | 4 | 4 | (8064, -10304), the first of cost 4 |

The tree (8064, -10048), a candidate of the first search with 10 life,
is no longer one in the second; most likely its fall changed the
high-level nodes and with them the cost. At 190.971909 the tree
(7936, -10304) had 40 life left. No draw and no step of the AI's tree
cursor goes with these choices.
Read in the game, `c-RYP-1` (trees numbered in creation order, from 0):
peasants 0 and 3 worked at tree 2; peasant 3's hit at 10010 felled it.
Peasant 0 (hit at 9996, backswing end 10109): another tree at 10109,
tree 1 (the first of cost 4, from the worker), arrival checks at 10119
(ready step) and 10125 (start), swing at 10129 (the end of the 0.1 s
pause), hit at 10216 on tree 1. Peasant 3 (backswing end 10123): tree
1 too, walked, arrival checks at 10167 and 10197, swing at once at
10197, hit at 10284. Peasant 0 after its delivery at 11578: candidates
costed from tree 2's point (cost 2 for the trees in the next
high-level nodes); the first of cost 2 in the visiting order was tree
9, so it walked to tree 9 (not to tree 1, which it had chopped since
10216). There its arrival check failed (both tests) at 12580, and 0.5 s
later (12680) it took tree 1 again, starting at 12700.

**A tree felled while a worker walks to it.** The worker keeps its order
and walks on. The only effect on the way is a new local search to the
same point at its next movement update (most likely because the target
object of the walk is gone); the felled tree's cells are open then, so
the path can lead to the tree's own point. The walk ends by the ordinary
arrival test, with its turn part. At the arrival the harvest finds no
tree, and in that same update:
- a worker with a full load of lumber walks back with it;
- a **computer player's** worker without lumber gets 851974 (no target),
  which is over at once; it is idle, and its AI sends it to wood: the
  cursor of the AI's wood list ("The melee AI's wood order") moves on one
  place and the worker gets the order 851971 on that place's tree. No
  search for another tree is made. This is the same switch as for a
  computer player's worker whose arrival check fails, without the 0.5 s.
  Both need the wood mark ("A marked worker that becomes idle"): a ghoul
  without it gets nothing and stands.
  The new tree is also the one it returns to after its delivery. The
  list is not checked at this point, so the place can hold a tree felled
  since the last refill. The order then names the felled tree, and the
  harvest makes the search of "Another tree" at once, with the circle of
  900 and the start of the paths at that tree's point; the felled tree
  becomes the remembered one (two cases, 43689 below);
- every other worker (a computer player's with some lumber; read, not
  seen: a human player's with any load) makes the search of "Another
  tree" above at once, with the circle of 900 and the start of the paths
  at its own place, and gets the order 852018 on the tree found (17
  records). The remembered tree does not change. When nothing is found
  (read, no case) it searches once more round its remembered tree, and
  then walks back if it has a load.

The same search is made at the end of a swing when the tree was felled
by another worker during it (seen for a computer player's worker with 4
lumber; without lumber not seen).

Read in the game, `c-SEA-4` Human peasant 33135 with 4 lumber (vector
`c-SEA-4.peasant33135-two-orders-217.00-218.55.tsv`): its tree 9643 is
felled by 33669 at 216.349136, its own hit at 216.563690 brings nothing,
and at the end of the swing, 217.127518, it takes 9692 (cost 4). That one
is felled by 43733 at 217.147476; at the arrival, 217.611511, it takes
9629 (cost 6, the first of three). At 218.359955 peasant 43689 arrives at
9692 with no lumber. The AI's list gives it 9692 again (place 1, refilled
at 217.097580 when 9692 still stood), and the search round 9692 takes
9629 (cost 4; 9636 has the same cost and is visited later). It works
there from 218.988647, vector
`c-SEA-4.peasant43689-felled-to-9629-218.21-218.99.tsv`.

The same worker once more: 9629 at (7808, -10304) falls at 293.22 while
43689 walks to it with no lumber. At 293.443726 the arrival test passes
127.35 from the felled tree's point. The worker is idle and stands; the
AI's cursor moves to place 7 of its list, which still holds 9629, so the
order 851971 names the felled tree, and the search round it (40
candidates) takes 9678 at (7872, -10432). The walk: local search at
293.478546, two iterations, path to (7920, -10320), where it touches the
tree; end of that path at 293.597931, 136.39 from the tree's point; by
the mark it arrives at 293.627777 (range fails, touch passes, walk given
again); second search 293.657623; the work starts at 293.717316, 131.75
from the point. Vector
`c-SEA-4.peasant43689-tree-9678-293.32-293.72.tsv`.

Read in the game, `c-SEA-4` Human peasant 33135 (vector
`c-SEA-4.peasant33135-felled-tree-208.46-211.76.tsv`): sent to
(8064, -10304) at 207.831848, felled at 208.520416 by 41372; new local
search at 208.550354 (26 iterations); arrival at 210.047241 at
(8109.330, -10182.361), 129.8 from the tree's point. The AI's list was
refilled at 209.099213 (the felled tree out): 9643 (26), 9783 (27), 9692
(27), 1873 (27), 9685 (27), 9342 (28), 9300 (28), 9804 (28). The cursor
goes 7 -> 0, the first place: 9643 at (7808, -10048).

**Entering the gathering cycle.** A gold worker enters the cycle at
its first exit from a mine (below). A lumber worker changes its set of
closing kinds for searches (SPEC-0020, "Trees in the local search") in
two steps: at the first walk again to its tree (the arrival check
passing with the ready mark clear, "Arriving at the tree") it adds the gathering kind to
the ground kind; at the end of its first work at a tree (the walk back
with its load) it changes to the gathering kind only, and it is set to
that again after each delivery. Read in the game, `c-RYP-1`: peasant 5
searched with the first-walk set up to 1081 and with both kinds from
its retry at 1309 (its search of 1315); peasant 0: ground kind until
997, both from its retry at 997, the gathering kind only from 3183
(end of its first work) and again from 3985 (after its delivery);
peasant 4 at 1231 (not arrived) still had the first-walk set.

A move order between two harvest orders takes the worker out of the
cycle only while the move lasts. Read in `c-SEA-4`, peon 43345, which
had worked at trees before: moved off a building site (SPEC-0026) from
221.927536 to 223.010284, its cells are ordinary unit cells; the search
of its resumed harvest order (223.040222) and the one of the computer
player's next order to tree 4064 (223.100098) have the gathering kind
only again, so both touch the tree's gathering layer. The next arrival
check (226.068924, mark clear) adds the ground kind as after a first
walk: the search of 226.098862 has both kinds and touches nothing (701
iterations, one point, the closest cell).

**Workers in the gathering cycle do not block each other.** A
worker's cells (SPEC-0021, "Occupied cells") block other ground units
until it first comes out of a mine; from that moment on, while it goes
on gathering (walking to the town hall with its load, giving it,
walking back to the mine, waiting at the mine), its cells block only
the placing of buildings and no unit's local search, seeing a point or
look-ahead check. Nor does such a worker see other units in its own
checks: peasant 5 of `c-RXI-1`, out of the mine in tick 1071, had no
wait at its update of 1075 although peasant 2, still on its first walk
(blocking), was next to it, and from 1094 to 1108 it walked through
peasant 2 (down to 2.3 apart, both walking) without any wait or block.
So workers that have been in the mine once walk through each other and
through every other unit's way, with one exception: a worker WAITING at
the mine marks its cells so that the local search of a gathering
worker meets them as unpassable (`c-RXI-1` tick 1279: worker 4,
walking back to the hall, searched along the row past two waiting
peasants; the search touched their cells (350, 383) and (350, 384), so
it took the second-last point of its path first, SPEC-0020 step 2,
instead of walking straight to the end). A lumber worker WORKING at
its tree marks its cells in the same way (the same kind of entry as a
waiting worker at a mine): `c-RYP-1` tick 3537, peasant 2, working at
its tree since 1585, held cells x 350..351, y 387..388 with such an
entry, and peasant 5's search (gathering kind only, SPEC-0020) found
them closed and did not step onto (350, 389) next to them (read in
the game). A worker on its first walk to the mine,
or one waiting there for the first time, still blocks like any unit
(and sees others). Whether a gathering worker sees units other than
workers (creeps, soldiers) was not tested.

The same holds for the Orc peons of the melee AI in `c-SEA-1`, read at
every local search from 0.12 to 1.4 s (which unit each search met and
whether it closed the cell):
- the starting peons with a gold harvest order were passed by every
  search at 0.12 (the other peons', the builder's, which is not a
  gathering search), although none had been in the mine yet: at the
  start of the melee game they already count as workers in the
  gathering cycle. Whether that comes from their harvest order of the
  map start or from the AI's harvest order at 0.1 was not read;
- a harvesting peon's own search passes every unit except a worker
  waiting at the mine: peon 11089, waiting at gold mine 699 from its
  arrival at 0.54, closed the cells of peon 11229's searches at 0.66
  and 0.81, while walking peons (and wisps, acolytes and the builder)
  were passed;
- the builder 11299 and the wisps and acolytes are ordinary units:
  they close the cells of the searches of ordinary units (the wisps'
  and acolytes' searches met each other), and a harvesting peon passes
  them;
- later in the game, peon 10461's search at 50.515453 (on its harvest
  walk after the AI's order at 47.097) was refused ten times by peon
  11159, standing at mine 699 waiting to go in since 50.275585 (its
  cells (668, 666), (668, 667), (669, 667)); so the path was not clear
  (SPEC-0020, step 2).
A unit's own cells never close its own search, and a walking unit's
cells close no search (SPEC-0021). A worker inside the mine keeps its cells where it
entered (they count when the place of a worker coming out is chosen,
below), but blocks nothing while hidden. Read in the game (`c-RXI-1`,
the bits of the cells' entries for the six peasants every 6 ticks from
tick 850 to 1560 and at 19 s): first walk and first wait blocking;
blocking only buildings from the update after the first exit (peasant 5
out in tick 1071, peasant 4 in 1271, peasant 0 in 1471); all six so at
19 s. In the log, after tick 1003 no worker of `c-RXI-1` waited for or
was blocked by another, and 1745 times two walking workers were closer
than 32 (down to 0.12, a worker going to the mine and one coming back).
What ends this state (another order, a mine that is gone) was not
tested.

**Which cells a gathering worker's checks meet.** Each check of a
gathering worker (local search, seeing a point, look-ahead) uses the
gathering kind only (SPEC-0021, SPEC-0020 "Trees in the local search").
The cells of a worker in the gathering cycle carry only the kind that
closes them for the placing of buildings, never the gathering kind. So
a cycle worker's checks pass every other cycle worker, standing or
walking, turning in place after a search or not. Whether the other one
stands at that update does not matter. A worker that is not in the
cycle state has ordinary unit cells, which carry the gathering kind,
and cycle workers meet it like any unit (SPEC-0021: as a standing unit
in searches, and in look-ahead checks).

The look-ahead of an ordinary walking unit does not meet a cycle worker
either (read for a moving one; a standing one follows from the kinds).
`c-SEA-4` 199.369446 .. 199.609: ghoul 42460, on a
`move` from its captain, walks through the cells of ghoul 42894, which
returns to the hall with wood; no wait and no block (vector
`c-SEA-4.lookahead-entries-170-199.tsv`).

Read in the game, `c-SEA-2`,
every look-ahead cell test near mine 700:

- 11.309 .. 11.429, and 14.998 .. 15.118: peon 11119 stands at
  (9104, 9008), then at (9136, 9008), turning after its search, its
  cells cycle-only. The look-aheads of peon 11051 (returning) and of
  the other peons list it in their cells and pass it. The Orc mine
  marker (9024, 8928), ground kind only, is passed as well.
- 121.701324: peon 10594 stands at (9150.98, 9008.51), stopped at a
  corner of its path. Its cells carry the ordinary kinds, gathering kind
  included. The look-aheads of peons 11051, 12181 and 12471, all cycle
  workers, fail on them (SPEC-0025, the patience counter).
  - 10594 had come out of mine 700 at 121.541412 and was put at
    (9168, 9008). It kept its harvest order and took 3 records, not a
    return order with its load.
  - From then its own checks used the first-walk set (ground and
    gathering kinds), as a worker that has not been in the cycle yet.
  - What returns it to the cycle state, and why it came out without
    a load, was not read.

Ghouls on a tree order of the AI follow the same rule from the first
update of the order. `c-SEA-4` (`c-SEA-4.ghoul42460-track-190.09-192.62.tsv`):
the order of 190.098724 takes five ghouls out of a captain's group; at
that update ghoul 42460 already checks with the gathering kind only, and
it passes ghoul 33702 from 190.338226 on, 42894 and 43414 later (the
cells of all three read as cycle-only at 192.378983 .. 192.498734). It
also passes Crypt Lord 43213, who walks for his captain (191.989792,
192.019730): his cells carry the ground kind but not the gathering kind.
So a unit that is no worker does not close cells for a gathering check
here; whether that holds for every such unit was not read.

A lumber worker's cells change with its stay at the tree. From its
arrival at the tree (the update that takes its records for the tree) its
cells are ordinary unit cells, gathering kind included. This lasts
through its walk to the work spot and its work, until it leaves with
its load (its return order). On its walks to the tree and back they are
cycle-only again. Cycle workers' look-aheads therefore see a lumber
worker that walks to its work spot after its arrival (as a moving
unit), but pass one that walks to or from its tree. Read in the game,
`c-SEA-4`, the cell entries of peasant 41372 at every tick 150 ..
168.6:
- cycle-only (0x08) while walking to its tree;
- ordinary (0xDA) from its arrival at 153.1 until its return order at
  164.437;
- cycle-only again on the walk back and on the next walk to the tree;
- ordinary again from its arrival at 168.533569.
At 168.563507 peasant 43271 (cycle-only cells) waits for 41372 walking
to its work spot. From 167.9 to 168.4 the two walk side by side, down to
5.9 apart, both cycle-only, and neither sees the other.

Such a worker also changes where a cycle worker cuts its path ("Seeing a
point", SPEC-0020): while it stands it closes the cells there too.
`c-SEA-4` 199.608948: peasant 43271, on its way to its tree, does not see
(8336, -10320), because peasant 41372 stands on cell (643, 63), at (8304.668,
-10238.292). At its search of 199.459259 41372 was still walking to that
place, so the path goes through. The cells of a felled tree close nothing
from its death on: at 202.248459 the search goes through those of tree 9790,
which still closed its cells at 201.739517. All 8 cuts of this walk follow
the rule (vectors `c-SEA-4.peasant43271-walk-199.30-204.02.tsv`,
`c-SEA-4.peasant41459-walks-199.30-203.25.tsv`).

**Place set again from the world position.** At some steps of the cycle
the game puts the worker's movement place back to the unit's position in
world units:
- the end of its work at a tree (`c-SEA-4` peasant 41372: 149.343475,
  164.432098);
- its delivery at the hall (151.374252);
- the start of a walk to the tree (166.612564; also its first one after
  training, 85.766075);
- the start of its work, at the end of the work-spot walk (92.722252).
In cells of SPEC-0020, with `L` and `B` the map's left and bottom edge in
world units (`-12288` in `c-SEA-4`) and `P` the unit's world position,
`P = (add(px * 32, L), add(py * 32, B))` from the cell place `p` (the
multiplication by 32 raises the exponent by 5; `add` is that of
SPEC-0004, which drops the shifted-out bits, so `P` is rounded toward
minus infinity, not to nearest):
`T = (sub(Px, L) / 32, sub(Py, B) / 32)` (the division by 32 lowers the
exponent by 5); `C = add(p, mul(v, e))` (the current place, `e` the
elapsed time); `delta = sub(T, C)` per coordinate; the new place is
`add(C, delta)` per coordinate. All operations are those of SPEC-0004.
Because world units have fewer bits after the point, `T` can differ from
the old place by a few units of the last place.
`add` ignores an operand 23 or more binary orders smaller (SPEC-0004), so
a `delta` of one unit of the last place leaves the place unchanged, and
two units change it.
Read in the game for 41372 (velocity 0 at all four):
- 151.374252: y `0x42966D5E` (75.213608), world -9881.1640625 =
  `0xC61A64A8`, back `0x42966D60`, `delta` `0x37800000` (2^-16), new y
  `0x42966D60`; x `0x44215C7A` unchanged;
- 149.343475 and 164.432098: `delta` y `0x37000000` (2^-17, one unit at
  y 64.0), so no change; at 166.612564 `delta` is 0;
- 85.766075 (start of its first walk to a tree after training): y
  `0x42831D1A`, `P` y `0xC61F38B9`, back `0x42831D1C`, new y `0x42831D1C`;
- 92.722252 (at the end of its work-spot walk): y `0x42BED9D2` -> `0x42BED9D4`.
All six cases are reproduced bit for bit with the SPEC-0004 `add` and
`sub` (with IEEE rounding to nearest, 85.766 and 92.722 come out wrong).

A worker on a build order checks with the ground kind only, so it passes
the cells of cycle workers as well; its own cells are ordinary.
`c-SEA-4` 0.33 .. 0.45:
- Human peasant 43759 walks to its Altar site (9120, -9632) and makes
  look-ahead tests on cells (662, 73), (663, 73) and (664, 71 .. 73).
- Start peasant 43619 (harvest, cycle-only cells, at (8915.41,
  -9946.01) .. (8938.17, -9963.16)) is in (662, 73) at 0.33 .. 0.39
  and is passed. The two come within 10.8 of each other at 0.45, and
  neither waits.
- 43619's own checks (gathering kind) pass 43759's ordinary cells as
  well.

**A worker that starts waiting pushes others aside.** A worker that
reaches an occupied mine stands, and at its next update it starts to
wait (its cells now block as those of a standing unit). At that moment
every unit too close to the waiting worker (see the test below) is
moved to the nearest free place, found by the search of "Where a worker
comes out" (rings around the moved unit's own cell, the centre of the
first free cell). `c-RXI-1`: peasant 2 reached the occupied mine and
stood (its last step in tick 1111), and at its update in tick 1117 it
started to wait on cells x 350..351, y 384..385. Peasant 5 (in the
gathering cycle, walking west with gold, cells x 349..351, y 384..385)
was 16.26 from it and was moved: from its cell (350, 385) the ring 1 cells
(350, 384), (351, 384), (351, 385) (peasant 2), (351, 386), (350, 386)
(a worker waiting at x 350..351, y 386..387) were taken, (349, 386) was
free, and peasant 5 went on from its centre (-1104, 80) (the log shows
the new position in tick 1118). Other workers started waiting in ticks 871 (two),
1075, 1105 and 1177 with nobody on their cells: nothing moved.

The push test is made on distances between centres, not on cells.
A unit is pushed when its centre is closer to the waiting worker's
centre than the two collision sizes together plus 0.1 (32.1 for two
workers of collision 16). Only units of the waiting worker's player are
moved; hidden units (inside the mine) are not.

- The waiting worker uses its position where it stands.
- Every other unit counts at the place it has at the moment of the
  wait start. Within a tick:
  - units that walk freely take their step first, so they count at
    their place after this tick's step;
  - the wait starts (with their pushes) come next;
  - units whose look-ahead meets a block in this tick (they step to
    the reached point, or retry) are handled after that, so they count
    at their place before this tick's step.
- `c-SEA-1` 25.046797: 11089 walks freely. Its step to
  (9189.26, 9029.39) is made before 11159's wait start, so it counts
  there (32.65).
- `c-SEA-2` 166.283249: 1939 and 10444 both meet a block in this tick.
  - 11189's wait start sees 1939 at (9087.55, 9129.62), 34.55 away,
    and 10444 at (9111.63, 9133.77), 10.11 away.
  - 10444 is pushed to (9072, 9168) before its own blocked step.
  - 1939's step to (9092.86, 9131.68), 28.99 away, comes after the wait
    start, so 1939 is not pushed.
- This order rests on these two ticks (the order in which the
  positions were written).
- Sharing cells does not matter by itself: two workers 32.65 apart
  whose footprints share two cells are not pushed (`c-SEA-1` 25.046797
  below), and a worker 51 apart is not pushed either.

The same push is made when a worker arrives at its tree (the update in
which it takes its records for the tree). `c-SEA-4` 168.533569: peasant
41372 arrives at its tree at (8310.31, -10180.05). Peasant 43271 of the
same player, walking past, is 21.1 away after its own step of that tick,
(8331.36, -10181.93). It is moved to the cell centre (8368, -10224) and
then waits for 41372 (vector
`game-data/1.27b/replays/c-SEA-4.peasant43271-167.09-169.26.tsv`). Only this one case was read;
the distance test was assumed to be the mine's.

Checks (more in `c-SEA-1.push-distance-checks.tsv`, where the split is
between 31.80, pushed, and 32.65, not pushed):

| case | waiter at | other at | distance | pushed? |
|---|---|---|---|---|
| `c-RXI-1` tick 1117 (above), peasant 2 / peasant 5 walking | (-1050.50, 48.23) | (-1066.68, 46.62) | 16.26 | yes |
| `c-SEA-2` 166.283249, 11189 / peon 10444 | (9121.62, 9135.34) | (9111.63, 9133.77) | 10.11 | yes |
| same, peon 1939 (blocked this tick, before its step) | (9121.62, 9135.34) | (9087.55, 9129.62) | 34.55 | no |
| `c-SEA-2` 123.745201, 12181 put / peon 11329 | (9232, 9008) | (9251.71, 9007.90) | 19.71 | yes |
| `c-SEA-1` 95.425766, 11021 / peon 2276 walking | (9326.48, 9060.46) | (9323.32, 9028.82) | 31.80 | yes |
| `c-SEA-1` 25.046797, 11159 / peon 11089 walking | (9198.83, 9060.61) | (9189.26, 9029.39) | 32.65 | no |
| `c-SEA-4` 1.019999, 42486 / peon 42556 standing | (9126.88, 9095.91) | (9164.51, 9061.78) | 50.80 | no |

`c-SEA-1` 25.046797 (tick 5011), mine 699:
- peon 11159 reached the mine at 25.016802 and stood at
  (9198.83, 9060.61), cells 670..671 x 666..667. The mine was busy.
- peon 11089 had come out of the mine at about 24.93, put at
  (9200, 9040), and walked away with its load (return order). At
  25.046797 its step had already brought it to (9189.26, 9029.39),
  cells 670..671 x 665..666. It is on the grid (its cells are marked
  as a walking unit's).
- 11159's update comes first in the tick. It starts to wait (one
  record, 15278). 11089 shares (670, 666) and (671, 666) with it but
  is 32.65 away, so it is not pushed and walks on: (9186.59, 9026.72)
  at 25.076792.

**A worker that starts to wait where a waiting worker stands moves
itself.** If the cells of a worker that starts to wait meet the cells
of a worker already waiting, it is put at the nearest free place
itself, found by the search below (only waiting workers' cells
count). `c-SEA-4` 1.019999, two start peons at the busy Orc mine:
- 42486 starts to wait at (9126.88, 9095.91), cells 668..669 x
  667..668. 42556, 50.80 away, is not pushed by it.
- 42556, standing at (9164.51, 9061.78) (cells 669..670 x 666..667,
  sharing (669, 667) with 42486), starts to wait later in the same
  tick, at (9168, 9040): the centre of cell (670, 666), the first
  free cell of ring 1 around its own cell (670, 667). Its wait start
  makes 3 records.
- Not read: whether only the cells of waiting workers move it (the
  cases read are consistent with that); this is a guess from one case.

**A moved worker's wait start is retried.** In a tick, the wait starts
of the workers at a mine come before the movement updates, in an order
of their own. A worker's wait start tests whether it can wait where it
stands. A worker that was moved (by itself as above, or pushed by
another worker's wait start) fails that test. It then makes 3 records:
one freed in the deferred run of the same tick, one freed 0.5 s later
(a retry after 0.5 s), and one held longer. It also counts the try (at
most 10 tries).
- `c-SEA-4` 1.019999: 42486's wait start comes first. Then 42556's
  wait start, already at (9168, 9040), fails and makes 44608 .. 44610
  in the same update: 44610 is freed at 1.020099, 44609 at 1.520098,
  and 44608 at 2.220093.
- `c-SEA-4` 41.005680: Human peasants 43549 and 43481 both stood at
  mine 32043 since 40.975697, 2.6 apart. 43549's wait start comes in
  this tick and pushes 43481 to (9040, -10128) (no record).
  - 43481's own wait start comes in its next update, 41.035664. It
    fails and makes 50840 .. 50842: 50842 is freed at 41.035763, 50841
    at 41.535488, and 50840 at 41.785351.
- So the 3 records come with the moved worker's own wait start: in the
  same update when it moves itself, and one update later when it is
  pushed by another worker's wait start.
- What schedules a wait start: a worker that stops at a busy mine
  turns to face the mine, and its wait start comes in the update where
  its own movement reports that this turn is done. The workers' movements
  are handled one after the other in a tick, and a wait start is made
  at once, so an earlier worker's wait start can push a later one.
  A pushed worker gets a new place and a new heading to the mine, so it
  does not report done in that tick. It turns again, and its wait start
  comes when that turn is done.
  - `c-SEA-4` 40.975697: 43549 and 43481 stop by a block, speed 0, each
    turning to the mine.
  - 41.005680: 43549 reports done first, starts to wait and pushes
    43481. 43481's heading to the mine is now 0.09 rad from its new
    place, and it does not report done.
  - 41.035664: 43481 reports done, starts to wait, fails and retries.
- Not read:
  - what the test checks (in the cases read it passes for a worker that
    stood where its walk ended, and fails for a moved one);
  - when the third record is freed (what ends the retry).

A worker that goes into the mine in the same tick is not pushed. It is
hidden from that moment and is no longer on the grid. `c-SEA-2`
0.569999, two start peons at the empty mine 700:

- 11051 stood at (9125.96, 9094.76), cells 668..669 x 667..668;
  11119 at (9162.82, 9059.16), cells 669..670 x 666..667. Both
  reached the mine at 0.539999.
- At 0.569999 (queue 0.570000) 11051's arrival comes first. The mine
  is empty, so 11051 goes in: one record, 13127. It comes out at
  1.57 with its return order.
- 11119 then starts to wait (one record, 13128). It shares (669, 667)
  with 11051, but 11051 is going into the mine, so nothing is pushed
  (the two are 51 apart in any case), and 11119 does not move itself
  either: 11051 is not a waiting worker.

`c-SEA-2` 166.762253, two peons at mine 700:
- peon 10444 reached the mine at 166.732315, its look-ahead meeting the
  mine's cells. It stood, already facing the mine.
- peon 1939 reached it the same way at 166.762253, earlier in that tick
  than 10444's update, and stepped to (9124.10, 9195.34).
- 10444's update then started its wait at (9121.23, 9198.20) and moved
  1939, which overlapped it. From 1939's cell (669, 671), ring 1 was
  all taken (the mine's cells, 10444 waiting, a standing peon). The
  first free cell of ring 2 was (669, 673), so 1939 was put at its
  centre (9136, 9264).
- The moved worker keeps its reach mark and its path: it stands,
  turns to the mine, and starts to wait when turned, at 166.822128.
- No draw and no record are made for the move.

The worker's walk to the mine comes to rest when it starts to wait.
Its path and cluster are freed at the next visit of its movement
(SPEC-0018, "at rest"), one update (6 ticks) after the wait start.
They are not freed with the frees that the wait start itself defers.
`c-SEA-1`:
- peon 10494/14061 starts to wait at 158.694031 (take 31223, deferred
  frees 30875, 30874 at queue 158.699020); its walk's 30883, 30882 are
  freed at 158.723969;
- peon 11229/11237 starts to wait at 130.582489; its walk's 27744,
  27743 are freed at 130.612427.

This search counts other units differently from the exit search: a
footprint is refused only by the cells of waiting workers (and of the
worker that starts to wait); walking units, first-walk workers
included, and the moved unit itself do not count (standing units of
other kinds were not in the footprints read). `c-RXD-1` tick 4249:
worker 0 started to wait at (443.1479, 383.3138) (cells 442..443,
382..383) and moved worker 4 from its cell (442, 383); every ring-1
footprint meeting x 442 was refused, and (441, 384) was taken (worker 4
put at (1840, 16), its next step to (1834.30, 16.03)) although its cell
(440, 383) held worker 1, walking on its first walk to the mine.

**Going in pushes others aside too.** When a worker goes into the mine,
the units whose footprints overlap its footprint are moved in the same
way. `c-RXI-1`: peasant 3 came out in tick 3497 at cells (351.12,
385.53); peasant 2 reached the free mine standing on the same place
(3499), and when it went in (3505) peasant 3 was moved to (350.5,
383.5). (Found by the implementer in the agents file of that replay,
one case.)

A pushed worker that is walking keeps its velocity, its local path and
the point it walks to; it makes no new search. `c-SEA-4` 223.459351:
peon 42416 goes into the free mine from (9120.816, 9070.633). Peon 42556,
on its way home with gold, has just stepped to (9123.164, 9091.164), 20.7
away, and is moved to (9136, 9136). Its next update steps from there with
the old velocity to (9132.791, 9132.791) and then turns to the same path
point as before, (9104, 9072). It loses about 45 units of way. Vector
`c-SEA-4.peon42556-walk-223.17-225.62.tsv`.

**A worker reaching a busy mine decides at its next update.** A worker
that reaches the mine while another is inside stands; at its next
update it goes in if the mine is free by then, and otherwise starts to
wait; only workers already waiting are taken in when the mine becomes
free. `c-RXI-1`: peasant 4 reached the mine in tick 6001 with peasant 5
inside; peasant 5 came out in 6003, and peasant 4 went in at its update
of 6007, not in 6003. (From the log of that replay, one case.)

**Coming out.** A worker that comes out of the mine starts a new walk
(to the town hall) as for a new order: it stands at its updates while
it turns towards its path (SPEC-0019, "Stop, hold position and new
orders while walking") and then walks; peasant 5 came out in tick 1071
facing the mine, stood at its updates 1075 to 1093 and moved from
1094, already turned by about 52 degrees.

### Speed on gold trips

A worker gathering gold has its movement speed adjusted each time it
enters a mine, so that its trip fits the mine's cycle. Each worker
keeps a 10 s timer, its current speed bonus `b`, the time of its last
trip `W` and the bonus `bW` it had during that trip (all 0 at the
start; the timer not running). With `M` the mine's mining duration
(`DataB` of `Agld`, 1.0) and `K = 5.0`, at the moment the worker
starts its turn at the mine (SPEC-0004 operations): when it goes in
at once, or, if the mine is busy, when it starts waiting there. Going
in after a wait does not compute again, and neither does being sent
aside to stand by:

1. `r` = the remaining time of the timer (0 if it never ran or has
   expired); `t = sub(sub(10, r), M)`: the time since its last entry
   less the time it spent inside.
2. If `r > 0`, `M < 10` and `t > 0`:
   - `s = mul(t, add(b, 1))`, `n = 1.0`;
   - if `W != 0`: `s = add(s, mul(W, add(bW, 1)))`, `n = add(n, 1)`;
   - `q = div(s, mul(n, sub(K, M)))`, clamped to `[0.5, 1.2]`;
   - the new bonus is `b' = sub(q, 1)`; then `W = t`, `bW = b`.

   Otherwise `b' = 0`, `W = 0`, `bW = 0`.
3. The unit's speed changes at once from `spd * (1 + b)` to
   `spd * (1 + b')`, and `b = b'`.
4. The timer is restarted with 10 s.

`s / n` is the average of the last one or two trips, each scaled to
the base speed; `q > 1` means the trips are longer than the `K - M` =
4 s the rule aims at, so far mines make the workers faster (up to 1.2
times `spd`) and near ones slower (down to 0.5 times).

Measured in replay `c-RXI-1` (six peasants, trips of about 8 s), the
values of every entry read in the game: worker 5 entered at 4.350 s
(first entry, `b` 0), 13.319 s (`t` 7.96992, `q` 1.99 -> 1.2: its
speed 190 -> 228, 1.14 per tick from its next walk) and 21.117 s (`s`
= 6.799768 * 1.2 + 7.96992 = 16.12964, `q` 2.016 -> 1.2). A worker
whose last entry was more than 10 s earlier goes back to bonus 0.

Measured in replay `c-SEA-1` (orc peon 11229): it started waiting at
the mine at 106.914 s (`r` 0.910, `t` 8.090, `s` 19.343, `q` 2.418 ->
1.2, so `b` stays 0.2) and went in only at 112.47. The timer ran out
at 116.914, 10 s after the wait start. Sent to stand by at 116.754, it
kept `b`. It started waiting again at 119.513 with the timer expired
(`r` 0): `b`, `W` and `bW` became 0 and its speed 228 -> 190 at once,
for its walk back at 125.5. A delivery changes nothing.

Checked in `c-SEA-4` on the five Orc peons of mine 31997, 165.0 .. 231.4:
all 66 starts of a turn give the new bonus of this rule bit for bit
(vector `c-SEA-4.peon-gold-trip-speed-165-231.tsv`). Peon 42556 started a
turn at 211.848495, 215.930008 and 222.167038: `t` 3.079834, 3.079834,
5.239746, `b` -0.135405, -0.290409, -0.202389. So it walks home at 151.546
after 223.17, and at 177.333 after its start of 227.870178.

### Where the resources go

The peasant takes them to the building that takes that resource and
is nearest **along the path**: with one town hall 896 from the mine
behind a wall and another 1344 from it in the open, the gold went to
the one in the open; without the wall, to the nearer one (test RUJ).

The comparison, read in `c-SEA-4` (Orc peon 41863 returning lumber at
173.009262, queue 173.013855, from (9604.24, 8627.51)):

- Each candidate building gets a high-level search (SPEC-0020) from
  the worker's position to the building's position (its centre). The
  value compared is that search's cost; the straight distance and the
  legs plus straight rest are not used.
- The first candidate is searched with a limit of 128. Each next one
  is searched with a limit of the best cost so far plus 10, and is
  taken if its cost is lower.
  - War Mill 43266 (8672, 8096) first, limit 128, cost 37;
  - then Great Hall 42305 (8768, 8640), limit 47, cost 28, so the
    Great Hall is chosen.
  - The order of the candidates (the War Mill first here, though the
    hall is older and nearer in a straight line) was not read.
- The cost is the sum over the path's legs, from the worker's block to
  the goal's block, of `isqrt(4 * (dx^2 + dy^2))`. Blocks are integer
  high-level nodes: cells / 2, truncated. Exception: a leg whose
  earlier node is marked special counts 2 instead; no such node in
  these two paths. Vector `c-SEA-4.dropoff-paths-173.009.tsv`:
  - start block (342, 326) for both;
  - hall (329, 327): (342, 326), (341, 326), (339, 326), (339, 325),
    (337, 325), (329, 327); legs 2 + 4 + 2 + 4 + 16 = 28;
  - mill (327, 318): (342, 326), (341, 326), (339, 326), (339, 325),
    (337, 323), (335, 323), (331, 323), (327, 318); legs 2 + 4 + 2 + 5
    + 4 + 8 + 12 = 37.
- At its next update (173.029221) the worker searches its walk to the
  chosen building's position: high-level searches with limits 5000 and
  400, then the local search.

**Upkeep.** The gold a worker delivers (10) is cut by the player's
upkeep at the moment of the delivery, by the food the player uses
(units over the food cap count as well): 10 with 41 food used, 7 with
61, 4 with 81, 101, ... 181 (test RYS: one peasant mining while 10 more
footmen were created every 8 s; deliveries 10, 10, 10, 10, 10, 7, 7, 4,
4, ...). The steps of upkeep (by the
usual table: up to 50 food none, 51 to 80 low, from 81 high) were not
measured at their borders, and lumber was not tested.

**Placed again at a delivery and at a mine exit.** At each delivery of
gold and each time a worker comes out of a gold mine, the worker is
placed again at its own position by the occupied-ground rule of
SPEC-0013 ("Position"). It stays where it is unless a cell of its
footprint is closed. If one is, it moves to the first free cell of the
ring search around its own cell, at the centre of that cell, with
velocity 0 and its path dropped, in the same update.

At a delivery the cells are tested with the ground kind, as for an
ordinary walking unit, although the worker is in the gathering cycle
(before and after the delivery its checks use the gathering kind only).
So these close a cell:

- terrain and the closed cells of a building;
- the footprint of any other unit with ordinary cells, whether it stands
  or walks.

These do not: the open margin of a building, and a worker in the
gathering cycle (its cells carry only the kind for placing buildings,
"Which cells a gathering worker's checks meet").

Read cell by cell in `c-SEA-4`, 234.770828. Peon 43261 (class 1)
delivers its lumber at the War Mill from (8548.60, 8792.81), cell
(651, 658), footprint (650..651, 657..658). Headhunter 43593 (class 2)
walks past for its captain at 270 per second. After its step of this
update it is at (8501.20, 8781.74), footprint (648..650, 657..659).

- Cell (650, 657) is closed by the headhunter, so the place is not free.
  The same four cells tested with the gathering kind, in the same
  update, were all open: the headhunter's cells do not carry that kind.
- Ring 1: (651, 657) is closed by the headhunter; (652, 657),
  (652, 658), (652, 659) by the closed cells of the War Mill, column
  652; (651, 659), (650, 659), (650, 658), (650, 657) by the headhunter.
- Ring 2: its first cell (650, 656) is free, although cells of its
  footprint lie on the War Mill's margin. The peon is put at
  (8528, 8720), 75.7 away, and searches its walk to the tree from there
  at its next update (vectors
  `c-SEA-4.peon43261-placing-234.770828.tsv`,
  `c-SEA-4.peon43261-walk-234.77-238.97.tsv`).

Peon 43345 at the same War Mill (202.098770) was tested the same way;
only the margin and its own cells were there, and it stayed.

Measured in replay `c-SEA-1`:

- peon 11229 (class 1) ends its walk back at (9018.85, 8883.93), path
  cell (665, 661), next to the Blademaster (class 2) standing at
  (9043.62, 8867.35), cell (666, 661). At its delivery (128.960861) ring
  1 is tried as bottom (665, 660), (666, 660), right (666, 661),
  (666, 662), top (665, 662), (664, 662). The first five overlap the
  Blademaster's footprint, so the peon is put on the centre of
  (664, 662), (8976, 8912);
- this is the only moved one of 122 deliveries and 119 mine exits of
  the replay up to 129 s
  (`game-data/1.27b/replays/c-SEA-1.worker-replacements.tsv`).
- a worker in the gathering cycle does not count. Peon 11089 (class 1) delivers at
  161.273666 at (8981.48, 8892.96), cell (664, 661). Peon 11229 (class
  1) stands on (8976.00, 8912.00), cell (664, 662), and its footprints
  overlap 11089's in row 661. But 11229 searched its walk to the mine at
  161.213791 and is still turning, so it is in the cycle. 11089 is not
  moved (`game-data/1.27b/replays/c-SEA-1.peon11089-deliver-161.tsv`).
  An earlier version of this text explained it by the started walk; the
  case of 43261 above shows that a walking unit does count. The cell
  kinds of 11229 were not read here, they follow from the rule.

Cells are numbered from the map's lower left corner (world =
`32 * cell - 12288` on this map).

**A return walk that is boxed in.** Peon 43345 (`c-SEA-4`, vector
`c-SEA-4.peons-42626-43345-196.90-197.90.tsv`) had its full load at
196.92 and stood at (8179.09, 9091.01) with no way out: each local
search ended after 4 cells. Its walk to the hall (852017) was blocked
from 196.939499; the search throttle allowed searches only at some
updates, and only an update with a search counts as blocked. At the 7th
block (197.658005) the patience counter ran out (SPEC-0025, `P` = 7), and
the walk ended at 197.687943 where the peon stood. It was not at the
hall, so nothing was delivered: in the same update it got a new return
order (852660, no target) with a new walk to the same hall, whose first
block (197.717880) drew a new patience counter.

### New orders while carrying

A peasant that carries gold and is ordered elsewhere (`move`) keeps the
gold. Given `harvest` on the mine again, it walks to the mine and, when
it reaches it, does not enter: its order becomes 852017 and it first
takes the carried gold back (test RUJ).

### Lumber

1. The peasant walks to the tree and stops within reach of it (in RUF
   at 127.8 from the centre of a tree at (-2048, 4096)).
2. It hits the tree every 1.1 s (220 ticks); each hit takes 1 life from
   the tree and gives the peasant 1 lumber. The first hit came 99 ticks
   after it stopped.
3. After the 10th hit (114 ticks later in the test) its order becomes
   852017 and it carries the 10 lumber to the nearest building that
   takes lumber: with the town hall at (-4096, 4096) and a lumber mill
   at (-2560, 4096) it went to the lumber mill and delivered at
   (-2369.04, 4015.97), 191 from the mill's centre; the player's lumber
   grew by 10.
4. It goes back to the same tree and goes on (next hits 338 and 350
   ticks after the delivery for the two peasants of the test).

**The harvest swing.** The lumber hits follow the timing of an attack
with the worker's second weapon (`Custom_V1\Units\UnitWeapons.slk`,
peasant: `targs2` tree, `cool2` 1.1, `dmgpt2` 0.433), and the walk to the
tree is a chase of SPEC-0019 whose search goal is the tree's centre. The
walk ends at the first update at which the worker's centre is within
`Rng` of `Ahar` (116) plus its collision size (16) of the tree's centre:
in `c-RYP-1` peasants 0, 1 and 5 stopped 128.4, 131.1 and 130.0 from
their trees, the worker's step being 8.4 per update. The first hit
comes 99 ticks after the stop, then one every 220 ticks; after the
10th the worker leaves 114 ticks later with order 852017.

**An ordered tree out of reach.** Three peasants of `c-RYP-1` (and four
of test RYQ, each ordered to the middle tree of a 3 x 3 block) were
ordered to trees inside the block. Each searched towards its tree
again at its updates while blocked at the edge of the block, then,
without a draw of any generator, took another tree of the block and
harvested it (from its place or after a short walk), the first hit 207
to 249 ticks after it had stopped; on its later trips it came back to
that tree. Which tree it takes is open (not always the nearest one:
RYQ peasant 0 took a tree 123 away although three were nearer).

When a tree has no life left it dies; a peasant that is not full yet
goes on at the nearest other tree (test RUJ: a tree with 3 life, then
a tree 320 away, until it carried 10) and then returns.

### Animations

The peasant's model (`units\human\Peasant\Peasant.mdx`) has each of its
`Stand`, `Stand Ready`, `Stand Work`, `Attack` and `Walk` sequences in
three variants: plain, `Gold` and `Lumber`. The variant follows what the
peasant carries: nothing -> plain, gold -> `Gold`, lumber (even 1) ->
`Lumber`. Read from the running game (test RUX, the sequence played by
each peasant's model polled every 20 ms):

- **Walking** to a mine or a tree: `Walk`; back with gold or lumber:
  `Walk Gold`, `Walk Lumber`.
- **Waiting at a busy mine**: the ordinary standing sequences (`Stand`,
  `Stand -2`, ...), as an idle peasant. Inside the mine the peasant is
  hidden and its model is not drawn; as it comes out with the gold it
  shows `Stand Gold` for a moment and then walks with `Walk Gold`.
- **Chopping**: one attack sequence per hit, 1.0 s long, within the
  1.1 s between hits: `Attack` for the first hit when the peasant
  carries no lumber yet, `Attack Lumber` for the next ones. In the rest
  of the cycle it showed `Stand Ready Lumber`, or nothing new before the
  next hit.
- An idle peasant plays `Stand` most of the time and from time to time
  one of the other plain `Stand` sequences.

`Stand Work` (a short loop of 0.6 s) was not seen in gathering.

### Undead: acolytes on a haunted mine

A haunted mine (`ugol`) stands on a gold mine and has its gold
(SPEC-0024 for how it is made). Its ability `Abgm` gives the numbers:
`DataA` 10 (gold per payment), `DataC` 5 (acolytes at a time), `DataD`
200 (radius of the places round it). An acolyte (`uaco`) gathers with
`Aaha`. Acolytes do not go in and carry nothing; the gold goes to the
owner directly. Read in `c-SDA-1`.

1. `harvest` (852018) on the haunted mine: the acolyte walks to it like
   a peasant to a mine (it stops where its footprint reaches the mine,
   in `c-SDA-1` 260 to 268 from the mine's position). In its next
   update (0 to 7 ticks later) it is put at once, without walking, on
   a free place round the mine, and stands there with order 852018,
   not hidden.
2. The places: five points on a circle of radius `DataD` (200), one
   straight up (+y) from the centre and the others every 72 degrees
   (angles 90, 162, 234, 306 and 18). The centre is the mine's
   position plus (16, 16): for the mine at (0, -384) the places are
   (16, -168), (-174.21, -306.20), (-101.56, -529.80),
   (133.56, -529.80) and (206.21, -306.20), the coordinates of
   `c-SDA-1`.
3. The acolyte takes the free place nearest to where it stopped.
   In `c-SDA-1` the arrival order was acolyte 2 (place 90), 0 (162),
   4 (18), 1 (234), 3 (306).
4. When the five places are taken, the order `harvest` on the mine is
   refused (`IssueTargetOrder` returns false; acolyte 5 at log tick
   1700).
5. Payment: the mine pays `DataA` (10) gold every `5 / n` seconds,
   with `n` the acolytes on their places. The mine's gold
   (`GetResourceAmount`) and the owner's gold change in the same tick.
   When `n` changes, the part of the period already done is kept and
   the rest runs at the new rate. Equivalently, each acolyte on its
   place adds 1/5 of a payment per second, and a payment is made each
   time the sum reaches 1. Examples from `c-SDA-1`:
   - with five acolytes the payments come every 200 ticks (ticks 971,
     1171, ..., 3972, with one step of 201 at 3372);
   - acolyte 2 is stopped at tick 4101, 129 ticks after the payment of
     3972; the next payment comes 88 ticks later (4189, the 71 ticks
     left of 200 at 5/4 of that time), then every 250 ticks;
   - acolyte 2 is ordered back at 5301 (from its place, so it does not
     move), 112 ticks after the payment of 5189; the next one comes at
     5412, then every 200 ticks;
   - the first payment: the acolytes reached their places at ticks
     652, 682, 773, 803 and 935, and the first payment came at 971.
     The sum rule gives 969; each acolyte starts adding about 2 ticks
     after it is put on its place.
6. A stopped acolyte stays where it stood on its place (order 0) and
   the place stays its own: ordered to harvest again it does not move.
7. No carrying, so the necropolis takes nothing from the acolytes in
   this cycle; `c-SDA-1` does not test a haunted mine without a
   necropolis.
8. Each payment is a timer of the engine on the world clock and fires
   between ticks (SPEC-0027). It replaces two objects of the mine
   (SPEC-0024, "Objects by mechanic", Harvest). In `c-SEA-1` four
   acolytes were on the places of mine 11433/11455 and the payments
   came 1.25 s apart (18.692325592, 19.942424774).
9. **Time of the payments.** All operations are those of SPEC-0004
   (`add` truncates toward minus infinity; it is not IEEE addition).
   The rule is the same for the haunted mine and the entangled mine
   (`c-SEA-1` mine 781/11747, read from the first wisp on).
   - **Period.** With `n` workers counted, `P = recip(div(i2r(n), 5.0))`:
     `0x40A00001`, `0x40200001`, `0x3FD55556`, `0x3FA00001` for 1 to 4.
     The rate of the countdown is `r = -recip(P)` per second.
   - **Countdown.** The mine keeps a value `v` with a base time `t0`;
     its value at time `t` is `add(v, mul(r, sub(t, t0)))`. A payment is
     due when it reaches 0: from a time `t` with value `v` the time left
     is `d = div(sub(0, v), r)`, and the crossing is `add(t, d)`. (The
     game checks at most 4.0 s ahead: a longer `d` is re-evaluated at
     `add(t, 4.0)` with the same rule.)
   - **First worker.** When the first worker is counted the countdown
     starts at `v = 1.0`, `t0` = that time, rate `-recip(P_1)`.
   - **Count change.** When `n` changes, the value is first carried to
     the time `T` of the change, `v = add(v, mul(r_old, sub(T, t0)))`,
     `t0 = T`, then the rate becomes `add(r_old, sub(r_new, r_old))`
     (`r_new = -recip(P_new)`; in the cases read this equals `r_new`),
     and the crossing is computed again from `T` as above. So the time
     left is not `remaining * old / new`: it is `div(sub(0, v), r_new)`
     with `v` the value carried to `T`.
   - **Payment.** The payment runs at the crossing `e` (the world clock
     reads `e`), takes the mine's two new objects and starts a new
     countdown at 1.0. In the deferred step 0.0001 later (when the two
     old objects are freed) the countdown is counted from
     `add(e, 0.0001)`, so the next payment is at
     `e' = add(add(e, 0.0001), t)` with `t = div(sub(0, 1.0), r)`
     (equal to `P` for 3 and 4 workers).
   Measured, `c-SEA-1` mine 781 (bits of the world clock):

   | Time | Event | Value / rate after |
   |---|---|---|
   | `0x3F6147A0` 0.879999161 | 1st wisp counted, countdown starts | 1.0, -0.2 (`0xBE4CCCCD`) |
   | `0x3F7851DC` 0.969999075 | 2nd wisp | `0x3F7B645A` 0.981999993, -0.4 |
   | `0x3F8B8516` 1.089998960 | 3rd wisp | `0x3F6F1AA0` 0.934000015, -0.6 |
   | `0x3F9EB848` 1.239998817 | 4th wisp; time left `0x3F870A3F` 1.055000186 | `0x3F581064` 0.844000101, -0.8 (`0xBF4CCCCD`) |
   | `0x4012E143` 2.294998884 | 1st payment (the crossing) | 1.0, restarted |
   | `0x4062E2E6` 3.545098782 | 2nd payment | |
   | `0x40997244` 4.795198441 | 3rd payment | |

   Each worker is counted 0.01 s (two ticks) after the update at which
   it arrives at the mine (a wisp) or is put on its place (an acolyte),
   with the clock of that tick as `T`: the wisps arrived at the updates
   0.869999 and 0.959999 and were counted at 0.879999161 and
   0.969999075. The count `n` (and so `P`) already changes at the
   update itself; only the countdown waits for `T`. A worker that
   leaves (an acolyte ordered away from its place) is counted the same
   way: `T` is the clock of the tick 0.01 s after the update at which
   it leaves. `T` is always that tick's clock, not the update's clock
   plus 0.01, which can differ in the last bit.

   Haunted mine 11433/11455 of `c-SEA-1`, from its first acolyte:

   | Time | Event | Countdown after |
   |---|---|---|
   | `0x3E8F5C21` 0.279999763 | 1st acolyte counted (on its place at the update of 0.27), countdown starts | 1.0, -0.2 |
   | `0x3F8B8516` 1.089998960 | 2nd acolyte counted (update of 1.08); time left `0x4006147D` 2.095000505 | `0x3F56872E`, -0.4 |
   | `0x404BD708` 3.184999466 | 1st payment (the crossing) | 1.0 |
   | `0x40B5EC56` 5.685099602 | 2nd payment | |
   | `0x4102F693` 8.185198784 | 3rd payment; base time `0x4102F6FB` 8.185297966 | |
   | `0x4123D41A` 10.239282608 | 3rd acolyte counted | `0x3E36B01C`, -0.6 |
   | `0x41289605` 10.536625862 | 4th payment | |
   | 12.203391075, 13.870156288 | next payments (three acolytes) | | The chain then goes on with
   the rule above to 22.296586990, 23.546686172 and 24.796785355 (four
   wisps throughout). The same rule gives the haunted mine's payments
   18.692325592 -> 19.942424774 (four acolytes) and the three-acolyte
   chain 10.536625862 -> 12.203391075 -> 13.870156288 (steps of
   1.666765213). Later count changes of the same mine:

   | `T` | Acolyte | Count | Value carried to `T` | Time left | Next payment |
   |---|---|---|---|---|---|
   | `0x4191437D` 18.157953262 | 10269 put on its place | 3 -> 4 | `0x3EDAE126` | `0x3F08CCB8` 0.534373760 | 18.692325592 |
   | `0x41FB869A` 31.440723419 | 10269 leaves (update of 31.430725) | 4 -> 3 | `0x3F4D5A00` | `0x3FAB2055` 1.336924195 | 32.777645111 |
   | `0x4210C0D9` 36.188327789 | 10076 put on its place | 3 -> 4 | `0x3F742A00` | `0x3F989A40` 1.192207336 | 37.380535126 |
   | `0x422E0469` 43.504306793 | 10269 put on its place again | 4 -> 5 | `0x3DCFA000` | `0x3DCFA000` 0.101379395 | 43.605686188 |

   All payments of this mine up to 48.61 s, with every value in bits,
   are in `game-data/1.27b/replays/c-SEA-1.ugol11433-countdown.tsv`. In `c-SDA-1`, five acolytes, `P = 1.0` and the step is
   about 1.0001 s, so the payments come every 200 ticks with an
   occasional 201. A payment and its deferred step are the "two-record
   replacement" seen in `c-SEA-1` turns 24, 37 and 49 (SPEC-0024,
   Harvest).

### Night Elf: entangling a gold mine

The tree of life (`etol`) entangles a gold mine with `Aent`, order
`entangleinstant` (852148) on the mine. Read in `c-SDB-1` and
`c-SDC-1`.

1. A rooted tree of life first uproots: it does not move for 2.5 s
   after the order (ticks 300 to 803 in both tests).
2. It then walks to the mine at 40 per second and stops when its
   centre is about 656 from the mine's position (655.6 in `c-SDB-1`,
   656.9 in `c-SDC-1`).
3. In its next update (7 ticks later) it roots again. It is put on a
   point of the building grid next to where it stopped: (0, 271.57) to
   (0, 256) in `c-SDB-1`, and (70.53, 269.07) to (64, 256) in `c-SDC-1`.
4. 2.5 s after it roots (500 ticks: 1703 to 2203, 1451 to 1951) the
   mine is entangled:
   - the gold mine is hidden;
   - an entangled gold mine (`egol`) appears at its position with the
     gold mine's gold (12500 here);
   - the tree of life's order becomes 0.
   From then on, gathering takes the entangled mine's gold. The hidden
   gold mine's own amount stays as it was.

### Night Elf: wisps on an entangled mine

A wisp (`ewsp`) gathers with `Awha`; the entangled mine holds wisps
with `Aenc` (`DataA` 5) and pays with `Aegm` (`DataA` 10). Read in
`c-SDC-1`.

1. `harvest` on the entangled mine: the wisp walks to it. When it
   reaches it (185 to 200 from the mine's position in `c-SDC-1`) it
   goes in: hidden, at the point where it stopped, with order 852018.
2. At most five wisps are inside. A wisp that reaches the mine while
   five are inside loses its order (order 0) and stands where it
   stopped (wisp 3 at tick 2513).
3. Payment: as for the haunted mine. The mine pays 10 gold every
   `5 / n` seconds, with `n` the wisps inside, and a change of `n`
   keeps the part of the period already done. In `c-SDC-1` the wisps
   went in at ticks 2045, 2273, 2375, 2471 and 2477. The first payment
   came at 2530 (the sum rule gives 2528), then one every 200 ticks.
4. A wisp inside ignores `stop` (its order stays 852018 and the
   payments keep their period). A new `harvest` on the mine is refused
   (`c-SDC-1` ticks 5300 and 6501).

### Night Elf: wisps on trees

1. `harvest` on a tree: the wisp walks towards it. When it reaches it
   (about 118 from the tree in `c-SDC-1`) it is put at once on the
   tree's position. Only one wisp sits on a tree: a wisp whose tree
   is taken is put on another tree nearby (wisp 6, ordered to tree 0
   at (-704, 448) after wisp 7 sat on it, was put on tree 1 at
   (-704, 576), 128 away).
   - The other tree comes after a second walk (`c-SEA-4` wisp 42666,
     AI wood order on tree 8572, which wisp 43575 holds):
     - 217.396957: the walk to the point near the tree passes its reach
       test. No records are taken and no tree is chosen yet.
     - 217.426895: a new walk to the tree's own point (8512, -5440). Its
       path has one point, so the wisp stands and turns, 0.6 rad per
       update.
     - 217.486771: it points at the tree and the reach test passes. In
       this update it gets a harvest order (852018) on the new tree.
       There is no 0.5 s delay.
   - The search is the one of "Another tree" (visiting order, limit 32,
     then the removal count plus 16), with two differences, both read in
     this one search:
     - trees held by another wisp are not candidates (four were in range);
     - the 900 is measured from the wisp, not from the tree it leaves.
   - On the new, free tree it stops at its path's end at 217.731262 and
     is put on the tree at the next update, turned to it.
   - The second walk is not always there. `c-SEA-4` wisp 43321, AI wood
     order of 230.095551 on tree 8432 at (8192, -5824), which wisp 40570
     holds since 228.379120:
     - Its last walk target is the tree's own point, taken at 236.088089
       from the waypoint (8304, -6032). It stops at its path's end at
       236.567093, 145.06 from the tree, turns for two updates and passes
       at 236.626968. In this update it gets the harvest order (852018)
       on the free tree 8369 at (8064, -5824). No second walk, no 0.5 s
       delay.
     - The walk to 8369 has a waypoint next to the tree, (8048, -5840).
       The wisp stops 78.79 from it at 239.026978 and passes at
       239.056915. Then it walks to the tree's own point (a 1-point path,
       it only turns) and is put on the tree at 239.116791.
     - Suggested by both wisps, not read directly: the walk goes through
       the waypoints of its route, and the tree is tested only when the
       target is the tree's own point. The "point near the tree" of 42666
       is then such a waypoint, and the second walk is the next leg.
     - The search for the other tree is the one above: the wisp's own
       tree and the six held trees in range are left out, and the 900 is
       measured from the wisp (two searched trees are more than 900 from
       the old tree, none is more than 893.1 from the wisp).
     - Vectors: `c-SEA-4.wisp43321-every-update-229.27-239.12.tsv`,
       `c-SEA-4.wisp43321-searches-229.27-239.12.tsv`.
2. From the moment it is put on the tree, the owner gets 5 lumber
   (`Awha` `DataA`) every 8 s (`Dur`): 1600 or 1601 ticks. In
   `c-SDC-1` wisp 7 was put on its tree at tick 1151 and wisp 6 at
   1337; the lumber rose by 5 at 2751, 2937, 4351, 4537, ...
   The wisp carries nothing and goes nowhere.
3. The tree loses no life (both trees stayed at 50).

**Undead: ghouls on trees.** Read in `c-SEA-4` for ghoul 42830
(player 2, Necropolis 42703 at (8768, 4800)), 4.1 .. 60 s. The ghoul
gathers wood with Ahrl, walking to the tree and back with its load, like
a peasant. It does not enter the tree.
- The order: the AI's wood order of 4.099941 names tree entry 20899 at
  (9536, 4480) (smart, 851971; 20 records, see the turn tables).
  - At 2.1 the same ghoul was given tree 20920 at (9536, 4608).
  - The tree differs at 4.1 because the AI hands out the trees of its
    list in turn: 20899 is the second of the Undead list. See "The
    melee AI's wood order".
- Arrival:
  - The ghoul stops at (9393.66, 4460.18) at 4.829888, 143.7 from the
    tree's point, and turns to the tree.
  - Its walk's path (search of 4.109940) runs (9268.73, 4346.57),
    (9296, 4368), (9328, 4400), (9360, 4432), (9392, 4464), (9424, 4464)
    and ends at (9456, 4464). The stop is 62.5 short of that end, next
    to the point (9392, 4464). The test that ends the walk there (a
    reach distance to the tree) was not read.
  - Its 4 records then: 45141 (freed at 4.859986, the next tick but one),
    45142 and 45143 (freed in the deferred run of that tick), and 45144
    (freed at once).
  - It also searches a short walk: 45145, 45146 (cluster and path), freed
    at its next movement update (4.889884).
  - The same 6 records at every arrival: 21.957315 (47944 .. 47949),
    39.056751 (50594 .. 50599), 45.388271 and 56.097385.
- Work: it stands at the tree with no records and no search. A full
  load takes 13.01 s from the arrival to the return order:
  4.829888 -> 17.838007 and 21.957315 -> 34.968998.
  - Hits (read on the tree's life, first load):
    - The first hit is 0.42 after the arrival's queue time (q 4.829989 -> 5.249989).
    - Then one hit every 1.35 (the tree weapon's cooldown): q 6.599988, 7.949987, 9.299985, 10.649983, 11.999982,
      13.349980, 14.699979, 16.049976, 17.399973.
    - Each hit takes 2 from the tree's life (50 -> 48 .. 30 after 10 hits). The load is 10 hits; 2 per hit and
      20 per load match Ahrl's 2 and 20 (the lumber itself was not read).
    - The return order comes 0.44 after the 10th hit (q 17.399973 -> 17.839972).
    - The hits are made by the ghoul's own update chain, not by a draw or a script call.
    - Why 0.42 and 0.44, against the weapon's damage point 0.433 and backswing 0.433, was not read.
- Return: return order (852017) to the Necropolis, at 17.838007 and
  34.968998, 16 records:
  - 1 freed at once;
  - 5 freed in the deferred run of the tick;
  - 8 kept until the delivery;
  - 2 (the walk) freed at the next movement update.
  The walk back takes about 2.02 s.
- Delivery: at 19.857668 and 36.987888 the ghoul gets its harvest order
  (852018) back to the tree, with the tree's point (9536, 4480), 17
  records:
  - 1 freed at once;
  - 5 freed in the deferred run;
  - 8 kept until the next return order;
  - 1 freed at the arrival;
  - 2 (the walk) freed at the next movement update.
  The walk to the tree takes about 2.10 s.
- Another tree:
  - At 45.318310, 6.26 s into the third stay, the ghoul is given a
    harvest order on tree 20948 at (9472, 4352), from the same place.
    It takes 17 records, as at a delivery, and has its arrival at
    45.388271.
  - It returns at 52.064602, 6.68 s later. The two stays add up to
    12.94 s, about one load.
  - So the first tree most likely ran out of wood after 2.5 loads; the
    tree's life was not read. The next tree is the nearest one to the
    ghoul, (9472, 4352) at 140.8 from it; that is a guess from one case.
- Every hit takes the full 2, in broken loads too. `c-SEA-4` tree 20920 at
  (9536, 4608), all 25 hits of 0 .. 260 (written life read in the game;
  `c-SEA-4.tree20920-life-0-260.tsv`):
  - Ghoul 43414: 5 hits (load 10 -> 20), 10 hits, 3 hits (load 6); 42894:
    1 hit (load 2); 38997: 6 hits. 50 life = 25 x 2, it falls at 252.498962.
  - The load grows by 2 in the event of the hit. The hits of one stay are
    1.350 apart in queue time.
  - A ghoul that goes on at another tree in the middle of a load, with no
    way to walk, keeps this rhythm: 43414's last hit at tree 20941 and its
    first at 20920 are 1.35 apart, with the change of tree 0.44 after the
    hit.
  - `AddAssault` takes a ghoul off its tree between two hits (159.432495,
    0.889 after the hit; 198.431396, 1.071 after it). The swing that
    would hit next is dropped and takes nothing. The part load (6; 2) is
    brought home by 852660.
  - The hit that fells the tree still gives 2. The ghoul (load 12) stays until
    the end of that swing, 0.44 later, and then takes another tree.
- Records of every stage, with creation numbers and free times, are in
  `game-data/1.27b/replays/c-SEA-4.ghoul42830-wood.tsv`.

**The melee AI's worker counts.** Each peon pass of the melee AI starts
with ClearHarvestAI and then calls HarvestGold(town, n) and
HarvestWood(town, n) in its script's order. The AI remembers for each
of its workers the job it gave or counted in the previous pass.
- ClearHarvestAI: a worker that was on gold in this pass is marked as
  "was on gold" (and likewise for wood); the other mark is cleared.
- HarvestGold(town, n) first counts the workers already on gold, up to
  n, in the AI's list order (newest first). A worker counts when all
  of these hold:
  - it belongs to that town;
  - it was on gold in the previous pass;
  - it can gather gold;
  - it is gathering now, at any point of the trip: walking to the mine,
    waiting, inside the mine (hidden), or returning with its load.
  Its order kind is not checked beyond that: a return order with gold
  counts the same as a harvest order.
- Not counted: a worker that builds or repairs, an idle one, and one
  that was on wood in the previous pass (even if it can gather gold).
  The mark is the AI's, from its previous pass. What the worker does
  now does not change it: a worker given wood in that pass that now
  gathers gold (harvest order on the mine, or carrying gold back) is not
  counted on gold, and is taken anew.
- `c-SEA-1` 3.099971 (the Orc pass before it was at 0.1), HarvestGold(0, 4):
  - counted: 11229 (walking to mine 699), 11159 (inside it, hidden) and
    11089 (returning with gold, 852017 to the Great Hall 10978). All
    three were given gold at 0.1.
  - not counted: 11299, building the Orc Altar.
  - 11021 (harvest 852018 on mine 699, at (8922.6, 8890.6) near the
    hall) was given wood at 0.1. It is not counted, and is taken as
    the one new gold worker: its order is replaced.
- For each place still open, it then takes a new worker and gives it the
  gold order. Candidates are workers not yet counted in this pass that
  can gather gold and are idle or gathering. A worker on wood can be
  taken this way; a builder cannot.
- HarvestWood(town, n) does the same for wood. It counts the workers
  that were on wood, can gather wood and are gathering now. For a ghoul
  the first test has an alternative: it also counts when it carries
  lumber, even if it was not on wood in the previous pass. New ones get
  the tree at the list's cursor ("The melee AI's wood order", below).
- **The mark is lost by one pass that does not count the worker.** A
  worker that is on another activity at a pass (moved off a building
  site, for example) is not marked in it. At the next pass it is not
  counted, even if it is back on its old tree by then, and is taken as a
  new worker: 851974 and then 851971 on the tree at the cursor.
  - `c-SEA-4` peon 43345, no lumber, harvest order on tree 3966:

    | pass | order, activity | was on wood | result |
    |---|---|---|---|
    | 219.098419 | 852017 with 10 lumber, gathering | yes | counted |
    | 222.097183 | 851986, moving off a building site | yes | not counted, not taken |
    | 223.095108 | 852018 on 3966, gathering | no | not counted, taken as new, tree 4064 |
    | 225.095947 | 851971 on 4064, gathering | yes | counted |

  - Its own way back (852018 on 3966) began at 223.010284, at the end of
    the move. That order comes from the unit, not from the AI, and does
    not set the mark.
- **A marked worker that becomes idle** gets work in that same moment.
  When a unit of the AI that is in no captain's group loses its last order,
  can gather wood and is marked as on wood in the latest pass, the AI gives
  it `smart` (851971) on the tree at the list's cursor, as for a new worker.
  A worker marked as on gold gets the gold order in the same way (rule
  read, no case seen). Without a mark a ghoul waits for the next pass.
  This does not happen at the end of a 852660 with nothing waiting behind it
  ("A job for a worker that carries a load").
  A peon differs: with a load it gets 852660, and without a load and without
  the wood mark it gets 852018 on the town's gold mine at once, whether or
  not it is marked as on gold (four peons put out of a burrow, `c-SEA-4`
  270.875031, SPEC-0055). Peasants most likely behave the same (not seen).
  The mine is the first one of the town, else the second (rule read).
  - `c-SEA-4`: `AddAssault(6, ugho)` of 254.429947 gives 852660 to three
    ghouls with lumber. The latest Undead pass was before 254.13, the next
    one is at 257.096039, `HarvestWood(0, 2)`:

    | ghoul | on wood in the latest pass | delivers | then |
    |---|---|---|---|
    | 43329 | no | 256.608551 | idle until the pass, tree 6843 |
    | 41748 | yes | 256.966705 | 851971 on tree 20983 at once |
    | 38997 | yes | 257.115936 | 851971 on tree 7739 at once |

  - The same at a failed arrival check: `c-SEA-4` ghoul 43329, no lumber,
    tree 25148 at (7680, 3840), gives up at 289.066284, 221.34 from the
    tree and not touching it. The pass of 286.096588, `HarvestWood(0, 8)`,
    counted and marked it. The pass of 287.096436, `HarvestWood(0, 2)`,
    counted 38997 and 41748, the first two of the AI's list, and ended
    there, so 43329 lost the mark though it was on its way to the tree.
    There was no Undead pass after that one. So at 289.066284 it gets
    851974 (7 records), is idle, makes no tree search, and stands until
    `AddAssault` takes it at 289.429413. Vector:
    `c-SEA-4.ghoul43329-walk-end-288.30-289.46.tsv`.
  - The three trees follow each other in the AI's list. In the pass 43329
    takes the first of the two places as an idle ghoul, 38997 (carrying
    lumber) is counted second and marked. 41748 is not reached: it loses
    the mark and keeps its order.
- **A computer player's ghoul looks for enemies while it is on wood.** When
  a ghoul (`ugho`) of a computer player starts a walk to a tree, by any
  harvest order, a timer of 1.0 s starts, and it repeats every 1.0 s, on the
  way and while the ghoul chops. A new walk to a tree starts it anew, and
  another order ends it (whether it runs on the way back with a load was
  not read). Peons, peasants and wisps do not have it.
  - Each time, the ghoul makes the search of its own check for enemies
    (SPEC-0019): same place, range (500) and tests of a candidate. Here one
    candidate that passes is enough: the ratings are not compared, and an
    enemy building counts too. The unit is not kept as a target.
  - Nothing found: nothing happens, no records.
  - Found: the ghoul gets `stop` (851972), 7 records: order, task action,
    four tasks, task action. In the same tick they are freed again, together
    with what was left of the wood order. Order of the frees: the first
    task action of the stop, the old wood order (9 records, newest first), the
    other five of the stop newest first, the stop order. The two records of
    the old walk stay until the next search.
  - The stop leaves the ghoul without an order but is no "becomes idle" of
    the rule above: the AI gives nothing. The ghoul's own check comes
    0.01 s later, now with ratings, and it takes a target with the usual
    10 records. A new order before that, as from a harvest pass in the same
    tick, ends that check.
  - `c-SEA-4` Undead, wood orders of 281.097351, timers due at 282.097198,
    just before the harvest pass of that tick:

    | ghoul | 282.097198 | 283.097046 | 284.096893 |
    |---|---|---|---|
    | 42460 | finds 38423, stop | finds 43647, stop | (attacks) |
    | 42894 | finds 38423, stop | (timer ended by its move away) | - |
    | 43329 | nothing | nothing | nothing |
    | 43414 | finds War Mill 43266, stop | nothing | nothing |
    | 42830 | finds War Mill 43266, stop | finds 43647, stop | (attacks) |

    The pass of 282.097198 takes the four as idle ghouls (next rule). At
    283.097046 there is no pass: 42460 and 42830 take 43647 at 283.106995.
    42894 gets a tree again at 283.485046 (end of its move, marked as on
    wood), finds 43647 at 284.484894, stops, and takes 37960 at 284.494843.
    Tracks: `c-SEA-4.ghoul-stops-tracks-282.00-284.70.tsv`.
- **Idle ghouls come first.** HarvestWood for town 0 starts with one
  step before the count, whatever `n` is (above 0). Every ghoul of the
  AI that is idle (no order), is in no captain's group and has no other
  AI task gets the wood order at once and is marked as on wood in this
  pass. Each takes one from `n`, down to 0; when `n` is already 0, the
  remaining idle ghouls are taken too. The count then goes on with the
  `n` that is left, so a ghoul that chops can stay uncounted in that
  pass.
  - `c-SEA-4` Undead, 223.095108, HarvestWood(0, 1): 43329 is idle and
    takes the one place (tree 7739). Ghoul 41748, chopping tree 6843, is
    not reached by the count and gets no mark and no new order.
  - 225.095947, HarvestWood(0, 1): 41748 has no mark but carries 18
    lumber, so it counts. 43329 is not reached, as `n` is met.
  - Idle means without an order at the pass: at 220.096344 the same
    43329 was cannibalizing and was left alone.
  - 282.097198, HarvestWood(0, 8): 42460, 42894, 43414 and 42830 are idle
    (stopped in the same tick, rule above) and take four places, in the AI's
    list order. The count then takes 38997, 41748, 33702 and 43329, so no
    further worker is looked for and the tree list is not checked.
  - From the code, not seen: another behaviour in which the idle ghouls
    most likely join a captain. What switches it on was not read.
- **Ghouls and captain groups.** For new wood workers the AI goes through
  its units in the same list order. A unit is taken when it is not hidden,
  was not given a job in this pass, can gather wood, and is idle or
  gathering; a ghoul (`ugho`) also when it is walking, that is while its
  order is `move` (851986) or the AI move (851988). A ghoul with the
  attack order (851983), to a unit or to a point, counts as attacking
  from the start of that order, whether it has found an attack target or
  not, and is not taken; nor is an idle one that has taken a target, or
  one that casts or cannibalizes. A ghoul held by Ensnare when the attack
  order starts counts as walking instead, until it takes a target after
  the net. Being in a captain's group does not
  protect it: it is removed from the group at that moment and gets the
  wood order. Only when the script has set `SetSlowChopping(true)` is a
  group member left alone (from the code, not seen; it was off here).
  - `c-SEA-4` 190.098724, Undead `HarvestWood(0, 6)`: the attack group
    walks home (`move`, since 188.507). List order: beetle 39552 and the
    Crypt Lord (cannot gather), 42460, 42894, 33702, 43329, 43414 (taken),
    the acolytes, 42830 (cannibalizing, not taken). The captain keeps 3
    members of 8.
  - `c-SEA-4` 294.095367, Undead `HarvestWood(0, 1)`, none counted: 38997,
    41748, 33702, 43329 and 43414 walk with the attack captain on 851983
    to (8959.11, 8047.14), all without an attack target, and are left;
    42894 cannibalizes and is left; 42830 walks to the defense captain on
    851986 and is taken. Vectors
    `c-SEA-4.undead-harvestwood-pass-294.095.tsv` and
    `c-SEA-4.ghoul-activity-160-191-291.5-294.3.tsv`.
  - At the 18 `HarvestWood` calls of 158.095 .. 189.096 the count was 0,
    so none was taken, although ghouls walked with the group at several
    of them. The count comes from the script. Vector
    `c-SEA-4.undead-harvestwood-158-201.tsv`.
  - 43329 was ensnared: its order on the tree is made as a walk (19
    records), not as a harvest, and ends at 190.133652. The next passes
    order it again (191.10, 193.10).
- **A held worker ordered to a tree.** When the unit cannot move at the
  moment of the order (Ensnare here), the walk to the tree gets an
  unlimited reach instead of the reach of the work. The unit counts as
  near enough from the start, so no path is searched, neither high-level
  nor local, and the point it turns to is the tree's own place. At each
  movement update:
  1. the arrival test: the angle from the heading to the tree is within
     0.2 (the common rule, SPEC-0020). If it passes, the order ends in
     that update. No chopping starts, and the heading stays.
  2. if it fails, the unit turns toward the tree by at most its turn rate
     (ghoul 0.5) and waits for the next update.

  The test comes before the turn, so an order that needs a turn ends at
  the update after the last one. The walk records go one update after the
  order's end. `c-SEA-4` ghoul 43329 (vector
  `c-SEA-4.ghoul43329-held-tree-orders-190.06-193.22.tsv`):

  | order | tree, cells | angle at each update | ends |
  |---|---|---|---|
  | 190.098724 | 20850 (688, 532) | -0.3046, 0 | 190.128662 |
  | 191.096649 | 1229 (674, 562) | -0.7093, -0.2093, 0 | 191.181473 |
  | 193.097488 | 20983 (684, 516) | 0.8273, 0.3273, 0 | 193.162354 |

  The unlimited reach is chosen when the order is given; that other
  walks to a target (attack, build) of a held unit do the same is likely
  and was not seen. A walk to a point, and a walk that began before
  the unit was held, keep their own reach and path (SPEC-0050, edge cases).
- **A job for a worker that carries a load.** When the AI gives a job to a
  worker (also when a builder is released) and the worker carries gold or
  lumber, it gets only the return order 852660, without a target. When
  that order ends at the hall, the load is delivered and the worker is
  idle. It does not go back to a mine or tree by itself, as it does after
  852017. The AI then gives it a job at once if it is marked for this pass
  ("A marked worker that becomes idle", below); else it waits for the next
  pass. `c-SEA-4` peasant 42087: farm
  42939 finished, released at 187.554016 with 8 lumber, 852660;
  delivered at 190.008911, no order; 190.098724 `HarvestWood(0, 15)`
  gives it a tree. (In `c-SEA-2` two such workers, 11051 and 12272,
  ended idle at the hall too; whether they delivered was not read.)
  - "At once" needs another order that waits behind 852660. The AI gives
    work when a unit starts an order such as 851974, not when 852660
    ends. The ghouls of 254.429947 had their 852660 with an 851974
    waiting behind it (most likely put there by the captain): it starts
    at the delivery and brings the work. In the hand-out the 851974 comes
    first and 852660 is given out of it, so nothing waits. The worker
    then stands after the delivery until the next hand-out, up to 3.0 s.
  - `c-SEA-4` peon 43046 (vector
    `c-SEA-4.peon43046-track-282.43-290.68.tsv`): builds the Voodoo
    Lounge with 9 lumber, released at 282.431488 with 852660 to War Mill
    43266, 852660 again at the hand-out of 283.097046, delivers at
    284.778381 (160.0 from the mill), no order; tree 4995 at the hand-out
    of 286.096588. Peon 43345 stood in the same way after 276.675140
    (SPEC-0056).
- `c-SEA-4` 2.099996, Orc HarvestGold(0, 4):
  - peon 42626 builds (the Orc Altar, hidden): not counted;
  - 42556 waits at mine 31997, 42486 is inside it (hidden), and 42416
    returns with gold (order 852017 to the Great Hall). These 3 were on
    gold at 1.1 and count.
  - 42348 is on wood (tree order). It is not counted, then taken as the
    one new gold worker (22 records).
- `c-SEA-4` 2.099996, Human HarvestGold(0, 4):
  - 43759 repairs the Altar (order 852024): not counted;
  - 43689 is inside mine 32043, 43619 walks to it, and 43549 returns
    with gold. These 3 count.
  - 43481 (wood, tree 9755) is not counted and is taken as the new one.
- `c-SEA-4` 2.099996, Undead HarvestGold(0, 5): acolytes 42903 and
  42864, mining at the haunted mine, count. 42945, building, does not.
  No acolyte is free to take.

The melee AI's wood order, read in `c-SEA-4` (Night Elf on the full
(12)IceCrown):

- The AI's wood order to a wisp is a smart order (851971) on a tree.
  The wisp's local search goes to the tree's point.

  | order | wisp(s) | tree |
  |---|---|---|
  | 0.0, both passes | the 5 start wisps | (8512, -5696) |
  | 14.128630 | 41816 | (8192, -5824) |
  | 45.598156 | 33631 | (8384, -5696) |

- The tree of the AI's wood assignment (the HarvestWood of the AI's
  peon pass, any race) is chosen from the town, not from the worker:
  - The AI keeps, per player, a list of 8 trees found around its town
    hall: the trees whose centre is within 1200 of the hall's centre.
  - The trees that count are living and not excluded by the AI. The
    exclusion test was not read, and no tree near these towns was
    excluded.
  - Each tree is ranked by a path value, an integer:
    - The search is the high-level search of SPEC-0020 (blocks of 64,
      the same block states, nodes, costs, estimate, heap and order of
      equal keys) with the settings of a ground unit's search
      (movement type 0, granularity 1), and these differences:
      - it runs from the tree to the hall: the start is the tree's
        point and the goal the hall's centre, both in blocks,
        (x - map left) / 64 and (y - map bottom) / 64 (in `c-SEA-4` the
        map's left and bottom are -12288);
      - for this search the tree's own pathing and the hall's own
        pathing are taken out of the map (each object's whole
        footprint), and, as in a worker's search to a tree (SPEC-0020),
        the 3 x 3 level-0 blocks centred on the tree's block count as
        free. The larger squares follow from this changed level 0.
        (With these, the values and lists of all four `c-SEA-4` towns
        come out as the game's);
      - its iteration limit is 32, counted as the 5000 and 400 limits of
        the unit searches;
      - if the goal's node is not reached, there is no value (the
        closest node is not used), and the tree is not listed.
    - The value comes from the nodes of the result, not from a waypoint
      list. Walking from the goal's node back to the start's node, it is
      the sum over each two consecutive nodes of floor(sqrt(4 * (du^2 +
      dv^2))), with (u, v) each node's position: the query block that
      found it, an integer block. This is the length in units of 32,
      rounded down per segment. A node of a special kind adds 2 in place
      of its segment; none was seen here.
      - Example (8512, -5696): nodes (327, 95) (325, 99) (325, 103):
        floor(sqrt(80)) + floor(sqrt(64)) = 8 + 8 = 16.
    - If the start and the goal are in the same node, or the start
      block has no node, the value is floor(sqrt(4 * (du^2 + dv^2)))
      between the two points directly. This was read, not seen.
  - The list is filled in the order the trees are visited:
    - The map is cut into buckets of 256 x 256: column floor((x - map
      left) / 256), row floor((y - map bottom) / 256), from the tree's
      centre.
    - The buckets that cover the circle's bounding box are visited
      row by row (row ascending, so south to north), and in a row
      column by column (west to east).
    - Inside a bucket the newest tree comes first. For the trees placed
      with the map this is the reverse of their order in war3map.doo.
    - Each tree in a visited bucket is kept only if its centre is
      within 1200 of the hall's centre.
    - Checked in `c-SEA-4` for all four towns (Orc 80, Night Elf 77 and
      Human 62 trees at 0.1, Undead 39 at 2.1): the order is the game's
      tree for tree. The vector is `c-SEA-4.ai-wood-tree-visits.tsv`.
    - The 8 places start empty, with the value 99999.
    - A visited tree takes the first place that holds the largest value,
      and only if its value is strictly lower. Of equal values, the ones
      visited first stay.
    - Then the 8 are sorted ascending: for each place from the first,
      the first smallest value among it and the places after it is
      swapped into it. Equal values can change order this way.
  - The list is made at the AI's first wood assignment of the game. At
    every later wood assignment (a `HarvestWood` call whose count is not
    met by the workers already on wood, at the start of its step that
    sends new workers, once per finished town hall of the AI, whether or
    not a worker is then sent; calls whose count is met do not check),
    each place whose tree has no life left
    (life <= 0) is emptied. If a place is empty then, the tree search is
    made again and fills the list by the same rule; an empty place
    counts as 99999. Then the list is sorted. Otherwise the list stays
    as it is (unchanged in `c-SEA-4` from 0.1 to 46 s). The cursor is
    not touched.
    `c-SEA-4` Orc, wood assignment of 164.097794:
    - tree 3959 (place 3) died at 163.044983 (its 50th hit);
    - its place is emptied;
    - the visited trees 4064 (value 33), 5002 (32), 3966 (30) and 5072
      (28) take it in turn;
    - the sort gives 3896 (23), 1061 (24), 5058 (26), 3854 (27), 1117
      (27), 3910 (27), 5072 (28), 5065 (28);
    - the cursor stays at 3, and the next pick (166.882004, peon 42019)
      gets place 4, tree 1117.
    At the next assignment (165.096) all 8 trees live and nothing
    changes.
  - **More than one building.** The refill goes over the AI's own
    finished buildings that take lumber, the town hall and also a lumber
    building such as the Orc War Mill (the "hall" above is each such
    building in turn, with its own centre for the 1200 circle, the
    buckets, the path values and the footprint taken out):
    - At each building the places are checked first. If none is empty,
      the whole refill ends there, **without the sort**. If one is
      empty, the tree search is made around that building and fills the
      list by the rule above.
    - The sort is made only when the last building has been gone
      through. So with one building a refilled list is always sorted;
      with two, the first building's search usually fills the list, the
      second building ends the refill, and the list stays as it was
      filled.
    - The values of the trees already in the list are kept, also when
      they were made from another building.
    - `c-SEA-4` Orc (vector `c-SEA-4.orc-wood-refills-164-200.tsv`):
      164.097794 and 167.096558, War Mill 43266 (8672, 8096) not used
      (it was started at 102.35, so most likely not finished yet): the
      search is made around the Great Hall (8768, 8640), and the list is
      sorted. 200.097931: the search is made around the War Mill, only
      there. 4064 (26) ends in the emptied place 0, 5002 (27) replaces
      5072 (28) in place 6, 3966 (24) replaces 5065 (28) in place 7. The
      list stays 26 26 26 27 27 27 27 24, and the pick of 202.098770
      (place 7) is 3966.
    - Order of the buildings: the War Mill came before the older Great
      Hall, here and for a returning peon at 173.01; newest first fits
      both (a guess).
  - The trees are handed out in turn. The AI keeps per player a cursor
    over the 8 places of the list, set before the first place at the
    start.
    - Each time a worker is sent to wood, the cursor moves one place on
      (after the 8th it goes back to the first) and the worker gets
      that place's tree.
    - An empty place is skipped, and the cursor moves on (at most 8
      times).
    - The first worker sent to wood gets the first tree of the list.
    - Checks:
      - Human 43481 at 0.1: the first tree;
      - Undead ghoul 42830: the first tree, 20920 at (9536, 4608), at
        2.1, and the second, 20899 at (9536, 4480), at 4.1. The list is
        unchanged between them.
    - The start wisps' orders made at load were not counted with the
      cursor (all 5 name (8512, -5696), the first tree).
  - Ties, `c-SEA-4` Night Elf: (8448, -5568) and (8768, -5440) also
    have 24. They are visited after (9408, -6208), (8640, -5440) and
    (8512, -5440) have filled the places with 24, so they do not enter.
    (9408, -6208), visited second, ends 8th after the sort.
    (8320, -5568) has no path.
- Checks, `c-SEA-4` (tree's place, path length, straight distance from
  the hall):
  - Human player 4, town hall at (8576, -9664), list at 0.1:
    (8064, -10048) 20 (640.0), (8320, -10304) 21 (689.3),
    (7872, -9920) 23 (749.1), (8192, -10304) 23 (746.4),
    (7936, -10048) 24 (746.4), (8384, -10432) 24 (791.6),
    (8000, -10176) 25 (770.7), (7808, -10048) 26 (858.7).
    Peasant 43481 at (8950.56, -9877.41) gets (8064, -10048) at 0.1.
    That tree is not the nearest one to the peasant: (8896, -10432)
    is 557 from it. Its path, to its search's end at (8304, -9872),
    runs west.
  - Night Elf player 3, Tree of Life at (8640, -6208), list at 0.1:
    (8512, -5696) 16 (527.8), (8384, -5696) 18 (572.4),
    (8192, -5824) 19 (590.1), (8256, -5696) 19 (640.0),
    (8064, -5824) 23 (692.3), (8640, -5440) 24 (768.0),
    (8512, -5440) 24 (778.6), (9408, -6208) 24 (768.0).
    The start wisps' orders at load name (8512, -5696), its first tree.
- The orders of 41816 (14.128630) and 33631 (45.598156) do not come
  from this assignment. They fall at the wisps' training, between the
  AI's passes, and name the third and the second tree of the list.
  Where they come from (most likely the Tree of Life's rally point) is
  open (question 8).
- 41930's order of 29.606031 searched to (8624, -5712), which is not a
  tree's point.
- Most of these orders are replaced by the AI before the wisp reaches
  its tree:
  - the start wisps go to the gold mine or build at 0.12 s;
  - 41816 builds a Moon Well at 15.63 s;
  - 41930 builds at 31.62 s.
- Wisp 33631 reaches its tree; the step 1 "at once" takes two updates
  here:
  - it walks to its path's end (8496, -5776), 116 from the tree;
  - at 48.026821 its look-ahead is blocked as reached; it steps to
    (8496.05, -5786.41) and stands;
  - at 48.086788, two updates later, it is put on the tree's point
    (8384, -5696), facing 1.786, taking 4 records and making one draw;
  - it then stays there up to 120 s.

### Orc: peons

A peon (`opeo`) gathers with the same ability `Ahar` as the peasant
and walks at the same speed (190). A great hall (`ogre`) takes gold
and lumber (`Argl`). Everything above holds for it unchanged except
the timing of the lumber swing. Read in `c-SDE-1`.

1. Gold: as for the peasant. The peon enters the mine one update after
   it stops (6 ticks: stop at 670, hidden at 676), is inside 1.0 s
   (out at 877 with order 852017; the mine loses 10 gold there), and
   delivers 10 gold at the great hall (tick 1355). One peon is inside
   at a time: with six peons on the mine it loses 10 gold every 200
   ticks (7080, 7280, ...).
2. Lumber: 1 life from the tree and 1 lumber per hit, a hit every 1.1 s
   (220 ticks), 10 per trip. The swing follows the peon's second
   weapon (`targs2` tree, `cool2` 1.1, `dmgpt2` 0.5):
   - the first hit comes 106 ticks after the peon stops (the peasant's
     99): one update and then 0.5 s, the swing point `dmgpt2`;
   - after the 10th hit the peon leaves 100 ticks later (the peasant's
     114).
   For both workers the hit and the rest of the swing add up to 1.0 s
   (0.433 + 0.567, 0.5 + 0.5). That is `cool2` less the 0.1 s pause
   between swings.
   `c-SDE-1`: peon 1 stops at 544 and hits tree 0 at 650, 871, ...,
   2631 (life 40), and leaves at 2731; peon 2 stops at 490, hits tree
   1 from 596, and leaves at 2677 after its 10th hit at 2577.

## Edge cases

- Two peasants on two neighbouring trees hit in their own cycles of
  220 ticks (in RUF 36 ticks apart).
- The mine's gold drops when the peasant leaves the mine, not when it
  enters.

## Open questions

1. Whether the rule for trees adds the peasant's collision size or a
   fixed 16.
2. Which peasant enters a busy mine next.
3. How "nearest along the path" is measured (the high-level search of
   SPEC-0020 or another), and the next tree when several are at the
   same distance; a peasant with no mine or tree left nearby.
4. The interface's return button (852020), the automatic gathering
   orders 852021 and 852022, and peasants given a new order while
   carrying.
5. Other races (orc peon and its burrows, undead acolytes and haunted
   mines, night elf wisps and entangled mines).
6. In "Another tree": the second search point when none is found, and
   which nodes count 2.
7. The gold trip speed bonus when the worker stops gathering, and its
   order against the other events of the entry tick.
8. The tree of a newly trained wisp's first order (`c-SEA-4` 41816 at
   14.1, 33631 at 45.6). It comes from the AI's tree cursor, not from a
   rally point.
   - The AI gives a new worker with no job a wood order on a picked tree.
     The Night Elf cursor moves twice for each trained wisp (14.1:
     places 2 and 3; 45.596: places 8 and 1).
   - 41816 gets place 3. 33631 gets place 2, which neither pick gave.
   - The check that passes a picked tree over (most likely a tree a wisp
     holds or is sent to) is open.

## Sources

- Test maps RUF and RUG on 1.27b under Wine, 2026-10-20: three
  separate places on a flat map (one peasant on a mine, five peasants
  on another mine, two peasants on trees with a town hall far and a
  lumber mill near), the orders, hidden state, the player's gold and
  lumber, the mines' gold and the trees' life logged at every change,
  and the positions of one gold and one lumber peasant at every tick.
- Test map RUH: names of the order ids by `OrderId2String`.
- Test map RUJ: a busy mine with three peasants, a mine with 30 gold,
  a tree with 3 life and two more trees, two town halls with and
  without a wall in between, a peasant ordered to move while carrying.
- Test map RUX (RUF with an idle peasant added), 2026-10-20: the sequence
  played by the model of each peasant read from the memory of the
  running game every 20 ms for 40 and 70 s.
- Test map RUI: eight mines with a town hall in eight directions and
  eight trees with a lumber mill, a peasant on each; positions at
  every change of order or hidden state.
- `Units\AbilityData.slk`, `Units\UnitAbilities.slk`,
  `Units\DestructableData.slk`.
- Replay `c-SDA-1` (map c-SDA run live), 2026-10-28: six acolytes, a
  necropolis and a haunted mine; positions, orders, the player's gold
  and the mine's gold logged every tick for 44 s.
- Replays `c-SDB-1` and `c-SDC-1` (maps run live), 2026-10-28: a tree
  of life entangling a gold mine (with a long walk in SDB), wisps on the
  entangled mine and on two trees; positions, orders, gold, lumber, the
  mines' gold and the trees' life logged every tick for 59 s.
- Replay `c-SDE-1` (map c-SDE run live), 2026-10-28: a great hall, a
  peon on a gold mine, two peons on two trees, five more peons on the
  mine from 31.5 s; positions, orders, gold, the mine's gold and the
  trees' life logged every tick for 59 s.
- Replay `c-RXI-1` (map c-RXJ run live), 2026-10-21: the timer, the
  trip times, the sums and the bonus of every mine entry to 28 s, and
  the speed of worker 5's path agent, read in the running game.

## Verification

1. **Gold** (RUF, one peasant, order at tick 100): hidden from tick 568
   to 768 at (-4080.40, -4932.93); visible with order 852017 in tick
   769, when the mine drops from 12500 to 12490; delivery (order back to
   852018) in tick 1451.
2. **Lumber** (RUF): the first tree's life goes 50, 49 (tick 379), 48
   (599), ... 40 (2359); order 852017 in tick 2473; lumber 10 -> 20
   when this peasant delivers in tick 2735; the tree's next hit in tick
   3085.
3. **Approach** (RUI): at every one of the 181 entries into a mine and
   deliveries logged, the footprint of the peasant touches a red cell
   of the building (cell distance 1); at the 16 first hits on trees the
   distance is 128.0 to 132.0.
4. **Busy mine** (RUF, five peasants): the mine's gold drops by 10 at
   ticks 769, 969, 1169, 1369, 1569, ...; each entry is in the tick of
   the previous peasant's exit.
5. **Haunted mine** (`c-SDA-1`): the five acolytes stand at
   (16, -168), (-174.21, -306.20), (-101.56, -529.80),
   (133.56, -529.80) and (206.21, -306.20); the sixth acolyte's order
   is refused; the player's gold is 10 at tick 971, 160 at 3972, 170
   at 4189, 210 at 5189, 220 at 5412 and 390 at 8814.
6. **Entangle** (`c-SDC-1`): the tree of life roots at (64, 256) in
   tick 1451, and the entangled mine appears in tick 1951 with 12500
   gold.
7. **Wisps** (`c-SDC-1`): gold 10 at tick 2530 and 210 at 6531; lumber
   5 at 2751, 10 at 2937, 15 at 4351 and 60 at 10940; the trees stay at
   50 life.
8. **Peons** (`c-SDE-1`): peon 0 is hidden from tick 676 to 877 and the
   player's gold is 10 at 1355; tree 0 has 40 life at 2631 and peon 1's
   order is 852017 from 2731; peon 2's from 2677.
