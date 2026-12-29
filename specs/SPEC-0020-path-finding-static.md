---
id: SPEC-0020
title: Path finding and path following around static obstacles (part 1)
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (static analysis of the binary, process memory, test maps)"]
---

## Behaviour

This part covers one ground unit with a `move` order on a map whose
obstacles come from the pathing map (`war3map.wpm`) only: no other
units, buildings, doodads or cliffs in the way. Movement between path
points (heading, `turnRate`, `propWin`, speed, arrival radius 0.49 cells)
is SPEC-0018; this spec says which point the unit walks to at each
update and when it stands still.

Path finding has two levels. A **high-level search** over a quadtree of
free blocks gives a coarse list of waypoints for the whole route. A
**local search** over single cells gives the exact path to a point a few
waypoints ahead; the unit walks that path, shortcutting it where the way
is free, and searches again when it gets to its end.

All arithmetic of this spec is integer arithmetic or the engine
arithmetic of SPEC-0004, as stated. Coordinates are relative to the
map's lower left corner (`minX`, `minY` of the camera bounds as in
SPEC-0013, for the test maps -12288).

### Units of length

- A **cell** is 32 world units. Cell coordinates are `(x - minX) / 32`
  as real numbers; cell `(i, j)` is the square `i <= cx < i + 1`,
  `j <= cy < j + 1`. "The cell of a point" is the pair of floors.
- A **block** is 2 x 2 cells (64 world units). Block coordinates are
  cell coordinates divided by 2; block `(u, v)` holds cells `2u, 2u+1`
  by `2v, 2v+1`.
- The pathing grid has the size of the `.wpm` (the test maps: 768 x
  768 cells). Points outside the grid are not passable.

### Pathing cells

For a ground unit a cell counts as passable:

- in the **high-level search** (the block states below) if its `.wpm`
  byte has neither 0x02 (not walkable) nor 0x04 (not flyable) set;
- in the **local search**, in **seeing a point** and in the
  **look-ahead check** if its `.wpm` byte does not have 0x02 set; 0x04
  alone does not matter there.

(The flags of the grid were checked against process memory for all 256
byte values; the test walls used `.wpm` byte 0xCA. A wall of cells with
only 0x04 set made footmen take a high-level detour while their local
paths crossed those cells: test BC2 of SPEC-0022, both walkers within
0.01 world units of a model with this rule.)

### Size classes and footprints

The unit's collision size `c` (`collision` of `UnitBalance.slk` or
`ucol`) gives `r = c / 32` and a size class: `r < 0.5` class 0,
`r < 1.0` class 1, `r < 1.5` class 2, otherwise class 3 (footman 31 ->
1, peasant 16 -> 1, knight 32 -> 2, abomination 48 -> 3, collision 8
-> 0).

A unit standing in cell `(x, y)` covers a square **footprint** of
`k + 1` by `k + 1` cells for class `k`:

| Class | Footprint x range | Footprint y range |
|---|---|---|
| 0 | x | y |
| 1 | x-1 .. x | y-1 .. y |
| 2 | x-1 .. x+1 | y-1 .. y+1 |
| 3 | x-2 .. x+1 | y-2 .. y+1 |

A **step** from cell `p` to a neighbouring cell `q` (one of the 8
neighbours) is allowed if every cell that the footprint at `q` covers
and the footprint at `p` does not is passable; for a diagonal step the
same must also hold for the footprints at the two cells `(q.x, p.y)` and
`(p.x, q.y)` (no cutting of corners). Cells of the footprint at `p`
itself are not checked again.

### Local search

Input: start point `s`, goal point `g` (cell coordinates), size class,
an iteration limit (700 for the local search of a moving unit; 32 for
the wander moves of a critter, whose high-level limit is 400: `c-SEA-1`
sea turtle 9516 at 21.447401 and 21.627371, each search expanded 32
cells, the start included, and ended at the closest cell reached; see
`c-SEA-1.turtle9516-report.md`).

A critter's wander move has no waypoints between its position and its
wander point: its high-level path is the wander point only. Every local
search of the move therefore goes from where the critter stands
straight to the wander point, with the limit 32: the search made with
the order, and each new search when the critter reaches the end of a
local path or is blocked. Each local path ends at the closest cell the
search reached, so a wander point that cannot be reached is approached
in short legs. `c-SEA-1` critter 9436/9436, wander point (2020.99,
-4487.18), from 39.626438 to its arrival at 49.286129: six searches
(at the order and at 41.725, 43.554, 43.884, 46.078 and 48.866), all
with that goal; the first path ran straight south from (1775.5,
-4284.9) to (1776, -4496), the cell of that column closest to the goal.
The move ended by the mark (SPEC-0025) at (2159.98, -4510.58)
(`c-SEA-1.critter9436-walk.tsv`).

- The start cell is the cell of `s`, the goal cell that of `g`. If they
  are the same, the path is `s -> g` at once.
- A* over cells. A node's cost `G` is the sum of step costs, 15 for a
  straight and 21 for a diagonal step. The estimate `h` of a cell
  `(x, y)` to the goal cell `(gx, gy)` is computed in unsigned integers:

      a = 15 |x - gx|,  b = 15 |y - gy|
      big = max(a, b),  small = min(a, b)
      if small > (big >> 2):
          small = small + (small >> 1)
          h = big + (big >> 6) + (small >> 2) + (small >> 7) - (big >> 4)
      else:
          h = big

  (`>>` is the logical shift; the result is taken modulo 2^32.)
