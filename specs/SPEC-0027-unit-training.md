---
id: SPEC-0027
title: Training units (Human barracks and town hall)
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (test maps, replays with mouse clicks, memory reads)"]
---

## Behaviour

This spec covers a finished building of the player that trains units:
the Human barracks (`hbar`) training footmen (`hfoo`) and the town
hall (`htow`) training peasants (`hpea`). It describes the order, the
costs and the food, the queue, the timing, where the new unit appears
and the rally point. Ticks, the movement clock `clock(k)` and the
update cycle are those of SPEC-0018; arithmetic is that of SPEC-0004.

The values below were measured in the game: a footman costs 135 gold
and 0 lumber, uses 2 food and takes 20 s; a peasant uses 1 food and
takes 15 s. A farm gives 6 food, a town hall 12 (the food cap of
8 farms and 2 town halls was 72).

### The order

- From a script: `IssueImmediateOrderById(building, 'hfoo')`, with the
  rawcode of the unit type as the order id. It returns true when the
  order is accepted.
- From the user interface (building selected, hotkey of the unit): a
  replay action `0x10` (order without target) with flags `0x0042`, the
  rawcode as order id (`0x68666F6F` for `hfoo`) and two 32-bit fields
  `0xFFFFFFFF` (no object). It takes effect in the turn after its slot
  (SPEC-0024).

When an order is accepted:

1. a trigger on `EVENT_PLAYER_UNIT_ISSUED_ORDER` runs with the rawcode
   as `GetIssuedOrderId`;
2. the gold and lumber cost is paid at once;
3. the unit is put at the end of the building's queue; if the queue was
   empty, its training may start at once (below);
4. `GetUnitCurrentOrder(building)` returns the rawcode until the end of
   the tick and 0 from the next tick.

An order is refused (returns false, nothing is paid, no queue change)
when the queue already holds 7 units (the 8th of eight orders in one
tick was refused) or the player has less gold than the cost (100 gold
for a footman).

### Start of training

The first unit of the queue starts training as soon as the player's
food allows it: `food used + food of the unit <= food cap`. At the
start a trigger on `EVENT_PLAYER_UNIT_TRAIN_START` runs
(`GetTrainedUnitType` is the type) and the player's food used grows by
the unit's food. If the food does not allow it, the unit waits at the
head of the queue without any event; it starts at the moment food is
freed: when a unit of the player was killed by `KillUnit` from a
script, the waiting footman started inside that call (its start event
came before the next script line), with food 6/6 before and after.

The time of the start, `Ts`, is the movement clock at that moment:

- for a training started by an order or by freed food, `clock(k)` of
  the tick;
- for a training that starts because the one before it finished, the
  expiry of that training plus 0.0001: `Ts = add(e_prev, 0.0001)`
  (0.0001 is `0x38D1B717`).

The training ends at the expiry `e = add(Ts, bldtm)` of the type's
build time.

### Timers of the engine

The end of a training is a timer of the engine on the movement clock,
like the end of a construction (SPEC-0026). Such a timer fires in the
first tick `k` with `clock(k) >= e`, before the script timers of that
tick, and while its actions run the movement clock reads `e` instead of
`clock(k)`. So a training ends between two ticks of the clock, and its
end can come 4001 to 4007 ticks after its start for 20 s, depending on
the drift of the clock (measured in one barracks training seven
footmen one after the other from 1.5 s: the ends had the clock values
21.4999981, 41.5000954, 61.5001945, 81.5002899, 101.5003891,
121.5004883 and 141.5005798, in ticks 4302, 8303, 12306, 16308, 20310,
24312 and 28319).

A timer started while the actions of another engine timer run counts
from that timer's `e`, the value the clock reads then. A deferred
freeing (timeout 0, expiry `e + 0.0001`) started there fires in the
same tick when `e + 0.0001 <= clock(k)`, still before the units'
updates of the tick. Started from an update of the tick it counts from
`clock(k)` and fires in the next tick. Read in `c-SEA-1`, tick with
clock 19.942653656: the haunted mine's payment fired at 19.942424774,
its deferred freeing at 19.942523956, then the updates of the tick ran
(a critter's new wander move at 19.942653656); that move's deferred
freeing came at 19.942752838, in the next tick.

### End of training

When the timer fires:

1. the unit is created, of the player of the building, facing 0
   (`GetUnitFacing` 0), at the place found as below; as any unit with a
   weapon it draws game generator 2 once (SPEC-0007); the training
   draws nothing else;
2. a trigger on `EVENT_PLAYER_UNIT_TRAIN_FINISH` runs
   (`GetTrainedUnit` is the new unit); the food used does not change;
3. if the building has a rally point, the unit gets an order to walk
   there (below); otherwise its order is 0 and it stands;
4. the next unit of the queue starts training at once (its start event
   comes right after the finish event), if the food allows it.

**A worker trained by a computer player (`c-SEA-1`, Orc peons from
the Great Hall, whose rally point is the gold mine).** Both peons read
(10494/14061 at world 15.100000381, 10609/15923 at 30.263439178) take
73 objects in the same groups: 9 (the unit; its first take is the
unit itself), 18 (more parts; game generator 2 is drawn after the 7th
of them), 18 (a harvest order on the mine: 15 records, then a walk's
three, whose first, the helper, is freed at once), 9, 18 (a second
harvest order on the mine, the same way), and 1 more, freed in the
next tick. There is no further record. The last two of the first
order's walk (its path and cluster) stay until the unit's first
update, which searches the path of the second order and frees them.
That first update is the first update batch whose queue time `U(m)`
(SPEC-0018) is above the training end's expiry: for the peon of 30.26
the batch of the same tick (expiry 30.265920639, batch 30.269309998);
for the peon of 15.10 the batch of a later tick (expiry 15.103466034,
batch of its tick 15.089898109, next batch 15.119897842), so the two
records were freed 18 ms after the completion there. From their first
update on, both peons walked the same path with the same velocities
and positions (start (8528, 8368)).

A computer player's harvest pass (AI natives `HarvestGold`) gives such a
worker, already walking to the mine with the order of its training, a
new harvest order on the same mine: `c-SEA-1` 31.095781326, peon
10609/15923: 20 records and a walk's three (helper freed at once); the
replaced order's records are freed in the next tick, its walk's path
and cluster at the worker's next update, which searches again. A wisp
already harvesting took only three objects in the same pass, freed in
the next tick.

The time between two harvest passes is random: at its end each pass
draws `GetRandomInt(1, 3)` from the script generator and sleeps that
many seconds, so the next pass of that computer player comes 1, 2 or 3 s
later. All draws of the four computer players in `c-SEA-4` 270 .. 285 fit
(vector `c-SEA-4.script-draws-270.00-285.00.tsv`). Example, the Undead
player: 281.097351 (= 1), 282.097198 (= 2), 284.096893.

**A hero trained by a computer player (`c-SEA-1`, the Blademaster
`Obla` 2041/27154 at the Orc Altar of Storms, world 124.265144,
55 s after its start at queue 69.266663).** 63 objects in this order:

1. the unit, 25 objects: the hero first, its parts, the abilities
   `Amov` and `Aatk` (two draws of the game generators among them and
   one of the script generator after them), four more parts, the
   inventory `AInv`, two tasks and a unit reference list;
2. the computer player's tail for the unit, 9 objects: its AI state,
   a stop order (851972), a task action, four tasks, a task action and
   a unit reference list. Between the AI state and the stop order the
   AI picks the hero's first skill (SPEC-0035): two objects, the
   ability (`AOmi` here) and one more;
3. the AI's order to move to its captain (851974, then a move order
   851986 on the captain): order, task, target, task action, a task
   with the order's parameter, nine search tasks, a task action, and
   a walk's three (the helper freed at once, its entry taken again by
   one more object);
4. the training-finished event (one object), and a trigger run (one
   object): the trigger's filter sees the trained hero as
   `GetFilterUnit`, so a hero test passes. The trigger's actions
   (`GetTrainedUnit`, `GetOwningPlayer`, `GetPlayerId`,
   `UnitAddItemById`) give the hero an item, here a Town Portal scroll:
   six objects, among them the item's ability `AItp` (the fifth).

In the same tick the two objects kept since the hero's training start
(SPEC-0026, the training entry) are freed first, then two of the
unit's parts, its two tasks, the tail's task actions, four tasks and
stop order, the captain order's order and task, six of its search
tasks and its task action, and last the trigger run and the event.

### End of research

A research runs in the queue of its building like a training and ends on
the same kind of timer. Read in `c-SEA-4` for two computer players: the
Undead `Ruac` (level 1, building usep 43026, end at
185.430817) and the Orc `Rome` (level 1, war mill ofor 43266, end at
233.263733).

**Records.** At the end the game takes:

1. one record for the player's upgrade (this player, this upgrade). It
   holds the level;
2. one record for each effect the upgrade has in `UpgradeData.slk`
   (`effect1` .. `effect4`, the ones that are not empty), in that order.

`Ruac` has no effect there, so it takes one record (82303). `Rome` has
one, `ratd` (attack dice, base 1, step 1), so it takes two (97328 the
player's upgrade, 97329 the effect). The number does not depend on how
many units have the upgrade, nor on the building. The effect record is
the player's, not a unit's.

A further level of the same upgrade finds the player's record and
raises its level, so it takes neither of the two kinds again (read in
the game's rules, not seen in a replay).

The two records of the research's start (the running progress and the
alarm of its end) are freed 0.0001 s later on the clock, in the same
tick, the later one first: 73813, 73812 and 78168, 78167. The records
of the upgrade are kept: none of the three is freed by 260.0. That they
stay for the whole game is a guess.

**Units.** The units the player has at that moment change at once, if the
upgrade is in their `upgrades` list (`UnitBalance.slk`). For `Rome`
these were the two grunts 38455 and 43590: the number of damage dice of
their attack went from 1 to 2, so the damage goes from 17 + 1d4 (18 to
21) to 17 + 2d4 (19 to 25), and each hit draws one die more. The
Blademaster, the 14 peons and the burrows did not change. For `Ruac` no
value of the ghouls changed in the parts compared; the ability only
becomes available (SPEC-0051). The building's queue is cleared. That a
unit trained later gets the bonus at its creation is a guess.

### The captain's group order

The units a computer player trains are sent to one of its captains
(above). The captain orders its group again, as a whole, at whole
seconds of world time. Read in the game (`c-SEA-2`, Human player; the
same steps seen for the Orc and Undead players):

- At every whole world second each captain of the player is handed a
  number of that player's units in turn, its group members and others
  (workers, buildings, the mine). For each unit:
  1. a unit that is not a member of the captain's group is skipped;
  2. a member already counted as ready since the group's last order is
     skipped;
  3. otherwise the member is counted as ready. If the captain has no
     target unit and its ready count has reached its member count, the
     captain gives its group order: the AI move (851988) to the
     captain's point, to every member of the group in turn (the newest
     first in the one case with two members).
- The kind of that order is the captain's last kind, 851988 only while
  the captain attacks. A captain walking home repeats `move` (851986)
  to the home, and its agent walks on to it with a reach of 200 (500 in
  the home order itself). No enemy is needed. Read in `c-SEA-4` for the
  Human attack captain at 222.000000 (vector
  `c-SEA-4.human-captain-events-214.90-226.05.tsv`): no target of any
  kind, agent standing at (7918.60, -9225.74) since 214.907135; members
  counted 41519 and 42667 (220.0), 42608 (221.0), 43219 (222.0, the
  fourth of 4). Records: agent walk (helper freed at once, cluster,
  path), cluster group, one order record per member (43219, 41519,
  42667, 42608). The members already have this order, so they keep it
  with its walk and make no search; their new records stay until the
  next order (223.763809). The cluster group goes at the next update.
- So the group is ordered again when its last member not yet counted
  becomes ready. Members standing at the captain are ordered with the
  others (footman 11951 at 119.0, standing with no order since
  105.955).

| Second | Group (members) | Counted before | Counted now | Order |
|---|---|---|---|---|
| 103.0 | footman 11951 (1) | 0 | footman | footman, 21 records |
| 119.0 | Blood Mage 2443, footman 11951 (2) | footman | Blood Mage | Blood Mage, then footman, 35 records |

Records of a group order, per member:

- the first member gets the arrival three (the first freed at once and its
  entry taken again by one kept object), the order record, then its
  order target, task, search run and order;
- each further member gets its order target, task, search run, walk and
  order. The first member's order record is freed at once, and its entry
  is taken again by the last member's order.
- The arrival three's walk pair is the captain's own group walk. It is
  freed at the first update of that walk after the captain gives it up:
  one update after 119.0, 0.22 s after 103.0. When the captain gives
  it up was not read.

#### Which units are handed: the range checks

A captain is handed units by two range checks around its point, run
from the engine's timed event queue (above). Read in `c-SEA-2` from
100.0 to 119.0; vector `game-data/1.27b/replays/sea2-captain-range-checks.tsv`.

- Each check repeats every 1.0 s and fires at every whole world second.
  When the checks are first armed was not read; they fired at each
  whole second of the window.
- The inner check uses the captain's range, the outer one the range
  plus 200. Ranges seen: 1100 for most captains, 800 for one player's
  B, and Human B 1100 up to 101.0, 825 from 102.0, 850 from 119.0. The
  points did not move in the window: Human A (8330.23, -9491.96),
  Human B (8944, -9840), the Human player's mine marker (SPEC-0021;
  the group order itself goes to the marker's point (8896, -9888)).
- A check finds every unit within the range of the point (the player's
  units, its buildings and the gold mine alike) and keeps the list from
  its previous run. A unit found now and not at the previous run is
  handed to the captain (the counting step above is the inner check's).
  A unit no longer found is dropped from the list.
- When the range differs from the previous run, every unit found is
  handed: first the new ones, then the kept ones. This is B's long list
  at 102.0 and 119.0 (likely also the Undead player's at 80.0, not
  read).
- So most seconds a captain is handed one unit: a worker that came back
  into range. Likely a worker leaving the gold mine, where it is not
  found while inside (guess, not checked unit by unit).

Order at one queue time:

- the checks run in the order the captains were set up: per captain the
  inner check, then the outer one; A before B; the Orc player before
  the Human player here;
- within one check the new units come first, the last found first; then
  (after a range change) the kept units, from the end of the list to
  its start. The full rule is below.

One run of a check, for all four checks of a captain and for the checks of
units and buildings alike (read; it reproduces the unit list after every one of
the 3202 recorded runs of `c-SEA-4` that can be compared):

1. Finding. Squares of 256 x 256 world units are gone through row by row from
   the south, each row from the west, over the box centre +- range. A unit counts
   in every square its size touches and is found at the first of them that lies
   in the box. In one square the unit linked to it last comes first.
2. The unit is in range when the distance from the centre to its place is less
   than range + size (strict). Size is the radius of its movement agent, for a
   building too: 16 peon, 31 .. 32 most fighters, 50 gold mine, 72 Orc Burrow,
   144 Altar, Barracks, War Mill, 176 Great Hall. The distance runs to the
   centre of a building. A worker inside the mine is not found. Walking units
   were found up to 4.7 beyond this limit in 11 cases, less than one update's
   step; so the place tested is most likely the one moved on to the time of
   the check (guess).
3. The new units go to the end of the list in the order found.
4. The list is gone through once from its end to its start. A unit that is
   new is handed. A kept unit is handed only when everything is handed (the
   range changed, every 10 s, target gone). A unit not found is taken out and
   the unit that is last in the list at that moment takes its place.

A change of the range or of the centre changes nothing in step 4: units gone
are replaced in the same way (52 runs with a new range read). Example, Orc attack
captain, inner check: at 212.0 the range goes from 1100 to 875, peon 42348 is
gone, and grunt 38455, last in the list, takes its place (the fourth). The
order of the members in both lists from 213.0 on comes from that. All lists:
`game-data/1.27b/replays/c-SEA-4.orc-captain-lists-207-269.tsv`.

The two cases:

- The footman 11951, trained at 101.763275, was in range of A at 102.0
  and new, so A was handed it; it is not A's member, so it was skipped.
  B's range had just changed to 825 and the footman was not in it: B's
  list of 16 at 102.0 leaves it out. At 103.0 the footman was in B's
  range and new: B counted it and gave its group order.
- The Blood Mage 2443, trained at 118.763168, was in range of both
  captains at 119.0 and new for both, so it is the first unit of each.
  B's range also changed at 119.0 (825 -> 850), so B was then handed
  the peasant 10566 (also new) and its 16 kept units.

#### The small range check: attack when an enemy comes near

A captain that is out with its group (read for the Undead attack
captain in `c-SEA-4`, 168.0 .. 174.0) has more checks around its point,
which is the place of its own agent (below), so the checks move with
it. Ranges seen: 487.5 (the small check), 975 (inner), 1175 (outer)
and 1375. Vectors `c-SEA-4.undead-reorder-170-records.tsv`,
`c-SEA-4.human-captain-reorder-180.5-records.tsv`,
`c-SEA-4.captain-check-timers.tsv`.

- **Timers.** Every captain (attack and defense, all four players) has
  four range checks on two kinds of timers, all started at map
  start and never restarted (not by an attack order, not by a change of
  range; the same timers run all game):
  - the small check (487.5 for the Undead attack captain at 170) and
    the 1375 one: period 0.5 s, first at 0.5, so at every whole and
    half second (queue time a few ms after: 0.505000, 170.000519,
    180.503677);
  - the 975 and 1175 ones (the inner and outer checks of the ready
    counting above): period 1.0 s, first at 1.0, so at every whole
    second.
  - Each check's centre is the captain's point (its agent's place for
    a captain out with its group; a fixed home point otherwise) and its
    range is set by the captain; both change without touching the
    timer. Ranges at map start: mostly 400 and 1500 (0.5 s timers). At 170 and
    180.5: Undead attack 487.5 / 1375, Human attack 450 / 1300 (0.5 s);
    Undead attack 975 / 1175, Human attack 900 / 1100 (1.0 s).
- The Human attack captain of `c-SEA-4` gave the re-order below at a
  half second, 180.500000 (queue 180.503677), from its small check
  (450): murloc 36818 of a creep camp, which had acquired footman 41519
  at 180.194321 (with a reaction delay), was handed as new (then nmrr
  36788). The captain gave its four members (footmen 43219, 41519,
  42667 and Blood Mage 42608, in that order) the attack on 36818, with
  the record list below. The only difference is the first record after
  the captain's: a helper of the group's move request (freed at once).

- **Every 10 s the small check hands everything.** At world times that
  are multiples of 10 s (70, 80, ..., 200: all 14 read) the small check
  of all eight captains hands every unit it finds, the kept ones too,
  with an unchanged range. At the other half seconds it mostly hands new
  units only. The Undead attack captain got long lists also at 162.5 (its
  range had changed, 437.5 -> 487.5) and at 178.0 and 183.5 (range
  unchanged; the first runs after the deaths of its target at 177.569778
  and 183.108261, next bullet). The other three checks show no 10 s
  hand-out. The
  list of 170.0 below is this case. So known enemies go through the
  enemy step again every 10 s.
- **After the target is gone the checks hand everything once.** When the
  captain's target dies, its small, large (1375 above) and inner checks
  each hand every unit they find at their next run, with an unchanged
  range. This holds only when the captain is not sent home by that death:
  the Undead captain, sent home at 241.117630, handed no known unit at
  241.5 or 242.0. Read in `c-SEA-4`, Human attack captain: troll 35938, the target,
  dies at 241.117630; the small and the large check hand everything at
  241.500000, the inner one at 242.000000. When only the next target is
  gone, only the small check does so (read in the rule, no case seen).
- **Which checks run the enemy step.** The small check does, for every unit
  it hands. The large, inner and outer checks do not: with a living target
  their enemies change nothing, however near they are. One exception: a mark
  left by the loss of a target lets the first unit handed by the large check
  through once (the mark was read, its setting was not followed). `c-SEA-4`
  277.000000: target 43647 at 401.93; the large check hands peon 43261
  first, which runs the step without effect; the peons at 127 .. 135, handed
  later by the large, inner and outer checks, do not run it.
- The ready counting above was idle here: all 7 members were counted
  ready before 168.0, and the inner check handed only the camp's creeps
  (non-members, skipped).
- At 170.0 the small check found two of a creep camp's units (35748 and
  40672, neutral hostile) that it had not found at 169.0. They were
  handed first, then every unit kept from its previous run (the seven
  members), although the range had not changed. The captain then gave
  its group the attack (851983) on the first of them, creep 35748; the
  order's point (10847, 6049) is that creep's place. Each member takes
  the creep as its attack target at the order itself (no acquisition
  check is needed for it) and its acquisition check is restarted with
  0.01 s (SPEC-0019). That check (170.010498 for all seven) is the
  one of a unit holding a target: it finds no other enemy within its
  radius (the creeps were 643 and more away from every member), keeps
  the target and comes again 1.0 s later (171.008423). No record is
  taken by these checks.
