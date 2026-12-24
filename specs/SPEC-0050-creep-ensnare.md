---
id: SPEC-0050
title: Creep spells - Ensnare of the ice troll trapper
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (replay c-SEA-4 read in the running game: the spell's checks, orders, records and timings)"]
---

## Behaviour

Neutral hostile creeps use some of their spells on their own (see
SPEC-0047 for Shockwave). This spec covers the creep Ensnare (`ACen`,
base code `Aens`, order string `ensnare`) as the ice troll trappers
(`nitt`) of `c-SEA-4` use it. The other creep with `ACen` in the
1.27b data is `nmrr`; it runs the same checks (one seen at 172.5 in
`c-SEA-4`, not attacking, no cast).

### Data

`ACen` (`AbilityData.slk`, 1.27b patch): cast range 500, duration 10
(5 on heroes), cooldown 10, mana 0, cast time 0, `DataA` 0.6,
`DataB` 200, `DataC` 128, buffs `Bena` (air) and `Beng` (ground),
targets ground, air, enemy, non-hero, neutral. Missile speed 1500,
homing (`NeutralAbilityFunc.txt`). `nitt`: 400 life, no mana.

### When the creep considers the spell

Not at hits or calls for help in the way of SPEC-0047. The creep's
own spell check at those events (read 110 times in 171 .. 176) never
cast Ensnare on the ghouls that attacked it. Its condition for a
target that can move is that the target has no attack with a range
above 0, so it most likely only answers units without a weapon. Not
tested further.

The cast comes from a **range event of the ability**:

- The ability of each such creep watches the units near it. The watch
  runs every 0.5 s from the moment it is made: when the creep wakes
  (SPEC-0030), and before the first sleep most likely at the map's start
  (runs at 171.0, 171.5). In `c-SEA-4` the camp woken at
  219.856842 has its runs due at 220.356842, 220.856842, 221.356842 and
  so on, each in the first tick at or after that; the camp woken at
  234.790787 at 235.290787. Creeps woken together run in wake order
  (35710, 39916, 40034). Nothing is handed at the wake itself.
- A run hands the ability every unit that is in range now and was not in
  range at the previous run. The first run after the wake hands all that
  are in range.
- In range: the distance between centres is less than 700 + the
  collision size of the unit handed. The creep's own size is not added.
  Units were handed at 710.7, 713.7 (ghouls) and 726.2 (Crypt Lord).
- **The order of the units** is the visiting order of the call for help
  (SPEC-0019, cells of 256) taken backwards: the row with the highest y
  first, in a row the highest x first, in a cell the unit that entered it
  first. A unit whose body lies over several cells counts in the lowest
  of them (lowest row, then lowest column). It is not the order of
  distance. This gives all six runs with several units in the vector
  `c-SEA-4.ensnare-range-events-219.80-236.05.tsv`, and 42460 before
  42894 at 171.5. The order inside a cell is taken from SPEC-0019; the
  times of entry were not read.

### The decision

For each unit handed, a cast request is made when all of these hold:

1. the creep belongs to a neutral player (player number 12 or more);
2. the spell is ready (cooldown over, able to cast now);
3. the creep is attacking: its attack has a current target. At 171.0
   the trolls had not acquired yet (they acquired at 171.028381), so no
   request was made;
4. the unit is not an ally of the creep.

No draw is made. The request goes to the computer AI of the neutral
player:

- **An accepted request starts a pause of 1.0 s for the whole player.**
  While it runs, every request is refused, whichever creep, camp, target
  or spell it is for. A refused request is lost: the unit is not handed
  again while it stays in range.
- So of the creeps and units of one run, the first creep in the order of
  the runs gets the order, on the first unit handed to it that is not an
  ally. At 171.502396 that was 40642 on 42460 (42894 refused); at
  220.360794 it was 35710 on 39552, and the requests of 39916 and 40034
  for the same units were refused, although all their tests passed.
- The pause runs from the tick of the request: accepted at 220.360794,
  it still refused a request at 221.358719.
- The accepted request is carried out in the same tick, in its own event
  after the runs (220.361786, after the requests of 220.360794). The
  order is given if the target is still valid for the spell.
- **Neither the request nor that check looks at hero or non-hero.** Only
  the start of the order tests the spell's targets in full. So a hero
  handed to the creep takes the request and its pause, and the order
  then ends at once (edge case "An order on a hero").
- The length depends on a setting of the computer player: 1.0 s here,
  with other values 3.0 s or no pause. Most likely the difficulty (easy
  3.0, normal 1.0, harder none); only 1.0 was seen.
- Without a running pause two more rules would apply (read, not seen at
  work): a second request of the same creep replaces its first, and a
  request for a target that another creep has asked for is refused.

The rating rule of SPEC-0048 (row 18, "not ensnared") is for target
choice of attacks, not for this.

### The cast

- **The order** is a unit target order on the chosen unit. It replaces
  the creep's attack. Records in `c-SEA-4` at 171.502396 (vector
  `c-SEA-4.records-171.50-171.53.tsv`):
  - the order's records: order target, task action, the ability's task
    action and two tasks, a task order parameter and the ability
    target (both with the target unit as context), a task target, then
    three tasks, two task order parameters and a task action;
  - a walk: helper (freed at once), cluster, path;
  - at the end of the tick (deferred) the new order's transients go,
    and so do the seven records of the attack order the creep had taken
    at 171.028381.