- The open list is a binary min-heap on `G + h`, kept in an array from
  index 1, with these tie rules, which decide the path when keys are
  equal:
  - insert: put the entry at the end and move it up while its parent's
    key is greater than **or equal to** its own;
  - remove the minimum: take the entry at index 1, take the last entry
    out and sift it down from index 1: of the two children the right
    one is chosen if its key is less than or equal to the left one's;
    the entry stops when its key is less than or equal to the chosen
    child's key.
- A cell is in one of three states: not yet seen, open, closed. When a
  node is expanded its neighbours are tried in this order:
  `(-1,-1), (0,-1), (+1,-1), (-1,0), (+1,0), (-1,+1), (0,+1), (+1,+1)`
  (dx, dy). A neighbour outside the grid or not reachable by an allowed
  step is skipped. For the others, with `G' = G + step cost`:
  - not yet seen: it becomes open with `G'`; if its squared cell
    distance to the goal cell is strictly less than the best so far,
    it becomes the **closest node** (the start cell is the first);
  - open or closed: only if `G'` is strictly less than its `G`; then it
    gets the new cost and parent and becomes open again (closed cells
    are reopened). The old heap entry stays in the heap and is skipped
    when it comes out.
- Each removal from the heap counts one **iteration**, skipped entries
  included. The search stops when the goal cell is removed (found),
  when the heap is empty, or when the iteration count reaches the
  limit. If the goal was not found, the path ends at the closest node.
- The path is the chain of parents from the end cell back to the start
  cell, each cell given by its centre `(x + 0.5, y + 0.5)`; the start
  cell's point is replaced by `s`, and if the goal was found the goal
  cell's point is replaced by `g`.

### High-level search

**Block states.** For each block (level 0) and each larger aligned
square of 2 x 2 (level 1), 4 x 4 (level 2) and 8 x 8 (level 3) blocks,
the game keeps a state: **free** (all passable), **blocked** or
**mixed**:

- level 0: count the cells of the block that are not passable; 0 ->
  free, 4 -> blocked, 1 to 3 -> mixed;
- level `L + 1` from its four level-`L` children: mixed if any child is
  mixed or if 1 to 3 children are blocked, blocked if all four are,
  free otherwise.

States are built for blocks `0 .. W/2` of level 0 (inclusive, so one
block beyond the grid edge on a 768-cell map, whose cells count as not
passable) and `0 .. (W/2) >> L` of level `L`; squares beyond that count
as free. This was checked against process memory: no difference on any
level.

Below, "`F(u, v)`" means "level-0 block `(u, v)` is free".

**Nodes.** A node is a free square, found from a query block `(u, v)`
and a start level `L`: look at the level-`L` square holding `(u, v)`;
if it is blocked there is no node; if it is mixed there is no node at
level 0 and the query is to be split (see the side scan) at higher
levels; if it is free, go up while the next larger square is free (at
most to level 3). The node is that square. Its **position** is the
query block of the first query that found it during this search; later
queries that find the same square do not change it.

**Granularity.** Units of size class 0 and 1 use granularity 1, classes
2 and 3 granularity 2. With granularity 2 a node at block `(u, v)`
stands for a unit that covers blocks `u, u+1` by `v, v+1`, and more
checks apply (marked "gran 2" below).

**Costs.** Between nodes at positions `(u1, v1)` and `(u2, v2)` the cost
is `isqrt((24 |u1 - u2|)^2 + (24 |v1 - v2|)^2)`, with `isqrt` the
integer floor of the square root; the estimate to the goal is the same
formula to the goal's query block. The search is A* with the same
heap, the same node states and the same "closest node" rule as the
local search, and an iteration limit (see Open questions).

**Start and goal.** The start node is found from the block of the
start point at level 0; if there is none (the start block is not free)
the search gives no list (not tested). The goal node is found from the
block of the goal point. If both are the same node, the list is just
`goal, start`.

**Trees in the local search.** Trees are not part of the static
pathing map: their cells carry no static closing bits. Each tree is
held as three occupant entries (layers) over its 4 x 4 cells (the
occupied cells of SPEC-0021), in this order in each cell's list: one
that never closes a cell for a ground unit; one of the gathering kind
(the kind of the marks of workers waiting at a mine, SPEC-0029); and
its footprint layer, of the ordinary ground-unit kind. A search closes
cells only for the kinds of its unit's set (below), and its target is
the target tree's layer of that set's kind; the target layer itself
does not close. A cell test walks the cell's list from the front and
stops at the first closing entry, so the target is touched (which ends
a search to a target, as for chases and buildings) only if its entry
comes before any closing entry of that cell. Where the cells of two
trees overlap, the later created tree's entries come first in the
list (entries are added at the front), so its closing layer can hide
the target there: `c-RYP-1` peasant 3's search of 4929 (set C) to the
tree at (354, 382): cells (352, 382) and (352, 383), shared with the
tree above it, stopped at that tree's gathering layer; the touch came
in (352, 381), at the expansion of (351, 383), path end (351.5, 383.5).
A worker's set:

- first walk to its tree: the ground kind only: target = footprint
  layer, the gathering layer does not close: touch in the tree's cells
  (`c-RYP-1` peasant 0's search of 313: touched in cell (352, 380), the
  tree's lower left cell);
- from the harvest's first walk again to the tree (the arrival check
  passing with its ready mark clear, SPEC-0029 "Arriving at the tree")
  until the end of its first work: ground and gathering kinds: target = footprint layer,
  the tree's own gathering layer closes first: no touch (peasant 5 at
  1315, tree 27 at x 358..361, y 388..391: every step towards row 392
  refused, the search ran to its limit and ended at its closest cell
  (360, 393));