- The creeps' own checks (40642 at 170.015488, 35748 at 170.030457,
  40672 at 170.424637, then every 0.5 s) found no unit in range until
  171.028381, when 35748 took ghoul 43329 and its camp (40672, 40642)
  took the same target.
- **The creep of `AttackMoveKill` itself, `c-SEA-4` 217.500000** (vectors
  `c-SEA-4.undead-captain-events-210.43-219.50.tsv`,
  `c-SEA-4.undead-group-tracks-217.22-219.83.tsv`). The script had named
  creep 35710 at 210.43, 213.43 and 216.43; until 217.5 the captain walks
  toward it without an attack target.
  - The larger checks hand the creep earlier (1375 at 213.0, 1175 at
    214.0, 975 at 215.0) and nothing follows. The small check does it:
    the creep is 458.4 from the agent at 217.5, and was outside 487.5 at
    217.0.
  - The creep becomes the attack target and the group order follows at
    once, although only 4 of 7 members are ready: the agent's new walk
    (reach 200 to the creep), then the attack-move (851983, the creep's
    place) in formation for all seven. The agent is not put next to a
    member.
  - The members were on `move` to the captain unit, so each gets a full
    new order. At the agent's arrival (218.629395) the order is the same
    and each member keeps it, with one new order record.
- At 168.0 the small check handed a member that was new to it (42460)
  and no order followed. So most likely the order needs an enemy among
  the handed units; a creep camp unit counts. Whether a unit of an
  enemy player counts the same was not read.
- At 171.0 .. 174.0 the captain was handed nothing by any check and gave
  no order. Its agent stood at (719.70, 567.81) cells from 171.0 and
  the small check kept finding the 7 members and three creeps (35748,
  40642, 40672). So the order is given once per enemy newly in range,
  not every second it stays in range.
- **What the captain does with each enemy a check hands it** (read in
  the game; the tests in this order, each one stopping the step when it
  holds):
  0. the captain is retreating: nothing (read in the rule only);
  00. only for an enemy handed by a check: the enemy is invisible to the
     captain's player at that moment (invisibility, Shadowmeld) and not
     detected: nothing. The fog of war is not looked at: an enemy in a hidden
     cell passes. So `c-SEA-4` 266.000000, at night, Orc: nmrm 36371, the unit
     of `AttackMoveKill`, 484 from the agent, has Shadowmeld (`Ashm`) and is
     dropped, while nmrr 36439 of the same hand-out has none and gets as far
     as 0a. It is in the list from then on, so it is not new when it can be
     seen again. And at 170.000000 nitt 40672 passes for the Undead captain
     although its fog cell (181, 143) is hidden from player 2;
  00a. only for an enemy handed by a check: the captain has lost its target
     (dropped or dead) with no next one, its agent has not arrived anywhere
     since, and the enemy walks or attack-moves without a target: nothing
     (read, no case seen; the state was on for the Orc captain until its
     agent arrived at 267.348206);
  0a. the enemy is a sleeping creep (its owner is player 12 or higher)
     and is not the unit the captain's walk goes to: nothing. That unit is
     the enemy the AI keeps ("An enemy at the base"), and the unit given by
     `AttackMoveKill` only when none is kept. So while the AI keeps an
     enemy, a sleeping unit of `AttackMoveKill` is refused as well (it would
     have stopped 36371 at 266.0, which was asleep, had it not been invisible).
     Enemies owned by players below 12 never fail here.
     The check has it in its list all the same, so it is not new when it
     wakes up later: it comes to this step again only by a hand-out of
     everything (10 s, target gone) or by a member's call for help. Read
     at 234.000000 (Human attack captain, vector
     `c-SEA-4.human-captain-enemy-step-232-243.tsv`): trolls 39976 and
     39946, asleep until 234.790787, are found for the first time and
     refused; 39976 becomes the next target only at 240.000000. Troll
     35938, asleep too but the script's unit, became the target at
     232.500000;
  0b. the captain has no member, the enemy is invulnerable, it is invisible
     to the player as in 00 (again without the fog), or no member can attack it: nothing (read). This holds
     for an enemy of a member's call for help too;
  1. the enemy is the captain's target: nothing;
  1a. switch to a nearer enemy. A unit "can attack" when it has a weapon
     that is switched on and its attack is not disabled (part 8 of
     SPEC-0048). Its order, its target, a running swing and the cooldown
     play no part, so an idle or walking peon can attack; an altar and a
     burrow without peons cannot. With a target, in this order:
     - the target cannot attack: switch, whatever the distance and whether
       the enemy can attack or not;
     - the enemy cannot attack: no switch;
     - both can: switch only if the enemy is nearer to the captain's point
       than the target. At equal distance no switch.
     The point is the place of the captain's own agent. All three places are
     moved on by the velocity to the time of the check, and the distances go
     from centre to centre. After a switch the
     captain does
     the group step without a new order (its agent's walk to the new target's place, a cluster
     group, one record per member holding its current order). Vector
     `c-SEA-4.captain-nearer-enemy-tests.tsv`. Read at
     181.102432: murloc 36818 attacked footman 41519; target was 36720
     (654 from the point, 36818 413), so 36818 became the target
     (vector `c-SEA-4.human-captain-181.10-records.tsv`). The same
     test kept 36818 at 181.0, when 36720 (farther) was handed.
     The whole enemy step (all items of this list) also runs with the
     attacker as the enemy whenever a member makes a call for help
     (SPEC-0019 "Call cooldown": a damaged unit of a computer
     player calls at most once in 0.5 s). Read in `c-SEA-4` 170 .. 200 for all 41 calls of both attack
     groups' members: every call ran the step; none of the 22 hits inside a
     member's 0.5 s timer did (vector `c-SEA-4.member-calls-170-200.tsv`);
     `c-SEA-4` 277.000000, the Undead small check hands everything, point
     (9355.82, 8083.94), target hero 43647 at 401.93. Altar 33612 cannot
     attack: nothing. Peon 42626 (134.66) becomes the target, then 42416
     (131.61), then 42556 (127.20). 41863 (130.49) is farther: nothing.
     43647 is handed next and is farther: it comes back by step 5.
  1b. the enemy is the next target: nothing;
  2. the captain has no member: nothing;
  3. no target (a target without an attack of its own counts as none, but
     step 1a has switched from it already): the enemy
     becomes the target and the group gets the attack on it (the
     re-order of 170.0 and 180.5 below);
  4. a target and no next target: the enemy becomes the next target
     (36788 at 180.5, 40672 at 170.0); no order;
  5. a target and a next target: only if the enemy is attacking some
     unit at that moment, every member's attack gets a notice "this
     enemy attacks that unit", in group order (all members passed the
     notice's tests: alliance, owner, able to attack the enemy). The
     attack decides itself whether to take the enemy as its target at
     once by the rating rule of "The group step" below (no record
     otherwise). "Attacking" here is another test than in 1a: the enemy must
     have an attack target at that moment (43647 at 277.000000 has 42894,
     during its cooldown). At 181.000000
     footman 41519 (attacked by nmrm 36720 since 180.194321, its target
     then murloc 36818) took 36720 and the other three kept theirs; at
     181.501602 nmrr 36758, new and attacking 41519 (whose target was
     36720), was offered to all four and none took it, so the hand made
     no record. Right after the notice to a hero member (not an illusion),
     when its attack
     target differs from the captain's target, the hero's target becomes
     the captain's target and the captain gives the group step without a
     new order: its agent's walk to the new target's place, a cluster group, one record per member
     holding its current order (the Blood Mage on 36720 at 181.0;
     vector `c-SEA-4.human-captain-181.0-records.tsv`).
     Another case, 190.000000 (the 10 s hand-out; vector
     `c-SEA-4.human-captain-190.0-records.tsv`): target 36720, next
     target 36818. Handed in this order: 36720 (the target, nothing),
     36788 (casting, it attacks no unit: nothing), 36818 (the next target,
     nothing), 42667 and 43219 (members), 36758, the Blood Mage. 36758
     attacks 42667, and the Blood Mage's attack target is 36818. So the
     target becomes 36818 and the next target 36720. Members that hold
     an attack order get the member record only. 43219, on a `move`
     (851986, its move away), gets the full attack order on 36818 as
     well.
     A case that starts from a call for help, 220.575348 (vector
     `c-SEA-4.troll-fight-events-220.50-221.20.tsv`): 39916's shot hits
     beetle 39552, which calls. The call itself is answered first: the
     Crypt Lord, 43414, 33702 and 42894 leave 35710 for 39916, 42460 and
     39552 keep 35710. Then the enemy step runs with 39916. The target is
     35710, the next target 40034. Step 1a does not switch: 39916 is 305
     from the captain's point and 35710 is 192, and 35710, which is
     casting Ensnare then, can attack all the same. Step 5 offers
     39916 to all seven (nobody changes), finds the Crypt Lord on 39916,
     and makes 39916 the target and 35710 the next target. The group step
     follows without a new order, walk first (305 > 232).
  - **A member's own acquisition starts the step too.** When a member's
    acquisition check (SPEC-0019) finds an enemy, and the member had no
    attack target when that check started, it takes the enemy and then
    tells its captain of it, in the same event. The tests, in this order:
    1. the check finds an enemy;
    2. the member had no attack target before the check. A member that
       only changes to a better target tells nothing;
    3. the unit is in a captain's group.
    The order the member has, its type and a timer play no part. Taking a
    target in any other way (the offer of the group step or of step 5,
    the answer to a call for help) does not tell the captain.
    Then the captain looks at its own state, for this report and for a
    member's call for help alike:
    - at home (at most 710.63 from it, "The retreat state" below):
      nothing if it is retreating and less than
      half its members (rounded down) are inside the inner range; else the
      retreat ends and the step runs;
    - away from home and retreating: nothing;
    - away from home, not retreating: the step runs. Only an attack captain
      with `SetGroupsFlee` on whose group is marked weak goes home
      instead ("The weak group" below; Undead 279.605042, at a call for
      help).
    The step has all items from 0 on except 00 and 00a, which belong to
    the range checks. So the report can also set the next target (4) or
    offer the enemy to the members (5); neither was seen after a report.
    Read in `c-SEA-4`, 268.30 .. 279.12, all 156 checks of Orc and Undead
    units (vector `c-SEA-4.member-checks-268.30-279.12.tsv`): 5 checks found
    an enemy for a unit without a target, and all 5 told the captain; 8
    changed a target (ghoul 42894 from the burrow to peon 42556 at
    268.442566, beetle 39552 from the burrow to peon 42626 at 270.899902),
    and none did.
    - 271.884827: ghouls 42894 and 42460 lost their target 0.01 s before.
      The check of 42894 runs first: it takes burrow 41919 and tells the
      captain. The burrow (167.6) is nearer than its target, peon 41863
      (328.9), so step 1a makes the burrow the target and 41863 the next target, and the group step
      offers the burrow to all six. Then comes the check of 42460. It has
      the burrow from the offer by now, keeps it and tells nothing.
    - 276.575653, 0.01 s after the burrow's death: the same with ghoul
      42830 and Blademaster 43647. 42460, 43213 and 39552 take it from the
      offer, and their own checks follow in the same tick without effect.
    - 274.665497: 42894 finds the burrow, which is the target: step 1,
      nothing.
  - An enemy is "new" only at the first fire that finds it; it is not
    offered again at later fires, except by the 10 s hand-out. 40642, new for the Undead small check
    at 171.000000, was attacking no unit then (its camp took ghoul 43329
    at 171.028381): nothing happened, and nothing at later fires.
  - The area of a check: most likely centre distance at most the range
    plus the unit's collision size (40672 found at 501 for 487.5, 36788
    at 458 for 450, 40642 not found at 524.2 for 487.5 at 170.5). The
    point is the captain agent's place moved on by its velocity to the
    time of the check: at 234.000000 trolls 39976 and 39946 are found at
    506.72 and 506.67 for 475 (vector
    `c-SEA-4.human-captain-small-checks-232-243.tsv`).
- **The next target.** At 170.0 the captain also kept the second
  creep handed, 40672, as its next target (the first, 35748, became its
  target). 40642, found by the check only from 171.0, was not kept.
  - When 35748 died (177.569778) the captain made the kept unit its
    target at once and cleared the kept slot.
  - It gave the members whose attack target was the dead creep (42830,
    43329, 42894, the Crypt Lord, 33702) the attack order again, each
    with 40672 set as its attack target directly. There is no
    acquisition check and no rating (SPEC-0048) in that choice.
  - 43414 (already on 40672) and 42460 (no target) got nothing.
  - How it comes about was read at the next such death, see "The target
    dies" below; the attack target comes from the group step's offer.
  - Read in the game: the captain's target and next-target slots at
    every write, 150 .. 177.58 (vector
    `c-SEA-4.death-35748-177.57-records.tsv` for the records).
  - When the target changes to another enemy while the captain has one
    (step 1a, and the hero part of step 5), the old target becomes the
    next target, replacing what was kept. Read in `c-SEA-4` (Human attack
    captain, every write of both slots 180.0 .. 183.36):
    - 180.5: no target; 36818 becomes the target (step 3), then 36788
      the next target (step 4).
    - 181.0: hero part of step 5 (Blood Mage on 36720): target 36720,
      next 36818.
    - 181.102432: step 1a (36818 attacks 41519): target 36818, next
      36720.
    - 183.352753: 36788 (attacking footman 42667) is handed. It is
      neither target nor next target. 36818 is attacking (the Blood
      Mage), so step 1a keeps it. Step 5: the Blood Mage's attack target
      is 36720, so the target becomes 36720 and the next target 36818,
      and the group gets the step on 36720. 36788 is not kept.

Records of the attack re-order at 170.0, in this order:

1. The captain: walk helper (freed at once; its entry is taken again by
   the next record), cluster, path, cluster group.
2. Per member, in group order: order target, a transient, task action,
   task order parameter, two tasks, task point, six transients, order.
   The first member has the order record before these (freed at once,
   its entry taken again by the last member's order). Before its order
   the last member gets a cluster and a path; both are freed at
   170.000519 with the old order's ones (step 5). So 42460's 15 records up to
   its order are its first 13, then the cluster and path.
3. Then each member's order is started, in group order: two tasks, task
   target, a transient, then a walk helper (freed at once), cluster and
   path. The tasks, task target, cluster and path were still held at
   the end of the window (170.0055).
4. At the next update (170.000092) 105 records are freed, per member in
   group order: the old order's order, the new first transient, the old
   task point, two tasks, task order parameter, task action and order
   target, then the six new transients from the last to the first.
   After the last member, the transients of step 3 in member order. The
   old records are the seven kept records of each member's previous
   group order (163.0), which had the same 14 records per member.
5. At 170.000519 the captain's old cluster and path, the last member's
   old cluster and path, and the last member's new pair (step 2) are
   freed.
6. At 170.030457 the new cluster group (step 1) and the old one of the
   163.0 order are freed, the new one first. Nothing is taken between
   170.006 and 170.06.

#### Which units `AddAssault` takes

`AddAssault(n, type)` works for the attack captain, `AddDefenders(n, type)`
for the defense captain by the same steps. `need` starts at `n`. The units
are met in the order of the AI's own unit list (in `c-SEA-4` at
254.429947: 38997, 41748, 42460, 42894, 33702, 43329, 43414, 42830). The
call ends with true as soon as `need` is 0.

1. **Members first.** Each member of this group of the type lowers `need`
   by 1, whatever it does (ghoul 42460, eating a corpse, counts).
   Two exceptions, read, no case seen:
   - attack group only: a member that is not a hero and has less than half
     of its full life leaves for the defense group and loses its order;
   - a member with a load gets 852660 and is not counted.
2. **Healthy units.** Each other unit of the type, in list order:
   - skipped when it has less than **half of its full life**;
   - skipped when its running order is 851982 or 851983;
   - a unit of one class is skipped unless it is idle or gathering (most
     likely the worker class of the unit data, a guess; the ghoul is not in
     it, no case seen);
   - with a **load** (any amount): it gets 852660 (`AddDefenders`: nothing)
     and is **not counted**; it is free to join at a later call;
   - skipped when it belongs to a captain of the same or a higher rank
     (attack above defense): `AddAssault` takes units of the defense
     group, `AddDefenders` takes none of the attack group;
   - else it leaves its old group, joins this one, gets `move` to the
     captain unit, and `need` falls by 1.
3. **Injured units**, only if `need` is still above 0. The same list once
   more. With `SetIgnoreInjured(true)`, which the melee AI sets at its
   start, a unit below half of its life that passes the tests of step 2 on
   membership, class and order lowers `need` by 1 and gets **nothing**: no
   order, no membership; healthy units are passed over. With
   `SetIgnoreInjured(false)` this pass takes units by step 2 without the
   life test (read, no case seen).
4. `need` still above 0: the call returns false.

`RemoveInjuries` is a different rule: it moves at most one unit, at half
of the life or less ("Which unit `RemoveInjuries` takes" below).

Types with two forms count as one: after each step for the type the same
step is made for its other form (`edoc`/`edcm`, `edot`/`edtm`,
`ohun`/`otbk`, `ospw`/`ospm`, `ugar`/`ugrm`; read, no case seen).

Verified on all 72 calls of `c-SEA-4` from 133.77 to 256.27, every decision
and result. Low life decided three times: 43329 with 102.5 of 330 at
198.431396 and 132.5 at 201.430161, 33702 with 125.0 at 254.429947. The
lowest healthy unit taken had 0.80 of its life, so the limit of one half is
read, not bracketed by cases. The 254.429947 call, `n` = 6:

| Step | Unit | Life | Load | Decision | `need` after |
|---|---|---|---|---|---|
| 1 | 42460 | 219 | 0 | member, counted | 5 |
| 2 | 38997 | 330 | 14 | 852660 | 5 |
| 2 | 41748 | 330 | 8 | 852660 | 5 |
| 2 | 42894 | 263 | 0 | joins | 4 |
| 2 | 33702 | 125 | 0 | skipped, below 165 | 4 |
| 2 | 43329 | 330 | 2 | 852660 | 4 |
| 2 | 43414 | 330 | 0 | joins | 3 |
| 2 | 42830 | 292 | 0 | joins | 2 |
| 3 | 33702 | 125 | 0 | counted, no order | 1 |

