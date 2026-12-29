---
id: SPEC-0030
title: Creeps guarding their place (Neutral Hostile)
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (test maps logged every tick)"]
---

## Behaviour

Units of the neutral hostile player (`Player(12)`, "creeps") stand at
the place where they were created, their **home**, and fight units of
other players that come near, as other units do (acquisition,
SPEC-0019). This spec gives what is particular to them: helping each
other and going back home. Measured with kobolds (`nkob`), knights, riflemen
and footmen, by day and at night; creeps with abilities are not
covered.

### Data

From `Units\MiscGame.txt`:

| Field | Value | Use |
|---|---|---|
| `GuardDistance` | 600 | distance from home after which a chase can end |
| `MaxGuardDistance` | 1000 | (see open question 1) |
| `GuardReturnTime` | 5.0 | seconds |
| `CreepCallForHelp` | 600 | radius of the call for help between creeps |

### Joining a fight

A creep acquires a target like any unit (its weapon's `acquire`, 500
for a kobold). Other creeps near it come as well: in test RUK two
kobolds stood 128 apart; a footman walking past came within 497.8 of
the first one (inside its 500) when it was 618.5 from the second, and
both left their places (in ticks 24 apart, the reaction delays of
SPEC-0019). A kobold 400 from one that a knight hit joined the chase
in the same way. The call reaches `CreepCallForHelp` (600) from the
creep that acquired or was hit (assumed from the data; the tests only
had creeps 128 and 400 apart).

While a creep chases by acquisition its current order is 0
(`GetUnitCurrentOrder`).

**Camp creeps placed with the map** can have a smaller acquisition
range. In `c-SEA-4` the three trolls of the camp at (10847, 6049)
(`nitt`, weapon `acquire` 500, collision 32) acquire with a range of
200, read in the game at each of their checks 170.03 .. 171.03 (the
weapon range 500 is not used). Their checks found ghoul 43329
(collision 31) at no time while it was 532.6, 526.5, 395.6 and 404.0
away; troll 35748 took it at 171.028381 at 257.78. So the reach is most
likely `200 + c_a + c_t` = 263, as for the normal range (bounds read:
above 257.78, below 395.6). The 200 is most likely the map's
per-unit "target acquisition range" set to the camp value (200 is the
editor's camp radius); the trolls were not created by a script.
Vector: `game-data/1.27b/replays/c-SEA-4.creep-checks-170.03-171.03.tsv`.
The 200 replaces `acquire` in all rules of SPEC-0019, so a creep that
has a target checks with the larger of 100 (half of 200) and its weapon
range. Read for trolls 35710, 39916 and 40034 at 221.37 .. 222.37: 200
without a target, 500 (their weapon range) with one, measured from the
creep's own place, plus the two sizes as usual. 35710's check without a
target of 221.378677 took ghoul 42460 at 152.3; 40034's of 221.867661
found nothing, the nearest enemies being ghoul 42894 at 268.5 (limit
263) and beetle 39552 at 289.1 (limit 248).

### Creep groups

The creeps of the neutral hostile player are kept in groups, which
spread a fight through a camp.

- **Joining.** A creep joins a group when it is created. It joins the
  nearest group that has had fewer than 12 joiners and whose first
  living member is near it: squared distance in path cells (32 world
  units) below 676, i.e. less than 26 cells (832 world units) between
  the centres, measured to that first member only. If there is no
  such group, it starts a new one. `c-SAK-1`: kobold 14 at (1050,
  -150) is 800 (25 cells, 625) from kobold 8 at (250, -150), the first
  of the camp made before, and joins it; kobold 15 at (1050, 150) is
  854.4 (26.7 cells, 713) from kobold 8 and starts a second group, which
  the later creeps join. A reach of 676 world units would have split
  them at kobold 14. The first creep of a group takes one more entry of
  the object table at its creation (SPEC-0024). A creep
  is in one group only and stays in it: walking away from its camp
  does not change its group. A dead member drops out; its place can be
  taken by a later joiner. In `c-RZJ-1` all eight creeps of the camp
  are in one group (the only group of the game).
- **Relay.** On every hit on a member, a fatal one included, every
  other living member of its group tries its own call for help, in the
  order of the group's places (the order of joining), each with its own
  0.5 s call timer (SPEC-0019, "Creeps: 0.5 s"). The relay does not
  depend on the victim's own call: when the victim's timer blocks its
  call, the relay still runs. A relay also runs when a creep acquires a
  target at its own acquisition check.
- **No further chain.** A call made in a relay is an ordinary call
  around the member that makes it (`CallForHelp`); it does not start
  another relay.

Read in the game, `c-RZJ-1`:
- 3722: ogre 14 dies of the Water Elemental's hit. Kobold 8, the Ogre
  Lord, gnolls 12 and 13 and ogre 15 try in that order, and ogre 15
  calls.
- 3731: the Archmage's missile hits the Ogre Lord, whose own call is
  blocked. Kobold 8, gnolls 12 and 13 and ogre 15 try, all blocked by
  their timers.
- Ogre 15's calls between 3700 and 4054: 3722 (relay), 3827, 3941 and
  4049 (its own hits). Its other tries fell within 0.5 s of a call.

### Going back home

A creep's home is the point where it was created; a `move` order from
a script does not change it (a kobold moved 600 away by a script, then
drawn into a chase, went back to the point of its creation).

A creep that has gone too far from its home gives up the chase
`GuardReturnTime` (5 s) after a **guard check** finds it outside its
zone (below): it gets a `move` order (851986) to its home, walks back
and stands there with order 0 (within 8 to 12 of the home point in the
tests). Attacks on it
did not delay this in any test: hits by a rifleman 3 s after it passed
600, hits every 1.5 s from the moment it passed 1000, and a hit by the
very knight it chased (which turned back and attacked it 2.5 s after
it passed 600) all left the time from passing 600 to turning back at
1052 to 1080 ticks. On the way home it does not answer attacks (a
kobold shot by a rifleman every 1.5 s kept its `move` order until it
was home) and fights again once it is home. A call for help from a
creep of its camp (SPEC-0019) does reach it on the way home, though:
it answers and attacks at once. Replay `c-RXD-1` (read in the game):
creep 8 reached home in tick 5917 (its order ended), its acquisition
check of 5919 took worker 2 and called for help, and creeps 6, 7 and 9,
still walking home, answered the call in that same tick (in the order
8, 6, 7, 9) and attacked worker 2. When the move order home ends,
the creep's acquisition check starts again 0.01 s later and its guard
check timer restarts (2.0 s); creep 8: home at queue time 29.5793381
(tick 5917), check at 29.5893364 (tick 5919). While the move order home lasts,
the creep's own acquisition check looks for no target at all: it only
restarts itself, after 0.5 s without a target and 1.0 s with one. An
attack taken up by answering a call does not end that state. It ends
only when the move order home ends. Creep 6 of `c-RXD-1` (read in the
game): the return timer gave the move order home at 4557, and its check
restarted with 0.01 s there (4559). Its checks at 4559 .. 5859 (every
0.5 s) and, after it answered the call at 5954, at 5959, 6159, 6359
(every 1.0 s) searched nothing. So it kept unit 2 although unit 3 was
nearer, until the move order ended at 8492.

**Losing the target.** When the target of a creep that fights from its
guard state dies, the creep gets a movement back to its guard point at
once, in that tick. The guard point is the creep's position where its
last walk home ended. Its acquisition check restarts 0.01 s later.
Read in the game, `c-RXD-1`:
- 5917: creep 8's walk home ends at (392.3828, 400.0463) (its committed
  position then, `43c43100`, `43c805ed`).
