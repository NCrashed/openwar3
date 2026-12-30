---
id: SPEC-0025
title: Group orders and formation (layout, holds, group speed)
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (static analysis of the binary, memory reads, replays with mouse clicks)"]
---

## Behaviour

A point order given to several selected units at once (replay action
with the group flag, SPEC-0024) does not send every unit to the order
point. The units are split into movement groups ("clusters"); each
cluster walks one path, and every member walks to its own place in a
formation around the cluster's waypoint. This spec gives the clusters,
the formation angle, the leader, the exact layout of the places, which
members wait so that the ranks form up in the right order, and the
common speed of the group.

Units in this spec: positions and lengths are in cells of 32 world
units, measured from the lower left corner of the world (SPEC-0018,
"Units of storage"). All arithmetic is that of SPEC-0004 and SPEC-0011
(`add`, `sub`, `mul`, `div`, `sqrt`, `sin`, `cos`); `i2f` is the
conversion of a small integer to float (exact). `angle(x, y)` is the
angle function of SPEC-0018 ("Angle of a vector"), with
`len = sqrt(add(mul(x, x), mul(y, y)))`.

### Clusters

The ordered units (at most 12 per walk request) are split into clusters:
two units are joined when their distance is at most a limit, and so on
transitively (a connected component).

- **Distance.** For units with hierarchical paths: the high-level path
  from one unit to the other, cost = the sum over its legs of
  `isqrt(4 * (dx^2 + dy^2))`, `dx`, `dy` in high-level squares of 64
  world units (so about cells of 32). A search that ends at its iteration
  limit means "not joined" (read, no case). For units without
  hierarchical paths: the integer part of the straight distance in cells
  (read, no case).
- **Granularity of that search.** When the two units differ in size
  class, the larger granularity (SPEC-0020) is used: a footman (class 1)
  towards a hero with collision 32 (class 2) is searched with granularity
  2 (read in `c-SEA-4` at 261.0, path found, and at 281.0 below, none). A search that finds no path means "not joined".
- **Limit.** 40, with at most 60 iterations. For the ready members of an
  AI captain's group order (below): 90, with at most 150 iterations.
- **Order of the tests.** The first unit of the request starts a cluster.
  The unit just added tests the remaining units in request order; a unit
  it adds makes its own tests before the earlier one goes on. The first
  remaining unit then starts the next cluster.
- **Records.** One walk helper per request, freed when the clusters are
  made. The clusters (and their paths) are made when the last unit of the
  request has its order parts, in the order they were found.

**Group order of an AI captain.** The members inside the captain's inner
range (SPEC-0027, the ready ones) go into one request, the others into a
second one; units of different requests are never compared. The first
request has the limit 90 and a cluster group (the shared speed limit);
the second has the limit 40 and, at 217.5 below, no cluster group. Two
group orders to the captain unit (162.431259 and 223.763718 in `c-SEA-4`)
also have the limit 40, but with a cluster group.

Example (`c-SEA-4`, 217.500000, Undead, seven members): ready 42894,
33702, 42460, 39552 with costs 8, 13, 2: one cluster. The others 43414,
42830, 43213: 43414-42830 51 (no), 43414-43213 5 (yes), 43213-42830 51
(no): two clusters, though the straight distances to 42830 are only about
35 and 31 cells. At 224.0 a Human pair is joined at cost 46 with the
limit 90. All requests of two or more units up to 235.0 are in
`c-SEA-4.walk-requests-pairs-0-235.tsv`; 217.5 is the only split.

A second split, the Orc group order of 275.197754: nobody is inside the
inner range, so there is one request (limit 40, no cluster group) with the
four members that get the order in full, 37960, 43593, 43590, 38455. Costs
from 37960: 133, 122, 128 (no); 43593-43590 11 and 43590-38455 5 (yes). So
37960 walks alone, and the three far ones have one cluster with one walk.
Members that keep their order are not in the request. In the next update,
275.207703, the cluster makes one high-level search from the place of 43590
to `T`, and each member makes its own searches to its own point of the first
segment, (6224, 7376) plus its offset. These searches make no records.
All three were alerted by the offer of the target, so the hold rule holds
none and they walk in that update. The walk stays for the next group order
(275.625549), which they get in short form.

A split by a missing path, the Human group order of 281.000000 to
(9036.332, -9230.886), one request of six ready members in the order
41603, 38799, 38346, 42456, 41519, 42608 (limit 90). Costs: 41603-38799
18, 38799-38346 6, 38346-42456 8, 42456-41519 14: one cluster. From each
of the five to the Blood Mage 42608 there is no path: she stands in the
gap of two blocks (x 333, 334) between two farms (blocks x 331..332 and
335..336, y 48..49), at block (334, 48), and granularity 2 needs block
(335, 48) as well. So she is the second cluster, alone. Each cluster has
its own walk and path (four records); the cluster group is one for both.
At 261.000000 she stood in the open and was joined at cost 18.

Each cluster gets the order point as its goal `T`.