Result false. Vector `c-SEA-4.add-assault-125-256.6.tsv`.

#### Units with timed life join the attack captain

A unit of a computer player that gets a timed life or the image buff joins
the player's attack captain at once, if the script has switched this on
with `GroupTimedLife(true)`. Neither being a hero nor the captain of the
caster matters. If the unit is in the computer player's list of units of a
town, it leaves it first (read, no case seen).

Read in `c-SEA-4` at 275.018677 for the two units of a Mirror Image
(SPEC-0040), 37960 and then 41395. Order for each: the unit is made (draw
of the first check delay, draw of the name), entered in the computer
player's lists, `stop` (851972), `stand` (851974), skills, items and
attributes of the hero, buff, member of the captain, `stop`, `stand`. The
start of this `stand` asks the captain as usual: 851986 on the captain unit,
walk with reach 50. Both units walk although they are still hidden. Where
the script's enter event falls was not measured.

#### Which unit `RemoveInjuries` takes

The call looks at the members of the caller's attack captain in member
order (the last to join first) and moves **at most one** of them to the
defense captain:

- left out: heroes, units with timed life, and units of one more kind
  (most likely illusions, a guess);
- left out: a member with more than half of its full life (exactly half
  is not left out);
- of the rest the one with the lowest **part** of its full life leaves; at
  equal parts the first in member order.

Not tested: the order, an attack target, casting, a load, the place, the
retreat state, the ready count. Without a defense captain nothing happens.

The unit that leaves gets one new member record and nothing else: it keeps
its running order and walk until the defense captain gives a group order.
It is the **first** in the member order of the defense captain.

Exception, read, no case seen: when the captain remembers a fountain of
health (one handed by its small range check) and an area of 900 around it
is clear (of enemies, most likely), every member that passes the first two
tests leaves, not only one, and each gets `move` (851986) onto the
fountain.

Verified on all 38 calls of `c-SEA-4` 0 .. 262
(`c-SEA-4.remove-injuries-calls-0-262.tsv`): one unit moved. Human,
259.762299: 38520 with 77.48 of 420 (0.184) leaves; 43219 (0.417) and 42667
(0.462) are below half too and stay. In all other calls every member had
more than half (lowest 0.534).

#### The captain's own agent

A captain has a movement agent of its own: a mover with no unit, at the
captain's point. It is the only member of the "arrival three"'s walk
pair above. Read in `c-SEA-4` (Human defense and attack captains;
vectors
`c-SEA-4.captain-pair-turn-107-151.tsv`,
`c-SEA-4.attack-pair-134.00-134.09.tsv`,
`c-SEA-4.attack-walk-158.06-158.12.tsv`, `c-SEA-4.captain-agent-157.79-158.45.tsv`).

- **Each group order moves it.** Its target is the order's point. For a
  defense or attack order that is the captain's home, often its own
  place. For `AttackMoveKill` (SPEC-0030) it is the target unit's place.
- **`AttackMoveKill` can put it next to a member first.** Read
  twice for the Undead attack captain (`c-SEA-4` 162.431259 and
  201.430161) and once for the Orc one (below):
  - The centre is the mean of the members' places at the call. A walking
    member counts at its order-time cut place (its place moved on to the
    call).
  - The member with the smallest distance to the centre is picked; on
    equal distances the earlier member in member order stays.
  - The agent is put on a free cell centre next to that member, with
    velocity 0, and its walk starts from there in the next update.
  - 162.431259: centre (8845.01, 4848.56), ghoul 43414 at (8988.97,
    4774.38), agent to (9008, 4752).
  - 201.430161: centre (9335.42, 5192.14), ghoul 42460 at (9196.03,
    5104.25), agent from (9093.96, 5261.54) to (9200, 5136). The centre
    and the pick are computed here from the recorded places (vector
    `c-SEA-4.undead-group-tracks-193.60-202.30.tsv`); at 162.431259 they
    were read directly.
  - Which free cell is taken when several touch the member was not read.
  - Third case, Orc attack captain, 211.264709 (vectors
    `c-SEA-4.orc-captain-tracks-211.26-216.02.tsv`,
    `c-SEA-4.orc-captain-records-211.26-215.00.tsv`,
    `c-SEA-4.orc-captain-events-211.00-215.00.tsv`): grunt 43590 at
    (8967.89, 8936.19) is nearest to the mean (9007.05, 8923.57), agent
    from its home (8568.69, 8415.78) to (8944, 8880).
  - **What decides: whether the group is ready.** Every group order
    without an attack target (from `AttackMoveKill`, from the ready
    counting, from the captain's own timer below) first starts the
    agent's walk from where it stands. Then it compares the ready count
    with the member count:
    - **Ready** (all members counted): the members get the order in
      formation (SPEC-0025): one cluster group, then each member. The
      agent stays where it is.
    - **Not ready:** a cluster group is made; a member not yet ordered
      onto the captain unit gets 851988 on the captain unit, a member
      whose order is already on it gets nothing. Then the agent is put
      next to the member and its walk starts a second time. So the event
      has two agent walks (helper, cluster, path each, helper freed at
      once), with the cluster group between them. A group that got no
      member goes at the next update cycle.
    - Undead 201.430161: 5 of 7 ready, the same two walks (88132 ..
      88134, 88154 .. 88156), the group 88135 and the Crypt Lord's order
      between them. Orc 211.264709: 0 of 3 ready, all three already on
      `move` to the captain from `AddAssault`, so no member order.
    - The Human call of 157.765961 left the agent at its own place, which
      fits a ready group; its count was not read.
    - More conditions of the placing (read, no case seen): the AI runs
      in melee mode, the captain has no attack target, and two more
      target slots of the AI are empty (meaning not identified).
- **When a member gets the order in full, and when in short form.** The
  choice is made per member. `InitAssault` and the unit target of
  `AttackMoveKill` do not matter by themselves. "Ready" is the test above
  (members inside the inner range against all members).
  - **Ready group (formation order).** A member keeps its running order
    when that order has the same kind as the group order and its point is
    less than 200 from the group's new point (the limit is read as 40000,
    taken as a squared distance; seen with equal points and at 166.6, the
    five footmen at 241.500000 below). An order on
    a unit has no point, so it never matches. A keeping member takes one
    new order record (the queued order behind the running one; the
    previous such record goes) and no search is made. Any other member
    gets the order in full.
  - Human attack captain, `c-SEA-4` 241.500000 (vector
    `c-SEA-4.human-captain-events-235.00-260.00.tsv`): the switch from
    39976 (10780, -8834) to 39946 (10823, -8995). The five footmen hold
    851983 to the old point, 166.6 away, and take one record each. The
    Blood Mage was given `smart` on an item just before in the same check
    ("Heroes take items"), so its running order has another kind and it
    gets 851983 on 39946 in full. The pick-up is not carried out.
  - **Group not ready.** A member whose order is already on the captain
    unit gets nothing, not even a record. Any other member gets 851988 on
    the captain unit in full. There is no short form here.
  - The order to the captain unit has the kind of the captain's last group
    order: 851988 when it attacks, `move` (851986) after it was sent home.
  - While the retreat state (`CaptainRetreating`) is set there is no
    ready test: each member gets `move` to the home point.
  - So the full form comes at each change between the two: from formation
    to the captain when a new member joins, and back when the last member
    is counted.
  - Orc attack captain, `c-SEA-4` 230.0 .. 260.0 (vector
    `c-SEA-4.orc-captain-events-230.00-260.00.tsv`):
    - 232.266037 and 232.999512, 3 of 3 ready, members already on 851988
      to (3630.5, 5081.5): short form.
    - 235.264801: headhunter 43593 joins, 3 of 4 ready. 43590, 38455 and
      43647 hold the formation order, so each gets the full order onto the
      captain. 43593 has just got `move` on the captain: nothing more.
    - 235.998276 .. 253.995850, 3 of 4: only the agent walks, twice each
      time; members get nothing.
    - 254.0: 43593 is counted, 4 of 4: formation order, in full.
    - 256.265320: headhunter 38423 joins, 4 of 5: again in full onto the
      captain.
  - **An attacking member keeps what it does** when the group order is an
    attack-move, wherever its own order points: it takes the one record
    only. Seen at 275.197754: headhunter 38423, which had just taken
    42894, keeps 851983 to a point 350 from the new one, and Blademaster
    43647 fights 42894 without any order.
  - Also read, no case seen: a member that is boarding a transport
    (852043) or on order 851985 keeps its order.
  - Orc attack captain, `c-SEA-4` 275.197754 and 275.625549 (vectors
    `c-SEA-4.orc-group-steps-275.197-275.626.tsv`,
    `c-SEA-4.orc-members-tracks-275.14-275.70.tsv`). The hero's own check
    finds 42894 and reports it.
    - Step 5 offers it to all six in member order, before the target
      changes. 38423 is on the attack-move (851983) without a target and
      in range: it takes 42894 with its own walk (reach 450). 37960,
      43593, 43590 and 38455 are on `move` (851986) to the captain unit:
      they are alerted and take nothing, at any distance.
      The rule by order is in SPEC-0048, "An offer refused by the
      unit's order"; the AI move (851988) refuses too.
    - 42894 becomes the target. The captain unit is 289.5 away: its walk
      comes first, then the cluster group and the members. 37960, 43593,
      43590 and 38455 get 851983 in full, 38423 and 43647 one record.
    - The group step offers 42894 to all six again. 37960, now on the
      attack-move, takes it. 43593, 43590 and 38455 are over 4000 away.
    - 275.625549, the captain's agent arrives (213.7 away): members first.
      All six keep their orders (the new point is 87.6 from the old one)
      and take one record each. The offer changes nothing. Then the
      captain's watch walk.
- **Records of the full order to the captain** (vector
  `c-SEA-4.orc-captain-records-235.264801.tsv`, 98281 .. 98352):
  - A joining member: member entry, stop order (order, task action, task),
    then `move` on the captain unit: order target, task action, task order
    parameter, three tasks, task target, five tasks, task action, walk
    helper (freed at once), cluster, path.
  - The agent's walk (helper, cluster, path), the cluster group and one
    walk helper for the group.
  - Per member 14 records, as in the formation order but with a task
    target in place of the task point: order target, task action, task
    action, task order parameter, two tasks, task target, five tasks, task
    action, order. The last member has the group's one cluster and path
    before its order, and the group's helper goes there.
  - The agent's second walk (helper, cluster, path).
  - The clean-up 0.0001 s later goes unit by unit in the order the units
    were ordered. Per member: the old order record, the new second record
    (task action), the six records left of the old order (its order target,
    second task action, task order parameter, two tasks, task point)
    backwards, then the new last task action and the five tasks before it
    backwards. What stays: order target, second task action, task order
    parameter, two tasks, task target, order.
  - The joining member: old member entry, old order record, the stop
    order's task action, the old order backwards, the stop order's task
    and order, then the new last task action and five tasks backwards.
- **Members leave and join.** A new unit goes to the defense captain
  first: 43593 at 229.263031 (trained) got `move` on it, was counted at
  233.0 and 234.0 and got that captain's group order at 234.0.
  `AddAssault(1, ohun)` of 235.264801 took it out and gave it to the
  attack captain. 38423 went the same way at 256.265320, with
  `AddAssault(2, ohun)`. A member that leaves the outer range is no longer
  counted there (43593 at 250.0, back at 251.0); it stays a member.
- **The attack captain is turned to an enemy at the base.** At 242.873489
  and 245.873489, 3.0 s apart, the Orc captain on its way got a group
  order to the place of an Undead ghoul: 42830 at (9847.34, 7677.43), then
  33702 at (9346.39, 7536.74). It came from the alarm of Orc Burrow 41919
  (range 800, period 3.0 s; SPEC-0026, "The later alarm checks"). The
  agent walked toward that place until the next `AttackMoveKill` or timer
  drop; the members, not ready, got nothing.
  The rule, and why the Orc defense captain got nothing visible, are in
  "An enemy at the base: which captain goes".
- **The captain's own 1.0 s timer drops a target it cannot see.** Each
  captain has a timer of its own, period 1.0 s (Orc: 210.995270,
  211.998184, 212.996109, 213.999023, 214.996948; queue time the whole
  second). It is not one of the range checks and at a whole second it
  came before them. While the captain holds the unit given by
  `AttackMoveKill`, the timer tests that unit. If it is dead or (most
  likely) not visible to the captain's player, the captain forgets the
  unit and gives the group order again to the point the unit had at
  `AttackMoveKill`. Later runs find no unit and do nothing, until the
  script calls `AttackMoveKill` again.
  - `c-SEA-4`, creep 36371 at (3630.5, 5081.5): called at 211.264709,
    dropped at 211.998184; called again at 214.263474, dropped at
    214.996948.
  - 211.998184, 0 of 3 ready: agent walk from (8844.49, 8872.91), cluster
    group, agent back to (8944, 8880), second agent walk.
  - 212.000000 (queue 212.003174), the inner check (range 875, changed
    from 1100): 38455, 43590 and 43647 are counted, the third makes the
    group ready, and the group order follows at once: agent walk from
    (8943.62, 8880), cluster group, one walk helper for the whole group,
    then per member (43590, 38455, 43647) 14 records: order target, task
    action, task action, task order parameter, two tasks, task point,
    five tasks, task action, order. The last member has the group's one
    cluster and path before its order. The helper goes before that
    order.
  - 214.263474 and 214.996948, 3 of 3 ready: agent walk, cluster group and
    one new order record per member, which keeps its running order. The
    group holds no cluster and goes at the next cycle.
  - The agent's speed follows the ready state (SPEC-0025): 208.37 =
    270 * (68 + 3) / 92 before 212.0, 270 after.
- **Group search first.** In the order's tick, the walk pair's update
  makes a high-level search with limit 5000 from the captain's point to
  the target (`c-SEA-4` 134.000381: cost 5001, the limit hit). That
  search counts in the player's 5000/800 table.
- **Then its own walk, like a unit's** (SPEC-0020, SPEC-0021): a
  high-level search with limit 400 and a local search, both size class
  0, run when the player's tables allow. At 134.0 and 152.0 the 5000/800
  table was over 800, so they ran at the next window reset.
  - 157.790909, in the tick after `AttackMoveKill` of 157.765961: from
    (8330.23, -9491.96), the high-level search to the target (2398,
    -8431) gives the segment goal (7664, -9168). The local path to it
    has 22 points, first aim index 20.
- **Turn, then go.** It turns in place by 0.4 rad per update toward its
  aim, without stepping (0 -> 0.4 -> ... -> 2.8 -> 2.9915 at 157.790909
  .. 158.000473). In the next update it takes its velocity without a
  step (158.030411), then it steps every update from 158.060349.
  - Speed 270 here. All members walk at 270 except the Blood Mage
    (320), so most likely it takes the group's slowest speed; this is
    not read.
  - Its aim choice is the unit one: 158.090286, index 20 -> 16, line
    tests of size class 0.
  - At every update the start window of SPEC-0018 applies with the
    agent's own values: turn rate 0.4 rad, window (`propWin`) 0.1 rad.
    When the direction to its aim (from its place) differs from its
    heading by less than 0.1, it walks in that update with that
    direction as its heading (re-aims and small corners); otherwise it
    stands that update (velocity 0) and turns by at most 0.4, and walks
    from the first update that passes the test. Read for both attack
    captains' agents (Human and Undead; both hold 6.25 / 8.4375 or
    6.8784 / 0.4 / 0.1 as reach / speed / turn rate / window): Human
    158.090286 (0.088) walks on, 159.202972 (0.27) stands, 161.842483
    (0.16) stands, 180.708252 (0.017) and 181.222183 (0.056) walk on,
    180.862930 (0.137) and 181.341934 (0.109) stand; Undead 162.531052
    (aim from path point 23 to the end point (689.5, 537.5) in line,
    0.2066) stands with velocity 0, turns to 0.2107 and walks at
    162.560989.
  - When it has nothing to do (the target is its own place, no turn
    needed), it leaves the walk pair at once, and the pair is freed at
    the next check (152.092758).
- **Update order.** It updates every update tick. In a group walk it comes
  after all of its group's members. When the members walk to it on their
  own orders, the newest walk steps first: after the order of 201.430161
  (`c-SEA-4`) the agent came before all members in all 37 update ticks of
  201.47 .. 202.55.
- **In the cells.** Its collision is 0 (size class 0), for both the
  Human and the Undead captain, whatever the members: its footprint is
  the one cell of its place (floor(world / 32)), with one current
  entry (kind 01), updated at its own update. After it crosses into a
  new cell, the cell it left keeps a pair of its entries (gone, then
  present) until the next clean-up of the grid, about every 0.1 s
  (SPEC-0021, "The entries of a unit in the cells"), also while it
  stands (`c-SEA-4` Undead agent: pair in (714, 561), current entry in
  (715, 562) from 170.000519 to past 170.09). The pair never shows the
  agent, so only the current cell counts. The entry carries the
  moving flag while it walks.
  - Members' look-aheads meet it like a moving unit's entry. At
    158.120224 footman 41519's look-ahead found it in cell (643, 87),
    from its 158.090286 place, and the footman was blocked.
  - In the same update the captain's agent got the blocker's wait: its
    path waits 20 updates (19, 18, ... counted down at its own
    updates). It stands, turning toward its aim (heading 2.6799) while
    it waits.
  - For local searches it is like any unit: while it moves it is
    passed by; standing (velocity 0) its current cell is closed. At
    170.000519 (`c-SEA-4`, standing after the re-order) the Crypt
    Lord's and ghoul 43414's searches went round cell (715, 562), while
    the Crypt Lord's path covered (714, 561), the cell with the pair
    (vectors `c-SEA-4.cryptlord-search-170.0005.tsv`,
    `c-SEA-4.ghoul43414-169.97-170.42.tsv`).
- **Arrival near the target.** When the agent comes within its reach
  (6.25 cells = 200) of the point it walks to, an arrival event of the
  agent follows (queue time just after that update). At it the captain
  takes, in this order: a new cluster group (context: its target), one
  record per member in group order, each holding that member's current
  order, then a walk for its agent (helper freed at once, cluster at
  the agent's place, path to the target's place). `c-SEA-4` Undead
  captain, attack on creep 35748: the agent stopped at (719.70, 567.81)
  cells, 6.16 cells from the creep at (722.97, 573.03) (6.40 at the
  update before); event at 170.928589 (queue 170.933578), records
  77549 .. 77559, 77557 freed at once (vector
  `c-SEA-4.captain-arrival-170.93.tsv`). The member records and the
  new walk stay (not freed by 170.97).
  The same reach test is made against a waypoint of its high-level
  path, and there it only ends the segment: it stands that update, the
  test point becomes the next goal, and it searches at its next
  update (SPEC-0020, "End of a walk within its reach distance"). Read in
  `c-SEA-4`, Undead captain on the way home (reach 15.625 cells = 500,
  speed 15.625): 189.679596 15.744 from the waypoint (10224, 5616), walks
  on; 189.709534 15.276, stands; 189.739471 search, test point now (9456,
  5360) (vector `c-SEA-4.undead-home-agents-188.51-190.19.tsv`).