- 6665: its target, unit 3, dies (creep 9's hit). The same tick already
  had creep 8's backswing-end check, earlier in the queue, which gave
  it a face movement towards unit 3. With the death, creep 8 gets the
  movement back to that point instead.
- 6667: it turns one step towards the point (5.476150 -> 5.976150) in
  its member step. After the batch, its restarted check takes unit 1.
The case of a creep that never walked home (whether the point is then
its start position) was not read.

**Losing the target in a backswing.** A creep whose target dies by its
own hit stands until its backswing ends (`D` + the backswing time on
the queue). A call for help answered during the backswing does not
survive it. At the backswing's end the attack's check finds no target,
so the creep gets the walk back to its guard point, with its
acquisition check restarted 0.01 s later. If that check finds a target,
the attack order follows after the reaction delay. Read in the game,
`c-RXD-1` creep 9:
- 6665: its hit kills unit 3 (backswing 0.6 s).
- 6667: it answers creep 8's call (log: a 9 1); this leaves no trace in
  its movement.
- 6665 .. 6785: no commit; it stands at (388.1508, 391.1045).
- 6785: backswing end. No target, so it gets the walk to its guard point
  (387.4614, 402.6797) = (`43c1bb10`, `43c95700`), its position where
  its walk home ended at 5761.
- 6787: first member step, one turn step towards that point (5.480618
  -> 5.980618). After the batch, its restarted check takes unit 1 (log:
  a 9 1 at 6787), reaction delay 0.1623 s.
- 6820: the attack order on unit 1. Goal: unit 1's position, (389.7260,
  385.4998).
- 6823: it walks; first path point (389.5, 390.5).

A creep that already attacks the target named by a call does not take
it again: its order and path stay, with no extra commit. Read in the
game, `c-RXD-1`: creep 7, chasing unit 1, at 6787 (creep 9's check
took unit 1 then). Creep 7 has only its ordinary walking commit there,
no acquisition row, and its path point (387.5, 388.5) is kept.

