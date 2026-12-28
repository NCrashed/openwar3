---
id: SPEC-0055
title: Orc Burrow and the peons it calls
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (replay c-SEA-4 read in the running game)"]
---

## Behaviour

The Orc Burrow (`otrb`) has Battle Stations (`Abtl`), Stand Down (`Astd`)
and a hold for 4 peons (`Abun`). Its weapon (range 700, `cool1` 4,
`dmgpt1` 0.3, `backSw1` 0.3, 23 .. 27 pierce) works only with a peon
inside. Case read: burrow 41919 of `c-SEA-4`, 242.87 .. 259.21.

### The attack by the number of peons

With `n` peons inside:

- `n` = 0: the attack is switched off. There is no acquisition check at
  all, however near an enemy is.
- `n` > 0: attack speed factor `1 + n`. Cooldown, damage point and
  backswing are divided by it. The damage does not change.

| n | cooldown | damage point |
|---|---|---|
| 1 | 2.0 | 0.15 |
| 2 | 1.333 | 0.10 |
| 3 | 1.0 | 0.075 |
| 4 | 0.8 | 0.06 |

- A peon entering during a cooldown shortens the rest of it in the ratio
  of the factors: 2.0 s started at 243.817, second peon at 244.640,
  end at 245.424.
- When the first peon enters, an acquisition check comes 0.01 s later,
  then one every 0.5 s. After a target is lost the next check is again
  0.01 s later. The first swing starts 0.1 s after the acquisition
  (seen with 1, 2 and 4 peons inside).
- When the last peon is put out the attack is switched off at once.
- **While the call order runs, no target.** The order 852099 lasts 0.51 s
  from its start by its own timer, whatever the peons do. Until it ends the
  burrow takes no target, though the attack may be switched on already: no
  acquisition check runs, and an attacker that hits it is not taken. The
  hits still do the rest (the stand-down timer, the call for help).
- When the order ends with a peon inside, the acquisition check comes
  0.01 s later.
- **Hit without a target and without an order running:** the burrow takes
  the attacker at once, in the event of the hit, if it can attack it (the
  common reaction of SPEC-0019). The swing starts 0.1 s later. With a
  target, a hit changes nothing; only the acquisition check does (every
  1.0 s while it has a target).
- A change of target before the swing starts the 0.1 s anew.
- `c-SEA-4`, order from 271.845032, first peon in at 271.874878:
  - 272.267853 (hit by beetle 39552) and 272.312622 (Crypt Lord 43213): the
    order runs, no target.
  - 272.357391: the order ends; ghoul 43414 hits in the same tick, after
    the end, and is taken at once.
  - 272.367340: the check finds Crypt Lord 43213 and changes to it.
  - swings start at 272.466827 and 273.267700, launches at 272.526520 and
    273.327393. Hits by 42894, 42830 and 42460 in between change nothing.

### When it calls peons

Whenever a unit is told of an attacker, because it was attacked itself or
because a call for help reached it, the burrow makes these tests, in this
order:

1. the attacker is an enemy;
2. the hold has a free place;
3. the attacker is within the attack range of the burrow: 700 plus both
   collision sizes (72 + 16 for a ghoul);
4. if the stand-down timer has less than 5.0 s left (or does not run), the
   burrow gives itself the order 852099 (`battlestations`);
5. in every case that passed 1 .. 3, the stand-down timer starts again
   with 10.0 s.

A computer player's buildings also raise the alarm of SPEC-0026 ("The
later alarm checks"). It reaches the burrow as an attack without damage, so
the burrow calls its peons before anything has hit it.

### Which peons

- Candidates: the player's own peons within 2000 (`Area1`), not already
  on the way to a burrow (order 852043). A peon inside the mine was not
  among them.
- For each, the high-level path cost to the burrow (the measure of
  SPEC-0029, 2 per square of 64, with a search limit of 384). A peon
  without a path is dropped.
- Order: idle peons first, then by lower path cost, then by higher unit
  number. Busy peons are taken as well (`DataB1` = 1).
- As many are called as there are free places.
- Each gets the order 851972 (`stop`), then 852043 (`board`) on the burrow.
  The order it had (tree, repair) is dropped and does not come back.

`c-SEA-4`, 242.873489: 12 candidates, costs 10 (42019), 15 (41863), 27
(42416), 28 (42626, 42556, 42486), 38, 41, 42, 48, 48, 56. The first four
were called; 42626 won the tie at 28.

271.845032, second call: ghoul 42830 hits peon 42626, whose call for help
reaches the empty burrow (no timer runs). Costs: 4 (42626, 42556), 6
(42416, 41863), 7 (42019), 26, 27, 28, 30, 44, 47, 49. The first four are
called in the order 42626, 42556, 42416, 41863. All were busy: 42556 was repairing the
burrow, the others walked to trees. 42019 is the fifth and goes on to its
tree. 41863 was created after 42416 but has the lower unit number, so the
tie goes by unit number.

### Boarding

The peon walks at its plain speed (190) and enters when it is within 208 of
the burrow's centre (`Rng1` 120 + 72 + 16). It keeps the gold or lumber it
carries.

### Standing down

- When the timer ends, the burrow gives itself the order 852113
  (`standdown`), whether or not enemies are near. All peons are put out in
  the same event, in the order of their places in the hold.
- Because of test 2, a full burrow does not renew the timer. So it empties
  10.0 s after the last alarm that came while a place was still free.
  `c-SEA-4`: last renewal 246.536850 with 3 inside; the fourth entered at
  247.219940; alarms and a real hit at 254.87 .. 255.65 changed nothing;
  stand down at 256.538910.