- **The walk and the range test** (vector
  `c-SEA-4.troll40642-ensnare-171.50-173.54.tsv`). The creep walks a
  path to the target's place. The test point is that place as taken
  at the walk's search, renewed about every 0.51 s (171.502396,
  172.011337, 172.520279), as for a chase (SPEC-0019). The creep is in
  range when the distance between centres is at most cast range plus
  both collision sizes, 500 + 32 + 31 = 563.
  - At 172.520279 the renewed point (10580.13, 5919.30) was 538.5 away.
    The creep stood and turned by its turn rate (0.5 per update) to
    face the target.
  - At 172.699905 it was facing (within 0.2, as SPEC-0035), and the
    cast started there.
  - The walk's cluster and path are freed at its next cluster update
    (172.729843); the order's task target goes at the start of the cast
    (deferred, 172.699997).
  - The path of 171.502396 first led away from the target, round the
    camp. Earlier, while walking, the creep was 534 from the target
    itself but not near the then test point, so it did not stop.
- **A waypoint on the way.** When the high-level path has waypoints,
  the range test is made against the current waypoint, with the same
  reach. When it passes there, the creep does not cast. It takes the
  next goal of the path, drops its local path and stands. From its next
  update it asks for a new local path, and that search is held by the
  search throttle (SPEC-0020 step 4). Until the search runs, it stands
  and only turns toward the new goal. Read in `c-SEA-4`, murloc 36758 on
  footman 41519, ordered at 188.003082 (vector
  `c-SEA-4.murloc36758-ensnare-stand-188.03-188.54.tsv`):
  - 188.028030 (cycle 7292): local search to the waypoint (2608, -7696),
    155 iterations; the stamp stays at 7292.
  - 188.122833 (7295): 17.534 cells from the waypoint, reach 17.5625:
    it passes. The next test point is the order's goal.
  - 188.152771 .. 188.302460 (7296 .. 7301): six attempts, all refused
    (7296 - 7292 = 4 up to 9, below 10). It stands, turned to the
    order's goal.
  - 188.332397 (7302): the 10th cycle, the search runs (136
    iterations) and it walks in the same update.
  - The stop does not restart the renewal countdown of SPEC-0019. It
    was set to 16 at 188.028030 and ran out at 188.541962, 17 cycles
    later. The goal became 41519's place of that cycle.