**Calls restart the return timer.** A call for help reaches every
creep of the camp. A receiving creep whose return is still in progress
gets its return timer (`GuardReturnTime`, 5 s) restarted, if it stands
within `MaxGuardDistance` (1000, read in the game) of its home point
(its start position in the camp). The return is in progress from the
start of its return timer until its walk home ends. This also holds
when the creep keeps its order because it already attacks the
caller's target. The creep's zone (`GuardDistance`) plays no part.
A creep whose return is in progress and that stands farther from home
does not answer the call at all: the distance test is the one of the
walk back's "already there" (SPEC-0019), squared distance in path cells
against `(1000 / 32 + c)^2`, `c` its collision size in cells, so the
reach is 1000 plus its collision. Nor does such a creep answer while it
is walking back with at most 0.6 of its maximum life. `c-SAK-1`, tick
2587: gnoll 16, its walk home ordered at 2566 and still standing at
(64.292, -335.255), 1089.05 from its home (1150, -250), was looked at
by seven calls and answered none.
The same restart comes from every event that reaches the creep this
way, not only from a creep that acquires a target:
- the call of a camp creep that is hit while it is busy fighting
  (SPEC-0019: a damaged unit calls whether idle or busy, at most once
  in 3 s);
- the area call of a spell and the impact call of a missile
  (SPEC-0019, "Reach", "Spell damage");
- a hit on the creep itself.
`c-RZJ-1` ogre 14 (read in the game): its return timer started at 1436
and was restarted at 1511, 1549, 1577, 1629, 1685, 1781, 1829, 1847, 1955,
2051, 2117, 2141, 2220, 2321, 2341, 2387 and 2423. The causes were hits
on itself, calls of creeps 9 and 10 hit by footmen and the Paladin,
Blizzard waves and an elemental's missile. So it fought footman 2 on
and did not walk home.
When the timer expires, the creep gives up: a stop commit, then the
walk home. Read in the game, `c-RXD-1` (homes in world units: creep 6
(100, 450), 7 (-60, 520), 8 (260, 520), 9 (100, 600)):
- creeps 6 and 7 have their return in progress from 4557 on (their
  walk home never ended before 8492); creeps 8 and 9 had ended theirs
  (5917, 5761);
- calls at 5919, 6667, 6763 and 6787 reached all four creeps, and each
  restarted the timers of creeps 6 and 7 only, both within 1000 of
  home;
- the last restart (6787, q 33.9292488) expired at tick 7788;
- creeps 6 and 7 got stop commits at 7788 and walked home from 7790.
Their guard checks (every 2 s) do not stop or restart this timer.

**What restarts the guard checks.** The guard check is a periodic
2.0 s timer. Its phase is set anew (first check 2.0 s later) when:
- the creep's walk home ends;
- the creep enters a fight from having no target: its own acquisition
  check takes a target, or it answers a call;
- the creep's target dies (also for the killer).
A switch to another target while already attacking does not restart
it. Read in the game, `c-RXD-1`, creep 8:
- restarts at 5917 (home), 5919 (its check takes unit 2), 6665 (unit 3
  dies) and 6667 (its check takes unit 1, q 33.3292503);
- no restart at its switches of 6419, 6619 and 6968;
- the checks of 6667 + 2 s * k found it out of its zone at k = 3: return
  timer started at 7868 (q 39.3292503), give-up at 8869.
Creep 9: restarts at 5919 (answering the call), 6665 (its own kill of
unit 3) and 6787 (its check takes unit 1). The creeps that answer
draw their reaction delays like any (order 8, 6, 7, 9 here), and one
that enters the fight outside its zone starts its return timer at once
(creeps 6 and 7). Measured, by the distance from home logged every 4 ticks
(ticks counted by the test's 0.005 s periodic timer from the start of
the test, game tick = count + 202):

| Creep | Passed 600 | Passed 1000 | Turned back | Farthest |
|---|---|---|---|---|
| kobold chasing a fleeing knight | tick 731 | 1027 | 1811 | 2056 |
| the same, shot by a rifleman from tick 1364 | 737 | | 1815 | 2048 |
| kobold shot every 300 ticks from passing 1000 | | 1058 | 1823 | 1362 |
| kobold hit again by the knight it chased (tick 1708) | 816 | | 1896 | 1651 |
| kobold hit by a knight, chasing | 779 | 1079 | 1831 | 2017 |
| second kobold of that camp | 775 | 1091 | 1831 | 1976 |

So the creeps turned back 1052 to 1080 ticks (5.3 to 5.4 s) after
passing 600 from home, attacked or not, and passing 1000 did not make
them turn back at once. The two kobolds of one fight turned back in the
same tick. The rule behind these times is the guard check below.

### The guard check

Each creep has its own check, made at fixed times:

- **When it starts.** When the creep enters a fight (it acquires a
  target, or it is called to help, SPEC-0019), it is checked at once and
  then every 2.0 s (400 ticks) from that moment. A creep called to help
  enters the fight in the same tick as the creep that called it, so the
  creeps of one camp are checked in the same ticks.
- **The zone** is the circle of radius `GuardDistance` (600) plus the
  creep's collision size around its home: the creep is outside when
  the distance between its position and the home is larger than that
  (kobold, collision 31: inside at 626.0, outside at 637.1, measured
  over 12 kobolds of speeds 270 to 303; at 621 inside, at 651 outside).
- **At a check that finds the creep outside**, the checks stop and a
  timer of `GuardReturnTime` (5.0 s, 1000 ticks) starts; when it
  expires the creep gets the `move` order home. Attacks on the creep or
  by it in the meantime do not change the timer.
- **The timers.** Both are timers of the engine's queue (SPEC-0002):
  the check timer starts at the queue time of the fight entry and
  repeats with expiries `e(n + 1) = add(e(n), 2.0)` (the truncating add
  of SPEC-0004); the return timer starts at the expiry of the check
  that found the creep outside and expires at `add(e, 5.0)`. Each fires
  in the tick `k` with `Q(k) < e <= Q(k + 1)`, so over a long fight the
  ticks drift from the "400 and 1000 ticks" count. Replay `c-RXD-1`
  (creeps 6 to 9, read in the game): start 7.7798247 (tick 1557),
  checks 9.7798243 ... 17.7798233 (ticks 1957 ... 3557, bit for bit by
  the add), outside at 17.7798233, return at 22.7798233, which falls in
  tick 4557 by this rule (Q(4557) = 22.7771778, Q(4558) = 22.7821770):
  the move order home of all four.

So the time from the passing of 600 to the turn is 1000 ticks plus the
wait for the next check (0 to 400 ticks) plus the time the creep needs to
cover its collision size; in the tests 1040 to 1415 ticks. Creeps of
one camp turn in the same tick when they are outside at the same check;
one that is still inside at that check (a kobold slowed to 150 behind
one at 270) turns 400 ticks later, at the check that finds it outside.
Measured (tick of the passing of 600 by the creep's distance from home
logged every tick, and of the `move` order home; times of the checks
read in the running game):

| Case | Passed 600 | Check that found it outside | Turned |
|---|---|---|---|
| two kobolds 128 apart, chasing one knight | 773, 779 | 818 | 1818, 1818 |
| a kobold and a kobold slowed to 200, 128 apart | 797, 873 | 1211 | 2211, 2211 |
| a kobold alone | 870 | 1265 | 2265 |
| a kobold and a kobold slowed to 150 | 743, 931 | 811, 1211 | 1811, 2211 |

### Sleeping

Creeps whose type has `canSleep` 1 (the kobold) sleep at night: they
fall asleep at `Dusk` + 0.01 (18.01) and wake up at `Dawn` + 0.01 (6.01)
of `Units\MiscData.txt`, all in the same tick, in the pass through all
units of SPEC-0017 "Day and night for the units" (test RVC, time of day
running at 4 times the normal speed from 17:30: asleep from the tick at
which the time of day was 18.011, awake from 6.0106). `UnitIsSleeping`
is true from the start of a test at 0:00, and setting the time of day to
6:30 woke all sleeping creeps in the same tick.

**Who falls asleep.** A creep of a type that sleeps falls asleep when
it is night, it is alive and not asleep yet, and its attack has no
target and is not in a swing. Whether it stands or walks is not part of
this test, so by the rule a creep that wanders or walks home at dusk
sleeps too (read from the rule; no such case was logged). The test is
made:

- at dusk, for every creep in its turn;
- when the creep's attack ends;
- every 2.0 s for each creep that is idle, on a timer of its own.

`c-SEA-4`, dusk at 200.199966: of 186 creeps of sleeping types 180 fell
asleep. The other six were five dead ones and `nmrm` 36720, which was
attacking footman 43219. It stayed awake and was killed at 202.498, so
no creep that fell asleep later was seen up to 258. The next changes
were wake-ups by hits: three `nitt` of one camp in one tick at
219.856842 (a Carrion Beetle hit 35710), three of another at 234.790787
(a footman hit 35938).

**What it makes and frees.** Falling asleep takes no object of the main
record table. It makes one draw of game generator 37 (SPEC-0007) per
creep, in the order of the creeps, and none of the script generator.
The watches of the creep's computer-cast abilities end: for each such
ability an alarm on mana at (cost - 0.1), and for Ensnare also the
watch of units within 700. They are freed 0.0001 s later, in the order
of the creeps. In `c-SEA-4` that is 180 mana alarms and 47 range
watches (33 `nitt`, 14 `nmrr`); with the two old alarms of the time of
day, freed first, 229. Creeps without such an ability (`nmrm`, `nfrp`)
free nothing.

