---
id: SPEC-0026
title: Build orders and construction (Human worker)
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (replays with mouse clicks, test maps, memory reads)"]
---

## Behaviour

This spec covers a Human worker (peasant, `hpea`) ordered to build a
farm (`hhou`) on open, buildable ground: the order, the costs, the walk,
the moment construction starts, where the worker stands, what the game
draws from the random generators and what changes for the checksum
(SPEC-0024), and then how the building grows until it is finished.
Other races and several workers on one building are not covered (open
questions).

### The order

A build order given with the mouse (build menu key B, then key F for
the farm, then a left click on the ground) is recorded in a replay as
action `0x11` with:

- flags `0x0004`;
- the order id, which for a build order is the rawcode of the building
  type: `0x68686F75` (`hhou`);
- two 32-bit fields `0xFFFFFFFF` (no target object);
- the target point as two floats.

The point in the replay is already on the building grid (SPEC-0022,
"Snapping"): the recorded point was (192, -384), the place where the
farm then stood. Opening the build menu is a separate one-byte action
`0x67`, which changes nothing in the game (no effect on the checksum).
`IssueBuildOrderById(worker, 'hhou', x, y)` from a script behaves the
same way (tests below).

### When the order is accepted

The order takes effect in the turn after its time slot (SPEC-0024,
"When actions take effect"). At that moment:

- the costs are paid at once, before the worker moves: gold 500 -> 420
  and lumber 500 -> 480 for a farm (`goldcost` 80, `lumbercost` 20);
- the worker's current order (`GetUnitCurrentOrder`) becomes the
  building's rawcode as an integer (1751674741 for `hhou`).

### Where a building may be placed

A build order (`IssueBuildOrderById` from a script, the click of the
interface) is refused at once when the place is not allowed: the
native returns false, nothing is paid and the worker's order does not
change. The place is the building's position snapped to the grid
(SPEC-0022, "Snapping") and its cells are all the cells of its pathing
texture there (SPEC-0022), also the unblocked border of textures like
`12x12Simple` (the barracks: 12 x 12 cells, of which only the inner
8 x 8 block walking). The place is allowed when all of these hold:

1. **Buildable ground.** No cell has the "not buildable" flag (0x08)
   of `war3map.wpm` (SPEC-0020). The other flags do not matter: cells
   with only "not walkable" (0x02), only "not flyable" (0x04), without
   the ground flag 0x40 (water), with 0x20 or with 0x80 were accepted.
   Measured by marking one cell at a time: every one of the 12 x 12
   cells of a barracks (offsets -6 to 5 from the cell at its centre in
   both directions) and of the 4 x 4 of a farm (-2 to 1) refused the
   order, the cells just outside did not.
2. **No other building or destructable.** The texture does not
   overlap the texture of another building of any player (two farms
   128 apart, that is touching, were allowed; 64 apart refused) or a
   destructable (a tree at the centre refused it). A gold mine counts as
   a building with its texture `16x16Goldmine` (a farm 256 from a mine
   was refused, 320 allowed).
3. **No unit of another player.** No unit of another player (an enemy,
   also a unit of `Player(15)`) has its footprint (SPEC-0020) on a cell
   of the texture: a footman 64 from the centre of a farm refused it,
   96 did not. The player's own units do not count (a footman standing
   at the centre did not refuse it; they are moved away when the
   building starts, above).
4. **Town halls away from gold mines.** A town hall (`htow`) is
   refused when the distance between its centre and the centre of a
   gold mine is below a limit between 749 and 768: distances 704, 707,
   716, 724, 730, 746 and 749 refused it, 768, 771, 773, 781, 810, 815
   and 820 allowed it, in all directions (along the axes and at other
   angles; the limit is a distance between the centres, not a gap
   between the textures). Other buildings (farm, lumber mill,
   barracks) near a mine only obey rule 2.

The earlier refusals of script build orders on the IceCrown test map
(sites at (192, -384), (2304, 2304) and others) came from rule 1: that
map's own `war3map.wpm` marks those cells as not buildable (checked:
flag 0x08 there, only 0x40 at the sites that were accepted); maps made
with a pathing map of all 0 refused none of them.

### The walk and the start of construction

The worker walks towards the building's position like a `move` order
(SPEC-0018; on open ground in a straight line, at its own speed).
Construction starts at the first update of the worker at which its
distance from the building's position is at most 100 world units
(measured: 99.89 started; 100.14 did not, and the worker started at its
next update at 94.44) and its heading is within 0.2 radians (11.46
degrees) of the direction from the worker to the building's position.
A worker that is close enough but faces farther away first turns on
the spot (SPEC-0013, facing) and starts at the first update at which
the difference is at most 0.2 (measured: 11 degrees started at once,
12 degrees turned first). On a straight walk the worker already faces
the building, so only the distance matters.

At that update:

- the building is created at the target point, in the tick of that
  update. The actions of a trigger on
  `EVENT_PLAYER_UNIT_CONSTRUCT_START` run right after the creation. The
  order between this and the script timers firing in the same tick is
  that of SPEC-0018, "Order within an update tick": the start comes at
  the time `U` of the update cycle. In `c-RSR-1` and for the last two
  farms of test RTI it came after the periodic timer of the tick (the
  timer still read the worker before the start and the unit count
  without the building, and saw them from the next tick), for the first
  two farms of RTI before it (the timer of the creation tick already
  read the building's life, and the trigger saw the timer's counter of
  the previous tick);
- the worker's current order becomes 852024 (`repair`, by
  `OrderId2String`) while it builds;
- if the worker's footprint (SPEC-0020, size classes; a peasant is
  class 1, 2 x 2 cells) overlaps the building's footprint (farm 4 x 4
  cells around its position), the worker is moved at once to a free
  position next to the building, at a cell centre (`32 k + 16`); if it
  does not overlap, the worker stays where it is. Measured, relative to
  the building's position: workers that started at (98.13, 0) to
  (99.89, 0) stayed there; workers that started at (94.44, 0) to
  (95.69, 0) were moved to (112, 0); workers arriving from 30 and 45
  degrees were moved to (112, 16) and (112, 48); a worker arriving from
  the north-west at about (-44, 88) was moved to (-16, 112). The search
  that picks the free position is the general placement of units on
  blocked ground (SPEC-0013, open question 3) and was not studied.