**Order of handling.** In a tick, the members of a cluster are handled
one after the other in the cluster's order (the order of the units in
the order, member 0 first), and the clusters among themselves and
among single units newest order first (SPEC-0021, "Searches of many
units in the same tick"). In `c-RSM-2` the members' look-ahead checks
came in the order 0, 1, 2, 3 in every tick, member 0 being the first
created footman.

**Queued and immediate orders to a group.** Read in `c-RTW-3` (seven
footmen; one case each):
- a queued (Shift) point order to the group makes one queue entry per
  member at once, the member nearest the order point first: at
  26.196604 the seven entries were made in the order of the members'
  distances to (309.5, -581.0) world (the group's goal when the move
  started; the action's point itself was not read): 218, 295, 422,
  429, 493, 584, 619. The fourth entry was footman (933, 936)'s
  (distance 429), freed with the end of his move at 27.811333.
- an immediate order (`stop` at 27.921314) to the selection goes first
  to the units without an order (footman (933, 936), whose move had
  ended at 27.809410), then to the others in selection order (843,
  861, 879, 897, 915, 951 by creation).
- the stop also drops the walk a member kept from its queued group
  start: walk 1526/1527 (made at 27.656359) was freed at that
  member's update after the stop (27.929405).

### Formation angle and leader

- When the order is given, the formation angle is
  `A = angle(sub(Tx, Cx), sub(Ty, Cy))`, with `C` the mean position of
  the members (sum of the positions by `add`, in member order, times
  `div(1.0, i2f(n))`).
- At the cluster's first update the **leader** is chosen: the member
  whose position is nearest to `T` (squared distance; members with
  hierarchical paths are preferred). The cluster's path is searched from
  the leader's position to `T`, and the angle becomes
  `A = angle(sub(Wx, Lx), sub(Wy, Ly))`, with `L` the leader's position
  and `W` the cluster's current waypoint (on open ground the goal `T`).
  The layout below is computed with this angle.
- Exactly: `L` is fixed when the order is given. At the order the
  cluster stores the position (committed plus velocity times the
  elapsed time) of the member nearest to the goal as it is at that
  moment. A member whose current path carries the "hierarchical" mark
  is preferred: the nearest marked member is taken if there is one,
  else the nearest of all. Distances are squared, and a later member
  replaces the best only when strictly nearer. The angle at the first
  update is taken from that stored point to `W`.
- When the goal is a unit that moves between the order and the first
  update, the choice is made again with the new goal at the first
  update, but the angle still starts from the stored point. Example:
  c-SEA-4, Undead AImove on the captain at 162.431259. At the order
  the goal is the captain's place (8643.86, 5073.11) and the Crypt Lord
  (164.3 away) is nearest. AttackMoveKill then moves the captain's agent
  to (9008, 4752), and at 162.441238 ghoul 33702 is nearest (260.0).
  `A` = 5.3587 is taken from the Crypt Lord's stored place
  (659.0403, 541.0618) cells to `W` = (665.5, 532.5).
- In c-SEA-4 all member paths read carried the mark, so the preference
  did not decide anything there.

Example (test RSO, four footmen at x = -150, -50, 50, 150, y = 0, order
to (13.79, -464.70)): `C` = (0, 0) gives `A` = `0x4097BEDC` (-88.3
degrees); the leader is the footman at (50, 0) and `A` becomes
`0x40944ED2` (-94.5 degrees).

### Layout

Inputs for each member `i` (in the cluster's member order, which is the
order of the units in the order):

- `p_i`: its current position (SPEC-0018: committed position plus
  velocity times the elapsed time). For the first layout of a cluster,
  made at its first update, this is the position at the moment of the
  group order, not at that update: in replay `c-RTW-3` (tick 5497) the
  leader 918 was walking, and the layout used its position of the order
  (its commit of tick 5491). (Found by the implementer with the agents
  file of that replay; one case.)
- `r_i`: its collision radius in cells (read from memory: footman
  `0x3F780000` = 0.96875, knight and rifleman 1.0, peasant 0.5);
- `k_i`: its formation rank, the `formation` column of
  `Units\UnitData.slk` (0 for most melee units, 2 for most ranged units,
  4 for workers; values up to 15 possible).

With one member, its place is (0, 0). Otherwise:

1. **Projection.** With `s = sin(-A)`, `c = cos(-A)` (the sign bit of `A`
   flipped):
   `u_i = sub(mul(px_i, c), mul(py_i, s))` (forward along `A`) and
   `w_i = add(mul(px_i, s), mul(py_i, c))` (sideways, to the left).
2. **Ranks.** The members are grouped by rank; the ranks are taken in
   increasing order 0, 1, ..., 15, skipping empty ones. Let `R` be the
   number of non-empty ranks.
3. **Width of a rank** with `m` members: `rmax` = the largest `r_i` of
   the rank (start 0); `Dk = add(rmax, rmax)`;
   `big = 1` if `rmax >= 1.5`, else 0; the number of columns is
   `cols = min(m, table[m + 13 * big])`, with the table

   | `m` | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 |
   |---|---|---|---|---|---|---|---|---|---|---|---|---|
   | `R = 1`, small | 1 | 2 | 3 | 2 | 3 | 3 | 3 | 3 | 3 | 4 | 4 | 4 |
   | `R = 1`, big | 1 | 2 | 3 | 2 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 |
   | `R > 1`, small | 1 | 2 | 3 | 4 | 3 | 3 | 4 | 4 | 4 | 4 | 4 | 4 |
   | `R > 1`, big | 1 | 2 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 |

   With `kf = i2f(cols)` and `Sk = add(Dk, 2.0)`, the rank's width is
   `Wk = add(mul(Dk, kf), mul(Sk, sub(kf, 1.0)))`. `Wmax` is the largest
   `Wk` of all ranks (start 0).
4. **Places.** `depth` starts at 0. For each non-empty rank in order:
   - sort its members by `u` in decreasing order (front first). The
     sort decides ties, so it is given exactly: for `k` from the last
     position down to 1, scan positions `k - 1` down to 0 and remember a
     position whenever its value is strictly smaller than the smallest
     seen so far (starting with the value at `k`); swap the remembered
     position with `k`;
   - take them in that order in rows of `cols` members (the last row
     may be shorter). For a row of `q` members:
     - `q = 1`: the place is `(depth, mul(Wmax, 0.5))`;
     - `q > 1`: sort the row by `w` in increasing order (as above,
       but remembering a position whose value is strictly greater than
       the largest seen so far, so the largest moves to the end); with
       `g = div(sub(Wmax, Dk), i2f(q - 1))` and `b0 = mul(Dk, 0.5)`, the
       `j`-th member of the row (from 0) gets
       `(depth, add(b0, mul(g, i2f(j))))`;
     - after each row except the rank's last,
       `depth = sub(depth, add(Dk, 2.5))`;
   - after the rank, `depth = sub(depth, 5.5000005)` (`0x40B00001`, not
     exactly 5.5).
5. **Centre and turn.** `ma` and `mb` are the means of the first and
   second coordinates of all places (sums by `add` in member order,
   times `div(1.0, i2f(n))`). With `S = sin(A)`, `Co = cos(A)`,
   `da = sub(a_i, ma)`, `db = sub(b_i, mb)`, the member's offset is

       ox_i = sub(mul(da, Co), mul(db, S))
       oy_i = add(mul(da, S), mul(db, Co))

So the first rank stands in front (towards the goal), the later ranks
behind it, each 5.5 cells further back plus the rows inside a rank; the
places of a row are spread evenly over the width of the widest rank,
and a single member stands in the middle.

Example (c-SEA-4, the Undead attack group's whole-second order of
163.000 to (10847, 6049), 7 members, all rank 0, `r` = 1.0): the leader
is ghoul 33702 (nearest to the goal), at (667.1803, 538.4213) cells;
the first waypoint of the cluster's path from it is `W` = (690.5,
542.5), so `A` = 0.1732 (`S` = 0.17229528, `Co` = 0.98504519). `Dk` =
2, `cols` = 3, `Wmax` = 14, rows at depth 0, -4.5, -9. Sorted by `u`
the rows are (33702, 43414, Crypt Lord), (43329, 42830, 42894),
(42460); sorted by `w` inside a row the places are 43414 (0, 1), 33702
(0, 7), Crypt Lord (0, 13), 42894 (-4.5, 1), 42830 (-4.5, 7), 43329
(-4.5, 13), 42460 (-9, 7). The means are (-3.2142859, 7.0), and the
offsets in cells are 42830 (-1.2665, -0.2215), 43414 (4.2000,
-5.3565), 43329 (-2.3003, 5.6887), 42894 (-0.2327, -6.1318), Crypt
Lord (2.1324, 6.4641), 33702 (3.1662, 0.5538), 42460 (-5.6992,
-0.9969); the game's values agree to 0.001. Each member walks to `W`
plus its offset.

### Where the members walk

Each member walks to the cluster's current waypoint plus its offset (see
"Following the cluster's path"): on open ground
`(add(Tx, ox_i), add(Ty, oy_i))`. (Checked to about 0.01
in world units; the exact order of the operation was not read.) A member
stops when it is within its arrival radius of that point (SPEC-0018),
so a group comes to rest roughly in the formation's shape around the
order point.