A sleeping creep does not acquire: a footman walking past two sleeping
kobolds at 300 was not attacked. A hit wakes the creep that is hit and,
in the same tick, every sleeping creep within about 832 of it (all
creeps of the tests were of `Player(12)`) (tests RVB, RVG, RVH: kobolds at 828, 829.5, 830.5 and 831.5
from the one hit woke up, at 833, 836, 840, 846 and more they slept on).
The radius is the same for creeps with another night sight or collision
size: with `nsra` (night sight 900, collision 16) as the creep hit, the
other one or both, those at 810 to 831.5 woke up, those at 840 and 920
to 945 did not (tests RVI, RVJ). They woke up in the tick of the damage event
of the footman's first hit.

**What a woken camp does** (`c-SEA-4`, the two wake-ups above; vector
`game-data/1.27b/replays/c-SEA-4.troll-wakes-219.86-234.89.tsv`). The
creep that is hit wakes first, then the others of its camp in the same
tick. Each takes, in this order: the mana alarm and the 700 watch of its
Ensnare (freed when it fell asleep), then ten watches of its attack on
the attacker (the last two are freed 0.0001 s later), then makes the
draw of the attack delay. None gets an order; the current order stays 0.
Each makes an acquisition check 0.01 s after the wake.

**The structure check.** A creep looks for enemy structures near its
home, awake or asleep:

- every 2.0 s, on the idle timer above, which goes on while the creep
  sleeps. In `c-SEA-4` the six `nitt` are checked at queue times 202.0,
  204.0, ... (whole multiples of 2.0), in creation order;
- also at the acquisition checks of a creep that is awake.

The conditions, in this order (1 to 3 read in the rule and seen in the
values of `c-SEA-4`, the rest read in the rule only):

1. The creep is not hidden, has no activity, and belongs to a neutral
   player (12 or above).
2. **Its level is 7 or more, or its acquisition range is 300 or more.**
   Otherwise no structure is looked at. The range is the one in use, so a
   camp creep placed with the map with range 200 does not pass below
   level 7. The `nitt` (level 3, range 200) stop here at every check
   202.0 .. 218.0.
3. Structures of its enemies within 1500 of the creep are tried in turn.
4. A structure must also be within 1500 of the creep's home point.
5. It must be a valid target for the creep's attack.
6. If the structure has an attack, that attack must be able to hit the
   creep. A structure without an attack passes.
7. For a ground creep, a high-level path query to it must give 46 or
   less (the unit is not confirmed, most likely steps of that path).

The first structure that passes wakes the creep, which gets an
attack-move to the structure's place; its camp is then called, most
likely as by a hit. A structure can also carry a mark that makes the
check skip it; when the mark is set is not known. No separate test of
"under construction" or of sight was seen; test 5 may contain one. No
creep of `c-SEA-4` that passes test 2 had a structure to try from 200.15
to 220.0, so tests 4 to 7 have no example there.

### The melee AI's creep targets

The AI natives `GetCreepCamp`, `SetAllianceTarget` and `AttackMoveKill`
work on the creep groups above. Read in `c-SEA-4` (Human AI, 154.762207
and 157.765961; vector `c-SEA-4.creep-camps-154.76.tsv`; all 15 calls of
the four AIs from 232.266037 to 259.762299; vector
`c-SEA-4.creep-camps-232.27-259.76.tsv`).

**`GetCreepCamp(min, max, allowAir)`** goes through all creep groups in
the order they were made and returns the first member of the chosen
group, or none.

1. A group with no members is skipped. Dead members are no members.
2. A group is skipped when every member is hidden from the AI's player.
   A member is hidden when one of these holds:
   - it is invisible, and the player has no detection of invisible units
     on it;
   - it is burrowed or submerged, and the player has no detection of
     burrowed units on it (the detection types of the unit editor).
   One member that is not hidden keeps the group. This skipped none in
   the calls read: at night the `nmrm` of a murloc group is invisible,
   but the other three members are not.
3. Its distance comes from a high-level (region) search of SPEC-0020.
   - It runs from the **present place of the attack captain** (its own
     agent, SPEC-0027) to the group's first member. While the captain
     stands at its home this is the attack home (hall - 300 x
     unit(mine - hall); at 154.762207 (8330.23, -9491.96)). While its
     group is out it is the captain's place in the field, moved on to
     the time of the call.
   - The script calls `AttackMoveKill` for its last choice before the
     next `GetCreepCamp`, in the same update. If that order puts the
     captain at another place (SPEC-0027), the search starts from the
     new place: 235.264801 from (4592, 6384), not from
     (4379.64, 5894.77).
   - It uses the same arguments as the captain's group search of
     SPEC-0027. No unit's cells are freed for it.
   - Its iteration limit is 5000 for the first group. After every
     search the limit becomes min(limit, iterations used + 100). A search
     that runs out uses limit + 1 iterations, so it leaves the limit
     unchanged.
   - A search that does not reach the group gives no distance, and the
     group is skipped.
   - If start and goal lie in the same region, the distance is
     isqrt((2 |dx|)^2 + (2 |dy|)^2), with dx and dy the differences of
     the two points in region units (world / 64, truncated).
   - Otherwise the distance is the sum, over the region path from the
     goal back to the start, of isqrt((2 |dx|)^2 + (2 |dy|)^2) between
     consecutive region points. isqrt is the integer square root,
     rounded down. A step from a region marked by the search counts 2
     instead; no such step occurred here.
   - So the distance is a path length in cells of 32 world units.