### Construction progress

Ticks are numbered and clocks taken as in SPEC-0018 ("Phase from the
start of the game", "Game clock"): `clock(k)` is the movement clock in
tick `k`, the result of `k - 1` additions of 0.005 with the addition of
SPEC-0004 (so it falls slowly behind `0.005 (k - 1)`: `clock(1891)` is
`9.4494152`). All arithmetic is that of SPEC-0004.

**Start of work.** The worker starts working on the building at one of
its updates:

- if the worker was not moved (it stayed outside the footprint), at
  the update at which the building is created, in the same tick;
- if it was moved out of the footprint, usually 2 updates later (12
  ticks); in 2 of 12 such tests 3 updates later (18 ticks), and in one
  test (worker moved to (-80, 48) from the building) at once. Most
  likely the worker's facing decides, by the 0.2 radian rule above: at
  its updates it turns towards the building by its turn step (0.6 for a
  peasant) while it is more than 0.2 away, and it starts work at the
  first update that finds it within 0.2. It does not turn further then
  and works with the facing it has. Read for one worker: `c-SEA-4`
  peasant 42660, Blacksmith at (9600, -9600), moved to (9456, -9584) at
  203.720398 with heading 0.6076, 0.718 away from the direction to the
  building (6.1725); 203.750336: 0.0076 (0.118 away); 203.780273: work
  starts. It still has the heading 0.0076 when the building is finished
  70 s later. This agrees with the workers that faced 41 degrees (0.716)
  away and started after 12 ticks. That the 18 tick cases were more
  than 0.8 away (two turns) is a guess (open question 1).

Call `ks` the tick of that update and `Ts = clock(ks)`.

**Life.** With `max` the building's `HP` and `bldtm` its build time
(farm 500 and 35, barracks 1500 and 60):

    base = mul(max, 0.1)
    rate = div(mul(max, 0.9), bldtm)
    Tb   = add(Ts, 0.0001)    worker not moved
    Tb   = Ts                 worker moved
    life = clamp(add(base, mul(rate, sub(T, Tb))), base, max)

where `T` is the clock of the tick in which the life is read. For a
farm `base` = 50 and `rate` = 12.857142 (`0x414DB6DB`), for barracks
150 and 22.5. The life is not stepped tick by tick: every read
(`GetUnitState(u, UNIT_STATE_LIFE)`, the checksum, the display)
evaluates the formula. So the life is `base` until the work starts and
in the tick `ks` itself, and grows from tick `ks + 1` on: the first
increase is `mul(rate, 0.0049)` (50.0629997 for a farm started at 1.53
s), each further tick adds `rate` times one clock step. The 0.0001 is
the threshold of SPEC-0018 (`0x38D1B717`); it fits all 4 x 30 values
read in test RTI to the last place of the life (the time `T - Tb`
derived from the life is `clock(k) - Ts - 0.0001` to within 5e-6 s
everywhere, also after 35 s). For a moved worker the life was not read
this precisely; its `Tb = Ts` comes from the end of the construction:
in test RSY the completion timer had the expiry 62.7899780, which is
`add(clock(559), 60.0)` for the start of work in tick 559 and 0.0001
less than with `add(Ts, 0.0001)`.

**Completion.** The end of the construction is a timer of the engine
with the expiry `e = add(Tb, bldtm)` (SPEC-0027, "Timers of the
engine"): it fires in the first tick `kc` with `clock(kc) >= e`, before
the script timers of that tick, and while it runs the movement clock
reads `e`. So a periodic timer of tick `kc - 1` still reads a life
below `max` (499.97 for a farm), and from tick `kc` on the life is
`max`; `kc - 1` is the last tick with `sub(clock(kc), Tb) < bldtm`.
Because of the clock drift `kc - ks` depends on when the work started:
for a farm 7002 ticks when started at 1.53 or 4.71 s, 7003 when
started at 9.45 or 14.13 s; for barracks started at 2.79 s, 12005
ticks. When it fires:

- the life is set to `max`; from then on it is an ordinary unit life
  (SPEC-0013);
- the actions of a trigger on `EVENT_PLAYER_UNIT_CONSTRUCT_FINISH` run
  (before the script timers of the tick, so a counter of the periodic
  timer still has the value of the tick before);
- the player's food cap grows by the type's `fmade` (6 for a farm);
  `GetPlayerState(p, PLAYER_STATE_RESOURCE_FOOD_CAP)` read by a timer
  shows the new value from tick `kc` on;
- the worker stops building: its current order changes from 852024 to
  0 at its next update (one tick after `kc` in the tests) and it stands
  where it was.

The progress was the same in every run and in playback of the replay.

### Internal objects (SPEC-0024)

The construction creates and frees entries of the object table
(SPEC-0024, "Object table"), which change `C` and `D`. Measured in
test RTI (`c-RTI-1.objects.tsv` lists every creation and freeing with
its tick, entry, creation number and the kind of object, in order) and
RSY. Offsets are in ticks; "deferred" means a freeing done by an engine
timer started with timeout 0, which expires 0.0001 later. Started by
an action of the tick it runs in the next tick; started by another
engine timer that fired between two ticks it can still run in the same
tick (SPEC-0027, "Timers of the engine").

Worker not moved (RTI, four farms, the same each time):

| Tick | Objects |
|---|---|
| the build order is taken | 17 new; the 15th of them freed at once; 7 of them freed in the next tick (deferred) |
| `ks` (creation and start of work) | 45 new |
| `ks + 1` (deferred) | 20 freed: 7 of the build order's objects and 13 of the 45 |
| `ks + 6` (the worker's next update) | 2 freed: the last two of the build order's 17 (the worker's walk, SPEC-0024) |
| `kc` (completion) | 2 new, then (deferred, still in tick `kc`) 7 freed: 5 of the 45 and the 2 new ones |
| `kc + 3` | 6 freed (of the 45), after an event 0.01 s after the completion |
| `kc + 177` | 5 freed (of the 45): the objects of the building's blight dispel, which runs from the completion in 11 steps of 16 ticks (0.08 s each) |

The order of creation and freeing inside each row, which decides the
entries reused (the last freed first), is that of
`c-RTI-1.objects.tsv`. Of the 45 objects 29 are freed by the end of
the construction; the other 16 stay with the building, and all 17 of
the build order are freed.

Worker moved (RSY): at the creation 49 objects are made, the 45 above
less 3 that are made only when the work starts (two rate objects and a
threshold object, the 43rd to 45th of the list above) plus 4 for the
worker's walk to its new place (one of them freed at once, two freed
at its next update after the start of work); the deferred freeing in
the next tick frees 20 as above. When the work starts (12 or 18 ticks
later) the 3 objects are made and one more object is freed in the next
tick.

### Random numbers

When the building is created, its alarm ability (the ability buildings
use to warn of attacks) draws **game generator 21** (SPEC-0007) once:
one step, mapped to a real `x` in `[0, 1)` with the mapping of
`GetRandomReal(0.0, 1.0)` (SPEC-0007, "Natives": the low 23 bits of
the output over 2^23). `x` is the delay until the first run of the
ability's periodic check (below). Nothing else was drawn when the farm
was placed. (The worker itself drew game generator 2 when it was
created, as every unit with a weapon does, SPEC-0007 and SPEC-0019.)
The draw belongs to the creation of any building with the alarm
ability, not only one placed by a worker: in test RTS a farm and two
barracks created by `CreateUnit` from the script drew game generator
21 three times, in the tick of their creation.

### First alarm check

The first check is a timer on the queue clock (the clock of the
queue-time column of the replay observations, the clock of the missile
timers in SPEC-0024, "Missiles"), with expiry `e = q + x`, where `q` is
the queue time at which the building was created. While the check
runs the queue clock reads `e`; the world clock reads that of the tick.
In
`c-SEA-1` the check ran with queue time `e` in every case:

| Building (owner) | Created at `q` | Draw | `x` | Check at |
|---|---|---|---|---|
| Crypt `usep` (Undead) | 1.349999 | 6020D62A | 0.256536 | 1.606535 |
| Altar of Storms `oalt` (Orc) | 1.499999 | D4930899 | 0.148700 | 1.648699 |
| Altar of Elders `eate` (Night Elf) | 1.589999 | 945D4BCC | 0.728876 | 2.318875 |
| Orc Burrow `otrb` (Orc) | 19.199760 | F8A3A097 | 0.278338 | 19.478098 |

The burrow's check came in the tick of world clock 19.477732, while
the burrow was still under construction with its peon hidden inside.

**Object of the first check.** If the building's owner is a player
with controller computer (`MAP_CONTROL_COMPUTER`), the first check
takes one entry of the object table (SPEC-0024, "Objects by
mechanic"). The object watches the area around the building for the
alarm. It is kept as long as the building stands and is freed only
when the game is torn down after its end. The check of a building
owned by the user's player, or by a neutral player, takes nothing.
Measured:

- `c-SEA-1` (players 1 .. 3 computers running the melee AI, player 0
  the user): every computer building (Great Hall, Tree of Life,
  Necropolis, Haunted and Entangled Gold Mines at the start; Crypt,
  Altar of Storms, Altar of Elders, Ziggurat, Moon Well and Orc Burrow
  when built) took one object at its first check; the user's Town Hall
  and all neutral buildings (gold mines, way gates, fountains of
  health, the goblin merchant and the mercenary camps) took none.
- `c-SCC-1` (the same map and players, without the AI started): the
  same five start buildings of the computers took one object each at
  the same checks. So the rule depends on the controller of the
  player, not on a running AI.

The checks after the first take nothing that has been seen.

**The later alarm checks.** The first check only sets up the watch and
looks for nobody. From it on, a search with range 800 runs every 3.0 s
(`Aalr`: `Dur1` 3, `Rng1` 800), the first one 3.0 s after the first check, also
while the building is still being built: Burrow 38496 of `c-SEA-4`, first
check 282.370789, first search 285.370789.

A search is one run of a range check with the rules of SPEC-0027 ("One run of
a check": finding by squares, distance to the centre less than 800 + the
unit's size, the list kept from one run to the next). **Only units that
are new in the list are handled.** An enemy that was in the list after the
search before does nothing, however near it is; it counts again only after a
search that did not find it. The new units are handled in the reverse of the
order in which they were found. They are not sorted by distance.

For each new enemy the building is treated as attacked by it, without damage:
it calls for help (radius 900), and the AI's captains and an Orc Burrow
(SPEC-0055) react as to a real hit. With several new enemies the first makes
the report, and the calls of the others fall into the 0.5 s of the first
(SPEC-0019). A new unit is passed over when (read; only the own units and
the dead building were seen) the building is dead, or the unit is not visible
to the building's owner, does not belong to a player (neutral), is the owner's
or an ally's, or has no working attack. It is in the list all the same, so an
enemy that is not visible when it comes into range is not looked at later.

Checked on all 41 searches of the Orc buildings of `c-SEA-4` 273.35 .. 288.2
(vector `c-SEA-4.orc-alarm-checks-273.35-288.20.tsv`):

| time | building | enemies found | new, in the order handled |
|---|---|---|---|
| 276.536835 | War Mill 43266 | all six | none |
| 276.561218 | Voodoo Lounge 42397 | 43414, 42894 | 42894, 43414 |
| 276.654999 | Great Hall 42305 | 43213, 43414, 42894, 42460 | 43213 |
| 279.536835 | War Mill 43266 | all six | none |
| 279.561218 | Voodoo Lounge 42397 | 43414, 43213, 39552, 42894 | 39552, 43213 |
| 279.654999 | Great Hall 42305 | all six | 39552, 42830 |
| 281.464966 | Altar 33612 | 42830, 39552, 42894, 42460 | none |
| 282.536835 | War Mill 43266 | all six | none |
| 282.561218 | Voodoo Lounge 42397 | all six | 42460, 42830 |
| 285.370789 | Burrow 38496 | 42894, 42830, 42460, 39552 | 39552, 42460, 42830, 42894 |

The War Mill had all six in its list before 273.536835, so it stays silent
until one leaves its range and comes back. A dead building goes on searching
for a while and reports nobody: Burrow 41919, dead since 276.565704, still at
287.873474 (ghoul 42894 new).

Besides the searches, a unit that comes out near the building (a unit that was
hidden and is there again) is handled at once, without the list. Seen only for
own units, which do nothing: Blademaster 43647 at 275.187805 after its Mirror
Image, peon 43046 at 282.431488. For an enemy the same tests would apply (read,
not seen).

Not tested: a building of a user-controlled player in a network game
seen from another computer.

### Checksum (SPEC-0024)

- The turn after the order's slot: `C` and `D` change (the order
  creates internal objects), and `C` again one turn later.
- The turn after construction starts: `C`, `D`, `R` and `G` change
  together: `R` through the draw of generator 21, `G` through the
  player's type record of the building (below), `C` and `D` through the
  new building's objects.
- The turn of the first alarm check of a computer player's building:
  `D` grows by 1 and `C` changes through the check's one object
  ("First alarm check" above).

### The player's type record of the building

The player's list of type records (SPEC-0024, "Game sum G") gets a
record for the building type when the first one is started, appended
after the existing records. With three farms under construction the
record was `q0` = 2147483647 (no limit), `q1` = 0, `q2` = 3,
`q3` = 0, `q4` = 0, `q5` = 0, `q6` = 4. For comparison the record of
eight existing peasants was `q0` = 2147483647, `q1` = 8, `q2` = 0,
`q3` = 0, `q4` = 8, `q5` = 0, `q6` = 8. So `q2` counts buildings under
construction, `q1` and `q4` count finished units (their difference is
not known), and `q6` is 4 for a building type and 8 for a unit type.
`q2` also counts a unit queued for training: in `c-SEA-1` the Orc
player's peon record went from (2147483647, 7, 0, 0, 7, 0, 8) to
(2147483647, 7, 1, 0, 7, 0, 8) in the tick of the AI's
`SetProduce(1, opeo, -1)` (world 31.265752792), which queued a peon at
the Great Hall, and G changed with it (C7218CD9 -> 47218CD9).
A hero counts in `q2` once its training starts, as other units do. A
hero order that cannot start because the player's food is used up
does not count. In `c-SEA-1` the Night Elf player's
`SetProduce(1, Emoo, -1)` (Priestess of the Moon at the Altar of
Elders, queue 61.599998) and the Orc player's `SetProduce(1, Obla, -1)`
at 63.27 came with 10 of 10 food used. Each made four transient
records and changed neither the hero's record nor the `HERO` record.
For the Priestess these were (1, 0, 0, 0, 0, 0, 8) and
(3, 0, 0, 0, 0, 0, 0); the wisp queued in the same wake still raised
the `ewsp` record's `q2` from 0 to 1. The Orc's
`SetProduce(1, Obla, -1)` at queue 69.266663, after its first Burrow
had raised the food cap, returned 1 and started the Blademaster. It
made six records, two of them kept, and changed
the `Obla` record. G changed in that turn (43A4E1CD -> 03A4E1CD).
When a building is finished, its record moves the building from `q2`
to `q1` and `q4`: in `c-SEA-2` the Human `hhou` record went from
(2147483647, 0, 2, 0, 0, 0, 4) (two farms under construction) to
(2147483647, 1, 1, 0, 1, 0, 4) at the completion of the farm started at
16.858171 (world 51.858368, queue 51.859715), and G changed with it
(81424934 -> 815A4934).

### Other races

Read in `c-SDD-1`: an acolyte builds a ziggurat (`uzig`, on blight
made by `SetBlight`), a wisp a moon well (`emow`) and a peon an orc
burrow (`otrb`), all three with build time 50 and ordered in the same
tick from 256 north of their sites; a second peon is ordered to
`repair` the burrow 3 s after its start.

1. The walk, the start and the placement are those of the peasant.
   Each starts at its first update with its distance from the
   building's position at most 100 (acolyte 99.47, wisp 96.72, peon
   96.93). The building stands on the snapped position of the site
   (requested (-768, -256), (0, -256), (768, -256); placed at
   (-800, -288), (32, -288), (800, -288)).
2. In the construction start trigger the building's life reads its
   `HP` (550 or 600). From the next tick it reads the growing life.
3. The life grows by the formula of "Construction progress" with
   `Tb = Ts`, `Ts` the clock of the start tick, for all three. The work
   starts at once (no delay of 12 ticks for a moved worker). The life
   is `base` in the first tick the periodic timer reads it (tick 448
   for the moon well, whose start event the log has in tick 447) and
   `base + rate * 0.005` in the next one (60.0540 for 600 and 50 s,
   55.0495 for 550). For a Human worker that was not moved, this step
   is `rate * 0.0049`. The completion event comes 10004 log ticks after
   the start event for all three, as for `add(Ts, 50)`.
4. What the worker does:
   - **acolyte (Undead):** at the start it is moved out of the
     footprint (to (-752, -144) here). It keeps its build order for 1 s
     (201 ticks), then its order becomes 0 and it stands there. The
     building grows without it.
   - **wisp (Night Elf):** at the start it is put on the building's
     position and hidden, with its build order. At the completion it
     appears again, alive, at a free place next to the building
     ((-48, -400), that is (-80, -112) from the building's position),
     and its order becomes 0 in the next tick. In this version it is
     not used up. An Ancient (here an Ancient of War, `eaom`, `c-SEA-1` wisp
     10585/15769 at 33.115017) uses the wisp up: it is put on the site
     and hidden as for the moon well, the player's wisp record loses one
     from `q4` in the tick of the start ((2147483647, 7, 1, 0, 7, 0, 8)
     -> (2147483647, 7, 1, 0, 6, 0, 8); `q1` unchanged) while the new
     `eaom` record is (2147483647, 0, 1, 0, 0, 0, 4), and at the
     completion (93.117035) the wisp is removed instead of coming back,
     with no further change of the wisp record.
   - **peon (Orc):** the same as the wisp: hidden inside while it
     builds, out at (720, -400) ((-80, -112) from the building) at the
     completion, order 0 in the next tick.
   - **shop buildings:** at the completion, before the worker's
     records, a building with the shop abilities takes one range
     watcher per ability around its position, kept while the building
     stands: first one for item purchase (radius 300 plus the
     building's collision), then one for shop sharing with allies
     (`Aall`, radius its `DataA`, 600). `c-SEA-4` Ancient of Wonders
     (`eden`, collision 144) 43057 at 170.242615: 77431 (radius
     13.875 cells = 444) and 77432 (18.75 cells = 600), both still
     held at 185.0. An Ancient of War (no shop abilities) takes none.
     Not per item and not related to the item stock. The Voodoo Lounge
     (`ovln`, collision 50) 42397 at (8320, 8000) takes the same two at
     282.431488: 114220 (350) and 114221 (600), both around the centre
     of the building. The Arcane Vault and the Tomb of Relics have the
     same two abilities (not read; no such building is finished in
     `c-SEA-4` by 300.0).
   - **shop sharing (`Aall`), who becomes the buyer:** the 600 check
     looks every 2.0 s, the first time 2.0 s after the completion. A
     unit that comes and goes between two looks is not noticed. A unit
     is in range while the distance of the centres is below 600 plus
     the unit's own collision size (a Ghoul, 31, is found at 612.2, a
     Grunt, 32, at 609.8, a Tree of Life, 144, at 692.3; the Priestess,
     32, stays in range at 610.5). At a look the shop is told of each
     unit that was not in range before, one after the other:
     1. a unit of an enemy player is refused;
     2. the shop has at most one buyer per player. While that player
        has a hero as the buyer, the unit is ignored;
     3. an image and a hidden unit are refused;
     4. a unit without a usable inventory is refused (`DataB` = 1 of
        `Aall`; with 0 the unit must be a hero; the 0 case is not seen
        in a game). Workers, Grunts, Headhunters and buildings
        all fail here;
     5. otherwise the unit becomes its player's buyer, and the shop
        shares its vision with that player.
        A computer player's hero then tries to buy an item, in the same
        look (SPEC-0027, "Computer heroes buy at a shop").
     The first time a shop shares its vision with anyone it takes one
     record. The record belongs to the shop and is used again later:
     when the buyer is out of range at a look, the sharing ends in that
     look and nothing is freed, and the next buyer takes no new record.
     About 0.01 s after the buyer's leaving the shop forgets which
     units were in range, so the next look tells it of all of them
     again. `c-SEA-4`
     (`c-SEA-4.shop-sharing-looks-170.24-300.00.tsv`): Ancient of
     Wonders 43057, Priestess of the Moon 42414 is the buyer from
     172.242615 (record 77919) to 298.242615; Voodoo Lounge 42397,
     Blademaster 43647 from 288.431488 (record 115785) to 292.431488
     and again from 298.431488 (no record). Neither record is freed by
     300.0. The Ancient of Wonders is told of all units in range again
     at some other looks too (214.24, 216.24, ..., 296.24), which
     changes nothing while the buyer stands; the cause is open.
5. A second Orc worker cannot help: its `repair` order on the burrow
   under construction is refused (`IssueTargetOrder` returns false).
6. The burrow's own abilities (workers going in to fight) are not
   covered here.

**Buildings ordered by a computer player (`SetProduce` of a building
type, `c-SEA-1`, Undead).** The worker that gets the build order is the
player's most recently created worker: acolyte 11618/11634 for the
Crypt (0.100000) and the Ziggurat (3.429963), acolyte 10269/14134 for
the Altar of Darkness (31.430725). The distance to the site does not
decide: at 3.43 and at 31.43 the chosen acolyte was the farthest of the
player's acolytes. The sites, relative to the Necropolis at
(8768, 4800): Crypt (8576, 4224), Ziggurat (9312, 4576), Altar
(9312, 5152); how the game chooses them is not specified here.
The order is the build order of this section (17 takes, the 15th freed
at once, then one more). Altar of Darkness: the acolyte walked from
(8986.44, 3950.20): a search at 31.435724 to a first segment goal at
(9008, 4656), past the west side of the gold mine; one block and a new
search to the same goal at 32.455379 / 32.485363; a search to the site
at 34.919025;
and started the construction at its update of 37.527592, the first at
which the distance from its position after the step to the site was at
most 100 (96.06; 102.70 at the update before). It was put at
(9264, 5040), kept its build order to 38.547031 and then stood with
order 0; the AI's harvest pass sent it back to the mine at 40.096180.
The start took 42 objects of the main table and the building's first
alarm check one more at 38.052303 (SPEC-0026, "First alarm check").

### Buildings ordered by a computer player

**When the call comes.** The melee AI's build thread goes through its
list of wanted things (a type and a total count each) once per pass, a
pass every 2.0 s. A pass starts from the player's gold and lumber at
that moment and handles the entries in order:

- An entry whose count is already reached is skipped. The count
  includes units in training and buildings ordered but not started.
- Otherwise, if what is left of the gold or the lumber does not pay for
  one, the pass ends here; later entries are not looked at.
- Otherwise its cost (for all that are missing) is taken off what is
  left for this pass, and `SetProduce` is called. A false result ends
  the pass too.
- An upgrade that cannot be paid or started does not end the pass.

`c-SEA-4`, Human, Blacksmith (`hbla`, 140 gold, 60 lumber; table
`c-SEA-4.human-build-passes-185-201.tsv`): the passes of 185.762741 and
187.763580 ask for a footman (135) first and have too little left. The
passes of 189.764420 .. 195.761948 end at the Blacksmith with 60, 70, 96
and 123 gold. The pass of 197.762787 has 143 gold and 443 lumber and
gives the order. At 199.763626 the Blacksmith, not started yet, counts
as 1.

**The builder.** Again the player's most recently created worker (see
above): peasant 42660, at 197.762787. It is taken in the middle of its
tree work with 7 lumber, though not the nearest; it keeps the 7 lumber.
Whether a hidden or an already building worker is passed over was not
seen here.

A computer player's `SetProduce` of a building (melee AI) picks its
site by itself. The site is chosen in the call; the order then goes to
the builder, which walks and starts as above.

**The square.** The search works on a square of 101 x 101 points, 32
apart, round the midpoint of the player's town hall and that town's gold
mine: point `(i, j)`, `i, j = 0 .. 100`, is at
`(cx - 1600 + 32 i, cy - 1600 + 32 j)`, where `(cx, cy)` is the midpoint
of the two. Before the search every point gets a class:

1. Ground: the point is a place where the building could not stand
   (its placement test on the ground alone fails): class *unbuildable*.
   A point whose ground is not connected to the centre point's ground:
   class *apart*. Otherwise *free*.
2. Buildings: every building found in the square, and the gold mine,
   stamps its footprint. A footprint is the building's path texture as
   cells of 32 (town hall 16 x 16, gold mine 16 x 16, barracks 12 x 12,
   altar 10 x 10, burrow, ziggurat and moon well 6 x 6, farm 4 x 4). Its
   cells become class *taken*. Round each footprint cell a square of
   side `2 r + 1` points gets the zone `z`, both from the building's
   unit data:
   - `buffType` townhall: zone 0, `r` = `buffRadius` (8);
   - resource (gold mine): zone 1, `r` = `buffRadius` (7);
   - factory: zone 2, `r` = `buffRadius` (9);
   - buffer (towers, burrow, ziggurat, moon well): zone 3,
     `r` = `buffRadius` (9 or 15);
   - any other building (farm): zone 3, `r` = 6.
   Marks combine by the stronger class: unbuildable, then taken, then
   apart, then zone 0, 1, 2, 3, then free. The order of marking plays no
   part.

**The search.** Breadth first from the centre point `(50, 50)` with a
first-in first-out queue; a point is queued at most once. When a point
`(i, j)` is taken out of the queue:

1. Its site is its position snapped for the building: with `o = 0`
   when the building's footprint width in cells times 16 is a multiple
   of 64 (farm, barracks, town hall) and `o = 32` otherwise (altar,
   burrow, ziggurat, moon well), each coordinate `v` becomes
   `sign(v) * (floor(|v| / 64) * 64 + o)`. The class and the "done"
   mark used below are those of the point at the site.
2. If that point is done, nothing more happens for this site. If its
   class is free, the builder can reach the site, and the building's
   full placement test at the site passes ("Where a building may be
   placed", with the race's rules, for example blight for Undead), the
   site is the answer and the search stops. If its class is zone `z`,
   no fallback for `z` is kept yet, and both tests pass, the site is
   kept as fallback `z`.
3. Its neighbours are queued, in this order: `(i-1, j)`,
   `(i-1, j-1)`, `(i-1, j+1)`, `(i+1, j)`, `(i+1, j-1)`, `(i+1, j+1)`,
   `(i, j-1)`, `(i, j+1)` (only those inside the square and not queued
   before). Then the site's point is marked done.

**The reach test.** "The builder can reach the site" is a high-level
path query (SPEC-0020) from the square's centre point (the hall-mine
midpoint, not the builder's place) to the site:

- its iteration limit is **15**: the goal must come out of the heap
  within the first 15 removals. Otherwise the query finds nothing and the
  site is rejected;
- size class 1; the footprints of the player's town hall and of the gold
  mine do not close anything for it;
- the result is a distance, 0 when the site lies in the centre point's
  own square of the high level. Only "found or not" is used.

So the test is not one of connection: a site a short way behind a
building or a line of trees fails, a farther one over open ground (few
large squares) passes, and a site can start to pass when the buildings
around change. (9568, 4448) fails at 61.43 and passes at 199.43. The
limit was read at each of 470 queries of `c-SEA-4` (vector
`c-SEA-4.undead-sites-61-135-199.tsv`): 238 found, 232 not found. The
Night Elf search at 173.598038 (763 queries, 715 not found, answer
(8864, -7200); vector `c-SEA-4.emow-site-173.598-queries.tsv`) goes
through the same test.

When the queue is empty and no free site was found, the answer is
fallback 3, else 2, then 1, then 0. If there is none, the call finds no
site.

So a building goes on the free point nearest the hall-mine midpoint in
breadth-first order, outside the zones round the hall, the mine and the
other buildings.

Test cases (`c-SEA-2`, read in the game; the number of points taken
out of the queue includes the last):

| time | player | building | site | points |
|---|---|---|---|---|
| 0.1 | Orc | altar (`oalt`) | (9312, 8672) | 287 |
| 0.1 | Undead | crypt (`usep`) | (8576, 4224) | 374 |
| 0.1 | Night Elf | altar (`eate`) | (9120, -6304) | 358 |
| 0.1 | Human | altar (`halt`) | (9120, -9632) | 270 |
| 3.430 | Undead | ziggurat (`uzig`) | (9312, 4576) | 511 |
| 15.263 | Orc | burrow (`otrb`) | (8736, 9184) | 305 |
| 15.598 | Night Elf | moon well (`emow`) | (8416, -5728) | 546 |
| 15.763 | Human | farm (`hhou`) | (8512, -10240) | 464 |
| 17.763 | Human | barracks (`hbar`) | (8192, -10240) | 1704 |
| 31.266 | Orc | burrow (`otrb`) | (8416, 9568) | 1445 |
| 31.431 | Undead | altar (`uaod`) | (9312, 5152) | 1795 |
| 31.596 | Night Elf | ancient of war (`eaom`) | (8128, -6144) | 1532 |
| 47.762 | Human | farm (`hhou`) | (8704, -10560) | 1739 |

In the Undead altar's search the free sites taken before
(9312, 5152), the first at (9568, 3936), are rejected, most likely by
the reach test (the same site fails it in `c-SEA-4`; not checked here). In all the
other searches the first free site passes. The classes of every point
for the farm of 47.762 are in
`game-data/1.27b/replays/c-SEA-2.buildsite-47.762-classes.tsv`.


**Undead sites and blight** (`c-SEA-4`, player 2, hall (8768, 4800),
mine (9088, 4096), centre (8928, 4448)):

| time | building | site | points | free sites tested |
|---|---|---|---|---|
| 61.429455 | ziggurat (`uzig`) | (8224, 4704) | 1864 | 29 |
| 135.432404 | graveyard (`ugrv`) | (8064, 4096) | 2622 | 31 |
| 199.429321 | ziggurat (`uzig`) | (8160, 5280) | 2500 | 22 |

- The classes of the points do not know blight: points off the blight
  are *free*.
- The need for blight (`requirePlace` `blighted` in
  `Units\UnitBalance.slk`) belongs to the full placement test, which runs
  only after the reach test has passed. In the three searches it refused
  nothing: every site that passed the reach test lay wholly on blight,
  and the free sites before the answer all failed the reach test. The
  answer is the first free site that is reached.
- The three answers have all cells of their footprint blighted (36, 144
  and 36). That all of them must be blighted is the likely rule; no
  refusal was seen to prove it.

**How blight grows.** Blight is set on terrain vertices (128 apart). A
blighted vertex blights the four terrain tiles around it, that is the
8 x 8 cells from -128 to +128 around it.

- The centre is the building's position rounded to the nearest vertex:
  Ziggurat (8224, 4704) -> (8192, 4736), (9312, 4576) -> (9344, 4608).
- Growth runs in steps `k = 1, 2, ...`, the first at the building's
  completion, then one every 0.08 s (16 ticks), with the radius `64 k`.
  A ziggurat, crypt, altar or another building with the small growth
  makes 12 steps (radius 768); the Necropolis and the haunted mine make
  16 (radius 1024) from 0.0 of the game. At 0.0 the mine also sets
  a circle of `n = 6` round (8960, 4352) at once.
- Step `k` sets the circle of size `n = floor((k + 1) / 2)`. Half width
  in vertices for the rows 0, 1, 2, ... above and below the centre:

| n | half widths |
|---|---|
| 1 | 0 |
| 2 | 2, 1, 0 |
| 3 | 3, 3, 2, 1 |
| 4 | 4, 4, 3, 3, 1 |
| 5 | 5, 5, 5, 4, 3, 2 |
| 6 | 6, 6, 6, 5, 4, 3, 2 |
| 7 | 7, 7, 7, 6, 6, 5, 4, 2 |
| 8 | 8, 8, 8, 7, 7, 6, 5, 4, 2 |

- The buildings of the other races clear blight with the same circles
  and steps: 16 steps for a town hall, 12 for the others.
- Check: these circles, in the order of their times, give the blight of
  the Undead base cell for cell at 2.5, 61.40, 135.40 and 199.40 (5888,
  6000, 6944 and 6944 cells; none missing, none extra).
- Growth starts of player 2: 0.0 (Necropolis, mine), 56.239788
  (Ziggurat), 61.349998 (Crypt), 97.587555 (altar), 116.776512
  (Ziggurat). The Ziggurat search at 61.43 runs while the Crypt's circle
  still grows.

**Units on the site are moved away.** When a builder gets the order to
build at a site (read for a computer player's `SetProduce`; the order
is given at once, before the builder walks), the engine sends the units
standing on the site to points just outside it, with a move order
(851986).
- When:
  - in the order, after the builder's first 2 records and before its
    other 16;
  - also when the builder arrives at the site, for units that stand or
    walk on it then (an earlier version said "not at the builder's
    arrival"; the case below corrects it).
    `c-SEA-4` peon 43046, build order `ovln` at (8320, 8000) from
    215.266388: at its arrival, 221.927536, peon 43345 walks over the
    site at (8444.268, 8156.340), on its way from the War Mill to tree
    3966, and gets the move to (8460.03, 8363.05). This fits the point
    rule below with a square of 384 (top 8192) and `c` = 16: ox 15.76,
    oy 27.05. Two script draws are made for it.
- A worker moved off the site keeps its harvest order waiting. When the
  move ends, that order starts again on the same tree (43345: 852018 on
  3966 at 223.010284). The computer player's worker counts lose it if a
  pass falls into the move (SPEC-0029, "The melee AI's worker counts").
- Which units: those near the site are visited in turn. The builder and
  hidden units are skipped. A unit whose place is on the building's
  footprint is moved; the others are left alone.
  - `c-SEA-4` 3.429963: acolytes 42864 (8913.79, 4173.80) and 42903
    (9104.00, 4312.00) are visited and left. Ghoul 42830 at (9256.91,
    4505.40) is moved.
  - `c-SEA-4` 81.263550, Orc barracks at (8192, 8512) (square x 8000
    .. 8384, y 8320 .. 8704): peon 42149 at (8243.465, 8719.574), 15.57
    above the square's top, is moved (to (8247.537, 8853.959), with
    `c` = 16). So a unit whose place lies just outside the square, within
    its own size of it, counts.
  - Which units count as near, which owners are moved, and how far
    outside the square a unit still counts were not read: two cases,
    own units only.
- The footprint is the building's square at the site:
  - for the ziggurat (9312, 4576), x 9216 .. 9408 and y 4480 .. 4672;
  - its distances from the unit's place `(x, y)` are `dL = x - left`,
    `dR = right - x`, `dB = y - bottom` and `dT = top - y`.
- The point, with two draws `r1`, `r2` from the script generator
  (uniform in [0, 1), the same draws as GetRandomReal(0, 1); E changes),
  made in this order:
  - `ox = 32 r1`, `oy = 32 r2`;
  - `dx = min(dL, dR)`, `dy = min(dB, dT)`;
  - `m = c + 128`, with `c` the moved unit's type value (31 for the
    ghoul; most likely its collision size, not checked against the
    unit data);
  - if `dy <= dx`, it leaves through the bottom or the top:
    `x' = x + ox`, and `y' = top + m + oy` if `dy` equals `dT`,
    otherwise `y' = bottom - m - oy`;
  - otherwise it leaves through the left or the right:
    `y' = y + oy`, and `x' = right + m + ox` if `dx` equals `dR`,
    otherwise `x' = left - m - ox`. This branch is read from the same
    routine and was not met in a case.
- Check, `c-SEA-4` 3.429963:
  - dL 40.91, dR 151.09, dB 25.40, dT 166.60;
  - r1 0.483531, r2 0.860842, so ox 15.473 and oy 27.547;
  - m = 31 + 128 = 159;
  - point (9256.91 + 15.473, 4480 - 159 - 27.547) = (9272.38, 4293.45),
    as the ghoul's order.
- Records of the move order (ghoul 42830):
  - after the two draws, 45013(33567), then 45014 .. 45029 (16);
  - 45027(41917) is freed at once;
  - in the deferred run (q 3.434963), 45014 and 45026 .. 45021 are
    freed;
  - 45013, 45015 .. 45020, 45028 and 45029 are kept.
  - The ghoul searches to the point at its next movement update
    (3.449962) and walks from 3.509961.

## Edge cases

- In one test five of twenty script build orders were not executed at
  all (the worker kept order 0 and did not move); all five sites were
  in one column of the IceCrown test map, whose pathing map marks those
  cells as not buildable (rule 1 of "Where a building may be placed").
- Objects created by a script also take entries of the object table
  (SPEC-0024): in a test whose script created and destroyed a group at
  every tick, the creation counter `D` grew every turn and the farm got
  the creation number 2580.

## Open questions

1. Whether the facing explains all the starts of a moved worker (at
   once, after 12 or after 18 ticks; see "Start of work"), the growth of the model, and cancelling.
2. The placement search for the worker, and the exact footprint test.
   For a computer player's site ("Buildings ordered by a computer
   player"): the cells a path texture with open corners stamps, the
   reachability test, which buildings in the square are stamped (only
   the player's own were present), and the `buffer` zone's other radii
   (5 and 15). A site refused for missing blight.
3. Placement beyond the four rules above (map bounds, visibility,
   blight, the exact limit of rule 4), what happens when the place
   becomes blocked while the worker walks, not enough resources, and
   what is refunded when construction is cancelled.
4. Whether the distance of 100 depends on the building or the worker
   (only farms and peasants were measured), and the exact comparison
   (cells or world units).
5. Several Human workers on one building; other races' placement rules
   (blight for Undead, the Night Elf rules) and cancelling for them.

## Sources

- Replays with mouse clicks on test maps RSN and RSR (`c-RSN-1.w3g`,
  `c-RSR-1.w3g` with a per-tick log of the worker, the resources and the
  number of units), checksum parts read from memory.
- Test maps RSS (eight peasants approaching from different angles) and
  RST (twenty peasants approaching from the east from 400.0 to 405.7)
  with script build orders, logged every tick.
- Test maps RSU and RSW (farm, life logged every tick with
  `R2SW(x, 1, 7)`), RSX (farm and barracks), RSY (barracks), RSZ and
  RTA, RTG, RTH (growth delay), RTZ, RUA to RUE (placement: one cell
  not buildable at each offset, cell flags, units, buildings, trees and
  gold mines at measured distances), RTB (worker positions and facings at
  the start), RTC .. RTF (heading of the worker at the start), RTI (four
  farms started at different times, life read every tick near the
  start and the end), RTL and RTM (four farms; the time of each
  construction start event and of every periodic timer call read
  through `TimerGetElapsed` of a reference timer).
- Replay `c-SDD-1` (map c-SDD run live), 2026-10-28: an acolyte, a
  wisp and a peon each building a 50 s building, and a second peon
  ordered to repair; positions, orders, hidden state and the
  buildings' life logged every tick (life near the start and every 100
  ticks).
- Debugger on the running game and on playback of `c-RSR-1.w3g`: the
  movement clock at the creation of the buildings, at the start of
  work and at each read of the script's periodic timer.
- Debugger on the running game: the random generator calls (generator
  and caller), the type records in memory.

## Verification

1. **c-RSR-1.w3g**: the build order is in slot 81; in the log
   (`c-RSR-1.log.tsv`) gold and lumber drop from 500/500 to 420/480 and
   the order becomes 1751674741 in the tick the order takes effect;
   the peasant walks at 190 towards (192, -384). Its updates fall on
   log ticks 1702 (distance 104.46) and 1708 (98.76; game tick 1909,
   movement clock 9.5394001, a tick `6 m + 1` of SPEC-0018). The farm
   is created at the update of log tick 1708, after the timer of that
   tick, so the log shows it (unit count 2) and the peasant placed at
   (176, -272) with order 852024 from log tick 1709. (The log tick is
   the game tick minus 201 here.)
2. **RST** (east approach): distances at the update of the start
   98.13 .. 99.89 (worker stays), 94.44 .. 95.69 (worker moved to 112
   east of the building); a worker at 100.14 at an update did not start.
3. **Random numbers**: placing the farm calls game generator 21 once
   and no other generator.
4. **Life during construction** (RTI, four farms of workers created 98
   east of their sites facing them, build orders at 0.5, 3.7, 8.43 and
   13.1 s after the start of the test): the farms are created in ticks
   307, 943, 1891 and 2827 (`clock` 1.5299985, 4.7098970, 9.4494152,
   14.1286297), the work starts in the same tick, the life read by a
   periodic timer is 50 in that tick, 50.0629997, 50.0629959,
   50.0629959, 50.0629959 one tick later, and follows the formula
   above with `Ts = clock(ks)` at every tick read.
5. **Completion** (RTI): the last ticks with a life below 500 are 7308,
   7944, 8893 and 9829 (life 499.9747619, 499.9536132, 499.9906005,
   499.9676513 there); the completion timer, with expiries 36.5300980,
   39.7099953, 44.4495125, 49.1287270, fires in the next ticks, 7309,
   7945, 8894, 9830, and the life is 500 from there. Test RSY
   (barracks, worker moved, work started 18 ticks after the creation)
   finished 12005 ticks after the start of work, test RSX (farm, worker
   moved, 12 ticks) 7002.
6. **Moved worker**: in RTG three of four workers moved out of the
   footprint start working 12 ticks after the creation and one 18
   ticks; in c-RSR-1 the farm is created in tick 1909 and the work
   starts in tick 1921.
7. **Heading** (RTC .. RTF): a worker created 98 units east of the site,
   facing 11 degrees away from it, starts at its first update; facing 12
   degrees away it turns first and starts later.
8. **Other races** (`c-SDD-1`): construction starts in ticks 447 (moon
   well), 477 (ziggurat) and 507 (burrow), and finishes in 10451, 10481
   and 10511; the moon well's life is 60.0540 in tick 449 and 575.6484
   in tick 10000; the wisp is hidden from tick 448 to 10451 and appears
   at (-48, -400); the acolyte's order is 0 from tick 678; the second
   peon's repair order is refused.