**A place that is not free or far by path.** For a cluster of two or
more, the place is checked by a high-level search from `W` with a limit
of 30 iterations. Cost at most 20: the place is kept. Cost above 20: `W`
is used. No path: the centre of the closest block reached is used. `c-SEA-4`
281.027710, `W` = (666.385, 95.535) cells: 38799 has (671.080, 99.958),
in a farm, and gets (669, 99), the centre of block (334, 49); 38346 has
(664.743, 96.209), in the other farm, and gets (667, 97), block (333, 48).
At 263.025482 38346 has (663.611, 96.500), in a farm, and gets (663, 95).

**When a member searches again.** A member's place is recomputed at
every cluster update, but the member does not search a new path each
time. It keeps the place of its last search, and at each of its member
steps it compares the new place with that one in squares of 2 x 2
cells (64 x 64): both points in cell coordinates, each coordinate
truncated to an integer and halved by an arithmetic shift right by 1.
If both squares are equal, nothing changes: the member keeps its path
and its old place (the next comparison is again against the place of
the last search, so small moves add up until one crosses a square
border). If they differ, the member takes the new place and searches
to it (the throttle of SPEC-0020 then applies as usual). A member that
has no place yet (just joined) always searches. Read in `c-RTW-3`,
all member steps of 5521, 5527, 5533, 5539 and 5545 (35): each search
came exactly where the squares differed. For example at 5539 member
936 went from (398.2733, 370.1612) to (398.6408, 369.2842) cells, y
square 185 -> 184, and searched; 864 went from (387.4362, 365.6202) to
(387.8037, 364.7432), squares (193, 182) both times, and kept its path.

The place that is compared is the member's own one: the waypoint of its
group's new high-level path that it walks to, not the group's final
goal. `c-SEA-4` at 209.149109 (every attempt of the Undead player:
`c-SEA-4.undead-search-attempts-209.02-209.54.tsv`): three ghouls'
groups renew to (8499.445, 6422.891), each with a high-level search.
- 33702: old place (8502.633, 6310.930), new place the waypoint (8496,
  6320), square (324, 290) both times. It does not search, although it
  has no throttle stamp, keeps its path of 208.939545, and its old place
  stays the one compared.
- 42460: the new place is the goal itself, square (324, 290) -> (324,
  292), last search 7 cycles old. Refused at 209.149109, 209.179047 and
  209.208984, walking on its old path; it searches at 209.238922, 10
  cycles after.
- 43414: (8560, 6192) -> (8496, 6320), last search 8 cycles old. It
  searches at 209.208984, 10 cycles after.

The test has a second part, seen in the last two cases above: when
the squares differ, the member searches only if two per-path times are
both at least 10 cluster update cycles old; otherwise it keeps its path
and its old place. The two times are the path's search-throttle stamps:
the local one of SPEC-0020 step 4 and one of the same kind kept for
the high-level search (0 when not set). Both were 0 in all the
`c-RTW-3` steps. The high-level time fits one later case (`c-SEA-4` Blood Mage
42608, SPEC-0019 "Waypoints of the chase path"): a high-level search at
201.500015 that ran to a point it could not reach, a local search
without a new high-level one at 201.619766, both again at 201.919144. A change of the cluster's goal serial
(a new goal for the cluster) makes the member search whatever the
squares are.

**Order of these searches.** The searches of the member steps are made
in the cluster's update, in the cluster's member order, before any
member's own update of that tick. So they take the player's search
budget (SPEC-0020) in member order, not in the order of the units'
own updates. Read in `c-SEA-4` at 169.341888, the update after the
Undead attack cluster went on to its next waypoint (all seven places
changed; `c-SEA-4.undead-searches-169.34.tsv`): 42830 (701 pops, limit
700), 43414 (65), 43329 (701), total 1467; then 42894, 33702 and 42460
found the budget of 1100 used up and got no search (they stand and
try again at the next updates: 42460 again without a search at
169.371826, with one at 169.401764); 43213 was refused by the
per-path throttle test. The searches after a block, at the end of a path or after a refused
search are made in the same place and order: in 22 recorded windows of
`c-SEA-4` all 728 path searches, 151 blocks, 158 waits and 119 patience
draws came inside the visits of the walks, in member order. (An earlier
version put these searches into "own updates" of the units in another
order. That second pass over the units comes after all walks and makes
no search, wait, block or draw.)

**All members decide first, then all move.** At a walk's visit every
member, in member order, makes its arrival test, search, look-ahead
check, wait or block. Only then do all members, in the same order, get
their new positions and velocities. So a member that decided to stop is
still met with the velocity and cells of its last update by the members
after it. (That a member which has just begun to wait is already skipped
as a waiting unit by the later ones, SPEC-0021 "Blocked by a unit",
follows from the rules; no such case was read.) Walks follow each other completely: a newer walk
has moved before an older one decides. Examples in `c-SEA-4`:
- 296.567627: archer 39111 (member 4 of 7) searches through the cells of
  42659 (member 5), which is blocked later in that visit;
- 129.325104: members 42667, Blood Mage 42608, footman 41519, in this
  order. The mage begins to wait for the footman; the footman, tested
  after it, does not have the mage in its cells and walks on. It meets
  the mage at 129.384979, standing: blocked, draw.

**Walks and members at a new order.** The member order of a walk is the
order of the units in the request; a computer's captain gives them in the
order of its member list. A unit that gets the order leaves its old walk
and is in a new one, whatever it did before (walking, standing, waiting,
turning); no place is kept from the old walk. New walks go to the front,
the last made first. The old walk stays at its place until its next
visit, takes no step there and ends. A member that is left out because
its order is unchanged stays in its walk, and that walk keeps its place:
at 308.000000 only 40021 and the captain's agent got new walks, and the
seven others were handled after both. Vector
`c-SEA-4.night-elf-update-order-295.57-310.00.tsv`.

### Members that wait for their rank to pass