- **When the cluster group is freed.** The group counts the clusters
  that belong to it: the clusters of members' move requests made
  through the group order. Members that keep their current order add
  none. Each update cycle (SPEC-0020 step 4, one every 6 ticks) starts
  with a pass over all cluster groups, before any cluster step. A
  group that holds no cluster at that pass is freed. The pass skips
  the cycle that made the group, since the group did not exist yet at
  its start. A cluster that ends in a cycle (its walk given up or
  replaced) leaves the group only at its own cluster step, after that
  cycle's group pass. So the group is freed one cycle after its last
  cluster ends, and at the first cycle after the arrival if it never
  had one. In that pass the group goes before the cycle's cluster
  steps, which free the captain's old walk (cluster and path, path
  first).
  - 170.928589 (queue 170.933578): group 77549 has no cluster. It is
    freed at the next cycle, 170.963516 (queue 170.963577). Then the
    walk of the 170.0 re-order is freed.
  - 179.480804 (queue 179.483231): group 79809 holds ghoul 43329's
    move-request cluster 79826. The cycle at 179.510742 (queue
    179.513229) passes the group while 79826 is still in it. 79826 is
    then freed at its cluster step, because 43329's new acquisition
    walk replaces it. The group is freed at the next cycle, 179.540680
    (queue 179.543228).
- **Chasing its target.** With a unit as target the agent walks by the
  chase rule of SPEC-0019, "Chasing a moving target", like any
  attacker. Read in `c-SEA-4`, Human attack captain on murloc 36720,
  188.45 .. 200.10 (vectors
  `c-SEA-4.human-captain-agent-188.45-200.10.tsv`,
  `c-SEA-4.human-captain-agent-goals-188.45-200.10.tsv`).
  - The renewal comes every 17 updates from the first update of the
    walk, whether the agent stands or walks. It takes the target's place
    after the target's step of that update; in another 64 square than
    the goal it is the new goal. Neither a stop at the target nor a start
    makes a new walk: the walk of 191.630539 was the same one up to
    199.788574.
  - Its reach is 200 plus the target's collision size (231 here) for a
    walk that only keeps watch, 200 for one that ends with an arrival
    ("The group step" below),
    measured to the goal and not to the target's present place. A new
    goal within reach: it only turns (192.648422, 194.180237,
    195.712051). A new goal out of reach: both searches in that update
    and a start (196.220993, 318.42 away). So a target that walks out of
    the reach between two renewals leaves the agent standing up to the
    renewal: it stood at (2819.41, -8237.25) from 196.580246 (229.83 from
    its goal) to 196.729935.
  - **Slower behind a slow target.** The 0.95 rule of SPEC-0025 ("Group
    speed") also holds for a watching walk of the agent ("The group step"
    below), with the target unit as the leader: while the target walks
    slower than the agent and the agent's next place is within its reach
    plus 4 cells (128) of its goal, the agent walks at 0.95 times the
    target's speed. `c-SEA-4` Undead agent (270) behind peon 41863 (190),
    reach 216, goal 238 .. 233 away: 180.5 at all seven walking updates
    271.636108 .. 271.815186 (vector
    `c-SEA-4.undead-captain-agent-270.97-272.03.tsv`). The walk that ends
    with an arrival is not marked for the rule (its speed behind a slow
    target was not seen).
  - While it walks, a new goal means new searches in the same update; it
    stands and turns for one or more updates if the new aim is not
    within its start window of 0.1.
  - The same window counts when it goes on to the next point of its local
    path. In the update whose next place is within 15.68 of the aim, it
    takes that place, turns by up to 0.4 toward the next aim and has
    velocity 0 if the heading *before* that turn was 0.1 or more off,
    even when the turn is finished in the same update. `c-SEA-4` Undead
    agent, 278.958374: at (9173.55, 8195.17), 13.97 from the aim
    (9168, 8208), next aim (9168, 8240) 0.285 off: heading exact at once,
    but no step in the next update. 279.525452: 0.56 off, two standing
    updates.
  - Its look-ahead follows SPEC-0021 with its own footprint of one cell.
    `c-SEA-4` 278.988220: cell (670, 641) ahead is covered by ghoul 42830
    (2 x 2 cells, walking at 270, its update comes later in the tick, so
    it counts at its old place). The agent has velocity 0 at that
    moment, so the ghoul is not slower and the agent waits 5 updates
    (278.988220 .. 279.107605), turning to its goal from the second on.
    It looks again at 279.137451, turns back to its aim (three updates)
    and walks at 279.226990. Vector
    `c-SEA-4.undead-captain-agent-278.29-279.62.tsv`.
  - A captain order on a target (190.0, 190.248413, 191.241348,
    191.600601) makes a new walk with its own count of 17 updates.
- **Members.** Each member makes its own searches to its own point of
  the group order (for example 41519 to (7591.52, -9118.77) at
  157.790909). They do not follow the captain's agent.

#### The group step: walk first or members first

Every group step on a target (re-order, steps 1a and 5, the captain's
arrival) makes one test at its start: is the captain unit within 200 of
the target, with the target's collision size added (limit 231 for the
murlocs of `c-SEA-4`)? Whether the captain is walking and how the step
was started play no part. Read for all nine steps of the Human attack
captain 180.45 .. 191.65 (vector
`c-SEA-4.human-group-steps-180.45-191.65.tsv`).

- **Outside:** the captain's walk (helper, cluster, path) comes first,
  then the cluster group and the members. This walk ends with an
  arrival event, unless a later step replaces it.
  Its reach is 200 without the target's collision size, and its arrival
  is the reach test of SPEC-0020: at an update whose next place is within
  200 of the goal the agent takes that place and stops; the arrival event
  comes at the first update at which it is also turned to the goal (0.2).
  `c-SEA-4` Undead, walk of 277.0 on Blademaster 43647, goal (9000.14,
  8271.11): 278.207245 201.4 away, walks; 278.237091 195.3 away at
  (9176.76, 8187.77), stops, 0.72 off, turns 0.4 per update; 278.296783
  arrival. The walk the step then starts (within) has reach 232 (vector
  `c-SEA-4.undead-captain-agent-277.06-278.33.tsv`).
- **Within:** the cluster group and the members come first, then the
  captain's walk records. This walk only keeps watch on the target: it
  has no arrival event. When the target gets out of range the captain
  gives the group order again (rule read, not seen here).

The step at an arrival makes the same test with the places of that moment.
When the target still stands near the walk's goal it is "members first", and no
second arrival follows. When the target has moved out of the limit, the step is
"walk first" again, with a new arrival later: `c-SEA-4` Orc attack captain,
arrival of 281.445557 at (9123.71, 8054.01), target Crypt Lord 43213 at
(8857.08, 7669.88), 467 away: the walk's records come first, then the group
and the members.

| Time | Target | Distance | Order |
|---|---|---|---|
| 180.500000 | 36818 | 432.1 | walk first |
| 181.000000 | 36720 | 424.2 | walk first |
| 181.102432 | 36818 | 333.5 | walk first |
| 181.671249 (arrival) | 36818 | 196.5 | members first |
| 183.352753 | 36720 | 175.4 | members first |
| 190.000000 | 36818 | 111.3 | members first |
| 190.248413 | 36720 | 61.5 | members first |
| 191.241348 | 36758 | 105.7 | members first |
| 191.600601 | 36720 | 61.5 | members first |

**The members' attack targets.** After the member records, the step
offers the target to each member's attack, in group order. The answer is
the one to a call for help (SPEC-0019), with the target rating of
SPEC-0048:

- a member that can move takes nothing when the target is too far from
  it. The limit is most likely 2000 plus both collision sizes (`collision`
  of `UnitBalance.slk`: 63 for a ghoul and a headhunter or troll). The
  cases bracket it between 2049 and 2183: at 275.197754 headhunter 38423,
  2054 away before its step of that moment and 2049 after it, takes ghoul
  42894. `c-SEA-4`
  ghoul 42830, without a target, offered 39916 as the captain's target: at
  220.575348 it was 2182.9 away and took nothing (twice), at 221.418594
  1991.7 away and took it (vector
  `c-SEA-4.undead-captain-events-219.85-223.50.tsv`);
- a member without an attack target takes it;
- a member with one takes it only if it rates higher than its current
  target;
- a member that cannot move (41519, most likely ensnared) takes it only
  within its attack range
  (190.0 .. 191.6: out of range, it took nothing);
- a member that is casting takes nothing (the Blood Mage at 181.671249,
  ghoul 42460 at 253.392105).

A member that takes it does so in the same tick, without a reaction delay,
and whether it was the one that was hit plays no part. `c-SEA-4`
253.392105, target Orc Burrow 41919: beetle 43808 (679 away) takes it;
beetle 39552 (2484 away) and the Crypt Lord (2653) are too far.

A switch takes the records of an acquisition. At 183.352753 footman
42667 left 36788, which was in range and attacking it, for 36720, out of
range: 36720 attacked the Blood Mage, and part 14 ("attacks an allied
hero") ranks above "in range" (part 16). At 190.248413 no member
switched. 43219 kept 36818 by part 16; 42667 and the Blood Mage, with
both enemies in range, kept it by part 21 (life below 100).

#### The captain's agent arrives: the group order again

When the captain's own agent arrives near its target (the arrival
event of its walk), the captain gives its group order again: the
attack on its target, to the target's place. Read in `c-SEA-4` at
179.480804, troll 40672 (vector `c-SEA-4.captain-arrival-179.48-records.tsv`).

- Every member gets a new captain order record, in member order
  (42830, 43414, 43329, 42894, Crypt Lord, 33702, 42460). The previous
  ones (of 177.569778) are freed at the end of the tick.
- A member whose order is still the group's attack keeps it.
- Ghoul 43329 was on its move away (851986, "Computer units moving
  away when hit"), so it gets the attack again in full:
  - order target and order (851983 to (10984.75, 6016.25)), attack
    order parts and a move request walk;
  - then at once its acquisition of 40672 and that walk.
  - Its move-away order's records go at the end of the tick.
- Then the captain's agent starts a new walk.
- The arrival ended 43329's flee only because the order replaced it.
  Its own move (to (10169.94, 5952.16)) had not ended.

#### The captain's home and the return home

**The home.** Each computer player gets its captains when its AI
starts (`CreateCaptains`, at 0.0 in `c-SEA-4`, one call per AI). The
scripts of `c-SEA-4` never call `SetCaptainHome`, `CaptainGoHome`,
`CaptainAtGoal`, `CaptainIsHome`, `TeleportCaptain` or
`ResetCaptainLocs` (all captain natives read, 0 .. 210). The homes
come from the player's town hall and the nearest gold mine (matches all
three races of `c-SEA-4` to 0.01):

- attack home = hall - 300 x unit(mine - hall);
- defense home = the midpoint of hall and mine.

The last bits of the attack home need the game's own division (SPEC-0004):
Undead (8643.8604, 5073.1055), Human (8330.2344, -9491.9648), night elf
(8465.6279, -6452.1201). An ordinary division gives (8643.8594, 5073.1099)
for the Undead.

| player | hall | mine | attack home |
|---|---|---|---|
| Human | (8576, -9664) | (9216, -10112) | (8330.23, -9491.96) |
| Undead | (8768, 4800) | (9088, 4096) | (8643.86, 5073.11) |
| Night elf | (8640, -6208) | (8960, -5760) | (8465.63, -6452.12) |

Which mine is used when there are several, and when the home is
computed (at the captains' creation, or again when the hall changes),
were not read.

**The target dies.** Read in `c-SEA-4` at 232.360840 (troll 39916,
target of the Undead attack captain; next target 35710) and again at
234.616150 (35710; next target 40034). In the event of the death:

1. The captain visits its members in group order. Each member whose
   attack target is the dead unit gets `stop` (851974): 3 records
   (order, task action, task). The others get nothing.
2. The stop ends at once and leaves the member without an order, so rule
   2 of "A member without an order" (below) runs for it before the next
   member is visited. The captain's target is still the dead unit. A
   member with a life above 100 gets the attack order (851983) to the
   dead unit's place, with a walk: 15 records. A member with 100 or
   less gets nothing and stays without an order.
3. Then the next target becomes the target, the next-target slot is
   empty, and the group step follows on the new target ("The group
   step", walk first or members first by the distance).
   The agent's goal can be another unit ("Which unit the agent goes to").
4. In that step a member that is attacking (also on its way under an
   attack order) gets the member record only and keeps the order to the
   dead unit's place. A member without an order gets the full order, 14
   records.
5. The step offers the new target to every member in group order; each
   takes it with 7 records (two tasks, two task targets, walk), except
   the held 42830, which takes nothing.
6. The dead unit's own order ends: 10 records.

| member | life | target before | step 2 | group step |
|---|---|---|---|---|
| 42894 | 261 | 39916 | attack, 15 records | record only |
| 43414 | 330 | 39916 | attack, 15 records | record only |
| 33702 | 287 | 39916 | attack, 15 records | record only |
| 42460 | 55 | 39916 | nothing (life) | full order |
| beetle 39552 | 95.36 | 39916 | nothing (life) | full order |
| 42830 | - | none, held by Ensnare | not visited | full order |
| Crypt Lord 43213 | 651.77 | 39916 | attack, 15 records | record only |

At 234.616150 the beetle (95.36) again gets the stop only. 42460 is on
its move away (851986) without a target there: no stop, full order in
the group step. The step is walk first there (368.5 from the target,
limit 232) and members first at 232.360840 (216.4). Vector:
`c-SEA-4.troll39916-death-232.360-records.tsv`.

The same steps at the death of a building, `c-SEA-4` 276.565704 (Orc Burrow
41919, next target peon 42019 at (8262, 7858)):

- 42830, 42460 and Crypt Lord 43213, whose hit it was, attacked the burrow:
  stop, then the attack order to (9312, 8160). In the group step they keep it.
- Beetle 39552 (life 78.8) attacked it too: stop only, then the full order of
  the group step to the place of 42019.
- 43414 and 42894 had hero 43647 as target: not visited, record only.
- All six are offered 42019 and nobody takes it, though it is only 870 to
  1250 away. Most likely it is not visible to the Undead player (SPEC-0019;
  the fog cell was not read).
- At 276.575653 the own checks come (0.01 s after the target was lost).
  42830 is first, finds hero 43647 and reports it. The captain takes the hero
  as target, 42019 becomes the next one, and the group step offers the hero to
  all: 42460, 39552 and 43213 take it. Their own checks run after that in the
  same tick and keep it.

Vectors: `c-SEA-4.burrow41919-death-records-276.56-276.71.tsv`,
`c-SEA-4.burrow41919-death-tracks-276.52-277.10.tsv`.

**Which unit the agent goes to.** The dead unit is compared with the
captain's goal unit: the enemy the AI keeps ("An enemy at the base", only
with a melee AI), and without one the unit of `AttackMoveKill`.

- The dead unit is not the goal unit: the agent goes to the new target.
- It is the goal unit: the new target replaces the unit of `AttackMoveKill`,
  and the agent goes to the goal unit chosen again. That is the new target,
  except when the AI keeps an enemy. The kept enemy still comes first, and
  when it is the dead unit itself the AI forgets it only after this step.

The place and state of the agent play no part. They only decide between
walk first and members first (limit 232 for these trolls).

| World | Dead | Unit of `AttackMoveKill` | Kept | Goal | Distance | Step |
|---|---|---|---|---|---|---|
| 177.569778 | 35748 | not read | not read | new, 40672 | 277.0 | walk |
| 183.108261 | 40672 | 40672 | not read | new, 40642 | 240.4 | walk |
| 232.360840 | 39916 | 35710 | not read | new, 35710 | 216.4 | members first |
| 234.616150 | 35710 | 35710 | not read | new, 40034 | 368.5 | walk |
| 241.117630 | 35938 | 35938 | not read | new, 39976 | 330.1 | walk |
| 249.939285 | 39946 | 39976 | 39946 | dead, 39946 | 99.6 | members first |

Where "not read" stands the goal shows that the dead unit was not kept. At
249.939285 the AI kept 39946 since the report of 249.540115.

The goal is the unit, also when it is dead: from 249.949265 to 255.198349
every reach test of the agent takes the place (10725.27, -9039.10), reach
232, until the captain is sent home at 255.213318. The agent stands, and it
does not turn, because its heading 6.000998 is 0.05 from that direction
(limit 0.2). That heading is from 248.751755, towards 39946 at (10741.42,
-9038.42). The new target 39976 does not matter to it.

The members do not depend on this: their orders and the offer use the
captain's target. At 249.939285 38520 gets (10780, -8834), the place of 39976.

**Who is told of the death first.** Read in `c-SEA-4` at the three deaths of
241.117630, 249.939285 and 255.213318; vector
`c-SEA-4.target-death-order-240.88-255.22.tsv`.

The death reaches everything that watches the dead unit one after another,
in the order in which it began to watch: a unit when it took it as attack
target, a captain when it became its target or next target. So it matters
who came first, the member or the captain:

- **The member took the target after the captain** (the usual case: the
  captain offered it). The captain is told while the member still has the
  dead unit as target: steps 1 and 2 above, whatever the state of its swing.
  Also in its backswing it gets the stop and the attack order at once.
- **The member took it before the captain.** Its attack has ended by itself
  when the captain asks, so it has no target and gets no stop. It keeps its
  order and its point, and takes the order up again as in SPEC-0019, "When
  the target dies": at once, or at the end of its backswing. A swing that
  has not hit is lost, with its cooldown.

At 249.939285 (39946 dies; the captain took it at 241.500000):

| member | took 39946 | order, point | swing | what it gets |
|---|---|---|---|---|
| 42456 | 241.127609 | 851983, (10693, -8988.25) | hit 249.879410, in backswing | nothing now; record only; refuses the offer |
| 41519 | 241.127609 | 851983, (10693, -8988.25) | began 249.470261, no hit yet | walk to its point; record only; takes 39976 |
| 42667 | 246.127213 | 851983, (10780, -8834) | hits now | stop, attack order; record only; takes 39976 |
| 42608 | 241.500000, offered by the captain | 851983, (10823, -8995) | hit 249.365479, in backswing | the same |
| 43219 | target 39976 | 851983, (10693, -8988.25) | - | record only |
| 38520 | no target, held | 851988 on the captain unit | - | full order |

- 41519: the walk of its order (3 records) is replaced in the same tick by
  the chase of 39976 that the captain offers (7 records). It searches at
  249.949265, reaches the range at 250.548019 and swings at once: hit at
  251.046982.
- 42456: a unit whose attack has ended but whose backswing still runs does
  not take the offered target. The backswing ends at 250.378372: the walk of
  its order (the 3 records). 0.01 s later its own check finds 39976 (the 7
  records).

At 241.117630 and 255.213318 all members with the dead unit as target had
taken it after their captain, and all got the stop. At 255.213318 this is
also seen with two captains: the Human defense captain is told after the
attack captain, and its members 38346 and 38799 get their stop only then.
39976 was the attack captain's target, then its next target, then its target
again; 43219 had it since 241.117630 and still came after the captain.

**A captain keeps its place, a member loses it.** Read in `c-SEA-4` at every
update of 268.5 .. 291.92; vector
`c-SEA-4.death-watch-order-268.50-291.92.tsv`.

- A captain begins to watch a unit when it first makes it its target or its
  next target. It keeps watching when it replaces the unit in both slots, and
  it keeps its place when it takes the unit again. The place is lost when the
  captain's 1.0 s timer drops the unit (42830, Orc defense captain, at
  248.996246: seen once).
- A member watches its attack target only while it has it. When it takes
  another target it leaves the order, and when it comes back it goes to the
  end.
- An offer of the target that a member already has changes nothing: at
  288.867310, 290.000000 and 291.498749 no such member moved.

Example, ghoul 42460, which dies at 291.906647. The attack captain watches it
since 280.000000 (target for a moment, then next target), also between
289.454285 and 290.000000, when its slots hold 39552 and 42830. The defense
captain watches it since 286.500000 (next target). All members left it by
288.867310 and came back from 289.509003 on. The order at the death: attack
captain, defense captain, 38423, 43590, 38455, 43647, 37960, 43593, 40122.