4. A group farther than the **distance cap** (at first 999999) is
   skipped.
5. Its **level** is the sum of the `level` of its members (`UnitBalance`).
   A flying member counts twice. Flying means the movement type `fly`,
   and not brought to the ground by Ensnare or Web. No member flew in
   the calls read.
6. A group with level above `max`, or (when `allowAir` is false) with a
   flying member (as in step 5), is **too strong**. It is not chosen, and
   the cap becomes min(cap, its distance + 200). A nearest group or
   nearest weak group found so far that is farther than the new cap is
   dropped.
7. Otherwise, a group with level below `min` is kept as the nearest weak
   group, and one with `min <= level <= max` as the nearest group. A tie
   keeps the earlier group.
8. The result is the nearest group's first member, else the nearest
   weak group's first member.

In the call of 154.762207 (0, 8, false), 56 groups:
- group 0 (`nrvi` and three `ngh1`, level 17, distance 114) is too
  strong, and the cap becomes 314;
- group 31 (three `nitt`, level 9, distance 77) is too
  strong, and the cap becomes 277;
- group 40 (mud golem `nmrm`, two `nmrr`, one `nmrl`: level 8,
  distance 192, no air) is chosen;
- all other groups gave no distance within the search limit (5000 for group 0, which used 50 iterations; then 150; 113 after group 31 used 13; group 40 used 70). The region paths of groups 0, 31 and 40 give 114, 77 and 192 by the sum above.
The result is unit 36720 (`nmrm`) at (2398, -8431).

In the call of 232.266037 (0, 9, false) of the Orc AI, whose group is
out, the search starts at (4966.69, 6440.77):
- groups 0, 12, 18 and 19 are too strong; the cap falls to 382;
- group 24 (three `nitt`, level 9, distance 142) is the nearest so far;
- group 25 (`nitt` 35710, 39916, 40034, level 9, distance 178) passes
  every test, but is not nearer;
- group 37 (`nmrm` 36371 and three more, level 8, distance 58) is nearer
  and is chosen. Group 54 (distance 46) is too strong (16).

These steps, applied to the distances read, give the limit of every
search, every cap and the result of all 15 calls. The distance sum of
step 3 gives all 112 distances found in them.

**`SetAllianceTarget(unit)`** stores the unit as the alliance target of
this AI and of the AI of every player allied with it. No other effect
was seen.

**`AttackMoveKill(unit)`** gives the attack captain the unit as its
target. If the captain already has that target, nothing happens; the
second call at 157.765961 changed nothing. Otherwise:
- the captain's target point becomes the unit's place (2398, -8431);
- its mode is set to attack;
- the group order of SPEC-0027 is given with the target.
Every member gets order 851988 (AImove) to the target point, without a
target unit. The native returns nothing: its JASS type is `nothing`,
and the value left in the result register is not a boolean. The AI
script then waits with its own `Sleep`.

### The melee AI's expansions

Read in `c-SEA-4`, 0 to 600 s, all four AIs. Vectors:
`c-SEA-4.expansion-natives-0-600.tsv`,
`c-SEA-4.expansion-choices-283-600.tsv` (17 choices),
`c-SEA-4.night-elf-ai-calls-292.59-298.60.tsv`.

**Places.** The game keeps a list of the gold mine places of the map (28
in `c-SEA-4`), in a fixed order. A place holds one or two mines: four of
the 28 have a second one. An AI has up to four towns, numbered 0 to 3;
each is one of these places.

**The expansion place** is one choice per AI, shared by
`GetNextExpansion`, `GetExpansionFoe`, `GetExpansionPeon` and
`SetExpansion`. It is kept for 10.0 s from the moment it was made. A call
within that time takes the kept place if its first mine still exists
and holds more than 600 gold. Any other call chooses anew and starts the
10.0 s again. The choice goes through the places in list order:

1. The place needs a first mine with more than 600 gold; if it holds
   less, the gold of the second mine is added. (All mines had more in the
   calls read.)
2. A place that is already a town of this AI, or of the AI of a player
   allied with it, is left out.
3. A place more than 20000 in a straight line from the start is left out.
   The start is the midpoint of the hall and the mine of the AI's town
   0, the mine marker of SPEC-0021 (all 17 choices).