- from the end of its first work on (walks to the hall and back): the
  gathering kind only: target = the gathering layer, which comes right
  after the never-closing layer: touch (peasant 0's search of 3993 to
  tree 2: touched in cell (352, 380) from cell (351, 379), path end
  (351.5, 379.5)).

Read in the game. A worker that does not touch reaches its tree through
the arrival test with the order's reach (SPEC-0019) and the touch or
patience cases of SPEC-0025.

**Two searches, and a target's footprint.** A path to a target runs
the high-level search twice in a row: first the cluster's search with
iteration limit 5000, from the start to the target point, then the
unit's own search with limit 400, from its position to the segment goal
(step 1) taken on the cluster's list; their removals are counted in
different budget tables (SPEC-0021, "High-level budgets"). The unit
then walks the list of its own 400 search: its segment goals for the
local searches are taken on that list, not on the cluster's. Replay
`c-RXD-1`, creep 7 at 4561 (open ground): the cluster's list was start,
(215.75, 193.75), (207.75, 193.75), (199.75, 200.75), goal (191.0625,
200.125); its segment goal (199.75, 200.75) (legs 1.29, 8.0, 10.63);
the unit's 400 search to that point went through (207.75, 200.75)
instead (4 removals), and its local search went to (207.75, 200.75)
(legs 1.29, 10.63 on its own list), (415.5, 401.5) in cells.
The goal block of the own search is the block that contains the
waypoint's point, not the block of the waypoint's node. With gran 2 the
point is the node's position + 1.25, so the goal block is one further in
both directions, and this can change the route. Replay `c-SEA-4`,
headhunter 43593 at 284.146637: the cluster's list ran over the node
(312, 309) to the node (320, 312), point (321.25, 313.25); the own
search therefore went to the block (321, 313). From its start block
(306, 309) the node (312, 312) had the key 160 + 217 = 377 and the node
(312, 309) 144 + 236 = 380, so the own list was (313.25, 313.25),
(317.25, 313.25), (321.25, 313.25), with legs 7.87 and 4.0, and the
segment goal was (317.25, 313.25). With the goal block (320, 312) the
keys would be 352 and 349, the order the other way round. All steps:
`game-data/1.27b/replays/c-SEA-4.hlsearch-headhunter43593-284.146.tsv`.
For a worker going to a tree, the goal point is the tree's position,
and for the search the 3 x 3 level-0 blocks centred on the block of
that point count as free, whatever covers them; the larger squares are
taken from this changed level 0 by the usual rule. This was read in
the state tables as each search saw them (`c-RYP-1` tick 307, the tree
block covering blocks x 176..181, y 188..195, all blocked before):
peasant 5 (tree at block (180, 195)): blocks x 179..181, y 194..195
free, level-1 square (90, 97) free, (89, 97) mixed; its 5000-limit
search went (176, 196) level 2, (179, 195) level 0, goal (180, 195)
level 1 in 5 removals. Peasant 4 (block (180, 190)): blocks x 179..181,
y 189..191 free; goal (180, 190) level 1 in 11 removals. Peasant 3
(block (179, 192), inside the tree block): blocks x 178..180,
y 191..193 free but enclosed; its search ran until its heap was empty,
2516 removals. The 400-limit searches took 3 removals each, and
peasant 3's path list came from its 400 search. All removals:
`game-data/1.27b/replays/c-RYP-1.hlsearch-307.tsv`. Whether the 3 x 3
depends on the target's size (both trees here are alike) was not
tested.

**Neighbours of a level-0 node** at position `(x, y)`: try the side
neighbours in the order below (south, east, north, west), each found as
a node from that block at level 0; then each diagonal only if both of
its adjacent side neighbours were accepted.

| Neighbour block | Accepted if (gran 1: always, when the node exists) gran 2 also needs |
|---|---|
| S `(x, y-1)` | `F(x+1, y-1)`, and if `x` is odd and the found node is above level 0: `F(x+1, y-3)` or `F(x-1, y-1)` |
| E `(x+1, y)` | `F(x+2, y)` and `F(x+2, y+1)` |
| N `(x, y+1)` | `F(x, y+2)` and `F(x+1, y+2)` |
| W `(x-1, y)` | `F(x-1, y+1)`, and if `y` is odd and the found node is above level 0: `F(x-3, y+1)` or `F(x-1, y-1)` |
| SE `(x+1, y-1)`, after S and E | `F(x+2, y-1)` |
| NE `(x+1, y+1)`, after E and N | `F(x+2, y+2)` |
| NW `(x-1, y+1)`, after N and W | `F(x-1, y+2)` |
| SW `(x-1, y-1)`, after W and S | nothing more |

**Neighbours of a node above level 0.** Let the node's square have
level `L`, size `S = 2^L` blocks, lower left block `(x0, y0)`, and let
`(x, y)` be its position; with gran 2, `x` and `y` are first lowered to
at most `x0 + S - 2` and `y0 + S - 2`. The four sides are scanned in
the order bottom, right, top, left, from these query blocks:

| Side | Query block | Runs along |
|---|---|---|
| bottom | `(x, y0 - 1)` | x |
| right | `(x0 + S, y)` | y |
| top | `(x, y0 + S)` | x |
| left | `(x0 - 1, y)` | y |

A side scan at level `L` from query block `q`:

1. Look up the level-`L` square holding `q`. Blocked or outside: nothing
   (no flag). Free: go to step 3.