At every update of a cluster with more than one member, before the
members move, each member's "hold" mark is cleared and then set again
by the following rule (when the rule is not suspended, see below). A
held member does not walk at this update (speed 0); it still turns
towards its target. It does not follow its path at this update either:
it makes no search (SPEC-0020), no look-ahead check, and neither waits
nor counts patience (SPEC-0021 and "Blocked units: the patience
counter" below); its path is kept for the update at which it is no
longer held.

1. For every member `i`, with its current position `p_i` (committed
   position plus velocity times the elapsed time, SPEC-0018) and
   `s = sin(-A)`, `c = cos(-A)`:
   `u_i = sub(mul(px_i, c), mul(py_i, s))` (as in the layout),
   `e_i = add(r_i, 1.0)`, `lo_i = sub(u_i, e_i)`, `hi_i = add(u_i, e_i)`.
2. Sort the members by `lo` in decreasing order (the selection sort of
   the layout, step 4).
3. Go through the sorted list from the last entry (smallest `lo`, the
   rearmost) to the first, keeping `low` = the smallest rank seen so far
   (start 16). Members that have reached their place are skipped. For
   the member at position `k` with rank `b`:
   - if `b > low`: it is held (a unit of a rear rank stands ahead of a
     unit of a front rank that is behind it);
   - otherwise (`b <= low`, and `low` becomes `b`): look at the entries
     `k - 1, k - 2, ...` towards the front while `lo` of that entry is
     strictly below `hi_k`; if one of them has not reached its place and
     has a smaller rank than `b`, the member is held.

The rule is suspended (no member is held) while a countdown of the
cluster runs: when, at an update with the countdown at 0, some member
is in a state that excludes it, the countdown is set to 66 updates
instead. The states read so far:

- its place was replaced (next paragraph);
- its current local path does not end exactly at its goal;
- its current high-level path does not end exactly at its goal;
- it is alerted (below);
- two more marks whose meaning was not read or only in part (open
  question 2).

The countdown belongs to the cluster. A new group order makes a new
cluster with its own countdown at 0; nothing is taken over from the
clusters the members were in.

**Alerted.** A unit is alerted for 3.0 s from each of these events:

- it is told of an enemy, whether it takes it as a target or not (a hit,
  a call for help, a target offered by its captain, an enemy that can be
  attacked again, SPEC-0019);
- its own acquisition check finds an enemy (rule read);
- it starts a swing.

An event less than 0.5 s after the last start of the 3.0 s changes
nothing (restarts seen from 0.500 s on, none up to 0.49 s); a later one
starts them again. A new order does not end the state. It belongs to the
unit, so it is there at the first update of a new group, and the rule is
then suspended from that first update on. `c-SEA-4`, Orc attack group
(43593, 43590, 38455):

- 268.487335: the cluster of the old order has 24 updates left.
- 268.5: the captain gives 851983 and tells each member of 39552, then of
  43414 and others. No member takes one; all three are alerted.
- 268.517181, first update of the new cluster: countdown 0, the test finds
  the alerted members, sets 66 and holds nobody. 65 at 268.547028, one
  less per update. All three search at once and walk after their turn.
- 269.5 and 270.0: told again, the 3.0 s start again. The state ends at
  273.004059.

The Undead groups of 253.397095 and 254.449905 were alerted in the same
way at their first update. The groups of 134.0, 254.0 and 256.27 were
not, and there the rule ran.
Vector: `game-data/1.27b/replays/c-SEA-4.orc-group-hold-268.45-269.00.tsv`.

The test is made before the members' steps of the update, on what the
earlier updates left. A new group order makes new member entries with no
marks and new paths. So the first update of a group without an alerted
member runs the rule by the places alone; a place replaced or a partial path
found in that update counts from the second update on. A member that
only searches (134.000381 below) does not suspend the rule.

Another such state: a member whose place `W` plus offset was replaced
at an earlier step by the short check of that place.

**The short check of a place.** When a member's place is computed anew
and its offset is not zero, a high-level search (SPEC-0020) goes from
`W` to `W` plus offset, with a limit of 30:

- The place is found, or the straight way to it is free: the length of
  the way is the sum of `isqrt((2 du)^2 + (2 dv)^2)` over its steps, in
  blocks (for the free straight way one step, from the block of `W` to
  the block of the place). Up to 20 the place stays; above 20 it becomes
  `W`.
- The place is not found: it becomes the centre of the search's closest
  node, `(u + 0.5, v + 0.5)` blocks. If the closest node is still the
  start, it becomes `W`.

The replaced place is the member's place in everything that follows: its
searches, its arrival test, the direction it turns to while it stands
blocked. Cases read in `c-SEA-4` (world units):

| update | member | `W` | `W` + offset | place |
|---|---|---|---|---|
| 292.215057 | 43213 | (8400, 6224) | (8488.63, 6293.29) | (8480, 6240) |
| 295.637421 | 38423 | (7632, 7888) | (7756.07, 8173.16) | (7904, 8096) |
| 295.637421 | 43647 | (7632, 7888) | (7580.12, 8177.30) | `W` |
| 295.637421 | 37960 | (7632, 7888) | (7575.61, 7985.35) | `W` |
| 298.995117 | 38423 | (7120, 8272) | (7386.67, 8431.99) | (7328, 8480) |

For the two that became `W`, which of the two reasons applied was not
read. The mark is
cleared each time the member's place is computed anew (first update of
the order, change of the waypoint) and may be set again right there; it
does not pass to the next group order. Read in
`c-SEA-4`, Human attack group (footman 43219 rank 0, r 0.96875; Blood
Mage 42608 rank 2, r 1.0): the mage is held at 161.243729 (axis gap to
the footman ahead 3.9587 < 0.96875 + 1 + 1.0 + 1 = 3.96875; 3.9933 at
the update before) and, with the new angle, at 161.273666 (gap 3.7651),
where it only turns to its new place (heading 2.7856). At 161.273666
member 42667's place is replaced, so at 161.303604 the rule is
suspended and the mage searches and walks. Vector:
`game-data/1.27b/replays/c-SEA-4.human-hold-161.18-161.30.tsv`.

The group order of 134.0 (footmen 41519, 42667; the same mage; angle
1.882890) shows the whole cycle:

- 134.000381, first update: the rule runs. The mage is not held, since
  the nearest footman, 42667, is 4.0645 cells ahead of it along the
  angle (it would be held below 3.96875) and 41519 4.7933.
  In its step the mage's place, `W` + (1.1259, -3.4895), is replaced by
  `W` itself, (8656, -9392), and it searches to that point.
- 134.030319: this mark sets the countdown to 66 (65 at 134.060257). The
  gap to 42667 is 3.8364 at 134.060257; without the countdown the mage
  would be held there.
- 136.011200: the countdown is at 0 and the group has a new waypoint
  (angle 3.439338), so the marks are clear: the rule runs and holds the
  mage (42667 is 0.3341 behind it, 41519 only 0.9813 ahead).

Vector: `game-data/1.27b/replays/c-SEA-4.human-hold-rule-134.00-136.11.tsv`.

One such state, read in `c-SEA-2`: a member whose current local path
does not end at its goal (its search ended at the closest node,
SPEC-0020) excludes it. The captain's group of 119.0 (footman 11951
rank 0, Blood Mage 2443 rank 2, angle 1.0189, places 2.75 cells either
side of the order point):

- 119.002808, first cluster update: no member has a path yet. The hold
  rule runs and holds the mage, which stands and turns. The footman
  searches; its local path ends one cell short of its place.
- 119.032791: the footman's partial path suspends the rule and the
  countdown is set to 66 (65 at the next update, then one less per
  update). The mage is not held. It searches a path that reaches its
  place, turns, and walks from 119.122742.
- So the mage walks although it stands ahead of the front rank. It
  meets the footman's footprint at 119.332626: blocked, with a patience
  draw.

Vector: `game-data/1.27b/replays/sea2-blm2443-119.tsv`.