4. A place is left out if a town hall or a Haunted Gold Mine of the
   player or an ally stands within 1200 of the mine. (Rule read; it left
   out nothing here, and "town hall" is the likely meaning of the mark
   tested.)
5. Its distance is the path length of `GetCreepCamp`, step 3 above, from
   the start to the centre of the first mine, with the blocks round that
   mine freed (below). The iteration limit is 5000 at first;
   after a place that passes step 6 as free it becomes min(limit,
   iterations used + 100).
6. If a unit of an enemy player (players 0 to 11, no creeps) is within
   1500 of the mine, the place is "enemy near", else it is free.

The result is the free place with the shortest path; if there is none,
the nearest "enemy near" place; if there is none, the place nearest in a
straight line among those without a path; else none (-1). A tie keeps
the earlier one. Creeps at the mine do not count against a place.

Example, Night Elf AI, 283.599457, start (8800, -5984): place 27 (6208,
-6400) with path 96 is chosen; place 3 (8896, -9888) with path 144 has
Human units near; place 5 (4736, -10048) has path 178.

**`GetNextExpansion()`** returns the number of the place in the list, or
-1. **`GetExpansionX`/`GetExpansionY`** return its coordinates (rule
read; never called here).

**`GetExpansionFoe()`** returns the unit nearest to the first mine of the
expansion place, or none:

- Candidates are living units within 1500 of the mine whose owner is not
  the player and not allied with it. Creeps count. Level, sleep, air and
  strength are not tested. Two more marks leave a unit out; their
  meaning was not read (hidden units are the likely one).
- The search starts at the mine's centre and its goal is the unit's place
  (the other way round than in the choice), with the blocks round the
  mine freed (below). The start matters: the position of a node is the
  block that found it.
- The measure is the path length (as above) between the unit and the mine,
  not the straight distance. A unit without a path within the limit is
  left out. The limit is 128 at first, and min(limit, iterations used +
  32) after each new nearest unit.
- The shortest path wins; a tie keeps the unit met first.

292.598083: 39310 has 18, 38252 has 15, 39338 has 20, 39366 has 14: the
result is 39366. The rule gives the result of all 24 calls. It makes no
record and no draw; its only trace is the kept place.

**The blocks round the mine.** In both searches the 9 x 9 blocks from the
mine's centre block - 4 to + 4 (blocks of 64, SPEC-0020; the 16 x 16 cells
of the mine's texture reach into them) all count as free, whatever closes
them: the mine itself, trees, and also the terrain. Read for the seven
places searched at 283.599457: all 81 blocks are free in each. Place 27,
centre block (289, 92): the mine's 4 x 4 blocks (287..290, 90..93) are
open, and so are the tree blocks (293, 88), (293, 89), (293, 92),
(293, 93), (293, 96); the tree blocks of column 294 stay closed. Place
22, centre block (192, 118): the blocks (188..193, 122), closed by the
terrain (`.wpm` byte 0xCA), are open. Nothing beyond the edge 4 changes.
The larger squares follow from the changed blocks. After the search all is as before. Nothing round the
start of the choice is freed. Granularity 1 (size class 0 and 1).

The path of place 27 at 283.599457, from the goal back, in blocks:
(289, 92), (290, 99), (291, 100), (295, 100), (299, 100), (302, 100),
(304, 100), (311, 96), (315, 94), (317, 94), (319, 94), (321, 95),
(321, 96), (322, 97), (323, 98), (325, 98), (327, 98), (329, 98); steps
14, 2, 8, 8, 6, 4, 16, 8, 4, 4, 4, 2, 2, 2, 4, 4, 4 = 96. That of 39366 at
292.598083: (282, 93), (289, 92), one step of 14. All paths:
`c-SEA-4.expansion-region-paths-283.60-293.60.tsv`.

**`GetExpansionPeon()`** (rule read, 6 calls): workers of the AI that are
not hidden and can build. The nearest to the mine by path (limit 700)
among those that are idle or only walking; if there is none, the nearest
of those set to wood; if there is none, the nearest other gathering one.

**`SetExpansion(worker, type)`** orders the building at the expansion
place by the site rules of SPEC-0026. It returns false, and orders
nothing, when another worker of the AI is already on its way to build,
when the worker cannot build the type now, or when no site is found.
After "no site" it refuses every call for 10.0 s (rule read).

**The town natives.**

- `GetMinesOwned`: the number of mines, second ones included, of the
  AI's towns. Night Elf: 1 until the town at place 27, then 3.
- `GetGoldOwned`: the gold left in the same mines.
- `TownHasMine(town)`: 1 if one of its mines exists.
- `TownHasHall(town)`: 1 if a hall is recorded for it; whether it is
  finished is not tested.