2. Mixed: split it into its two halves along the side (level `L - 1`).
   Let `m` be the first block of the upper half (along the side). If
   `q` lies in the upper half, first scan the lower half from the query
   block `m - 1` when `L - 1` is 0 and `m - granularity` otherwise, then
   continue with `q` in the upper half; if `q` lies in the lower half,
   first scan the lower half from `q`, then continue with `m` in the
   upper half. Each half is scanned the same way at level `L - 1`
   (splitting again while mixed). At level 0 a mixed square gives
   nothing.
3. A free square found at level `l` (the level reached by splitting,
   before the climb to larger free squares) gives the node found from
   the query block. Gran 2 adds a check on the query block `(qx, qy)`;
   with `e` the last block of the level-`l` square along the side:

   | Side | query before `e` | query at `e` |
   |---|---|---|
   | bottom | `F(qx+1, qy)` | `F(qx+1, qy)`, `F(qx+1, qy+1)` and (`F(qx+1, qy+2)` or `F(qx-1, qy)`) |
   | right | `C(qx, qy)` | `C(qx, qy)` and (`F(qx, qy-1)` and `F(qx+1, qy-1)`, or `F(qx-2, qy+1)` and `F(qx-1, qy+1)`, or `F(qx-1, qy+1)` and `F(qx, qy-1)`) |
   | top | `C(qx, qy)` | `C(qx, qy)` and (`F(qx-1, qy)` and `F(qx-1, qy+1)`, or `F(qx+1, qy-2)` and `F(qx+1, qy-1)`, or `F(qx+1, qy-1)` and `F(qx-1, qy)`) |
   | left | `F(qx, qy+1)` | `F(qx, qy+1)`, `F(qx+1, qy+1)` and (`F(qx+2, qy+1)` or `F(qx, qy-1)`) |

   with `C(a, b)` = `F(a+1, b)` and `F(a, b+1)` and `F(a+1, b+1)`.
   If accepted, the node is relaxed as a neighbour, and if `l` is above
   0 the piece sets the side's **end flags**: the low-end flag if it is
   the piece at the low end of the side (the lower half at every
   split), the high-end flag if it is the piece at the high end. A
   square found without splitting sets both.

After the four sides, the corners are tried, each only if both
adjoining side ends were flagged:

| Corner | Query block | Needs | Gran 2 also needs |
|---|---|---|---|
| bottom right | `(x0 + S, y0 - 1)` | bottom high end, right low end | `F(qx+1, qy)` |
| top right | `(x0 + S, y0 + S)` | right high end, top high end | `C(qx, qy)` |
| top left | `(x0 - 1, y0 + S)` | top low end, left high end | `F(qx, qy+1)` |
| bottom left | `(x0 - 1, y0 - 1)` | left low end, bottom low end | nothing more |

A corner query looks up the level-`L` square holding the query block
and, while it is mixed, the next lower level at the same block; mixed at
level 0 or blocked gives nothing.

**Waypoints.** The list runs from the end node back to the start node
through the parents. Each node gives the point `(px + o, py + o)` in
block coordinates, `o = 0.75` for gran 1 and `1.25` for gran 2, where
`(px, py)` is its position; with gran 2 and a node above level 0, a
coordinate equal to the last block of the node's square is lowered by
one first. The start node's point is replaced by the start point and,
if the goal node was reached, the goal node's point by the goal point.
With gran 1 a waypoint is the centre of the upper right cell of its
block.

### Following the path

When a unit gets a `move` order, at its first update (SPEC-0018) it runs
the high-level search from its position to the order point. Then:

1. **Segment goal.** Starting at the current waypoint (at first, the
   start), walk along the high-level list towards the goal, adding up
   the lengths of the legs in block units. The first waypoint at which
   the sum reaches 10.0 (640 world units) is the segment goal and
   becomes the current waypoint. If the sum reaches 10.0 only at the
   last point of the list, or never, the segment goal is the order
   point. This matters when the high-level search failed and its list
   ends at the closest node: the segment goal is then still the order
   point, not the closest node (replay `c-RYP-1`, peasant 3 at 1141:
   legs 2.06, 4.0, 2.24, 2.26 to the closest node (182.5, 193.5), sum
   10.55 only there; local search to the tree's point (358, 384) cells,
   which failed and ended at its closest cell (351, 384), point (351.5,
   384.5)).
2. **Local path.** A local search from the unit's position to the
   segment goal (class of the unit, limit 700). If any cell the search
   tested on its way was not passable (for a step or a ring check of an
   expanded cell), the unit's **target** is the first point of the path
   after the start point, and it is not shortcut yet. If the search met
   no unpassable cell at all, the target is the last point of the path
   (the unit walks straight to it). A closed cell counts even if it is
   beside the path only. `c-SEA-4`, the Human captain's agent, from
   (8112, -9328) to (8752, -9296): at 223.788666 its search (21
   iterations) met a closed cell, and it walked to the first point
   (8144, -9328) until the tested place was within 0.49 cells of it, at
   223.938354 (12.5), and then to the last point. The cell is most
   likely footman 42667's, standing one cell to the west (by
   elimination, not read). At 224.088043 a search along the same row met
   none (28 iterations), and the target was the last point at once.