- Each peon appears at a free point next to the burrow: the ring search of
  SPEC-0029 ("Where a worker comes out") from the burrow's cell (675, 639).
  The burrow closes cells 672 .. 677 x 636 .. 641, so the first free one is
  in ring 4, bottom row, which starts at (672, 635).
  - 256.538910: (672, 635) is free. All four came out there, (9232, 8048).
  - 270.875031: the Orc captain's own agent (SPEC-0027, a mover without a
    unit, one cell) stands at (9200, 8016), cell (671, 634), which is in the
    footprint of (672, 635). The next cell (673, 635) is free. All four
    came out there, (9264, 8048).
  - A peon put out earlier in the same event does not close the cell for the
    next one.
- Each peon keeps the facing it had when it went in.
- Each peon gets these orders in the same event, before the next one is put
  out:
  1. 851972 (`stop`) from the burrow;
  2. only for a computer player: 851974, which ends at once. The peon now
     has no order, and the computer player gives it work (SPEC-0029, "A
     marked worker that becomes idle"): with a load 852660, without a load
     and with the wood mark a tree, else 852018 on the town's gold mine;
  3. 852017 from the burrow, for every peon, loaded or not. It replaces the
     order of step 2, but keeps the target that step 2 set.
- 852017 without a load sends the peon to the target it remembers. After
  step 2 that is the mine. A user's peon skips step 2, so it would go to its
  own old mine or tree (rule read, not seen). If the target is no longer
  valid, another one is searched; if there is none, nothing happens (rule
  read, not seen).
- A repair the peon left does not come back.
- `c-SEA-4`, 270.875031 (last renewal 260.873474, no loads, order 42416,
  41863, 42019, 42626): no peon had a wood mark, as all were in the burrow
  at the latest pass. All four got 852018 on mine 31997 and 852017, though
  41863 and 42019 had worked on trees before. At 271.098877 the hand-out of
  SPEC-0029 gave each a tree.
- A peon that carries something brings it with 852017 to the nearest
  building that takes it: 42019 (7 lumber) and 41863 (10 lumber) to
  the War Mill, 42416 and 42626 (10 gold each) to the Great Hall.
- The melee AI's next hand-out of work (SPEC-0029) gives them new orders on
  the way as to any worker.
- A computer player's peon with no order checks 0.02 s after its last order
  ended whether there is something to repair (SPEC-0056). Here the burrow
  was damaged (591.96 of 600), so all four went back to it with order
  852024.

### The burrow dies with peons inside

Read in `c-SEA-4` at 276.565704: Crypt Lord 43213 kills burrow 41919 with
42556, 42416, 41863 and 42626 inside.

- The peons live. They are put out as at a stand down: in the order of their
  places in the hold, by the same ring search from the burrow's cell, each
  with the facing and the life it had inside. The death does no damage to
  them.
- The burrow's cells still count as closed in these searches. So the first
  candidate is again (672, 635), and all four come out at (9232, 8048). A
  peon put out earlier does not close the cell for the next one.
- Orders of each peon, before the next one is put out: 851972 (`stop`);
  then, for a computer player, 851974, which ends at once; then the work the
  computer player gives an idle worker. Here all four are without a load and
  without a wood mark: 852018 on the town's mine 31997, with a walk. The
  order 852017 of the stand down is not given.
- No enemy is offered a peon at that moment: a peon put out does not
  announce itself (SPEC-0019, "A unit that can be attacked again").
- The next hand-out of work (277.097961) gives them trees.

What happens in the event of the death, in this order:

1. The Undead attack captain, whose target the burrow was, and its members
   (SPEC-0027, "The target dies"), with the whole group step on the next
   target.
2. Peon 43345, on its way to repair the burrow (SPEC-0056, "The building
   dies").
3. The peons come out.
4. The computer player of the burrow is told of the loss.
5. The burrow's own orders end and its death begins (9 records).

**Cells.** All searches of that event still see the burrow. The next
searches, at the movement update of 276.585602, find paths through
its cells, outer and inner ones: peons, ghoul 42830, beetle 39552 and the
captain's agent.

## Edge cases

- An alarm from another building renews the timer too, if the call for
  help reaches the burrow and the enemy is in the burrow's range (War Mill
  43266 at 246.536850).
- An enemy in the alarm range but not in the attack range does nothing to
  the timer (42894 at 245.873489, 823.9 away).

## Open questions

- An idle candidate and a burrow of a user-controlled player were not
  seen. The idle-first rule was only read.
- A new call within the 10 s (test 4 with less than 5.0 s left and a free
  place) was not seen.
- Why the peons do not close the exit point for each other is a guess: with
  852017 they count as workers of the gathering cycle, which block no local
  search (SPEC-0029).

## Sources

`AbilityData.slk`, `UnitWeapons.slk`; replay `c-SEA-4` read in the running
game.

## Verification

Vectors in `game-data/1.27b/replays/`:

- `c-SEA-4.burrow41919-events-242.87-259.21.tsv`: every event of the burrow
  and its peons, with candidates, costs, timers, hits and loads;
- `c-SEA-4.burrow41919-records-242.87-259.21.tsv`: the records by kind;
- `c-SEA-4.burrow41919-peons-tracks-242.63-260.29.tsv`: the walks;
- `c-SEA-4.burrow41919-attack-271.84-273.39.tsv`: the end of the call
  order, targets and swings;
- `c-SEA-4.standdown-burrow41919-events-270.87-273.60.tsv`,
  `c-SEA-4.standdown-burrow41919-records-270.87-271.85.tsv`,
  `c-SEA-4.standdown-peons-tracks-270.87-273.60.tsv`: the second stand down,
  without loads, the hand-out and the second call;
- `c-SEA-4.burrow41919-death-records-276.56-276.71.tsv`,
  `c-SEA-4.burrow41919-death-tracks-276.52-277.10.tsv`: the death with four
  peons inside, the repairer and the attackers.