**The dead unit was only the next target.** Same death, Orc defense captain:
target 39552 (alive), next target 42460, one member, 40122, which attacks
42460. In the event of the death:

1. 40122 has the dead unit as target: stop, then the attack order 851983 to
   the present place of the captain's target, (9008.043, 7996.994).
2. The next-target slot is emptied. The target stays.
3. Nothing else: no group order, no group step, no offer, no walk of the
   agent, which stands at (9055.996, 7894.834).

At 291.916595 the own check of 40122 finds ghoul 42894 and reports it; the
slot is empty, so 42894 becomes the next target.

**Nothing, record only or full order.** A member that is casting (also
while it eats with Cannibalize) is left out of the group step: no record and
no order. Read in `c-SEA-4` for ghoul 42460 at 253.392105, 254.429947 and
254.998764. The range and its life are not looked at for this. The home and
follow orders have no such test: there the order waits behind the cast (one
order record for 42460 at 241.117630, 244.000000 twice, 246.000000 and
247.000000).

Any other member gets the record only when one of these holds:

- the step gives the attack order and the member is attacking or on an
  attack walk;
- it already has the order the step gives, to a place near the new one.
  Ghoul 42830 (held, no target, attack order kept): new place 154.6 from
  the old one: record only (234.616150); 312.4 away: full order
  (232.360840). The limit is 200: nearer than that is "near" (value read;
  the two cases agree). Another order never counts: 38520 at 249.939285
  has 851988, the step gives 851983, so it gets the full order;
- it has one of two other orders (not looked at).

**The AI move (851988) of a member with mana.** When the order starts, the
unit's present mana and its type are looked at:

- mana 0, or a real hero: the unit walks and makes no checks of its own for
  enemies while it has this order;
- mana above 0 and no hero, or an image of a hero: the unit keeps its own
  checks (SPEC-0019), the first one 0.01 s after the order, then every
  0.5 s.

The records of the order differ by one. Both have order target, task action,
task action, task order parameter, two tasks, task point; then the first kind
has five tasks and a task action, the second four tasks and a task action,
then the order. The tasks after the task point and the first task action are
freed at the end of the tick. 295.622498: image 37960 (mana 115 at its last
change, rising) is of the second kind; hero 43647 (mana 115 likewise),
headhunters 38423, 43593 and grunts 43590, 38455 (mana 0) are of the first.
A non-hero with mana was read, not seen. The attack-move (851983) has the same six
records for all six members: three tasks, task action, task, task order
parameter.

In 295.62 .. 296.6 only the image checks (295.632446, 296.129883, 296.632294)
and finds nothing; no member has an attack target. At 299.134399 the image's
check finds ghoul 43414; the captain takes it as target and offers it to all
six in the same event. Vectors:
`c-SEA-4.orc-base-fight-tracks-296.00-300.00.tsv`,
`c-SEA-4.orc-attack-group-tracks-295.60-296.60.tsv`.

**The target dies and there is no next target.** `c-SEA-4`
188.502045 (queue 188.502960): troll 40642, the Undead attack
captain's target, dies; the captain's next-target slot is empty (the
case with a next target is under "The next target" above).

1. The captain's agent walk: helper (freed at once), cluster, path.
2. One order-target record (kept).
3. Each member in turn gets a full `move` (851986) to the attack home,
   in this order: 43414, 43329, 42894, the Crypt Lord, 33702, 42460.
   Per member: order target, task action, task action, task order
   parameter, three tasks, task point, five tasks, task action
   (14 records), then a walk (helper freed at once, cluster, path).
   All six had the group's attack-move to the troll's place before.
4. The dead troll's own order is cleared: task action, eight tasks,
   task action.
5. A place entry of the last walk (four records under one creation
   number).
6. At the end of the tick, per member: the second and the last task
   action and the five tasks after the task point (43414: 83548,
   83560 .. 83555), then the troll's ten records.

Not sent home: ghoul 42830, which was casting Cannibalize (order
852188), and the beetle 39552 (a summon of the Crypt Lord; it kept its
attack-move). The beetle is a member and is counted; the home order
leaves out members that have the timed life buff (the rule was read, the
buff on the beetle was not looked at; its summon duration is 0 in the
data). There is no group walk, no member records and no new target.
Vector: `c-SEA-4.troll40642-death-188.502-records.tsv`.

**After that** (`c-SEA-4`, Undead; vectors
`c-SEA-4.undead-return-home-188.4-202.tsv`,
`c-SEA-4.captain-natives-0-210.tsv`):

- The captain's agent walks toward the home from 188.756516, at up to
  500 per second (faster than its members), with a standing update
  between steps at most direction changes. It stands from 193.287094 at
  (9094.0, 5261.5), 488 short of the home. It moves again at 201.534943
  after the next `AttackMoveKill`.
- `CaptainRetreating`: see "The retreat state" below.
  `CaptainIsEmpty` returns false at every call 180.43 ..
  188.43 (one a second while the attack ran).
- The ghouls walking home are given order 851971 on trees at
  190.103714 (43414, 43329, 42894, 33702, 42460; 43329 again at 191.10
  and 193.10). This is the script's `HarvestWood(0, 6)` of 190.098724,
  which takes them out of the captain's group (SPEC-0029 "Ghouls and
  captain groups"). The group keeps the Crypt Lord, 42830 and the beetle.
  The Crypt Lord walks on to the home (order ends 199.224747).
- 193.671295 (visible 193.676285): the beetle reaches the end of its old
  attack-move and gets `move` to the captain unit ("A member without an
  order" below).
- 198.431396: `InitAssault` and `AddAssault` again. The idle members get
  `move` to the captain unit at 198.436386 (42894 gets 852660 first, as
  in `AddAssault`). 201.430161: `AttackMoveKill` on a new creep.

**The retreat state** (what `CaptainRetreating` returns; vector
`c-SEA-4.captain-retreat-188.5-209.tsv`, both attack captains):

- The captain walks home with a reach of 500: its agent stops at the
  first update whose place is within 500 of the home (502.9 before,
  488.0 at the stop).
- "At home" everywhere in this spec is a wider test: the distance from the
  captain's agent, at its place at that moment, to the home point is at most
  sqrt(2 * 500^2 + 5000) = 710.63. The game compares squares. Seen for the
  Orc attack captain (vector `c-SEA-4.captain-events-300.00-320.00.tsv`): at
  home at 599.3, 599.7, 656.2, 705.0 and 706.9; away at 719.3 (three times),
  721.9, 724.7 and more. An agent between 500 and 710.63 is at home while it
  still walks.
- **A call ends the state.** A retreating captain that is at home when a
  member calls for help or reports an enemy, with half of its members inside
  (rounded down), stops retreating at that call and does the enemy step with
  it at once: the target, the group order and the walk of the agent all come
  in the event of the call. Nothing before the call ends it. The mark "weak"
  is not asked at home, so a weak captain takes the enemy too (308.984407),
  and it can be sent home again as soon as it is away. All calls to the Orc
  attack captain while it retreated, with the distance of its agent:

  | Clock | Caller, enemy | Distance | Inside | Result |
  |---|---|---|---|---|
  | 306.284697 | 43593, 38997 | 1051.5 | 6 of 6 | not retreating, weak: sent home |
  | 306.329693 | 40483, 43213 | 1051.5 | 6 of 6 | nothing |
  | 306.644670 | 43647, 33702 | 1055.3 | 6 of 6 | nothing |
  | 307.024643 | 43593, 43414 | 944.4 | 6 of 6 | nothing |
  | 307.739591 | 40483, 43213 | 599.7 | 6 of 6 | ends, target 43213 |
  | 308.684458 | 43647, 39515 | 721.9 | 6 of 6 | not retreating, weak: sent home |
  | 308.954412 | 40483, 43213 | 721.9 | 6 of 6 | nothing |
  | 308.984407 | 38455, 33702 | 706.9 | 6 of 6 | ends, target 33702 |
  | 309.689289 | 43647, 43213 | 820.2 | 5 of 5 | not retreating, weak: sent home |
  | 310.164209 | 40483, 43213 | 719.3 | 5 of 5 | nothing |
  | 310.424166 | 43647, 39515 | 599.3 | 5 of 5 | ends, target 39515 |
  | 311.224031 | 43647, 43213 | 719.3 | 5 of 5 | not retreating, weak: sent home |
  | 311.433996 | 40483, 43213 | 724.7 | 5 of 5 | nothing |
  | 312.643793 | 40483, 43213 | 656.2 | 5 of 5 | ends, target 43213 |
  | 315.543306 | 43590, 33702 | 854.6 | 4 of 4 | not retreating, weak: sent home |
  | 318.147869 | 38423, 33702 | 705.0 | 4 of 4 | ends, target 33702 |

- An arrival that gets a group order to the enemy the AI keeps does not look
  at the state: 311.953909, agent 485.8 from the home, 5 of 5 inside, order to
  43329, and it is still retreating at 312.643793. The members get `move` to
  the home point in that group order.
- Set: when the captain is sent home and has at least one member, in the
  same event as the home order. Undead 188.502045, Human 202.418106,
  each at the death of the last target.
- Cleared: when a member enters the captain's inner range (975, checked
  at whole seconds) and at that moment the captain is at home and the
  number of members inside is at least half the member count, rounded
  down. The same test is made when a home order is given and when the
  captain arrives. A new target also clears it (rule read, not seen as
  the cause here).
- Human, the home order of 202.418106: the captain arrived at
  214.907135 with 0 of 4 inside. Two are needed: 41519 and 42667 entered
  at 220.000000, and the second cleared the state (`CaptainRetreating`
  2 at 218.764114, 0 at 220.764954). The group order of 222.0 has no
  part in it.
- The captain's arrival alone does not clear it. Undead: 3 members, so
  1 is needed; at the arrival (193.282104) 0 were inside, because the
  captain is faster than its group. The Crypt Lord entered at 194.000000
  and the state was cleared then.
- The arrival can clear it when enough members are inside then. Undead,
  home order of 279.605042: the agent reached its goal at 285.798126 at
  (8606.6758, 5557.5898), 485.9 from the home (8643.8604, 5073.1055). It
  had 2 members, Crypt Lord 43213 and beetle 39552, so 1 was needed. The
  Crypt Lord was counted inside, and the state was cleared
  (`CaptainRetreating` true at 284.430176, false at 286.429871). At
  286.000000 the Crypt Lord was found outside the inner range and came
  back in at 287.000000, so an arrival after 286.0 would have cleared
  the state only at 287.0. The Undead script asks every 2 s here, and the
  answer changes its wood count from 8 to 2 (vector
  `c-SEA-4.undead-ai-calls-286.09-287.10.tsv`).
- Mortar teams, catapults, meat wagons and ballistae are not counted as
  inside (rule read, no case seen).
- **An own town hall moves the home.** When the small range check hands a
  unit that is no enemy, and
  - it is a usable building of the town-hall kind,
  - its owner is the captain's own player,
  - the captain is not at home (more than 710.63 from its home), and
  - the AI setting of `SetCaptainChanges` is on (it is by default; no
    script of `c-SEA-4` calls it),

  the captain's home becomes the present place of its agent, both
  coordinates. If it also has no attack target and no `AttackMoveKill`
  unit, its kind of order becomes `move` and it walks to that same place
  with reach 200, with the group step for the members. The retreat state,
  the ready count, the earlier kind of order and the distance to the hall
  (beyond being handed) are not tested. Attack and defense captains
  share the rule; the large, inner and outer checks do not have it.
  - Seen: Human attack captain, 259.500000, hall 43438 handed at 632 (limit
    475 plus the hall's collision size 176), captain 753 from its home. The
    home changes from (8330.2344, -9491.9648) to (9036.3320, -9230.8857)
    and is still there at 262.3. Farm 43607, handed just before, does
    nothing.
  - The six members are offered `move` to the new home point (retreat
    state set). It is skipped for each: they run a `move` without a target
    unit already, and points are not compared. They walk on toward the old
    home until the group order of 261.000000.
  - At 259.757324 the agent reaches its goal. The home test now passes at
    distance 0 and 5 of 6 members are inside (3 needed), so the retreat
    state is cleared there.
  - Records: vector `c-SEA-4.human-captain-259.5-records.tsv`.
  - On the first ways home it had no chance: the hall came within the small
    range only with the captain already at home (places computed from the
    tracks).

**The weak group** (`SetGroupsFlee`; vector
`c-SEA-4.captain-strength-275.99-281.00.tsv`). Each captain keeps a mark,
ok or weak. Only its 1.0 s timer changes it, before that timer looks at the
target.

- No target and no next target: ok.
- Otherwise three sums over the units within 1200 of the captain's agent:
  - each unit counts level * (life / max life). The level is the one of the
    unit type (peon and Orc Burrow 1, ghoul and Headhunter 2, beetle 1, town
    hall, barracks and most buildings 0), for a hero its hero level;
  - own = units of the captain's player and its allies, enemy = all others,
    both without heroes. A unit of a neutral player counts 0.9 of that on the
    enemy side (read);
  - heroes = the same over heroes, own minus enemy;
  - workers count. Images do not (37960 was never counted), and units
    inside a building do not (the four peons in burrow 41919 at
    275.998627). Neither sight nor membership in the group is asked (read).
- The mark, tests in this order:
  1. own <= 0.6 * enemy: weak, whatever the heroes are;
  2. heroes >= 0: ok;
  3. own > 1.5 * enemy: ok;
  4. a hero among the captain's members has more than 0.4 of its life: ok;
  5. weak.
- The mark alone does nothing. It is used when the captain is told of an
  enemy (call for help or report of a member), away from home and not
  retreating: an attack captain with `SetGroupsFlee` on and the mark weak
  forgets its three targets, sets the retreat state and goes home. With
  `SetGroupsFlee` off, or for the defense captain, the ordinary step runs.
  So the retreat comes at the first such call after the timer run that set
  the mark, up to a second or more later.
- Orc attack captain, 300 .. 320 (vector
  `c-SEA-4.captain-events-300.00-320.00.tsv`): sent home this way five times,
  at 306.284697, 308.684458, 309.689289, 311.224031 and 315.543306, each time
  at a call for help with the mark weak.

**The members on the way home.** `c-SEA-4`, Undead, 279.605042 (vector
`c-SEA-4.orc-base-fight-tracks-279.60-282.00.tsv`): each member gets
851986 to the home point and makes a walk of its own, a cluster (SPEC-0025)
of one member. No member waits for the group or takes over a common speed:
all four ghouls and the Crypt Lord walk at 270, the agent at 500 in its own
walk. The members meet each other and the agent as units of different
clusters (SPEC-0021, "Blocked by a unit"). A member's walk ends when it gets
another order: the four ghouls are taken out for wood at 281.097351, and
their walks home are freed at the next movement update, 281.117249. The
walks of the Crypt Lord and of the agent go on past 282.0.

All 16 runs with a target 275.99 .. 281.00 (Orc and Undead) fit. The Undead
attack captain:

| Timer | own | enemy | 0.6 * enemy | heroes | mark |
|---|---|---|---|---|---|
| 275.998627 | 8.0054 | 6.0336 | 3.6201 | +0.5224 | ok |
| 276.998474 | 7.8357 | 10.7907 | 6.4744 | +0.5276 | ok |
| 277.998322 | 7.6054 | 11.7927 | 7.0756 | +0.5462 | ok |
| 278.998169 | 7.6054 | 12.7947 | 7.6768 | +0.6689 | weak |

The last step is Headhunter 38423 (level 2), new within 1200 at 278.998169.
The calls of 277.306885 and 277.918732 came with the mark ok; the next call to
this captain is 279.605042. At 279.998016 it has no target and the mark is ok
again.

Tests 3 to 5 were seen with the Orc captains, whose hero is weaker than the
Crypt Lord: the attack captain is ok by test 4 at 275.998627 (own 8.0336,
enemy 8.0054, Blademaster at 0.98 of its life) and by test 3 at 276.998474
(12.7907 to 7.8357). The defense captain without members is weak at
275.998627 (10.0336 to 8.0054). The 1200 is a constant: a burrow at 1245.8
.. 1267 was left out, a gold mine at 1189.6 was visited; whether the unit's
size is added was not isolated.

The home order of 279.605042 goes to 42830, 43414, 42894, 42460 and 43213, in
the order of the group. Beetle 39552 (timed life) gets nothing: it keeps its
order and its target. Records: vector
`c-SEA-4.undead-captain-home-records-279.605-279.62.tsv`.

**In combat** (what `CaptainInCombat` returns; vectors
`c-SEA-4.captain-targets-0-260.tsv`,
`c-SEA-4.captain-in-combat-calls-180-260.tsv`):

- There is no kept flag, range or time. At the call the answer is true
  when the captain has a target or a next target (the two of "What the
  captain does with each enemy a check hands it" and "The next target"
  above) and that unit still exists. Members' orders, attacks, casts and
  damage are not looked at. The unit given by `AttackMoveKill` does not
  count until it, or another enemy, becomes the target.
- `CaptainInCombat(true)` asks the attack captain,
  `CaptainInCombat(false)` the defense captain, with the same rule. All
  255 calls of `c-SEA-4` 0 .. 260 fit; all of them pass true.
- It becomes true when an enemy becomes the target:
  - the small range check hands an enemy (170.0, 217.5 Undead; 180.5,
    232.5 Human);
  - a member calls for help, the attacker is the enemy (Undead
    253.392105, orc burrow 41919);
  - a member without an attack target finds an enemy at its own check
    ("A member's own acquisition starts the step too");
  - defense captain only: at a run of its 1.0 s timer without a target it
    takes the enemy that the AI knows at its base (Orc 242.998718 and
    254.998764).
- It becomes false when both are empty. The target or the next target is
  forgotten when that unit dies or is removed (the next target then
  becomes the target, so the answer stays true). The target, the next
  target and the `AttackMoveKill` unit are all forgotten when the captain
  is sent home, which is tried each time some unit it is told about is
  gone: it is away from its home, no member has an attack target and none
  can attack what is left (read; some AI settings change this test). Also
  read, not seen: `SetCaptainHome` makes the same try, and
  `ClearCaptainTargets` treats all three units as gone.
- The target can also be dropped by the captain's 1.0 s timer. A new
  target sets a count to -3; it is 0 when the next target moves up after
  a death or the defense captain takes the AI's enemy, and the switch of
  step 1a leaves it as it is. Each run adds 1; when
  the count is above 0 and some member's attack cooldown is running, it
  goes back to 0; at 3 the target is treated as gone. For the attack
  captain a run counts only while the target can move and is either
  walking without a target of its own or more than 800 from the captain.
  For the defense captain every run counts, and each new sight of an
  enemy at the base sets the count to 0. Seen once: Orc defense captain
  without members, ghoul 42830, taken at 242.998718 and dropped at
  248.996246. No attack captain's count moved in 0 .. 260.
- The same two values decide other things: the calls to a member that
  leaves or enters the inner range, the group order after a death, and
  the retreat (a captain sent home has no target, so it is retreating
  and not in combat at the same time). `CaptainRetreating` has a state
  of its own (above); `CaptainAtGoal` and `CaptainIsHome` compare places
  only.

**While the group walks home:** when a member leaves the outer range
(1175) and more than a tenth of the members (rounded down) are outside
the inner range, all members get the home order again, except those with
the timed life buff. A member that already has that order is skipped, so
usually nothing changes. Seen at 192.0 (Undead), 207.0, 208.0 and 209.0
(Human; at 207.0 it changed the Blood Mage's order).
This goes to the members only: the captain's agent gets no new walk and
keeps the one from its own home order. When not more than a tenth are
outside the inner range, only the member that left gets an order, `move`
to the captain unit, with timed life or without (rule read, no case seen).
The above is the case with the retreat state set. Once the agent is home
and the state is cleared, the same rule runs the ordinary group step with
the ready test. Human defense captain, `c-SEA-4` 256.0 and 257.0 (vector
`c-SEA-4.human-home-orders-255.21-260.00.tsv`; 38346 and 38799 walk home,
the agent is home since 255.437851):
- 256.0, inner check, 38346 enters: 2 of 2, a group order. Both already
  have `move` to the home point and keep it (one record each).
- 256.0, inner check, 38799 leaves: no order (no captain target).
- 256.0, outer check, 38799 leaves: 1 of 2 is outside the inner range, so
  all members get the group step, not ready now: `move` on the captain
  unit in full for 38346, then 38799. The agent is put beside 38799, at
  (10288, -9168), and walks home from there.
- 257.0, inner check, 38799 enters: 2 of 2, a group order. The orders on
  the captain unit have no point, so both get `move` to the home point in
  full. 38346 then leaves the inner range only: no order.

More cases, all without an effect: Undead 244.0 (twice), 246.0 and 247.0,
to 42460 (casting Cannibalize) and the Crypt Lord (already on that order).
So the agent makes no 5000 / 800
search and does not depend on that table. Read at 207.0, 208.0 and
209.0; the budgets of 207.018539 (vector
`c-SEA-4.human-path-budgets-206.66-207.29.tsv`) show one 5001 charge, for
the Blood Mage's new walk, and the agent, standing at a waypoint, searches
with the 400 / 900 and local tables in the same update and the next.

**Orders a member already has.** A captain's order is skipped when the
member's current order has the same id and the same target unit; two
orders without a target unit count as the same, and their points are not
compared. So the home order (851986, a point) of 202.418106 did nothing
to Blood Mage 42608, which was on its own move away from a hit (851986
to another point): no record, its waiting order stays.

**A member without an order.** When a member's order ends and no other
order follows, the first rule that fits is taken:

1. not inside the inner range: `move` (851986) to the captain unit,
   whatever the captain does and whether or not it has a target (beetle
   193.671295, captain without a target; Blood Mage 198.800629, captain
   with the target 36720);
2. inside, and the captain has a target: the attack order (851983) to
   the target's place, then the target is offered to it. A member whose
   life is 100 or less gets nothing (55 and 95.36 at 232.360840); one
   that is attacking already gets the offer only (rule read);
3. inside, no target, the captain not yet at the place it was sent to:
   the captain's last kind of order on the captain unit: `move` for a
   captain sent home (Blood Mage 204.498779; most likely beetle 43808 at
   250.428268, about 650 from the captain), 851988 for one sent to
   attack (archer 40021 at 306.764662 and 309.314352);
4. inside, no target, the captain there: nothing.

"Inside" is what the last inner check (whole seconds) found; the
distance at the moment of the order is not looked at. Archer 40021 at
306.764662 is 1144.9 from the captain's agent, but was 979.1 away at the
check of 306.0 (range 1000), so rule 3 applies. Rule read, not seen: the
four siege units (`hmtm`, `ocat`, `umtw`, `ebal`) always count as inside
here. "Has a target" means the captain's own target (the one its checks
and calls for help set, `c-SEA-4.captain-targets-0-260.tsv`). The unit
given by `AttackMoveKill` is not one: in both archer cases it is 39366,
and the captain has no target.

**Idle members on the captain's own 1.0 s timer.** The rules above run
once, when the order ends. Besides them, each run of the captain's own
1.0 s timer (just before the range checks of the whole second) does this
while the captain is not at home (more than 710.63 from it):

- Every member that has no order at that moment gets the captain's last
  kind of order on the captain unit: `move` (851986) for a captain walking
  home.
- Neither the ranges, nor the member's life, nor timed life matter (read
  in the rule; the beetle below was inside the inner range).