3. **Each update**, before moving:
   - **The position tested.** The two checks below (end of a segment
     and arrival at the target) test the unit's next position. This is
     its position plus the velocity it holds at the start of the update
     (the velocity set at its previous update), times the update
     interval 0.03 s. It is the point where this update's step would
     take it if its velocity did not change. A unit standing at the
     start of the update (velocity 0) tests its own position.
     - Read in the game, `c-SEA-2`: every arrival check with the unit
       within 0.8 cells of its target, 0 .. 62 s and two later cases.
       Of 2296 checks, 2192 had a nonzero velocity and matched this
       rule; 5 differed by a small rounding.
     - In all 2296 the result was "last point reached" exactly when this
       distance was at most 0.49 and the target was the last point of
       the local path.
     - In 217 of those 230 arrivals the unit's own position at the start
       of the update was still farther than 0.49. For example, peon 1939
       at 176.990982 was 0.50 away, its next position 0.32 away.
     - In 325 checks the target was an earlier point of the path; the
       target then moved on to a later point, tested the same way.
   - **End of a segment at a waypoint** (checked first): when the local
     path ends at a waypoint of the unit's high-level list (not at the
     order point), the segment is done as soon as the unit's position
     after this update's step, in high-level units (cells / 2), is
     within 0.49 of that waypoint (squared distance at most `0.49 *
     0.49`, that is 0.98 cells); then in the same update the next
     segment goal is taken (step 1 from that waypoint) and searched
     (step 2), and the unit walks on without standing. Replay
     `c-RXD-1`, creep 7 walking home, local path ending at the waypoint
     (207.75, 200.75): at 5209 its position after the step (416.3111,
     400.7957) cells = (208.1556, 200.3979), squared distance 0.2885:
     no; at 5215 (416.1200, 400.9616) = (208.0600, 200.4808), 0.1686:
     the segment ended, local search from there to the next segment
     goal (399.5, 401.5) in the same update, and the step of 5215 went
     on (read in the game). When the first point of the new local path is
     too far off the unit's heading, it stands and turns in that same
     update, by the usual turn rule: `c-SEA-4` headhunter 38423, local
     path ending at the waypoint (642.5, 640.5) cells, tested position
     1.2619 cells from it at 279.769196 (no) and 0.9681 at 279.799042:
     new segment goal (658.5, 642.5), local search from (641.705,
     639.948), first point (642.5, 639.5), 1.12 rad off its heading 0.6074:
     it stands at 279.799042 and walks from 279.828888.
   - **End of a walk within its reach distance** (read in one case,
     see below): each update also compares the tested position with
     the segment goal against the unit's reach distance for its walk,
     3.125 cells (100) for a build order. When it is within that
     distance, the walk is done for this update: the unit gets speed 0
     (it stands, with no step), asks for a new path, and searches at
     its next update (high-level search to the order point, then the
     local search). This holds even if the segment goal is a waypoint
     and not the order point.
     - `c-SEA-4` peasant 43689, build order 'hbar' at (8192, -9152):
       segment goal W = (661.5, 89.5) cells, a waypoint at (8880, -9424).
       - 20.427572: tested position (662.9039, 86.5908) cells, 3.230 from
         W: it walks on.
       - 20.457567: tested position (662.8264, 86.7512), 3.052 <= 3.125:
         it stands.
       - 20.487562: the new searches, to the site.
     - `c-SEA-4` headhunter 38423, chasing ghoul 42894, reach 16.03125
       cells (513): segment goal W = (658.5, 642.5), a waypoint. At
       279.978119 its tested position (642.891, 639.590) is 15.88 cells
       from W (about 16.12 before), but W is 0.331 rad off its heading: it
       stands and turns to 0.1843, the direction of W. At 280.007965
       distance and angle (at most 0.2) both pass; at 280.037811 the new
       searches, to the target's place of the walk's start.
     - Other walks read with this stop at a waypoint: a cast walk with
       its cast range (`c-SEA-4` murloc 36758, 17.5625 cells, SPEC-0050)
       and a captain's agent (SPEC-0027, "The captain's own agent",
       15.625 cells). The angle to the waypoint must be within 0.2 as
       well.
     - A walk to a tree stops the same way, with its 4.125 cells (116 / 32
       + 0.5): `c-SEA-4` peasant 42087, tree (7936, -10304), waypoint
       (8432, -10000) (vector
       `c-SEA-4.peasant42087-walk-190.10-196.52.tsv`). 193.461731: 4.267
       cells away, walks on; 193.491669: 4.089, stands. Its last local
       search was only 4 cycles old, so the search throttle (step 4)
       holds it: it stands until 193.671295, 10 cycles after that search,
       turned to the tree (not to the waypoint), and takes its first step
       at 193.701233.
     - This stop is not the arrival at the tree: it gives no harvest
       records and the order goes on. `c-SEA-4` peon 43345, tree
       (7872, 8256), waypoint (8240, 8368) (vector
       `c-SEA-4.peon43345-walk-202.10-207.05.tsv`): 205.007721, 127.165
       from the waypoint (reach 132) and turned to it: stands, still
       509.9 from the tree. 205.037659 (its last local search was 2.9 s
       old, so nothing holds it): high-level search to the tree, local
       search, walks on. It arrives at 207.018539, at the end of its new
       path, 168.198 from the tree.
     - Which search it asks for: while the throttle still refuses the
       local search, the high-level search made at the first update goes
       only to the old waypoint (193.521606). When the search is allowed
       again, a new high-level search goes to the order's target, and
       the segment goal is taken from it (193.671295; here the tree
       itself). This fits the two times test of SPEC-0025; one case.
     - Open: which reach distance other orders use, and why the
       `c-SEA-2` builders of about 31.3 and 31.4 s (W 10 and 18 cells
       short of their order points) walk on without such a stop. Their
       checks were not read.
   - **Arrival at the target**: if the squared distance in cells from
     the unit to the target is at most `0.49 * 0.49` (engine
     arithmetic): if the target is not the last point of the local
     path, the target becomes the farthest later point that can be
     **seen** from the position tested (the next position above, not the
     position the unit has at the start of the update; "Seeing a point"
     below; it is the next point if none farther can be seen). If it is the last point and the segment
     goal is a waypoint, the end of the segment above normally comes
     first; this older reading (the unit **stands still for this
     update** and searches at the next) is kept only for the case that
     the waypoint check did not fire (not seen since). If
     it is the order point, the order ends (SPEC-0018 arrival). If it is
     the end of a local path that did not reach its goal (the search
     ended at the closest node), or the unit has not arrived at its
     place there (SPEC-0019), it counts as blocked: the patience counter
     of SPEC-0025 ("Blocked units") applies, the unit stands still for
     this update and searches again from its position at the next
     update (`c-RXD-1` creep 9 at 5719).
   - **Look-ahead check**: take the cell of the unit, `c0` (of its
     position at this update, that is the position stored at its
     previous update plus its velocity times the elapsed time,
     SPEC-0018), and the cell of the point one cell length ahead
     towards the target (the target itself when it is closer than one
     cell), `c1`. The cells of the
     footprint at `c1` that a step from `c0` to `c1` newly covers (as for
     a search step; if `c1 = c0`, the whole footprint) must be passable.
     If not, the unit is **blocked**: it stands still for this update,
     drops its local path and at the next update searches again from
     its position to the same segment goal (step 2). The patience
     counter of SPEC-0025 ("Blocked units") applies to this block too,
     also when only static cells close the way.
   - Otherwise it turns and moves towards the target by SPEC-0018.
   - **At every update at which the unit stands still** because of one
     of the rules above, its heading still turns towards a point by the
     turning rule of SPEC-0018, without motion:
     - after a block and at a throttled search: towards the unit's
       **place**, the end point of its own walk at that update. For a
       member of a cluster (SPEC-0025; a single unit is a cluster of
       one) this is the cluster's current waypoint plus the member's
       offset, the same point that the reach test compares with. It is
       not the segment goal taken from the unit's own high-level list
       (the goal of its local search); the two are the same only when
       the own segment goal is the end of the own list. The angle is
       taken from the position after this update's step. The block does
       not change the place; it moves on only by the rules of SPEC-0025.
     - Read in the game, `c-SEA-4` ghouls 42460 and 42830, 5 blocks with
       turns that reach the direction and 1 limited to 0.5 (vector
       `c-SEA-4.ghoul-block-turns-196.31-222.26.tsv`), and 10 throttled
       updates that stand turned to the same point. In three of the
       blocks the own segment goal is another point and does not fit.
     - after a partial path end: taken to be the same point (not read
       in these cases);
     - at the end of a segment: towards the reached last point of the
       local path.