- **The missile** is launched at 173.198868, the cast point (`castpt`
  0.5) after the cast start. It flies at 1500 and homes. It arrives at
  173.498245, 0.30 s later. The launch takes the missile's records
  (four parts and the missile).
  - The re-aim every 0.1 s (SPEC-0016) is made only when the target's
    speed is above 0 at that moment. On a target that stands or is held
    the missile keeps its launch timer: it arrives in the first tick at
    or after launch + distance / 1500, not on a 0.1 s step.
  - Both cases on footman 41519 in `c-SEA-4` (vector
    `c-SEA-4.ensnare-flights-41519-189.09-191.905.tsv`):
    - walking, launched 189.090820: steps 189.190811 (7.695 cells left)
      and 189.290802 (2.013 left, less than a step of 4.6875), arrival
      in that step's event, 189.295395;
    - held, launched 191.520767 from (466.640625, 121.718750) at
      (469.262451, 139.520309), 17.9936 cells: no step at all, due
      191.904630, arrival 191.904968.
  - **A near target.** The test "less than one step (150) left" is made
    at the launch too, whatever the target's speed. When it holds, the
    net arrives in the next tick. `c-SEA-4` 35710 on 39552, which stood
    137.1 away: launched at 220.859756 from the troll's own place,
    arrived at 220.864746. A standing target at 150 or more gets the
    launch timer of distance / 1500.
  - The launch place is not always the creep's own place. 36788 stood at
    (467.143066, 122.223778), so the missile started 0.71 cells (22.8)
    away from it, on the far side from the target; from its own place the
    net would arrive two ticks earlier. The offset rule was not read.
- **The order's end** comes after the backswing (`castbsw` 0.51): at
  173.712891 the order's kept records go (77750, 77748, 77747, 77746,
  77745, 77743).
- **The buff** comes in the missile's arrival event (173.498245, queue
  the same). It puts the ground Ensnare buff (`Beng`) on the target for
  10 s on a non-hero (the data has 5 s for heroes, but the spell
  does not accept a hero). Records of
  `c-SEA-4`, 78300 .. 78335, all with the target as context (vector
  `c-SEA-4.ensnare-arrival-173.50.tsv`), in this order:
  - the buff: its record and two timing parts, kept to the buff's end
    (freed at 183.497543 = arrival + 10.0);
  - a walk for the target: helper freed at once, cluster and path freed
    at that walk's next cluster update (173.513214). It is made only
    when the target has a walk at the hit. A target that stands in range
    of its attack target has none, and nothing is made here;
  - two effect images of four parts each. The first four are freed at
    the end of the tick; the other four are kept.
  - a detection record and a shared-vision record (the target is
    revealed to the caster's side), kept. A unit gets each of them once:
    they stay after the buff's end, and a later net on the same unit
    makes none. `c-SEA-4` beetle 39552: made at 182.634247, still there
    at 220.864746;
  - a short order of the target, made and ended in the same tick: an
    order, task action, four tasks and a task action, all freed at the
    end of the tick;
  - the target's new order: task action, task order parameter, two
    tasks and a task point (kept), then four tasks and a task action
    (freed at the end of the tick);
  - its walk: helper (freed at once), cluster and path, kept. These and
    the five kept order records were freed at 183.108261 .. 183.108353,
    before the buff's end, for a reason not read.

  At the end of the tick (deferred) the target's previous order goes
  too. For ghoul 42460 these were its attack order records of 170.0
  (77314 .. 77318, 77370 .. 77372). Its old walk's path and cluster
  (77376, 77375) are freed at the next cluster update, 173.513214.
  - Expected from the data: the target cannot move and air units come
    down (`Bena`). Not read here: whether it attacks while ensnared.
  - Units with the buff rank lower in target choice (SPEC-0048, row
    18).
  - The missile's five records stay 5 s after the arrival (freed at
    178.497940).
- **A net on a target already ensnared** keeps the old buff and starts
  its time anew. Nothing else changes: no new records, no stop, no new
  order or walk, no new effect images; the order and the attack target
  stay. `c-SEA-4` 41519: buff 83900 .. 83902 of 189.295395 (due to end at
  199.295) is hit again at 191.904968 and ends at 201.904266, 10 s after
  the second hit. The second missile's records go 5 s after its arrival
  as usual.