- Read in `c-SEA-4`, Undead (vector
  `c-SEA-4.undead-captain-events-240.95-247.00.tsv`). 241.117630: troll
  40034 dies, no next target. The six members that had it as target get
  the stop; the beetle 39552 gets nothing after it (rule 2, life), and the
  home order leaves it out (timed life). It stands without an order until
  the timer's next run, 241.995804: `move` to the captain unit in full.
- At 188.502045 the beetle's target was not the dead troll, so it got no
  stop and kept its attack-move. At 189.0 .. 193.0 it had an order, and
  the timer passed it by.

**A member leaves or enters the inner range while the captain has a
target** (vector `c-SEA-4.captain-calls-182-210.tsv`, both attack
captains, 182 .. 210). The inner check (1.0 s, whole seconds) reports a
member that it found at its previous run and does not find now, and the
other way round. The captain handles each report alone:

- **Leaves the inner range:** the captain has a target and the member's
  current attack target is not that target: the AI move (851988) on the
  captain unit, to this member only. A member attacking the captain's
  own target gets nothing (rule read, no case seen). A captain without a
  target gives no order here, which covers a captain walking home.
- What the member is doing does not matter: a move away (footman 42667,
  197.0), an attack on another enemy (Blood Mage 42608 on 36758, 197.0)
  and an attack order that had no attack target yet (42608, 200.0) were
  all replaced. Read, not seen: a member that already has the same order
  on the captain unit is skipped, one boarding a transport too, and one
  busy with some orders (`smart`, `attackonce`) or in some busy state
  gets the new order behind its current one.
- **Leaves the outer range** (rule read, no case seen with a target):
  the same test, but with `move` (851986) in place of 851988.
- **Enters the inner range** with the captain having a target and not
  walking home: the captain's target is offered to the member as attack
  target, and a member that is not attacking first gets the attack order
  (851983) at the target's place. Seen: 39552 at 182.0, 42608 at 199.0
  and 201.0, 42667 at 200.0. A member with a life of 100 or less gets
  neither. This fits ghoul 43329, handed at 182.0 on its move away with
  a life of about 97 (120 before the troll's hit at 180.024673): it kept
  its move. The other six members (ghouls, Crypt Lord) handed then had their
  attacks and kept them.
- A member that stays outside is not called again at the next seconds
  (42667 and 42608 at 198.0).
- Reports of one check come one after another in the check's list order;
  42667 was handled before 42608, and the count of members inside went
  4 -> 3 -> 2.
- Distances are centre to centre from the captain's agent. At 197.0 with
  range 900: 42667 671.5 -> 1010.2, 42608 661.7 -> 993.1 (left); 43219
  654.8 and 41519 361.7 (stayed). The edge is a little beyond the range:
  members at up to 27 over it were found, members at 35 to 56 over it
  were not, with one ghoul found at 36 over. Most likely the unit's size
  counts; the exact rule was not read.

**The walk to the captain unit** (851988 or `move` with the captain unit
as target; vector `c-SEA-4.captain-walks-197.0-199.1.tsv`, 197.0 ..
199.1). It is the chase of SPEC-0019, "Chasing a moving target", with
the captain's agent as the target:

- **Goal.** The captain's place at the order. The first update of the
  walk and every 17th update after it compare the captain's place (after
  its own step of that update) with the goal by 64 squares; in another
  square it becomes the new goal and the high-level path is searched
  again. Called at 197.0, 42608 and 42667 keep the first goal at 197.029312
  (same square) and take new ones at 197.538254, 198.052185, 198.561127
  and 199.070068 (42608 left this walk at 198.141998). If the segment
  goal taken from the new high-level path is the same point as before,
  the member keeps its own path: 42667 at 198.561127.
- **Reach.** The captain gives each member its own range:
  `0.6 * rangeN1 + 70`, for a hero at least 600; 300 for a unit
  without an attack; 50 for a unit with timed life (and for one more kind
  of unit, not identified). The walk's reach is
  this range plus the member's collision size, and the captain adds none.
  Read in the game: footman 42667 and ghoul 42460 124 + 31 = 155, Blood
  Mage 42608 600 + 32 = 632 (0.6 * 600 + 70 would be 430), headhunter
  43593 340 + 32 = 372. The same reach ends a segment at a waypoint of
  the route: 43593 stands at 233.239014, 370.07 from the waypoint
  (8400, 8784), and searches on at its next update (vector
  `c-SEA-4.hunter43593-walk-229.26-235.28.tsv`). The value 50 is
  confirmed by beetle 39552, reach 66 = 50 + 16 (242.0, vector
  `c-SEA-4.undead-group-tracks-240.95-247.00.tsv`); 300 was read, with no
  case seen. In some captain state 200 is
  added to the range (what sets it was not read; not set in 182 .. 210).
  The follow range 300 of SPEC-0019 does not apply here.
- **The group order on the captain unit.** `AttackMoveKill` gave Crypt
  Lord 43213, an idle member, the AI move (851988) on the captain unit at
  201.430161 (vector `c-SEA-4.cryptlord-captain-walk-201.44-210.00.tsv`).
  This walk has the same target, the captain's agent, but other numbers
  than the calls above:
  - Its reach is 0.49 cells, not a range from the captain.
  - Its goal is renewed after 182 updates instead of 17 (SPEC-0019,
    "Schedule"): goal (9200, 5136) from 201.440140, then (8598.67, 6030.76)
    at 206.898788, the agent's place at that update. The other members, on
    `move` (851986), took new goals every 17 updates with reach 155.
  - The local search still aims at the old goal, but it ends where it
    touches the agent as it stands now. So the member trails the agent: of
    the 13 searches of 201.44 .. 207.14 that did not hit the limit, each
    ended one step before the agent's cell. The three that hit the limit
    (206.180283, 206.479660, 206.779037, the agent 370 to 490 away)
    ended at the cell closest to the old goal, and the member turned back.
  - Each path end is a stop with a new search at the next update, counter
    by SPEC-0025: 2 without a draw up to 384 from the goal, a draw beyond.
    At a path end where it touches the agent (204.379028) it is marked,
    turns, and passes the arrival test at 204.558655. The order and the
    walk go on: next update blocked, then a new search.
  - A member that stands beside the agent does not walk: its search
    touches the agent at the first expanded cell, so the path is its own
    cell. Footman 42667, order of 223.763718, agent one cell to the east:
    at 223.788666 it is marked and turns to its place, passes the
    arrival test at 223.848541 (0.14 rad left), is blocked and marked
    again at 223.878479, passes at 223.908417. At 223.938354 the agent
    has gone on to the next cell, there is no touch, and the block sets
    the counter by a draw (8). It stands until the group order of
    224.000000 on a creep (search at 224.028168, walks from 224.058105).
  - Several members walk to it in formation (vectors
    `c-SEA-4.orc-group-walks-235.26-238.60.tsv` and
    `c-SEA-4.orc-group-searches-235.26-238.60.tsv`). Order of 235.264801,
    captain's place (4592, 6384): grunts 43590 and 38455 and Blademaster
    43647 make one cluster whose waypoint is the captain's place, with the
    offsets of SPEC-0025: goals (4435.57, 6272.68), (4592, 6384) and
    (4748.43, 6495.32), reach 0.49 cells each. The goals stay the same to
    the end of the window (238.6), although the captain's agent walks off
    and is put to (4688, 6416) at 235.998276 and 238.263565.
  - The renewal after 182 updates holds for the group too: at 240.738419
    (first update 235.279770) all three members take new goals and search
    at once. The middle one, 38455, gets the captain agent's place of that
    update, (4501.18, 6135.36); 43590 (4320.83, 6201.24) and 43647
    (4681.52, 6069.49) get the same distance from it as before (192), with
    the line of the formation turned (vectors
    `c-SEA-4.orc-group-every-update-240.61-241.55.tsv`,
    `c-SEA-4.orc-group-searches-240.61-241.55.tsv`). Arrived members leave
    their places for this.
  - The local path of 38455 then ends at the first cell that touches the
    agent as it stood at the search, 77 before the goal. When 38455 gets
    there (241.486862) the agent is elsewhere (put to (4688, 6320) at
    241.262329): no touch, a path end, and the counter is drawn (8), since
    the cluster has more than one member. It searches again at the next
    update.
  - The next two renewals keep the rhythm: 246.197 (goal of 38455 (4583.08,
    6148.75), the agent's place then) and 251.655716 (goal (4334.21,
    6014.85)). The agent steps before the group in that update: the goal is
    its place after the step. The path of 38455 again ends in front of the
    agent, at (4400, 6032), 68 before the goal; the end is counted as
    blocked at 252.558838 (7), and the search of the next update reaches the
    goal. From 252.229523, at 142.6 from its goal, the grunt walks at 0.95
    of the agent's speed (SPEC-0025). Vector
    `c-SEA-4.grunt38455-captain-agent-251.00-253.22.tsv`.
  - A member that has arrived there stands and passes the arrival test
    again at every update: no block, no counter, no draw, no search. 43590
    from 236.896408 (11.98 from its goal), 43647 from 236.088089, 38455
    from 237.799530.
  - The touch of a member with collision 32 that stands at its path end:
    marked when its cell and the agent's cell, both after this update's
    step, differ by at most 2 in x and in y. Marked at differences (1, 2),
    (2, 1), (2, 2); a counter draw at (2, 3), (3, 2), (3, 3). So 38455,
    far from its goal, was marked at 237.135910, passed at 237.200775,
    drew at 237.230713 (the agent had gone one cell on), and the same
    again at 237.350464, 237.380402 and 237.410339.
  - The two together, headhunter 43593 after the order of 256.265320, its
    place 180 away behind the agent: search at 256.305115, 1 iteration
    (it touches the agent from its own cell), marked; the arrival test
    passes by the mark at 256.339935; marked again at 256.369781, passes
    at 256.399628; at 256.429474 the agent is 3 cells away in y: no
    touch, the counter is drawn (8). The next search is held by the
    throttle to 256.608551, the 10th update after the last one
    (`c-SEA-4.orc-group-every-update-256.24-260.00.tsv`). The touch
    marks and draws of this group up to 260.0 all fit the rule of 2
    cells.
  - Which orders use this mode was not read beyond these cases. The calls of
    a single member that left the inner range (also 851988) do not.
- **The captain's agent in the search.** The local search ends as a
  chase search does, at the first expanded cell from which a step test
  touches the agent's one cell (size class 0, above). The three searches of 42608,
  42667 and 42460 whose goal was the captain's place at the order fit
  this, and so do the two of 197.538254. When the segment goal is a
  high-level point before the captain, the path ends at that point.