A local path that ends early because it touches the unit it walks to
(the captain's agent, SPEC-0027 "The group order on the captain unit")
is such a path too. `c-SEA-4`, Orc attack group, order of 256.265320
(angle 0.257235, waypoint (4304, 5744); headhunter 43593 of the rear
rank stands ahead of the whole front rank):

- 256.275269, first update: the rule runs, 43593 is held and turns the
  rest of its angle. The front members search. The path of grunt 38455
  to its place (4346.55, 5755.19) ends at (4240, 5712), in front of the
  agent at (4304, 5744).
- 256.305115: the test finds that path, no member is held, the countdown
  is 66. 43593 searches at this update.
- 258.289886: the countdown is at 0, the test finds an unfinished path
  again (the one of 43593 itself) and sets 66 once more. So the rule
  held one member for one update in all of 256.27 .. 260.0.

Vectors: `game-data/1.27b/replays/c-SEA-4.orc-group-every-update-256.24-260.00.tsv`,
`c-SEA-4.orc-group-searches-256.24-260.00.tsv`.

In test RSP (peasant rank 4, rifleman 2, knight 0, footman 0 side by
side, order to the south) the knight and footman walked at once, the
rifleman was held for 18 updates and the peasant for 34, until the
front ranks had passed them.

### Members in each other's searches

At every update of a cluster with more than one member, while its
members take their steps, each member that is neither held nor already
walking is marked; the marks are removed after the step. A member counts
as walking from the end of its first step with a speed above 0.01; all
members count as walking once the cluster has gone on to a later
waypoint, and after 65 cluster updates on its first path. Local searches and seeing a point (SPEC-0021) ignore
marked units, as they ignore moving units; the look-ahead check sees
them. Held members are not marked and are standing obstacles for the
others.

An attack on a unit given to a group (the captain's re-order of
SPEC-0027) does not make one cluster for the group: each member gets
its own walk with a cluster of one member, so there are no marks.
Read in `c-SEA-4` at 170.000519, the first update after the attack
on creep 35748: seven new clusters of one member each (update count
0); the cluster of the 163.0 order is no longer updated. The clusters
update newest first, so the members search in the reverse of the
group order: 42460, 33702, 43213, 42894, 43329, 43414, 42830, each in
its own cluster's update and before all the members' own updates.
At 42460's search all seven had velocity 0 (stopped by the order)
and no mark or moving flag, so the six others were standing obstacles
(vector `c-SEA-4.ghoul42460-search-170.0005.tsv`). A member whose
cluster has already updated in this tick and set a velocity above 0
is passed by the searches that follow in the same tick, as a moving
unit; a member left at velocity 0 is a standing obstacle. Read at the
last of these searches, 42830's (vector
`c-SEA-4.ghoul42830-search-170.0005.tsv`): its path crosses the
cells of 43329 (velocity (6.629, 5.220) cells/s from its cluster's
update) and goes round those of the Crypt Lord, which had found its
path but was left at velocity 0 to turn in place first (its path's
first leg about 1.4 rad from its heading; 0.5 rad per update, moving
from 170.030457).

In `c-RSP-1` at the first cluster update the knight (50, 0) and the
footman (150, 0) were marked, the rifleman (-50, 0) and the peasant
(-150, 0) were held. So the footman's search could meet nobody, while
the rifleman's footprint stood next to the knight (this explains the
clean and the not clean search seen by the implementation; the searches
themselves were not read from memory). The footprint of a standing unit
in a search is the footprint of its size class at the cell of its
position (SPEC-0021, "Occupied cells"): the rifleman (collision 32,
class 2) occupies 3 x 3 cells around the cell of (-50, 0), that is
x from -96 to 0 and y from -32 to 64 in world units; the knight would
occupy x 0 to 96 (same y).

### Group speed

Each member computes its own speed for the update as a single unit
would (SPEC-0018). The cluster then limits it:

- If no member is held, no member has reached its place and no member is
  alerted ("Alerted" above), the group speed is the smallest speed limit
  (`spd`) of the members; otherwise there is no group speed. (A shared limit over the clusters of one
  captain order also exists; in the one split order read, `c-SEA-4`
  217.5, it had no effect, all members having speed 270.)
  "Reached its place" includes the arrival tests of this same update
  (SPEC-0019, "Arrival at the member's place", made on the position
  after this update's step). All members of the cluster are tested
  before any member's velocity of the update is set. So a member that
  arrives at this update lifts the group speed for the others at the
  same update, whatever the member order. Read in the game, `c-SEA-4`
  (`c-SEA-4.human-cluster-arrival-119.27-136.01.tsv`): footman 41519
  arrived at the test of 119.332626 (squared distance 0.0863; 0.2989
  at 119.302643), tested after the Blood Mage in that tick, and the
  Blood Mage walked at 270 at 119.302643 and at its own 300 from
  119.332626. Footman 41519 arrived at 135.981262 (0.1516), tested
  before the Blood Mage, and the Blood Mage walked at 300 from
  135.981262. The cluster went on to its next waypoint after that
  update; the new angle and the cleared marks are in place at the
  cluster step of 136.011200.
- One alerted member is enough to lift the limit for all. `c-SEA-4`, Orc
  attack group, order of 295.622498 (hero 43647 and image 37960 have 300,
  headhunters and grunts 270): all six are alerted, nobody is held or at
  its place, and the two walk at 300. The alerted state of five members
  ends at 298.263885, that of grunt 38455 at 298.622040; the two still
  get 300 at 298.607117 and 270 from 298.636963 on. The same group
  between 241.5 and 259 had no alerted member, and 43647 walked at 270
  except while a member was held or at its place.
  Vector: `c-SEA-4.orc-attack-cluster-295.637-296.03.tsv`.
- Each member's speed is `s = min(own speed, group speed)`, and its
  velocity is set from `s` as in SPEC-0018, step 5:
  `w = (mul(s, cos H), mul(s, sin H))`. The limit of step 5 still uses
  the unit's own `spd`, not the group speed, so with a group speed of
  190 the velocity's length is 190 only up to the error of `cos` and
  `sin` (between about 189.9999 and 190.004; in test RSP all 40
  velocities checked were exactly `w` with `s = 190/32` cells per
  second and no further limit).

So while ranks form up, the moving members walk at their own speeds;
once every member walks, all walk at the speed of the slowest; when the
first member reaches its place, the others go on at their own speeds.
In RSP all four walked at 190 (the peasant's speed) from update 35 on;
in RSO the last footman sped up to 270 after the others had stopped.

A further rule lowers a member that is faster than the leader to 0.95
times the leader's speed when it is close to its goal. Seen in the game
for members walking to their captain unit (SPEC-0027), with the captain's
agent as the leader: the member walks at 0.95 times the agent's speed
at an update at which the agent walks (its velocity after its own step of
that update is not 0) and the member's next place is within its reach
plus 4 cells (155 + 128 = 283 for a ghoul) of its goal; else at its own
speed. `c-SEA-4` 201.47 .. 202.55, agent at 220.11, ghouls 42460, 33702 and
42894 at 270: all 59 walking updates fit (30 at 209.1; 17 at 270 farther
away; 12 at 270 while the agent stood, 6 of them near the goal). Vector
`c-SEA-4.undead-ghouls-every-update-201.41-202.55.tsv`.

The goal of this rule is the cluster's current waypoint `W`, without the
member's offset. The two differ in `c-SEA-4` at 223.848541: Human group of
four, order on the captain unit, `W` = (8112, -9328), footman 41519 with
reach 0.49 cells and its own place (8148.88, -9352.00), agent at 217.17.
The limit is 4.49 cells = 143.68:

| Update | Tested place | To `W` | To its own place | Speed |
|---|---|---|---|---|
| 223.848541 | (7993.920, -9237.101) | 149.0 | 192.9 | 270 |
| 223.878479 | (7999.047, -9243.349) | 141.2 | 185.1 | 206.315 = 0.95 * 217.174 |

At 223.908417 the agent itself is 145.8 away and the member is still
slowed, so the agent's live place is not the goal either. Vector
`c-SEA-4.human-group-every-update-223.72-224.12.tsv`.

### Blocked units: the patience counter (script generator)

This rule belongs to path following in general (SPEC-0020, SPEC-0021),
for single units as well as group members; it is given here because it
draws the script generator.

Every unit following a path has a patience counter `P`, 0 while it has
path to walk. The counter is used at every update at which the unit's
look-ahead check (SPEC-0020) is blocked and no unit makes it wait by
the rules of SPEC-0021 ("Blocked by a unit"), whatever closes the
cells: units, buildings, trees, markers, or the static pathing map
(cells without the walkable bit) alone. There is no separate test
against the static pathing. Read in the game, `c-SEA-4` footman 42667
(Human attack group, 4 members) at 163.733551 at (7099.80, -8929.59):
its look-ahead met cell (603, 103), whose static flags are 0xDB (not
walkable; no occupancy entry in it), and no other cell; no unit to wait
for; `P` was set to 7 + one bit of the script generator, as below. A
single block of a unit alone near its goal (`P = 2`, no draw) looks
exactly like "stand and search again": only a second consecutive block
at the end of the path (case 2) or the draw shows the counter. At such an update:

1. if `P = 0`, it is set:
   - `P = 2` if the squared distance in cells from the unit's position
     to the end of its high-level path (the goal of its high-level
     search, or the closest node when that search failed) is at most
     144 (12 cells, 384 world units) **and** the unit's cluster has at
     most one member. `c-RYP-1`: peasant 3 at 1435, high-level search
     to an enclosed tree failed at the closest node (365, 387) cells,
     squared distance 188.31: 7 or 8, although the tree's point was
     6.7 cells away; peasant 4 at 1225, path ending at its tree's point,
     20.13: 2 (both clusters of one, read in the game). `c-SEA-4`:
     Crypt Lord 43213 at 192.588547, stopped by a static object 3.7
     cells from its goal, and peon 33480 at 192.648422, at the end of a
     partial local path 6.2 cells from its goal: 2 for both, no draw
     (clusters of one, read in the game);
   - otherwise `P = 7 + ((r >> 22) AND 1)` (7 or 8), with `r` one output
     of the **script generator** (SPEC-0007). (The game takes the
     integer part of `(x - 1) * 2` with `x = (r AND 0x7FFFFF) OR
     0x3F800000` as a float in `[1, 2)`, which is exact.)
2. if `P = 1`: the unit gives up on the path: it gets the "within
   reach" mark of the touch case below (it stands, turns towards its
   place, and arrives as soon as it is turned); `P` is not lowered.
   Replay `c-RYP-1`, peasant 4 at its tree: blocked at the end of its
   path in 1225 without touching the tree (`P` 2 -> 1), at 1231 a
   local search to the tree's point that ended at once (the path was
   its own position), blocked again with `P = 1`: marked; turned at
   1231 and 1237, arrived at 1243 (read in the game);
3. otherwise `P = P - 1`.

Except in case 2, the unit then stands still at this update and drops
its local path. At its next update it searches a new local path to the
same segment goal (SPEC-0020, step 2, with the throttle and the shared
budget of SPEC-0020 and SPEC-0021). That search sees the units that
stand in the way (SPEC-0021, "What each check sees"), so it usually
leads round them, and the look-ahead check is then made along the new
path.

**When `P` is cleared.** `P` is set to 0 at every update at which the
unit still has path to walk (it is not within 0.49 cells of the last
point of its local path, below), before its look-ahead check is made,
whatever that check then finds. So a block by the look-ahead always
finds `P = 0` and sets it anew, with a new draw in the 7 or 8 case: also
at the very next update, after a new search whose path is closed at
once, and after a wait of 5 updates. `P` counts on (cases 2 and 3) only
over blocks at the end of the local path, with no such update between
them. Read in the game, 22 windows of `c-SEA-4`: `P` was 0 at all 15432
look-ahead checks read; 120 of them ended in a block, 110 set `P` and
the other 10 were the touch case below. Example, `c-SEA-4` archer 42659
at (8500.49, -6413.99): blocked by the standing archer 39111 at
296.567627 (`P` = 8, draw); new path at 296.597473, 39111 now walking in
the same cells, so a wait of 5 updates; at 296.746704 39111 stands
again: blocked, `P` = 8 with a second draw. Archer 39111 draws in the
same way at 296.537781, 296.806396 and 297.015320, with waits for 40844
between them. Vector `c-SEA-4.night-elf-path-checks-296.50-297.93.tsv`.
(An earlier version cleared `P` only when the look-ahead was free.)