4. **Search throttle.** The game counts update cycles (one every 6
   ticks). The count goes up by one at the start of each cycle, before
   any cluster step or unit update of it, so every search attempt made
   in one cycle sees the same number. Each path keeps a stamp, 0 when
   none is set. At **every** attempt at a local search (each update at
   which the unit would search):
   - if `cycle - stamp < 10` the search is refused: the unit stands
     still at this update and the stamp is not changed;
   - otherwise the stamp is set to `cycle`, and the budget test of
     SPEC-0021 follows. A path that the budget refuses (queued) gets
     the stamp 0 again;
   - after the search, its iterations are added to the owner player's
     window count of SPEC-0021. If that count, after the addition, is
     below 64, the stamp is set to 0 (no wait). Otherwise the stamp
     stays, and the next 9 cycles refuse the path's searches; the
     attempt 10 cycles after the search is allowed.

   So the test is the iterations of the whole two-cycle window,
   including the searches of other units of the same player made before
   it in the window, not the search's own count. A search of 2
   iterations waits when the window already holds 701; a search of 66
   alone waits too. Seen in `c-SEA-4` (vector
   `c-SEA-4.search-throttle-169-175.tsv`): Crypt Lord 43213 searched
   (2 iterations, window 701 -> 703) in cycle 6662 at 169.132324, was
   refused in cycles 6669 .. 6671 and searched in 6672 (169.431702);
   the Blademaster searched (5 iterations, window 102 -> 107) in cycle
   6858 at 175.010101, was refused in 6863 .. 6867 and searched in
   6868 (175.309479). Searches of 15, 13 and 4 iterations into an
   empty window caused no wait.

   **A walk to a new target clears the stamp.** When a unit takes
   another attack target and starts its walk to it, the stamps of its
   path (this one and the high-level one of SPEC-0025) are set to 0
   first, so its next search is allowed at once. A walk that an attack
   makes anew to the **same** target (at the end of the attack cooldown,
   when the target is out of range) keeps them. Both in `c-SEA-4`
   (vector `c-SEA-4.ghouls-new-target-walks-276.52-277.32.tsv`), two
   ghouls that searched at 276.585602 and kept a stamp (window 103 and
   848):
   - 42830: cooldown end at 276.655243, new walk to the same target
     43647, stamp kept: refused, it stands until 276.889038, 10 cycles
     after its search;
   - 42460: cooldown end at 276.685089, new walk to the same target,
     stamp kept; at 276.704987 it takes a new target (37960, a call for
     help), the stamp is 0, and it searches and walks in the update of
     that same tick, 4 cycles after its search.

   The walk of an order most likely clears the stamps in the same way
   (orders to a unit and to a point); no track with an order inside the
   10 cycles was looked at. A new place that a member gets from its
   group (SPEC-0025) does not clear them.