- **Waypoints on the way, and a renewal held by the throttle.** The reach
  counts for the waypoints of the walk too (SPEC-0020, "End of a walk
  within its reach distance"), so with 632 the Blood Mage stands for one
  update long before each of them. Read for 42608, called at 200.0
  (vector `c-SEA-4.bloodmage42608-walk-199.86-201.08.tsv`):
  - 200.028076: first update and search, waypoint (2768, -7856).
  - 200.452194: 629.4 from it (638.3 one update before): stands.
    200.482132: searches, 87 iterations, local path to the high-level
    point (2768, -7728); the walk's own waypoint is now the captain's
    place, (2559.185, -7689.283).
  - 200.542007, the 17th update after the first: the captain's place is
    in another 64 square and becomes the goal, and the walk's waypoint
    goes from the captain to (2768, -7728). That is another point than
    before, so a new local path is due, although the old local path
    already leads to that same point. The throttle holds the search, the
    unit walks on along the old path, and the search runs at 200.781509,
    10 cycles after the last one (72 iterations). The step of that
    update is made as usual.
  - 200.931198: 625.4 from (2768, -7728): stands. 200.961136: the search
    is refused, 6 cycles after the last one; it stands and turns.
  - The walk stays the same walk through all of this: it takes no new
    records at a stand, a search or the renewal.
- No walk was seen to arrive, and no look-ahead check met the agent, so
  the end at the reach and the agent as a blocker of these walks are
  most likely as in SPEC-0019 and SPEC-0021, not confirmed here.

Open: the home with several mines.

#### An enemy at the base: which captain goes

Read in `c-SEA-4`, 241.75 .. 260.30: every call for help of the game, the
units it reaches, and the AI's tests with their results
(`c-SEA-4.ai-base-reports-241.75-260.30.tsv`). The three Orc events and
the two Human ones fit. Orc again 274.95 .. 285.05
(`c-SEA-4.orc-base-reports-274.95-285.05.tsv`). Parts marked "read" have no
case in either.

**The report.** A call for help (SPEC-0019) hands the attacker to every unit
of the same player in its range. A building of a computer player that gets
it reports the attacker to the player's AI, and so does a worker. Fighting
units do not. The place of the victim decides, through the range: 900 plus
the collision size of the reached unit, at most one call per victim in
0.5 s. The victim may be a member of the attack captain, and the
attacker may be a creep.

- `c-SEA-4` footman 38520 and Blacksmith 41864, centre (9600, -9600): at
  245.064423 the distance is 1218 and the call does not reach it; at
  247.060272, while it moves away, 795: it does; at 249.540115, 930: it
  does (the building's size counts).

**One report in each period.** The AI has a pass every 2.0 s (queue time the
even whole seconds in `c-SEA-4`). It allows one more report. The first
report after it uses this up, also when it leads to nothing; the later ones
do nothing until the next pass, except that every report sets the drop
count of the defense captain to 0 ("In combat"). The defense captain's
members play no part: with none, or with a case that is not serious, the
report uses the period up just the same (276.108063, 278.087860).

**The enemy the AI keeps.** One unit per AI.

1. If an enemy is kept and the new one is not nearer to the defense captain
   (straight distance from its agent, equal counts as not nearer), the
   report ends here. So a second report of the same enemy does nothing: Orc
   246.536850, ghoul 33702.
2. Otherwise the new one is kept when none was kept, or when it is the better
   of the two:
   - Rank first (read): a hero that is no illusion, then a unit with an
     attack of type Siege (either of its two attacks), then all others. The
     higher rank wins, whatever the paths are.
   - In the same rank the shorter path wins: the high-level path cost of
     SPEC-0025 "Clusters" (the sum over the legs, about 32 world units for
     each 1) from the place of the defense captain's agent to the place the
     enemy has at that moment, iteration limit 5000.
   - Equal costs: the kept one stays (read). No path counts as longer than any
     path; with no path to either, the kept one stays (read).
   If the kept one stays here, the report still goes on: serious test and
   group order, to the place of the kept enemy (read).

Members of the defense captain and the serious test have no influence on
which enemy is kept.

| Report (Orc) | Kept, distance | New, distance | Path costs | Result |
|---|---|---|---|---|
| 276.108063 | 42894, 453.83 | 42894, 453.83 | - | ends, equal |
| 278.087860 | 42894, 453.83 | 42460, 490.13 | - | ends |
| 280.366119 | 42894, 453.00 | beetle 39552, 521.29 | - | ends |
| 282.561218 | 42894, 897.11 | 42460, 970.54 | - | ends |
| 284.116791 | 42894, 1291.57 | 42460, 1007.22 | 41, 31 | 42460 kept, not serious; group order to (8907.8242, 7769.457) |

These are all the reports that counted in 274.95 .. 285.05. Ghoul 42894
stays the kept enemy from before 274.95 to 284.116791, because the captain
has the target 39552 at every 2.0 s pass.

It is forgotten when it dies, or at a 2.0 s pass when the defense captain
has no target and no next target. The pass comes before the captain's 1.0 s
timer of the same second. That is why the Orc captain takes the enemy as its
target and the Human one does not:

| Event | Kept | Next defense captain timer | Forgotten |
|---|---|---|---|
| Orc 242.873489 | 42830 | 242.998718: takes it as target | not at 243.996643 (has a target) |
| Human 247.060272 | 39946 | 247.998322 | 247.998322, just before that timer |
| Human 249.540115 | 39946 | 249.999161 | 249.939285, it dies |

**Serious or not.**

- Reached unit a building with its life below 0.6 of the maximum: serious
  (read; seen passed in, on a report that came too late).
- Reached unit a building with more life: serious when the strength round the
  enemy is above 8. Strength = the sum over the enemies of the AI's player
  within 1200 of the reported enemy of: level for a unit, (hero level + 1) / 2
  rounded down, + 4 for a hero (which units are left out was not
  isolated). Two Ice Troll Trappers of level 3 give 6:
  not serious. The Undead group at 242.873489 gives 17: serious. A beetle and
  a ghoul at 254.873489 give 3: not serious.
- Reached unit a worker: never serious (read).

Only the first reached unit counts, since it uses up the period.

**Who gets the group order.** Both to the place the kept enemy has at that
moment, which is neither the victim's place nor the captain unit's.

- The defense captain always, if it has a member. Its agent walks there
  (reach 200) and its members get 851988 to the point ("The captain's
  group order"). It gets no target from this.
- The attack captain only when it is serious, and also (read) it has at least
  3 members or its agent is at home (710.63); some member can attack
  the enemy; and the AI has no unit set by `SetAllianceTarget` (the last is
  a guess at what that unit is).

So Orc 242.873489 and 245.873489: serious, no member in the defense captain,
4 in the attack captain: only the attack captain turns. Human 247.060272 and
249.540115: not serious, one member (38799) in the defense captain: only
this one goes. A repeated order gives 38799 one new order record and no new
walk, because it already has 851988.

A structure under attack can also pass the report to allied computer players
that have the option for it (read, not studied).

**After that** the defense captain is an ordinary one (`c-SEA-4`, Human,
`c-SEA-4.human-defense-captain-events-241.99-260.00.tsv`, walks in
`c-SEA-4.human-defense-tracks-244.67-260.29.tsv`): at 255.0 its small check
meets troll 39976 and makes it the target; the troll dies at 255.213318 and
the captain goes home, with the retreat state until 256.0. Footman 38346,
trained at 251.762085, joins it and walks to the captain unit. At 259.762299
`RemoveInjuries` takes 38520 (life 77.5) out of the attack captain and puts it
here.

**The target is gone while the captain is at its home.** `c-SEA-4`, Orc
defense captain (home (9024, 8928)); track
`c-SEA-4.orc-defense-captain-agent-244.66-260.29.tsv`.

When the target is gone (dead, or dropped by the 1.0 s timer) and there is
no next target, the captain first tries to go home. An agent at home (at most
710.63 from it) is not sent. The captain then gets a group order (reach 200) to the
first of these that exists (all three were seen, the order of the list was
read):

1. the enemy the AI keeps, at the place it has at that moment;
2. the unit given by `AttackMoveKill`;
3. the captain's home.

Members get 851988 to that point. The captain gets no target from it. Only
that the unit is alive counts for points 1 and 2 (read): its distance, its
sleep and whether it is seen are not asked. This holds for a goal unit other
than the dead one; for the dead one see "Which unit the agent goes to".

| Time | Target gone | Agent, distance to home | Goal | Arrival (distance to goal) |
|---|---|---|---|---|
| 248.996246 | 42830, dropped by the timer | at home, 0 | (8746.3242, 7042.3906), kept ghoul 33702 | 252.558838 (184.6) |
| 256.170807 | 43808, dies (it was also the kept enemy) | (9163.0352, 8655.3184), 306 | the home | 256.847321 (193.3) |
| 295.622498 | 42894, dies (attack captain) | (9071.2070, 7909.7949), 160.7 | (6231.5, 10574), troll 35672 of `AttackMoveKill` | not read |

- The case of 295.622498 is the Orc attack captain. Its home is
  (9162.9531, 8041.7637) since 268.119232 ("An own town hall moves the home"
  and the events table of 260 .. 285), so it is at home. After the step it
  has no target and no next target, and the unit of `AttackMoveKill` is still
  35672. The Orc defense captain loses the same target in the same event. It
  is over 1000 from its home (9024, 8928) and goes home.
- **Away from home** the order home depends on these tests, in this order
  (read; the first one is seen as the cause for the defense captain above):
  1. The captain has a target, a next target or a unit of `AttackMoveKill`
     (the dead unit still counts as its target here), but no member has an
     attack target and no member has a weapon that can hit one of these
     units: home. A dead or invulnerable unit cannot be hit. Range, sight and
     sleep are not asked.
  2. A defense captain, or `SetGroupsFlee` off: it is not sent, unless it has
     no member.
  3. An attack captain with `SetGroupsFlee` on: home if the group is marked
     weak, or if it has fewer than 7 members of which fewer than 3 are
     counted as ready (which count this is was not settled).
  A captain that is not sent goes on as above.
- The goal does not follow the enemy. That the AI forgets 33702 at its 2.0 s
  pass of 249.999161 does not stop the walk either.
- An ordinary arrival ends the walk, and the captain tries to go home again.
  Farther than 710.63 and without a member (252.558838), the agent is placed at
  the home in that same tick and gets a walk to it with reach 500. This walk
  only turns the agent to heading 0 and arrives at 252.738464. At home
  (256.847321) nothing happens and the agent stays where it is.
- The cluster and the path of a walk are freed at the next movement update
  after its arrival.
- Speed of the agent: without a member 0.49 cells per update (522.6667 per
  second, the most a unit can move in one update); with one, the speed of
  the slowest member (270 for Headhunter 38423).

#### An enemy at the base: the hero uses a Town Portal

Seen once (`c-SEA-4`, Orc, 268.119232); the conditions are read, and the
values of both reports measured (table below). The test runs for every serious report ("An
enemy at the base: which captain goes"), for the attack captain when it is
sent and for the defense captain, just before its group order.

1. Nothing happens when a member's present target is a worker, a town hall or
   a Haunted Gold Mine.
2. The hero is the first member that is a hero (no illusion) and can use Mass
   Teleport now; without one, the first that can use a Town Portal item now.
3. The path from the hero to the reported enemy (the high-level path cost of
   SPEC-0025, used there to split walk groups; limit 5000) must be at least 60.
4. Town Portal: the goal is the player's own town hall with the shortest path
   to the enemy. Mass Teleport: a unit of its own near the enemy (which units
   count was not isolated; it falls back on the town hall).
5. saved = path of the hero - path from that goal to the enemy (limit 200).
   It must be at least 150 for a Town Portal and 60 for Mass Teleport.
6. Town Portal only: saved / (walk speed of the slowest member) must be at
   least 0.7. The speed is the one the member walks with at that moment, so
   the lower speed of a group's leader counts (270 * (68 + 5) / 92 =
   214.239 here). At 270 the least saving is 189, at 214.239 it is 150.

| Report | 3: hero to enemy | 4: town hall 42305 to enemy | 5: saved (at least 150) | 6: speed, ratio (at least 0.7) | Portal |
|---|---|---|---|---|---|
| 260.873474, beetle 39552 | 175 | 38 | 137 | not reached | no, test 5 |
| 268.119232, ghoul 43414 | 189 | 23 | 166 | 214.239, 0.7748 | yes |

Then the hero gets the order to use the item on that town hall, and at the
same moment

- the captain's home becomes the place of the enemy;
- its attack target, next target and `AttackMoveKill` unit are cleared;
- its agent is put there at once, wherever it was;
- the usual group order to the enemy's place follows.

`c-SEA-4`: ghoul 43414 at (9162.9531, 8041.7637) hits War Mill 43266.
Blademaster 43647 gets order 852008 on town hall 42305. The home changes from
(8568.6924, 8415.7793) to the ghoul's place, the agent from
(3806.3, 5313.7) to (9200, 8016). The members are far away now, so the checks
of 269.0 drop all of them from the count and order each to the captain (851988,
then 851986). The portal ends at 273.277649. At the report of 260.873474
(beetle 39552) the captain only turned: the saving was 137, below 150.

#### Heroes take items

A captain is handed items as well as units by its range checks (an
item lying within the check's range that was not found at its previous
run). For each item handed, the captain may send one of its heroes to
pick it up. Read in `c-SEA-4` at 178.000000 (vector
`c-SEA-4.crypt-lord-item-178.0-178.07.tsv`), read in the running game.

- Only if the player's AI has the option "heroes take items"
  (`SetHeroesTakeItems(true)`).
- While the captain has a target (its attack target, or the second
  target it keeps), only items whose AI priority is 30 or more are
  considered. The priority is most likely the item data's `prio`
  field. In `c-SEA-4` the captain's target had died at 177.569778, so
  the item of 178.0 was considered.
- The captain goes through its own units in their list order and looks
  for heroes (unit type code starting with an upper-case letter) that
  are alive and have an inventory. Illusions are excluded (a unit
  state, most likely).
  - The first such hero whose inventory is not full is ordered at once.
  - Otherwise, if the captain has no target, it orders the last hero
    met whose inventory is full and whose lowest carried item priority
    is below the item's (guess: to swap; not seen).
- The order is 851971 (smart) on the item, without a point.
- No test was seen for an item already targeted by another hero, nor
  for powerups against permanent items.
- With several items handed in one check, each is handled in the check's
  order, so a later item gives the same hero a new order (not seen).

**Which checks, and why the order repeats.** Read in `c-SEA-4`, item
41736 (`tin2`) dropped at 202.418106, Human attack captain (ranges 450
small, 900 inner, 1100 outer):

- The small check hands the item when it is new to it: 202.500000,
  250.7 from the captain's point. Order on the item.
- The inner check hands a new item too (203.0), but nothing follows.
- The outer check hands it at 203.000000 (110.4 away): order again. It
  does so only while the captain has no target at all.
- **An item handed by the small or the outer check makes the outer check
  hand everything it finds at its next run**, the kept entries too, with
  an unchanged range. So the outer check hands the item again every whole
  second while it lies in range: 204.000000, 520.6 away, order again. At
  203.0 and 204.0 it also handed the captain's four members, after the
  item.

**What the hero does with the order.** With each order on the item the
captain also puts an order 851974 behind it.

- The hero has another current order (202.5): its current and waiting
  orders are dropped and the pick-up starts.
- The hero's current order is already `smart` (or 851985, or it is in one
  busy state; these two read in the rule only): the current order goes
  on, the waiting orders are dropped, and the new `smart` and 851974 wait
  behind it. No new walk. Two records (order target, order 851974); those
  of the previous pair are freed 0.0001 s later.
- At the pick-up (204.498779) the waiting `smart` on the item, now gone,
  starts and ends at once, 851974 too, and the hero is a member without
  an order (rule 3 of "A member without an order", above).

Track: `c-SEA-4.bloodmage42608-item-202.40-204.62.tsv` (reach 183 to the
item; it stands within the reach, turns, and picks up at the next update).
What the item does then: SPEC-0034, "Attribute tomes and other items used
at the pick-up".

The case at 178.000000: the item was the permanent item that creep 35748
dropped at 177.569778 (vector `c-SEA-4.death-35748-177.57-records.tsv`), at (10847.2,
6049.1), about 197 from the captain's agent. It was handed at the first
whole second after it appeared. The Crypt Lord (the captain's only
hero) stood at (10927.71, 5879.20), about 188 from it, with free slots.

- At 178.000000 it took 16 records:
  - the order target (made by the captain), the order (freed at the
    end of the tick), and ten parts of the pick-up order;
  - its walk: helper freed at once, then cluster and path;
  - a captain record for the hero's order.
  Its previous attack order ended at the end of the tick, with the
  records of its acquisition of 40672.
- 178.038803: it picks the item up from where it stands; the item's
  ability record is taken, a defence bonus here. The pick-up order
  ends:
  - its parts, the order target and the captain record are freed at
    the end of the tick;
  - the walk's cluster and path are freed at the next cluster update
    (178.068741).
- In the same tick it gets an attack order (851983) to the point
  (10984.75, 6016.25), troll 40672's place, with its walk. At its
  acquisition check of 178.048782 it takes 40672 as its target. Which
  step gives that attack order was not read (most likely the captain's
  group attack).

#### Computer heroes buy at a shop

Read in `c-SEA-4` 0 .. 330 (vector
`c-SEA-4.computer-shop-purchases-0-330.tsv`): six tries, two purchases. Rules
marked (read) have no case.

**When.** At the moment a hero of a computer player becomes the buyer of a shop
(SPEC-0026, shop sharing), inside that look. There is one try for each time he
becomes the buyer. While he stays the buyer nothing is tried again, whatever
changes in gold, life or stock.

- The hero may be fighting, walking or retreating; his order is not changed.
- `SetHeroesBuyItems(true)` must be set, his inventory must not be full, and
  he is no image.

**What.** A fixed list, the same for all races, without a random draw from the
script generator. The first item that passes is bought and the try ends, so one
item at most:

| Order | Item | Test of its own |
|---|---|---|
| 1 | `sreg` | no attack target; at least 3 units in need, missing life 150 (read) |
| 2 | `hslv` | no attack target; at least 1 unit in need, missing life 300 |
| 3 | `stwp` | none |
| 4 .. 7 | `ofir`, `oli2`, `oven`, `ocor` | carries none of these four; a test of his attack, most likely that it cannot hit air (read) |
| 8 | `rnec` | a number of the hero is below 3, most likely his level (read) |
| 9 | `phea` | none |
| 10 | `pman` | misses at least 100 mana (read) |
| 11 | `plcl` | no attack target; at most 100 mana and misses at least 100 |

A unit in need: within 600 of the hero (himself included), no image, no attack
target, and it misses at least the life of the table, or it misses at least 50
and has at most 200. It is most likely a friend of the hero.

Tests of every item, before its own: not carried already; sold by this shop;
the required building is there; in stock. That the price must be payable is
assumed: the player had enough gold in all tries that got so far. No sign of
gold kept back for the build list was seen.

When none is bought, a shop that sells the zeppelin `nzep` is asked for one
while the player has fewer than 3 (read).

| Look | Hero, shop | Gold | Result |
|---|---|---|---|
| 172.242615 | Priestess 42414, `eden` 43057 | 160 | none: `stwp` carried; `oven`, `phea`, `pman` need a building; `plcl` fails its own test; the rest is not sold |
| 288.431488 | Blademaster 43647, `ovln` 42397 | 150 | none: `hslv` has an attack target; `stwp`, `oli2`, `phea`, `pman` need a building |
| 298.431488 | the same | 250 | none: `hslv` finds no unit in need (his life is 314.2) |
| 306.431488 | the same | 180 -> 80 | `hslv` 40678, first slot (his life is 208.1) |
| 312.431488 | the same | 130 -> 30 | `hslv` 38023, first slot |
| 326.431488 | the same | 170 | none: `hslv` out of stock |

**The purchase** is an order to the shop with the item code as the order. It is
carried out at once: gold paid, stock down by one, the item in the first free
slot, all before the next event. The hero does not walk to the shop (he was 529
and about 619 away); the 300 range for purchases does not matter here.

**Stock:** `hslv` 2 -> 1 -> 0, and still 0 at 330. Its data gives 60 s for a
new one (`stockRegen`); a return was not seen.

**Records:** order to the shop 122425 (freed 0.0001 s later), then the item
122426, its place on the map 122427 .. 122429, its ability on the hero 122430,
and that ability's watch on the hero's mana 122431. All six go with the last
charge (310.429264). 125273 .. 125279 at 312.431488 are taken and first freed
in the same way.

#### Computer heroes use a healing salve

Read in `c-SEA-4` (Orc, Blademaster 43647, item `hslv`, ability `AIrl`;
vector `c-SEA-4.hero-item-uses-0-330.tsv`). Six uses in 0 .. 330, all on
himself and all after a group order. Rules marked (read) have no case.

**Who asks.** The item itself tests a unit in need, and on success leaves a
request with the computer player. The tests run

- after the captain's group order has gone to all members, for each member;
- at a hit on the hero or on a friend, at calls for help and reports, and
  at a periodic report every 2.0 s. None of these led to a use here.

**Tests**, all needed:

1. The holder has no order, or its order is 851983 or 851988. With `move`
   (851986, the captain's retreat) the salve is not considered.
2. The unit is a friend or the holder, is a legal target and does not have
   the salve's buff.
3. It misses at least 400 life (`DataA`), or it misses at least 50 and has
   at most 200 life.
4. It has no attack target. This belongs to effects that a fight ends
   (`DataE` = 1). At a new group order the old target has just been
   cleared, which is why the uses follow group orders.
5. The player's last accepted request is at least 1.0 s old. Refused at
   0.630, 0.720 and 0.750 s. That is the middle AI difficulty; the lowest
   has 3.0 s, the highest no gap (read).

Enemies near are not tested.

**The order.** An accepted request starts the check of the computer player
that also orders hero spells (SPEC-0039), 0.001 s later on the queue clock.
When that is still inside the current update the order has the same world
time as the request (308.984407), otherwise that of the next event time
(307.739591 -> 307.744591). The check gives, in one event:

1. 852008 + the slot (852008 = first slot) on the unit. The use is complete
   at once: buff on, one charge gone, item gone with its last charge.
2. 851974 behind it. It starts when the use ends and leaves the hero without
   an order.
3. The captain meets a member without an order and gives it 851983 to the
   captain's point again. Its offer of the target is refused, because the
   hero still holds 851974 at that moment.

So the hero has no attack target, and a new walk. Its own check finds a
target 0.01 s later (307.754590, 308.994406).

**The buff** (`BIrl`): 400 life in 45 s, given in steps of 1.0 s, the first
1.0 s after the use. A hit on the unit removes it. In the five uses with a
known end it lasted 0.270 .. 0.940 s, so it healed nothing; the hero's life
shows only its own regeneration.

**Records** of the use at 307.744591: item order 122926 .. 122938, buff
122939, 851974 122940 and 122941, the new 851983 122942 .. 122953, its walk
122954 .. 122956. At 308.984407 the same in the same order: 123516 .. 123528,
123529, 123530 and 123531, 123532 .. 123543, 123544 .. 123546.

- Freed at once: 122954 (123544).
- Freed 0.0001 s later: the item order, the parts of 851974, the last six of
  851983 (122948 .. 122953; 123538 .. 123543), and the attack order of the
  group order that the use replaced.
- Kept: the buff until it is removed, and the first six of 851983 (122942 ..
  122947; 123532 .. 123537) until that order ends. Both went at the next hit,
  which removed the buff and started a retreat.
- The walk's two records live until the walk is replaced.

#### Computer units moving away when hit

A unit of a computer player that takes damage from an enemy may be
ordered to move away from its attacker. Read in `c-SEA-4`, 100 .. 200
(every test made, with its inputs; vector
`c-SEA-4.flee-tests-171-198.tsv`), and in the running game for the
rule.

The test is made when the unit takes damage (more than 0) from a unit
it can attack. It is made only if all of these hold:

- the unit belongs to a computer player and is not an illusion;
- it is not a summoned unit (`UNIT_TYPE_SUMMONED`). So a Carrion Beetle
  never moves away: `c-SEA-4` 39552, hit by trolls 39916 and 40034 at
  220.575348 and 220.615265, stops at this test, before its life is
  looked at;
- it is not casting a spell at that moment (read, not isolated);
- it is not already moving away (its current order is not 851986
  move). So there is no other cooldown;
- its player's AI has the option for it:
  - "heroes flee" (`SetHeroesFlee`) for heroes (unit type code
    starting with an upper-case letter);
  - "units flee" (`SetUnitsFlee`) for the others;
- its movement speed is at least 100, and the attacker has an attack.

A unit without an attack of its own always moves away. Otherwise let
`L` be its life before this hit's damage is taken off (the test runs
before the damage; `c-SEA-4` 43329: 330 = full life at 35748's hit of
171.657074, 309 at 40672's hit of 171.672043 after the first hit's
21):

- `rm` is its attack range against the attacker and `ra` the
  attacker's range against it.
- An attacker that cannot move: the unit moves away if `rm > ra`, or if
  the attacker is ensnared and is not the unit's own target.
- Life bands: it moves away if `L` lies in one of the bands
  [600, 610], [500, 510], [400, 410], [300, 310], [200, 210],
  [100, 110].
  - When `ra >= 200` and `rm <= 200` (a ranged attacker against a melee
    unit) only [200, 210] and [100, 110] count.
  - So most hits do nothing. A hit taken while the life is just above
    a multiple of 100 (by at most 10) starts it.
- If no band matched:
  - a non-hero moves away if `L < 150`;
  - a hero tests the 400 and 300 bands again, then moves away if the
    attacker is a hero with `ra < 200` and `rm > 200`, or if `L < 200`,
    or if its life is below 1/3 of its maximum.

The order is 851986 (move) to the unit's place plus `d` along the
direction from the attacker to the unit. The unit's place is the one
committed by the order itself: a walking unit is first stopped at the
time of the hit (its place at its last update plus its velocity times
the time since, as SPEC-0019 "After the swing"). `c-SEA-4` 43329 at
180.024673: place (4432709a, 440dcbe2) cells at its update of
180.019684, committed (44327345, 440dcb87), point (442e099c, 440c36b9);
`c-SEA-4.ghoul43329-moveaway-180.02-182.63.tsv`. Distance:

- for a non-hero, `d` = the attacker's attack range against it + 100
  (600 against the trolls' 500);
- for a hero, the same unless its life is below 200 or below 1/3 of
  its maximum, in which case it is 1200 (constant read, case not
  seen);
- 300 when the attacker has no attack (constant read, case not seen).

The point is computed in world units with the SPEC-0004 operations
(soft multiply, add, reciprocal; SPEC-0011 square root):
`dx = px - sx`, `dy = py - sy`, `len = sqrt(dx*dx + dy*dy)`, point
`= (px + dx/len*d, py + dy/len*d)`. IEEE single-precision arithmetic
gives a point up to 2 ulp off, and that can flip the side of the first
turn when the walk's goal lies almost straight behind the unit
(SPEC-0018 angle). The goal in cells is then `world * (1/32) + 384`,
with the same operations. `c-SEA-4` footman 43219 at 182.788925 (from
36818, d 200): place (45293fb0, c5fee85e), source (4524d400,
c6018400), dx 428d7600, dy 4303f440, len 4315b747, point (452f2777,
c5f96630) (IEEE gives (452f2779, c5f9662e)). Goal cells (43ebc9dd,
430699d0). Heading 40870d0a, signed angle to the goal -3.1415882, so
the first turn goes the negative way. The IEEE point gives -3.1415937,
which wraps to the positive side.

Units of a non-computer player in the same step get an attack order
(851983) to that point instead (not seen).

**The end of the move away.** Nothing of the time before the move is
remembered: neither the order it replaced nor the attack target. The
unit is then without an order (851974), and its captain orders it at
once ("A member without an order"): attack (851983) to the captain's
current target's place. The unit's next target check picks its
target, which may be another one. How often the captain gives the order
depends on how the walk ended:

- The unit is within reach of its point (distance at most 0.49 cells,
  tested on the next position): the order ends once, and the captain's
  attack is given once. 16 records.
- The unit gives up on its path (the mark of SPEC-0025, "Blocked units",
  case 2) and stands until it is turned: the move ends, the captain
  gives its attack, and then the giving up takes away the unit's
  current order, which by now is that attack. The unit is without an
  order a second time, and the captain gives the same attack again. 37
  records in the same tick; the first attack's go at its end
  (vector `c-SEA-4.records-184.729889.tsv`).

All eight ends read in `c-SEA-4` (footmen 41519, 42667, 43219, Blood Mage
42608) fit:

| End | Unit | Distance to its point (world) | Walk | Attacks given |
|---|---|---|---|---|
| 182.868759 | 41519 | 11.5 | reached | 1 |
| 184.729889 | 43219 | 32.0 | gave up | 2 |
| 185.812637 | 42667 | 13.0 | reached | 1 |
| 186.411392 | 43219 | 28.2 | gave up | 2 |
| 187.519089 | 41519 | 15.2 | reached | 1 |
| 188.182709 | 43219 | 58.2 | gave up | 2 |
| 196.610184 | 42608 | 8.2 | reached | 1 |
| 198.920380 | 43219 | 164.1 | gave up | 2 |

A ninth case, 38520 at 245.164215 (life 138.09, hit by 39976; at the hits of
245.064423 with 157.36 no test passed): point (10424.7754, -9582.2422), 600
from its place. It ends at 247.908508 at (10352.3848, -9571.1101), 73.2 from the
point: gave up. The hits on the way (life 115.80 and 94.84) change nothing.
Its life is then below 100, so the captain gives no attack: the captain's own
1.0 s timer at 247.998322 sends it to the captain unit (851988 on 43926). It
walks until 249.540115, when the net of troll 39946 holds it for 10.0 s.

The number of moves away before the end, the captain's target and hits
during the move play no part. The two endings belong to the walk of the
order, whoever gave it. Seen for an AI move (851988) to a place in the
formation: archer 40021 gives up at 306.764662 and 309.314352, and the
captain orders it twice in the tick, by the rules of "A member without an
order" (851988 on the captain unit). 37 records in the same order and
with the same free times as at 184.729889, with other kinds at six
places (vector `c-SEA-4.records-306.764662.tsv`). Read, not seen: an
order to board or to load (852043, 852046) is not taken away by the
giving up. A unit that gives up while it has an attack target may first
look for another enemy near it (not read further).

Cases in `c-SEA-4`:

- Ghoul 43329 (maximum life 330) hit by the trolls: the tests at life 330,
  309, 285, 261, 237, 214, 190 and 169 failed (ranged attacker: only
  the 200 and 100 bands). At 178.023834, life 145 < 150: it moves to
  (10169.94, 5952.16), 600 from its place (10768.09, 5999.21) along
  40672 -> 43329. Again at 180.024673 (life 120).
- Footmen 41519 at life 402.30 and 42667 at 405.23, hit by melee creeps
  (400 band). The Blood Mage at 507.26 (500 band) and 407.89 (400
  band).
- Records of 43329's order at 178.023834: order target (the attacker as
  context), order (end of tick), task action, task order parameter,
  three tasks and a task point (kept to the order's end), five tasks
  and a task action (end of tick), walk (helper freed at once, cluster
  and path freed at the walk's next cluster update after the order
  ends), and an order record with the attacker as context (kept).
- 43329's previous attack order ends at the end of the tick with its
  captain record, its acquisition records and its re-order parts.
- Footman 41519 at 181.731125 (hit by murloc 36720, a poison attack)
  gets the same records in the same order (vector
  `c-SEA-4.foot41519-flee-181.73-records.tsv`):
  - the poison of the hit comes first, with two records of its own (the
    poison effect and its damage over time, both kept beyond 185);
  - then the 14 order records, the walk (3) and the order record. That
    record has the attacker first in its context, so a trace that names
    the first unit lists it under 36720.
  - The kept order records are freed at 182.868851, when the order
    ends. The walk's cluster and path go at the next cluster update,
    182.898697.
  - End of the tick, in this order:
    - the captain's arrival record holding 41519's order (181.671249);
    - the transient order record;
    - the task target set by the captain's small check at 181.0;
    - the two task records of the attack's start (180.5);
    - the 180.5 group order's member records, from the last;
    - the five tasks and the task action of the new order, from the
      last.
  The ghoul had no poison records because the trolls' attack does not
  poison.
- Its order ended at 179.480804, when its captain gave its group a new
  order (the captain's records start that tick; not read further).
- In the same tick as the order, 43329's path agent was placed at
  (10736.0, 6032.0), the centre of the next cell diagonally (one cell
  -x, one +y) from its own. Why was not read.

**Damage from an ally or from itself.** A computer player's unit that
takes damage (not 0) from a unit of its own side (its own hero's Flame
Strike, `c-SEA-4` 193.292084 .. 194.280029, all ten moves read; vector
`c-SEA-4.fire-moveaways-193.29-198.15.tsv`) moves away with none of the
tests above:

- no life bands, no test for a move already under way: every damage
  step gives a new move that replaces the old one;
- there is no move when the damaging unit's own attack target is the
  damaged unit. One more test on the damaging unit was not identified;
  it passed for the Blood Mage each time;
- it moves away from its **own attack target** if it has one. Without
  one it moves away from the damaging unit. So at 193.292084 the
  footmen 42667 and 43219, both attacking murloc 36758, move 200 (range
  100 + 100) away from the murloc; at the next steps they have only the
  move order and go 700 (the Blood Mage's range 600 + 100) away from
  the Blood Mage;
- the Blood Mage is damaged by its own fire too. Casting, it has no
  target, so it moves away from itself: the two places are the same, and
  the direction is then its facing (the facing of SPEC-0013, which lags
  the heading of its walk). The offset is `(300 cos a, 300 sin a)`
  times `d / 300`, with `d` = 700, its own range + 100.

The direction from the facing is the general rule for two equal places.

#### Computer footmen order Defend when hit

A footman (`hfoo`) of a computer player reacts to a hit with its ability
Defend (`Adef`). Read in `c-SEA-4`, 235 .. 257 (vector
`c-SEA-4.footman-defend-hits-235-257.tsv`, every hit).

- **Which hits.** The ability reacts when its damage factor for the hit's
  attack type is not 1. By its data that is pierce (`DataA1` 0.5) only;
  the factor for magic and spells (`DataE1`) is 1, the other attack types
  have none. The troll's missiles are pierce. The unit's life, the size of
  the damage (21 .. 25) and the attacker do not matter. The hit of a net
  is not an attack hit and gives no reaction.
- **What happens.** If the ability's own timer is not running, the footman
  orders itself `defend` (852055). At every such hit, the timer is then
  started anew with 3.0 s. So only the first hit after a pause of 3.0 s
  makes the order.
- **The timer's end** orders `undefend` (852056) in the same way: 42667 hit
  last at 235.584137, end at 238.582901 (queue 238.584137, 3.0 s later).
- **The order without the research.** Defend needs the research `Rhde`,
  which this player does not have (no such research was seen; the ability
  was never on). The reaction does not test this: the order is made, takes
  one order record and is refused, the record goes at the next clean-up
  (0.0001 s later). The unit keeps its running order and attack, and the
  damage stays as it was. The same for `undefend`.
- **Place in the hit.** For one hit: the attacker is offered as a target,
  then the choice to move away (above), then the call for help, then this
  reaction. So the choice to move away is made earlier and does not depend
  on it: 42667 tested at 235.379562 (order Defend, no move away),
  235.574158 (neither) and 235.584137 (move away, no Defend order, timer
  started anew).
- Other units of the fight have no such ability, so they show no record.
- Not read: the case with the research done (the data give 0.5 of pierce
  damage, 30 percent chance to deflect, 0.3 for the speed); whether a
  footman of a human player has the reaction (most likely not, it needs the
  ability's automatic mark, which was set on all four footmen here).

#### Computer heroes answer a hit with a spell

Each ability of a unit under computer control has its own answer to a hit,
most often none. For Mirror Image the tests are in SPEC-0040. Many other
spells have one with conditions of their own, not studied: among them storm
bolt, war stomp, chain lightning, shockwave, frost nova, carrion swarm,
death coil, holy light, divine shield, blink, sleep, polymorph and the
summons.

Order of the steps at one hit, read in `c-SEA-4` at 274.217804 (ghoul 42894
hits Blademaster 43647):

1. the damage; the attacker's backswing starts;
2. the answers of the unit's abilities, one after the other. The attack
   ability is alerted (3.0 s) and keeps its target. Mirror Image gives the
   order 852123, which ends the attack, so the hero has no target now;
3. the call for help to the units near. The hero itself takes nothing, it
   is casting;
4. the captain is told of the attacker and runs its group step;
5. the unit's pause of 0.5 s between two calls starts.

So the captain is told **after** the spell order. Here it changes nothing:
its target 43414 attacks and is nearer to its point (about 45) than 42894
(about 316), and the other way to a new target, the target of its hero, is
closed because the hero has none. At 275.197754 the hero is back, its own
check takes 42894 and it tells the captain. Now the hero's target counts:
42894 becomes the captain's target, 43414 the next one, and the group gets
its order.

### Cancelling

The order 851976 (`cancel`; from the interface key Escape: replay
action `0x61` followed by `0x10` with flags `0x0040` and order 851976)
removes the last unit of the queue. Its cost is given back in full
(the gold shows from the next tick) and a trigger on
`EVENT_PLAYER_UNIT_TRAIN_CANCEL` runs. If that unit was in training,
its food is freed as well (food used 4 -> 2 in the test).

### Where the new unit appears

The unit is put on the first free place of a search in rings around
the building:

1. Let the building's pathing texture (SPEC-0022) cover the cells `X0`
   to `X1` and `Y0` to `Y1` (all its cells, also the unblocked border:
   the barracks texture is 12 x 12 cells with a blocked 8 x 8 centre).
2. Ring `n` (`n = 1, 2, ...`) is the border of the cell rectangle with
   `L = X0 - n`, `R = X1 + 1 + n`, `B = Y0 - n`, `T = Y1 + 1 + n`: the
   cells `(x, y)` with `x` = `L` or `R`, or `y` = `B` or `T`. For a unit
   of size class 1 (2 x 2 cells, SPEC-0020) these are the positions at
   which its footprint lies just outside the texture rectangle,
   touching it.
3. The cells of a ring are tried counter-clockwise, side by side in the
   cyclic order top, left, bottom, right, where
   - top is `(R - 1, T)`, `(R - 2, T)`, ... `(L, T)`;
   - left is `(L, T - 1)` down to `(L, B)`;
   - bottom is `(L + 1, B)` up to `(R, B)`;
   - right is `(R, B + 1)` up to `(R, T)`.
   The side the search starts with depends on the rally point
   `(rx, ry)` relative to the building's position `(bx, by)`, with
   `dx = rx - bx`, `dy = ry - by`:

   | Rally point | First side |
   |---|---|
   | `dx >= 0`, `dy >= 0` (also the building's own position) | top |
   | `dx < 0`, `dy >= 0` | left |
   | `dx < 0`, `dy < 0`, or no rally point | bottom |
   | `dx >= 0`, `dy < 0` | right |

4. A cell is free when the unit's footprint at that cell is passable
   (SPEC-0020, SPEC-0022) and not occupied by a standing unit
   (SPEC-0021). The first free cell is taken and the unit is placed at
   the centre of that cell. If no cell of the ring is free, the next
   ring is tried.

So without a rally point the footmen of a barracks at `(bx, by)`
appear at `(bx - 176, by - 208)`, then, while the earlier ones still
stand there, at `bx - 112`, `bx - 48`, `bx + 16`, ... (one footprint
further each time) on the same row. With a rally point to the north
or east the first place is `(bx + 208, by + 240)`, to the south-east
`(bx + 240, by - 176)`, to the north-west `(bx - 208, by + 208)`. For
the town hall (16 x 16 cells) the first places were
`(bx - 240, by - 272)` without and `(bx + 272, by + 304)` with a rally
point to the north.

### Rally point

The rally point of a building is set with
`IssuePointOrder(building, "setrally", x, y)` or, from the interface,
by a right click on the ground with the building selected (replay
action `0x12`, order 851971 `smart`, with the point and no object).
A unit trained by a building with a rally point gets the order 851970
(`OrderId2String` gives an empty string for it) right after it is
created, walks to the rally point by the rules of a `move` order
(SPEC-0018, SPEC-0020) and has order 0 once it has arrived (it stopped
within the arrival radius of the point: (587.86, -3000.57) for the
point (600, -3008)).

## Edge cases

- Units created by `CreateUnit` from a script take their food at
  once, also above the cap (test RTU: a footman, a peasant and three
  more footmen with one farm gave food 2/6, 3/6, 9/6), and a farm
  created by the script raises the cap at once (9/6 -> 9/12 in the
  same call). Only training waits for food.
- The first unit of a queue that starts at once is paid before its
  start event: the event already sees the lower gold and the higher
  food used.
- A unit that waits for food does not delay the units behind it in
  the queue from being paid (all were paid when ordered), but they
  wait behind it.
- Cancelling with only queued units removes the last one; the unit in
  training goes on.
- A trained unit that is placed where earlier units stand moves the
  place along the ring; units that walked away to a rally point free
  their place, so with a rally point every unit appeared at the same
  place.

## Open questions

1. Other buildings and units of other size classes (the ring rule was
   only seen for class 1 units), and units that cannot be placed at
   all.
2. Cancelling an item in the middle of the queue from the interface,
   and the replay action for it.
3. A rally point on a unit or a destructable.
4. What else a training changes in the checksum parts (SPEC-0024)
   besides the new unit; the parts per turn of `c-RTP-1` are given.
5. Training in a building under construction or being upgraded, and
   the food of units of other players.
6. The captains' range checks: when they are first armed, what sets a
   captain's range (Human B: 1100, 825, 850), the order in which a check
   finds units, whether the distance includes the unit's collision
   size, and what the outer check's units are used for. Also when the
   ready counts are cleared, and the captain's target-unit case.

## Sources

- Test maps on 1.27b under Wine, 2026-10-19, logged every tick (gold,
  lumber, food, orders, events with the game time of a reference
  timer): RTN (two barracks, one food-limited queue, one cancel), RTO
  (queue of 8 orders, cancel of the unit in training, positions on a
  flat map), RTQ and RTR (rally points in eight directions, town
  halls), RTT (waiting for food, not enough gold), RTS (random
  generators).
- A replay with mouse clicks, `c-RTP-1.w3g`.
- Debugger on the running game: the movement clock at the start and
  end events, the random generator calls.

## Verification

1. **Timing** (RTO): one barracks at (0, -3008), seven footmen ordered
   at 1.5 s (tick 301): start events at once and at each end; ends in
   ticks 4302, 8303, 12306, 16308, 20310, 24312, 28319, each with the
   movement clock values listed under "Timers of the engine". A second
   barracks given one footman ended in tick 4302 as well.
2. **Queue and costs** (RTO): gold 5000 -> 4865 at the first order and
   135 less for each of the next six; the eighth order returns false
   and costs nothing.
3. **Cancel** (RTO): the one footman of the second barracks cancelled
   at 6.0 s: gold back +135 and food 4/60 -> 2/60 in the next tick.
   (RTN): of two queued footmen the second is cancelled, food stays.
4. **Food** (RTN, food cap 12): the sixth footman of a queue does not
   start when food is 12/12; (RTT, cap 6): the fourth starts inside the
   `KillUnit` of one of the three trained footmen.
5. **Places** (RTO, barracks at (0, -3008), no rally point): the seven
   footmen at x = -176, -112, -48, 16, 80, 144, 208, y = -3216. (RTQ,
   RTR): first places for the rally directions as in the table above.
6. **Replay** `c-RTP-1.w3g`: the rally point at (13.787, -464.71) is to
   the south-east of the barracks at (0, 0), so the footman appears at
   (240, -176), takes order 851970 and walks to the point; random
   generator 2 is drawn once at its creation (RTS: one call, movement
   clock 23.999949 for a footman ordered at 4.0 s).
