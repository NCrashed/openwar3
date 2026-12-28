---
id: SPEC-0056
title: Repair, and workers that start it by themselves
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (replay c-SEA-4 read in the running game)"]
---

## Behaviour

Repair is order 852024 (`repair`) of the worker abilities `Arep` (peon) and
`Ahrp` (peasant). Two independent rules give it to a worker without a player's
click. Marks: (seen) = read in `c-SEA-4`; (rule read) = read in the game's
rules, no case seen.

### Rule 1: the ability is used automatically

- The automatic use is a switch of each ability. It is on for every worker of
  a computer player (seen: Orc, Human). For a user's worker it is off until
  the player turns it on (`repairon`, `repairoff`) (rule read).
- Restore (Undead) and Renew (Night Elf) have the same rule (rule read). The
  range below is not checked for them.
- **When.** The moment the worker loses its last order, a timer of 0.02 s
  starts. A new order stops it. When it ends, the check runs:
  - nothing found: next check 3.0 s later, and so on while it stays idle;
  - order given: next check 1.0 s later. If the worker has an order then,
    the check does nothing and no new one is started.
- **Search.** Range = the type's acquisition range (`acquire`), for a
  computer player's worker at least 600. So 600 for peon and peasant (500 in
  the data). It is measured from the worker's place to the edge of the
  target: centre distance minus the target's `collision`. A worker that
  cannot move uses at most the cast range (50) (rule read).
- **Targets.** What the ability's `targs1` allows: own buildings and
  mechanical units, also allied buildings (allied: rule read), visible.
  - Missing life at least 1.0.
  - The type has a repair time.
  - The player can pay at least 1 gold and 1 lumber, where the type costs
    them.
  - Unfinished buildings only for the Human peasant (rule read).
- **Choice.** The nearest one (rule read; in the replay only one candidate
  was damaged). How many workers are already on it is not asked, so there is
  no limit.
- **Order of workers.** The timers end in the order in which they started,
  so in the order of the deliveries within the tick.

### Rule 2: the computer player's own repairer

- Each computer player runs a repair pass every 2.0 s, in `c-SEA-4` at every
  even second. It remembers one worker, its repairer.
- The repairer is kept while it has no order or gathers. While it has the
  repair order, on the way too, the pass does nothing. If it does something
  else, is gone or was forgotten, a new one is searched first.
- **New repairer.** The player's units are looked at in the order newest
  first (the unit made last is the first). The first one that passes these
  tests is taken: it is a worker; it is not hidden (in the mine, in a
  burrow, in the building it builds); its repair ability is not switched
  off; it has no order, gathers, or walks (a move or an attack-move without
  a target). Distance, load, and the AI's marks for gold and wood are not
  asked.
- Then the pass looks at the repairer's repair ability. In an Orc Burrow it
  is switched off. In that case the repairer is forgotten and the pass ends
  there: no target is searched and no new repairer is chosen. That comes
  only with the next pass, 2.0 s later.
- Target: of the player's own units that miss more than 10 life, the one with
  the lowest life (the number, not the share). At equal life the first in the
  list (newest first) stays. Hidden units, buildings under construction and
  units that repair does not allow (living units) are left out. A unit that is not a
  building must stand and be within 1500 of the repairer (rule read).
- There is no range for buildings, and gathering is interrupted.

| pass | burrow life | missing | order to 42556 |
|---|---|---|---|
| 259.996094 | 591.96 | 8.04 | no |
| 261.995789 | 594.70 | 5.30 | no |
| 263.995483 | 552.74 | 47.26 | 852024, it was on its way to the mine |

Later passes of the same player (vector
`c-SEA-4.orc-repair-passes-272-284.tsv`):

| pass | repairer | result |
|---|---|---|
| 271.999237 | 42556, in the burrow, no order | forgotten, the pass ends |
| 273.998932 | none -> 43345 | 852024 on burrow 41919 (116.57 of 600) |
| 275.998627 | 43345, on its way with 852024 | nothing |
| 277.998322 to 283.997406 | 43345, gathers wood | kept, no target |

- At 273.998932 seven units that are no workers are passed over; peon
  42457 is in the mine, 43046 in the building it builds. 43345 is the next
  worker. It carried 10 lumber to the War Mill; the order replaces that and
  the load stays.
- 43345 never arrived. The burrow died at 276.565704, 615 away from it. The
  end of its order gave it work as in SPEC-0055 ("Standing down"): 852660
  with its lumber ("The building dies" below).