- `TownWithMine`: the first town that can be mined, or -1. Its first mine
  exists, and: for Human and Orc the hall is finished; for Night Elf the
  mine is a finished Entangled Gold Mine; for Undead the mine is no
  unfinished building.

**How the melee script uses them.**

- The build pass that wants one more hall asks `GetNextExpansion`. If
  there is a place, the script sets its mark "expansion wanted", even if
  the gold is not there. If the gold is there, it asks `GetExpansionFoe`:
  with a foe it does nothing more, without one it takes
  `GetExpansionPeon` and calls `SetExpansion`.
- The attack loop asks `GetExpansionFoe` before all other targets, when
  the mark is set and the group is strong enough (Night Elf: force level
  9 or more, or less than 2000 gold in its mines). The unit becomes the
  alliance target, the group is formed (first test 3 s later), and
  `AttackMoveKill` gets the unit. The upper creep level of
  `GetCreepCamp` plays no part.
- When that attack is over, the script waits 20 s and clears the mark.
- The hall is started by `SetExpansion`, not by `SetProduce`.

## Edge cases

- The knight that hit a kobold was not hit back while it fled at 350
  (the kobold's speed is 270), so the time without being attacked is
  counted from the passing of `GuardDistance`.

## Open questions

1. What `MaxGuardDistance` and the attacks mentioned in the data's
   description change (in the tests neither changed the time of the
   return).
2. Whether a creep that changes its target, or is attacked by another
   unit, restarts its guard checks; what the 0.3 in the other branch of
   the zone test is about (a creep with a target of some kind, not met
   in the tests).
3. Whether a creep going back home can be made to fight again on the
   way, its regeneration, and how creeps that went home choose their
   facing.
4. Whether woken creeps wake others in turn (a chain), sleeping creeps
   that are only approached (spells, `BuildingPlacementNotifyRadius`),
   tests 4 to 7 of the structure check in a running game,
   and a logged case of a creep that falls asleep after dusk (after a
   fight, on its way home).
5. The home of creeps placed in the map (`war3mapUnits.doo`).

## Sources

- Test maps RVA, RVD, RVE, RVF on 1.27b under Wine, 2026-10-20 (day):
  kobolds alone and in pairs 128, 400 and 800 apart, some slowed with
  `SetUnitMoveSpeed`, attacked by knights that ran away; positions of
  the kobolds every 2 or 4 ticks, orders and damage events at every
  change. In RVE the guard checks and the start of the return timer were
  logged in the running game, with the centre and radius they use.
- Test maps RVB, RVG, RVH, RVI, RVJ (time of day fixed at 0:00): eight
  pairs of sleeping creeps, the second of each pair 200 to 1100 north of
  the first, a footman attacking the first; `UnitIsSleeping` of every
  creep at every tick.
- Test map RVC: six sleeping-capable kobolds, time of day from 17:30 at 4
  times the normal speed, `UnitIsSleeping` and `GetTimeOfDay` at every
  change.
- Test map RUK on 1.27b under Wine, 2026-10-20, time of day fixed at
  12:00: (A) a kobold and a knight that attacks it and then runs away
  east, (B) two kobolds 128 apart and a footman walking past them at
  about 460, (C) two kobolds 400 apart and a knight that attacks one
  and runs away north. Positions, orders and life of all units logged
  every 4 ticks, damage events logged.
- Test maps RUL and RUN (day): attacks on a creep after it passed 600
  and 1000, by another unit and by the chased knight, a creep moved by a
  script before a chase, a footman attacking a creep on its way home.
- Test map RUM (time of day fixed at 0:00, then set to 6:30): sleeping
  kobolds, a footman walking past, a footman attacking one of a camp.
- `Units\MiscGame.txt`, `Units\UnitWeapons.slk`.

## Verification

1. (A) The kobold is hit in tick 273, chases the knight, passes 600 from
   home in tick 731 and gets order 851986 in tick 1811, 2056 from home;
   it stands at home again (order 0) from tick 3371.
2. (C) Both kobolds get order 851986 in tick 1831 and are home again by
   tick 3355 and 3343.
3. **Guard check** (RVE): a kobold alone, attacked by a knight that runs
   away west: passes 600 from home in test tick 870, is still inside at
   the check of tick 865 (595.7 from home), outside at the check of tick
   1265, gets order 851986 in tick 2265.
4. **Waking** (RVH): kobolds 828 and 831.5 from the kobold that a footman
   hits wake up in the tick of the damage; one 833 away sleeps on.
5. **Dusk and dawn** (RVC): all six kobolds fall asleep in one tick at
   18.01 and wake up in one tick at 6.01.
6. **Dusk in a melee game** (`c-SEA-4`, 200.199966): 462 records taken,
   180 creeps asleep, 180 draws of game generator 37, 229 records freed
   at 200.200058, 54 at 202.697556 and 385 at 203.200058.