- **Two notices per hit.** Every net hit, on a free or a held target,
  tells the target twice that it was attacked by the caster, first before
  and then after the buff. The first makes its call for help (SPEC-0019)
  and starts the call timer. The second finds that timer running and
  makes no call. Seen at 173.498245, 189.295395 and 191.904968.
  - **The second notice can give an attack target.** The buff's short
    order drops the target's attack target, and the new order is the old
    one given again: same order, same point, no target unit (ghoul
    43329, hit in a Cannibalize order, got its captain's attack point
    instead). The second
    notice then offers the caster to a unit without a target. The unit
    takes it if the caster is in range with the held range (128 plus
    both sizes, see the edge cases), otherwise it stays without one.
    `c-SEA-4` 220.864746: 35710 is 137.1 from beetle 39552, taken. At
    173.498245 (446.6 away), 182.634247, 186.246735 and 189.295395 the
    range test fails, also for the beetle of 182.634247, whose target
    before the hit was the caster itself.
  - Taking it makes seven records after the new order's walk: a task
    action, two tasks, a task target, a task, a task target and a task
    action (93412 .. 93418). The last two go at the end of the tick, the
    last one first. The fifth (93416) is freed at the end of the tick in
    which the reaction delay ends (world 220.919632). The first four stay.
  - The usual acquired attack follows (SPEC-0019), with the walk of a
    held unit: reaction delay 0.058291 from the arrival, end at
    220.919632; no path is followed, the "in range" of 220.939590 is the
    facing test (0.2 rad). The attack cooldown runs on through the net:
    it ends at 221.029404, the swing starts there and hits at 221.358719.
  - The acquisition check starts anew: 0.01 s after the arrival
    (220.874725), then 1.0 s after each check while it has a target
    (221.872650). Vectors `c-SEA-4.ensnare-hits-state-173.50-220.86.tsv`
    and `c-SEA-4.beetle39552-after-net-220.86-222.54.tsv`.
- **The target's mark.** The first Ensnare order on a unit makes a mark
  on it; further orders on the same unit share it, and it goes with the
  end of the last of them. `c-SEA-4` 41519: made at 188.003082 by 36758's
  order (83227), shared by 36788's of 189.504959, freed at 191.969925 with
  that order's kept records (84033, 84035 .. 84038), 0.449 s after the
  launch (`castbsw` 0.45).
- **After the cast** the creep goes back to fighting as after any spell
  order; when exactly was not read. Its next Ensnare is possible 10 s
  later.

## Edge cases