### The walk

- Reach = cast range + `collision` of target + `collision` of worker, centre
  to centre: 50 + 72 + 16 = 138 for a peon at a burrow.
- A worker whose path ends before that, because the building's own cells
  block the rest, stands, turns, and passes in the next update. It then works
  from where it stands.

| peon | stops | distance | work starts |
|---|---|---|---|
| 41863 | (9178.99, 8140.25) at 260.687531 | 134.47 | 260.687531 |
| 42416 | (9186.24, 8311.04) at 260.687531, blocked | 196.54 | 260.717377 |
| 42556 | (9292.00, 8316.99) at 268.188873, blocked | 158.26 | 268.218719 |

### The work

With `DataA` 0.35 (cost ratio) and `DataB` 1.5 (time ratio) of `Arep`, and
`HP`, `reptm`, `goldRep`, `lumberRep` of the target type:

- full time `T = reptm * DataB`; for the burrow 50 * 1.5 = 75 s;
- life grows evenly by `HP / T` per second for each worker: 8.0 with one,
  16.0 with two. It is a rate added to the target from the moment the work
  starts, there are no steps;
- each worker pays for itself, in single units. 1 gold and 1 lumber are taken
  when the work starts, then 1 gold every `T / (goldRep * DataA)` and
  1 lumber every `T / (lumberRep * DataA)`: 75 / 56 = 1.3393 s and
  75 / 14 = 5.3571 s for the burrow;
- if a unit of cost cannot be paid, the work ends (rule read);
- every 1.0 s the worker checks that the target is still valid and in reach
  (the timer was seen, what it does was read);
- when the work ends the worker's rate is taken away at once. Damage to the
  target does not stop it.

### The building dies

`c-SEA-4` 276.565704, peon 43345 on its way to burrow 41919, with 10 lumber.
In the event of the death:

1. The repair order ends with 851974, which ends at once. The peon stops at
   its place of that moment, (8701.85, 8239.98).
2. It has no order, so the computer player gives it work: 852660, here to War
   Mill 43266, with a walk.
3. The repair order on the dead burrow is put behind it as a waiting order.

It is already in reach of the mill (160 to the point (8672, 8096), distance
147), so it only turns, 0.6 per update, and delivers at 276.675140. With the
end of 852660 the waiting repair order goes too, as its target is dead (the
reason is a guess). The peon stands without an order. Its check 0.02 s later
finds nothing to repair, and the hand-out of 277.097961 gives it a tree.
A user's peon would skip step 2 (not seen).

## Edge cases

- `c-SEA-4` 260.873474: the burrow raises the alarm and calls the four peons
  (SPEC-0055). Each gets 851972, then 852043. The rate falls from 16 to 0 in
  that tick, at 594.702 life. Nothing is paid back.
- The order 852043 does not stop the 0.02 s timer. The check runs at
  260.896454, searches nothing and sets the next one to 3.0 s.
- The four peons were marked by the AI as on wood, but got no tree when they
  became idle. In the ghoul case of SPEC-0029 the tree comes at once. So the
  mark does not keep a peon from repairing.

## Open questions

- Why the idle rule of SPEC-0029 did not run for the four peons.
- An idle worker that is told of an attack on a friendly unit near it seems to
  repair that unit directly (rule read, not seen).
- The end of a repair at full life was not seen.
- One group of building types is left out by rule 2; which one is not known.

## Sources

`AbilityData.slk`, `UnitBalance.slk`; replay `c-SEA-4` read in the running
game.

## Verification

- `c-SEA-4.repair-burrow41919-events-258.65-270.10.tsv`: checks, buildings in
  range, orders, work, costs, life.
- `c-SEA-4.repair-peons-258.60-268.22.tsv`: tracks of the five peons.
- `c-SEA-4.repair-peons-records.tsv`: records taken and freed.
- `c-SEA-4.orc-repair-passes-272-284.tsv`: seven passes with every unit looked
  at and the test that stops it.
- `c-SEA-4.peon43345-track-273.99-277.30.tsv`: the walk and the orders of the
  new repairer.
- `c-SEA-4.burrow41919-death-records-276.56-276.71.tsv`,
  `c-SEA-4.burrow41919-death-tracks-276.52-277.10.tsv`: the death of the
  burrow while the repairer walks to it.
- Range test: of the 24 pairs of the four peons and six buildings, the
  17 with an edge distance up to 590.3 were looked at, the 7 from 619.8 on
  were not.