The same counter, with the same steps 1 to 3, is used when the unit
comes within 0.49 cells of the last point of its local path (one that
does not end at an intermediate waypoint, SPEC-0020 step 3: complete or
partial) while it has not arrived
(SPEC-0019, "Arrival at the member's place", tested against the place
as it is now). This happens to a member that kept its old path because
its new place lies in the same 2 x 2 square ("When a member searches
again"): it walks to its old place and is then counted as blocked
there. Replay `c-RTW-3`, member 900: at 5539 its place moved from
(394.5697, 363.7980) to (394.9372, 362.9210) cells (same square, old
path kept, its last point the old place); at 5545 it was at (394.3108,
363.7770), 0.2597 from the old place and 1.0607 from the new one: not
arrived, end of path reached, so blocked: `P` set (7 or 8, script
generator; the cluster has more than one member) and lowered by one in
the same update, local path dropped, standing. At 5551 and 5557 it was
blocked again in the same way (`P` 6 -> 5 -> 4), the last search
leading to its old place again.

Before the counter is used (both for units in the way and for the end
of the path), the game tests whether the unit touches its order's
target (the unit's cell against the target's footprint, with a margin
that depends on the pathing class; read in part). If it does, the
counter is not touched: the unit stands at this update, turns towards
its place by its turn rate (SPEC-0018), and from now on counts as
within reach in the arrival test (SPEC-0019, "Arrival at the member's
place") until it arrives; that mark is cleared at the arrival. Replay
`c-RYP-1`, peasant 5 walking to its tree at (360, 390) cells along row
393.5, local path ending at (357.5, 393.5): at 1297 its step took it to
(357.1828, 393.4994), 0.317 from that end and 4.4925 from the tree's
point (reach 4.125, not arrived): blocked, touching, so marked; speed
0, heading 6.2779 -> 5.6779 (0.6 towards the direction 5.3902 of the
tree's point). At 1303 within reach by the mark, angle -0.2877: stood
and turned the rest, heading 5.3902. At 1309 angle 0: arrived (speed 0,
path dropped, mark cleared). At 1315, 4.4925 > 4.125 and no mark: a
new search to the tree's point, local path to (358.5, 393.5).

The 0.49-cell test is made on the position after the step of the same
update: the step that brings the unit there is the last one, the unit
stands at that update, and what follows (entering a mine, the next
search) comes at its next update. `c-SEA-1` peon 11089/11093 walking to
gold mine 699/699: at 23.757013321 its step ended at
(9157.207031, 9061.164062), 0.4779 cells from its path's last point
(9168, 9072); it stood, went into the mine at 23.787008286, and the two
kept records of its harvest order were freed in the next tick
(`c-SEA-1.peon11089-mine-trip-report.md`).

A critter's wander move to an unreachable point ends this way too.
`c-SEA-1` sea turtle 9516 (a cluster of one), moving to a point in
unwalkable cells: its local path (limit 32) ended at (622.5, 419.5)
cells. At 21.597376 its step left it 0.4050 cells from that end:
blocked, squared distance to the goal 50.18, so `P = 2`, lowered to 1,
local path dropped. At 21.627371 the new search ended where it stood:
blocked with `P = 1`, marked; heading 5.5224 -> 5.0224, at 21.657366
4.8093 (turned), at 21.687361 arrived (order 0). The same sequence
ended its moves at 15.598 (c-SEA-1; the heading already pointed at the
goal at the mark, so it arrived at the next update) and at 9.209
(c-SCC-1). At every such arrival (by the mark) the critter takes three
objects and then draws the script generator once; the three are freed in the next
tick after the first of the move's remaining objects and before the
others (`c-SEA-1.wander-ends-report.md`). A wander move that ends by
an ordinary arrival at its point (within 0.49 cells of the last point
of a complete path, tested after the step) draws the script generator
once and takes nothing; its remaining objects are freed in the next
tick. `c-SEA-1` critter 9468: arrivals at 19.527723312 and at
28.256258011 (0.4031 cells after the step; 0.4969 after the step of the
update before, so no arrival there).

A partial path ends the same way. `c-RXD-1` creep 9 walking home to
(387.125, 402.75): its local path of 4561 had failed at the iteration
limit and ended at its closest cell (388.5, 402.5). At 5713 its position
after the step was 0.72 from that point; at 5719 0.4666 (arrival test:
1.862 from home, not arrived): blocked, not touching a target, so `P`
set (by the rule 2: one unit, near its goal; the value was not read)
and lowered in the same update, path
dropped, standing; at 5725 a new local search from (388.9479, 402.3693)
to home, 2 points.

Measured (`c-RSM-2.w3g`): member 1 is blocked at the update with clock
5.609832 by member 2, which stands waiting for its 5 updates; `P`
becomes 7 and member 1 stands. At the next update (5.639830) it makes a
local search, its look-ahead is free, `P` is cleared and it walks on
the new path round member 2 (velocity (-2.194, -8.147) cells/s), while
member 2 still waits. The same happens again at 5.729823 and 5.759821.

A unit far from its goal, or any member of a group, draws the script
generator every time it starts to wait this way. This is why `E` of
SPEC-0024 changes while a group walks although the script draws
nothing. Measured (RSO): a footman of the group blocked by another
member at (-8.51, -148.20), 403 from its place (101.99, -542.80), got
`P` = 8, stood one update, and the counter was cleared at the next
update when its way was free.

A member that stays blocked by units while it stands draws again at
each such update: the counter is set afresh from the generator rather
than lowered. Replay `c-RTW-3` (read in the game, every change of the
script generator from 27.25 to 27.75 s): one member, its place
(393.7123, 365.8444) cells, drew at 27.299431 while walking (entry
speed value 8.4375), then stood at (392.5837, 363.5888) (speed value 0)
and drew again at 27.329430 and 27.359428. The fourth draw of that
window (27.719414) was the same unit with a new place. The draws came
from inside the per-member test of its walk (the arrival test of
SPEC-0019), at the start of its updates.

### Following the cluster's path

The cluster has a current waypoint `W`: a segment goal of the cluster's
own path, which is searched from the leader's position. The segment
goals are chosen exactly as for a single unit (SPEC-0020, "Segment
goal": the first high-level waypoint at which the summed leg lengths
reach 10.0 blocks, or the goal; the same code is used). On open ground
`W` is the goal; in RSQ the first segment goal was (-464, -336). Each
member's place is `W` plus its offset, and a member that is at its place
(within its arrival radius) is marked "arrived".

When `W` moves on, the leg sum starts at the current `W` (the old
waypoint) and runs along the cluster's path. It does not start at the
member's position. Each member's own local search has a goal of its
own: the segment goal of its high-level path (limit 400) to its place,
with the sum taken from its position. The two can differ.
A blocked or throttled member that stands turns towards its place (the
replaced one, if the short check replaced it), not towards the goal of
its local search (SPEC-0020, step 3). `c-SEA-4` 292.548340: Crypt Lord
43213, blocked at (8614.457, 5124.758), turns from 2.0498 to 1.6908, the
direction of its place (8480, 6240); `W` = (8400, 6224) would give
1.7635.

`c-SEA-4` peon 43261 (a cluster of one, harvest order; arrival radius
= its harvest reach 4.125 cells), read in the game, in cells:
- `W` = (647.5, 649.5) from 173.148972. At 176.127777 the peon is
  4.1027 from it: arrived.
- At the cluster step of 176.182663, `W` becomes (639.5, 669.5). From
  (647.5, 649.5) the legs to (647.5, 653.5), (647.5, 657.5),
  (639.5, 665.5) and (639.5, 669.5) sum to 2.0, 4.0, 9.6569 and
  11.6569 blocks.
- The member's high-level search of 176.152725 goes from (648.5629,
  645.5374) to (639.5, 669.5) through the same points. Its local search
  goes to (639.5, 665.5): 11.7082 blocks summed from its position.
- The cluster's own path points were not read; they are taken to be
  the member's from (647.5, 649.5) on, which gives the observed `W`.

At every cluster update, unless the cluster is at its last waypoint:

- `near` = the members that have not arrived and whose squared distance
  from their place is below 256 (16 cells; 16, that is 4 cells, for
  clusters with a flag that is set for the AI captain's group walk:
  seen in c-SEA-4, Human attack group of 157.77, where 43219 at 4.04
  cells kept the cluster waiting at the update of 161.213791 and at 3.79
  let it go on at the update of 161.243729; the members use `W'` from
  161.273666. Also the Undead attack group,
  `c-SEA-4.undead-cluster-169.16-169.97.tsv`: three members arrived,
  the other four within 4 cells except 42460 (squared distance 17.110)
  at 169.282013; at 169.311951 42460 was at 15.084 and the cluster went
  on, with no countdown running; the new places are in use from
  169.341888, where two of them are replaced by the short check of
  "Members that wait for their rank to pass" and the countdown is set);
- if at least one member has arrived and every other member has arrived
  or is near, the cluster goes on to the next waypoint. While the
  countdown of "Members that wait for their rank to pass" runs, one
  arrived member is enough;
- if at least one member has arrived but not all others are near, a
  stall count goes up by one per update; when it exceeds 99 (198 or 396
  with flags not seen set), the cluster goes on to the next waypoint
  anyway.

At the last waypoint the stall count is used differently: it goes up by
one at every update (whether or not a member has arrived) and is reset
to 0 at an update in which a member leaves the cluster (in
`c-RSP-1.members.tsv` it is 1 at the second update).

Here "arrived" has a wider sense than "at its place": a member is also
marked arrived when its own path following has ended without reaching
the place, that is when it gave up (a path that cannot be continued,
SPEC-0020, partial path end with no way on). Such a member usually
also carries the "blocked" mark. An arrived member normally leaves the
cluster at once, where it stands. But if it is marked blocked, the
cluster has more than one member, the stall count is below 20 (the
first 20 updates at the last waypoint or since a member last left) and
its squared distance from its place is above 256 (more than 16 cells),
it stays in the cluster and searches its path to its place again. So a
member that got stuck far from its place gets new searches during the
first 20 updates, and after that it leaves the cluster where it got
stuck. A member that stopped within 16 cells of its place leaves at
once. (Read from the code, not tested.)

**After an arrival.** The cluster's own path (its 5000 search) is made
once, with the cluster, and kept. In the tick in which a member
arrives (SPEC-0019, "Arrival at the member's place") it stands and its
own path is dropped; `W` does not change in that tick (the cluster
step comes before the members' steps). At the next cluster step `W`
moves on by the rules above, and in the member's step of that tick its
place is the new `W` plus its offset: having no path, it makes its own
high-level search (limit 400, SPEC-0020 "Two searches") from its
position to that place and then the local search to the segment goal
on its own list. A cluster of one does the same: its `W` moves on at
the first cluster step after its member arrived. Read in the game:
`c-RXD-1` worker 3, `W` (417.5, 391.5) until its arrival in 3361, (448,
384) from the cluster step of 3367, member search to (224, 192) and
local search to (448, 384) in 3367; `c-RYP-1` peasant 4, `W` (353.5,
375.5) until 847, (360, 380) from 853, member search to (180, 190) in
853. No new 5000 search in either.

The test is made after the members' steps and the group speed of the
update. When the cluster goes on, every member's own path is dropped at
that point; the velocities set by the update's steps are kept, so a
walking member moves on with its last velocity, and at the next update
it has no path and searches to its new place (c-SEA-4 161.243729:
43219 keeps (-203.02, 177.99) and searches at 161.273666).

When the cluster goes on to the next waypoint `W'`, the formation angle
becomes `A = angle(sub(W'x, Wx), sub(W'y, Wy))` (from the old waypoint to
the new one), `W` becomes `W'`, the members' marks and the stall count
are cleared, and the layout is computed again with the members' current
positions. So the formation turns at every corner of the path.

A member that has arrived at its place at the last waypoint leaves the
cluster as described above (the cluster's member count falls); the
remaining members keep their offsets.

Measured (RSQ, the four footmen of RSO with a wall from (-500, -260) to
(600, -196) between them and the goal): first waypoint (-464, -336) at
the west end of the wall, `A` = 3.72059 (213.2 degrees, from the leader
to that waypoint); when the first member reached its place there (the
countdown was running), the cluster went on to the goal with
`A` = 6.01999 (344.9 degrees, from (-464, -336) to the goal); both
layouts matched bit for bit; then the members left the cluster one by
one as they arrived.

## Edge cases

- The script generator is drawn by group movement (above), so script
  random numbers after a group order differ from those without it.
- Units with `rmax >= 1.5` cells (collision 48 and more) use the "big"
  rows of the table.

## Open questions

1. The flagged rule of "Group speed" (0.95 of the leader's speed) and
   the value of the shared limit over several clusters.
2. The two marks not read (one set by the member's own walk step, one
   after a high-level search that met something) among those that start the 66-update countdown, and how the
   look-ahead decides "blocked" for group members (SPEC-0021).
3. How a member's own path to its place is searched (members also
   search their own paths; their targets move with the cluster's
   waypoint), and what happens when units join or leave a cluster other
   than by arriving.
4. Cluster splitting: one split was seen (`c-SEA-4`, 217.5). Not seen: a
   user order that splits, a search that ends at its iteration limit,
   units without hierarchical paths.

## Sources

- Analysis of the 1.27b game library (cluster creation, layout).
- Memory reads in live games (debugger): inputs and results of the layout
  for two groups, and the formation angle before and after the first
  cluster update.
- Test maps RSM, RSO, RSP, RSQ (groups of four selected with a box and
  given a right click on the ground; RSQ with a wall), replays
  `c-RSM-1.w3g`, `c-RSM-2.w3g` and `c-RSP-1.w3g` (with the members' state
  at every cluster update in `c-RSM-2.members.tsv` and `c-RSP-1.members.tsv`).

## Verification

1. **Four footmen** (RSO): positions (cells) (379.3125, 384),
   (382.4375, 384), (385.5625, 384), (388.6875, 384), all `r` 0.96875,
   rank 0, `A = 0x40944ED2`. Offsets (cells, bits):
   (`C04676C1`, `BFFDEDF6`), (`40306646`, `C01C2D3F`),
   (`C0306647`, `401C2D3F`), (`404676C1`, `3FFDEDF5`): two rows of two.
   The member at (379.3125, 384) gets (-3.101, -1.984), its walk target
   (-85.4, -528.2) in world units.
2. **Mixed group** (RSP): peasant (r 0.5, rank 4), rifleman (1.0, 2),
   knight (1.0, 0), footman (0.96875, 0) at the same positions, same `A`.
   Offsets: (`3F08BCA7`, `40DB55C2`), (`3DDAC775`, `3FAF77D1`),
   (`C053EE1D`, `C0784904`), (`402AE8B8`, `C08B0F32`): knight and footman
   in front, rifleman 5.5 cells behind, peasant another 5.5 behind.
3. Both formation angles of the example in "Formation angle and leader"
   follow from the angle function bit for bit.
4. **Holds** (RSP): the rule of "Members that wait for their rank to
   pass", computed with the engine operations from the members'
   committed positions, velocities and commit times read from memory,
   gave the game's hold marks at all 86 cluster updates of the test.
   The rifleman was held for 18 updates, the peasant for 34; from then
   on all four walked with speed 190 (`c-RSP-1.members.tsv`).