- An ensnared unit keeps its walk but has speed 0: it still searches
  its path, makes its look-ahead checks (with blocks and patience draws)
  and turns to its path point by its turn rate. `c-SEA-4` ghoul 43329
  (ensnared 186.246735): the captain's attack given again in that event
  (point (11000.32, 6071.17)) turned it to its first path point (10800,
  5904) in the updates 186.261703 and 186.291641 (vector
  `c-SEA-4.ghoul43329-heading-186.20-188.61.tsv`).
  An order to a tree given while it is ensnared is different: no path,
  it only turns to the tree and the order ends (SPEC-0029, "A held
  worker ordered to a tree").

- **An ensnared melee unit attacks within 128.** While the net holds, its
  weapon range is `DataC` 128 instead of its own (`rangeN1` 90 of a
  footman), and since it cannot move, its acquisition radius is the
  weapon range, not `acquire` 500. Both sizes are added as usual, so a
  footman (31) takes a murloc (31) within 190. The range is 90 again
  after the net's end. Everything else is the usual attack of SPEC-0019:
  the check every 0.5 s, the reaction delay, the face movement (no path,
  arrives by its angle), swing, cooldown. Read for `c-SEA-4` 41519
  (vector `c-SEA-4.foot41519-held-attack-195.44-202.52.tsv`): checks with
  murloc 36720 at 310.4 and 300.5 find nothing; those at 178.9
  (196.300827) and 188.3 (201.729538) take it.
  - A cooldown that ends with the target out of reach drops the target,
    as the unit cannot chase (199.219757, distance 449.6). In the same
    event the order's own walk to its point is made again: the unit turns
    to its path and stands until it takes another target or gets an
    order.
- **The order at the net's end.** The end gives the target an internal
  order without a target. A unit that has an order queues it behind that
  one (one record, kept until a new order clears the queue: 41519's
  88219 of 201.904175, freed at 202.418198 with the captain's new order;
  also ghoul 42460 at 183.497452 and beetle 39552 at 192.633453). A unit
  without an order runs it at once: a second record, its task, is taken,
  and both go at the end of the tick (ghoul 43329 at 196.245941: 86066,
  86067).

- Only the trapper that was already attacking cast. Its camp mate
  40672 had its units handed at 171.0, before the camp acquired, and
  was not handed new units after that up to 176.6, so it did not cast.

- **An order on a hero ends at once.** `ACen` allows only non-hero
  targets. 40034 was ordered on Crypt Lord 43213 (666.3 away) at
  221.857681, with its spell ready. The order's start refuses the hero;
  distance, cooldown, mana and the running swing play no part (the start
  was compared with 35710's good order of 220.360794: the tests are the
  same up to the hero test). What stays:
  - the spell is not used, its cooldown does not start; the pause of
    1.0 s runs as for a good request;
  - the attack is given up: no target, no order, no walk. The swing begun
    at 221.668076 never launches (due 221.968), and its cooldown of 1.6
    does not hold back the next one, which starts at 221.957474;
  - records: order target and task action are taken; at the end of the
    tick the task action goes, the old attack's records go, then the
    order target;
  - the refused order does not touch the acquisition check timer. The
    check of 221.867661 (queue 221.871582) is the usual one, started for
    1.0 s at 220.869736 (queue 220.871582), when the troll still had a
    target. Now it has none, so the radius is the camp's 200 (SPEC-0030)
    and the next check comes after 0.5 s. It finds nothing: ghoul 42894
    is 268.5 away with a limit of 263, all others are farther. The
    remembered enemy (39552, from the call of 221.358719) was cleared by
    the order, so it is not tried;
  - a call for help gives the troll its next target (221.937515, ghoul
    42460 hits 35710), with the usual reaction delay.
  Vector `c-SEA-4.troll-fight-events-221.20-223.50.tsv`.

## Open questions

1. Which setting picks the pause of 3.0 s, 1.0 s or none, and whether
   the neutral player always has 1.0 s.
2. (Closed: the order of 221.857681 was on a hero, see the edge cases.)
3. The exact use of `DataA` and `DataB` (`DataC` is the melee range of a
   held unit, see the edge cases).
4. What the creep does right after the order's end (173.71): most
   likely back to its attack; not read.
5. Whether the spell check at hits and calls ever casts Ensnare (on a
   target without a weapon).

## Sources

- Replay `c-SEA-4` (game-data/1.27b/replays), read in the running game
  under Wine, 2026-12-13: the spell's checks at every event 170.9 ..
  176.6, the computer AI's queue and order, and every record of the
  cast.

- The same, 2026-12-24: every run of the watch, request, pause and
  Ensnare order of the woken camps, 219.80 .. 236.05.

## Verification

1. `c-SEA-4`: troll 40642 is ordered to ensnare ghoul 42460 at
   171.502396 (queue 171.503387). Missile at 173.198868, buff at
   173.498245.
2. Vector `c-SEA-4.creep-ensnare-171-176.tsv`: every unit handed to the
   trappers' Ensnare, with the test results.
3. Vector `c-SEA-4.ensnare-range-events-219.80-236.05.tsv`: every unit
   handed, with the result of the request. Ensnare orders in it: 35710
   on 39552 (220.360794), 40034 on 43213 (221.857681), 39916 on 42830
   (226.358322), 35938 on 42667 (235.294739).