**Seeing a point.** A point `p` can be seen from position `s` if the
following walk finds no step that is not allowed for the unit's size
class. For the farthest-point rule `s` is the position tested in step 3
(the unit's next position). Let `d` be the vector from `s` to `p` in cells and `len` its
length; the direction is `d / len` (or `d` itself if `len` is at most
1). Sample the points `s + t * direction` for `t = 1, 2, ...` while `t <
len`. Whenever the cell of a sample differs from the cell of the
previous sample, check the step from the previous sample's cell to the
new one as in the search (only the newly covered cells, including the
corner rule for diagonal changes). The "previous sample" before the
first one is the cell `(0, 0)`, so the first sampled cell is always
checked as a step in the direction `(+1, +1)`. The farthest-point rule
takes the point after the reached target without a test, then tries
the points after that one in order and stops at the first that cannot
be seen; the new target is the last point before it (the point after
the reached target if already the first test fails). The cells checked
include those occupied by standing units (SPEC-0021). Replay `c-SEA-1`,
acolyte 10269 at 31.645689, at (8953.97, 3952.20), 9.97 from its
target (8944, 3952): (8944, 3984) was taken untested; seen were
(8944, 4016), (8912, 4048), (8880, 4080), (8848, 4112), (8848, 4144);
(8848, 4176) was not seen: its walk checked cells (663, 508),
(662, 509), (662, 510), (662, 511), (661, 512) and failed at the
diagonal step to (660, 513), whose corner footprint at (661, 513)
covers a cell of acolyte 11537 standing at the gold mine. New target:
(8848, 4144).

The first sampled cell is checked with the corner rule, so a standing unit
beside a straight way can hold the target back. `c-SEA-4`, ghoul 42460
(footprint 2 x 2) walks down x 668.5 past ghoul 42894 and beetle 39552,
which stand in the columns 665 and 666:

| Update | Next position | New target | Point after it, not seen because of |
|---|---|---|---|
| 279.704529 | (668.5859, 644.9814) | (668.5, 643.5) | (666, 643), 42894 |
| 279.828888 | (668.5251, 643.9339) | (668.5, 642.5) | (666, 642), 42894 |
| 279.948273 | (668.5074, 642.9266) | (668.5, 641.5) | (666, 641), 39552 |
| 280.067657 | (668.5021, 641.9192) | (668.5, 640.5) | (666, 640), 39552 |
| 280.187042 | (668.5006, 640.9119) | (669.5, 623.5), the last point | - |

A unit that was blocked earlier in the same update already stands for this
test. `c-SEA-4` 279.197144, Crypt Lord 43213 (footprint 3 x 3), next
position (668.6465, 636.7191), reached target (668.5, 636.5); points after
it: (667.5, 636.5) .. (663.5, 636.5), then (663.5, 637.5) .. (663.5, 641.5).
(663.5, 636.5) is seen and becomes the target. (663.5, 637.5) is not: the
second sampled cell, (666, 637), needs cells (665, 638) and (666, 638) of
ghoul 43414, which was updated and blocked just before (SPEC-0021, "Blocked
by a unit"). With that ghoul counted as walking the walk to (663.5, 638.5)
would be free and the one to (663.5, 639.5) would meet beetle 39552 at
(666, 640) (replayed from the cells at that time).

A walking unit does not hold the target back, a standing one does, and
one update can decide it. `c-SEA-4` 284.355560, agent of the Orc attack
captain (footprint 1 x 1), next position (666.7704, 632.7087), reached
target (666.5, 632.5), points after it (665.5, 631.5), (665.5, 630.5),
(665.5, 629.5), (665.5, 628.5). The image 37960 (footprint 3 x 3) covers
the columns 666 .. 668 and rows 627 .. 629 and stands there since
284.325714. The target becomes (665.5, 630.5): the walk to (665.5, 629.5)
goes from cell (666, 630) to (665, 629) and needs the side cell (666, 629).
With the image still walking (665.5, 629.5) and (665.5, 628.5) are seen
too (replayed from the cells at that time). Vector:
`c-SEA-4.orc-captain-agent-track-284.00-285.00.tsv`.

Where the walk starts decides the new target in three of the five cuts
of ghoul 42460 between 195.89 and 197.36 (`c-SEA-4`, vector
`c-SEA-4.ghoul42460-track-192.62-197.36.tsv`; the other two fit both
starts). In cells:

| Time | Position at the start | Next position | Target from the first | Target from the second | Game |
|---|---|---|---|---|---|
| 196.280869 | (687.0065, 535.5073) | (686.7538, 535.5034) | (685.5, 535.5) | (679.5, 531.5) | (679.5, 531.5) |
| 196.430557 | (686.0413, 535.3762) | (685.7950, 535.4324) | (679.5, 531.5) | (679.5, 530.5) | (679.5, 530.5) |
| 197.328690 | (680.0812, 531.4923) | (679.8286, 531.4958) | (679.5, 524.5) | (679.5, 523.5) | (679.5, 523.5) |

At 196.430557 the walk from the next position to (679.5, 530.5) checks
the cells (685, 534), (684, 534), (683, 533), (682, 532), (681, 532),
(681, 531), (680, 531), all free. From the position at the start its
last step goes to (679, 530) and covers the closed cell (680, 529).

## Edge cases

- A unit whose segment goal is the order point and whose start and
  order point are in the same free square walks the local path from
  the start (no waypoints).
- The look-ahead check can block a unit on a line that the "seeing"
  walk accepted, because it samples from the unit's current position:
  in the tests this happened when a unit cut close past the corner of a
  wall (footman, knight, collision 8, collision 64, abomination).
- A unit with collision 0 walked straight to the first segment goal
  from its first update: its search met no unpassable cell (the
  straight-walk rule of step 2).

## Open questions

1. The two high-level searches (limits 5000 and 400, above): which
   one's list is used when both succeed, and why the second one found
   a list for peasant 3 in 3 removals where the first failed.
2. (Resolved: collision 0, see step 2.)
3. What happens when a unit is blocked again soon after a block: the
   game keeps a per-path counter, set at the first block to 2 or to 7
   or 8 (from a random number, so the block may draw from a random
   generator; which one is not known), and does something not yet
   observed when it runs down. Also which point decides between 2 and
   7/8 (a distance of 12 cells is involved).
4. (Moved: the budget shared between units is SPEC-0021.)
5. Arrival at a high-level waypoint itself (as opposed to the end of a
   local path) was never seen to matter.
6. Buildings and doodads as obstacles, cliffs and water, unreachable
   targets, iteration limits being hit, warps. Units as obstacles are
   SPEC-0021.
7. (Resolved: the abomination that turned only 11 degrees after a
   block had already turned towards its place at the update of
   the block, see "At every update at which the unit stands still".)

## Sources

- Static analysis of the 1.27b game library (path finder, quadtree,
  path following) and reading the path objects, the pathing grid and
  the quadtree from the memory of the running game (lists and states
  compared one to one with an independent model).
- Test maps on 1.27b under Wine, 2026-10-18: the flat map of SPEC-0018
  with walls written into `war3map.wpm` (byte 0xCA), units walking past
  them, positions logged every tick.

## Verification

All walls are rectangles of unpassable cells, given as half-open world
ranges `x0 <= x < x1, y0 <= y < y1` widened to whole cells (each cell
touching the range is unpassable). Units are created at the start
point facing 0 and get the `move` order at once; ticks count from the
order (first update at tick 4). Positions are world coordinates.

**Test PF1.** For each row `y0` = -6000, -3000, 0, 3000 a wall
`-2000 <= x < -1968`, `y0 - 400 <= y < y0 + 400`; a unit at `(-2500, y0)`
ordered to `(-1500, y0)`: footman, peasant, knight, abomination.

- Footman: high-level list (world) `(-2500,-6000)`, `(-2512,-6160)`,
  `(-2000,-6416)`, `(-1744,-6352)`, `(-1500,-6000)` (start first). The
  first target is the cell centre `(-2480,-6032)`; at the update of
  tick 22 the target becomes `(-2032,-6416)` by shortcutting. The unit
  stands still from tick 484 to 490 at `(-2009.15,-6414.25)` (end of
  the first local path), then goes `(-1904,-6416)`, `(-1872,-6384)`,
  `(-1500,-6000)` and rests at `(-1507.54,-6007.75)`, last moving at
  tick 989.
- Knight: stands at `(-1977.04,522.90)` from tick 436 to 448 (end of
  the first local path, then 1 update turning without motion by the
  `propWin` rule), rests at `(-1503.87,4.38)`, last moving at tick 851.
- Abomination: blocked at tick 478 at `(-2065.35,3467.98)`, walks the
  cell path round the wall corner and rests at `(-1507.72,3010.23)`,
  last moving at tick 1127.

**Test PF2.** For each `k = 0 .. 9`, row `y0 = 2000 k - 9000`, a wall
`-2000 <= x < -1968`, `y0 - 400 <= y < y0 + 400`, a unit at `(-2500,
y0)` ordered to `(-1500, y0 + 100)`. Units: footman copies with
collision 8, 16, 24, 32, 40, 48, 64, 0, then footman and knight.

| Unit | Events (ticks) | Rest point, last moving tick |
|---|---|---|
| collision 8 | end of first local path 502; blocked at 550 at `(-1968.48,-8561.35)`, throttled at 556 and 562, moves again from 569 | `(-1506.70,-8894.89)`, 995 |
| collision 16 | end of first local path 508 | `(-1509.09,-6892.18)`, 983 |
| collision 32 | end of first local path 556 | `(-1507.10,-2893.71)`, 1031 |
| collision 48 | end of first local path 556 | `(-1507.68,1107.82)`, 1031 |
| collision 64 | blocked 478; turn only at 502 (new target at 20.5 degrees, heading 94.3); end of local path 580 | `(-1507.75,3108.23)`, 1067 |
| footman | blocked at 478 at `(-2035.00,7439.00)`, new path north; target switched east at 502, turn only at 502 (`propWin`, SPEC-0018), end of local path 526 at `(-2009.08,7469.67)` | `(-1509.22,7108.35)`, 1007 |
| knight | end of first local path 424; blocked 460 at `(-1941.28,9459.56)` | `(-1505.94,9105.19)`, 791 |

Path lists read from the game for the collision 8 unit of PF2 (same
test run alone): at tick 546 its local path (cells, goal first) was
`(337.125,105.875) (336.5,106.5) (335.5,107.5) (334.5,108.5)
(333.5,108.5) (332.5,108.5) (331.5,109.5) (330.5,109.5) (329.5,110.5)
(328.5,111.5) (327.5,112.5) (326.5,113.5) (325.5,114.5) (324.5,115.5)
(323.5,116.5) (322.5,116.5) (321.1450,117.1653)`, searched at tick 508
from its position to the order point in 66 iterations, and its first
high-level list (blocks, goal first) `(168.5625,52.9375) (164.75,55.75)
(162.75,57.75) (162.75,58.75) (160.75,58.75) (152.75,56.75)
(152.9375,51.375)`.

An implementation following this spec and the movement arithmetic of
SPEC-0018 reproduced these trajectories within 0.1 world units at
every tick (collision 8, 40 and 0 run alone: largest differences 0.013,
0.030 and 0.016). With straight-line movement in ordinary floating
point instead, the differences stayed within 1.5 except for the
collision 40 unit, whose block at tick 604 depends on 0.05 world units
next to a cell boundary.
