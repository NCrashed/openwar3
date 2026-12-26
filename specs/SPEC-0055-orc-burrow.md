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
- Order: idle peons first, then by lower path cost, then by higher
  creation number. Busy peons are taken as well (`DataB1` = 1).
- As many are called as there are free places.
- Each gets the order 851972 (`stop`), then 852043 (`board`) on the burrow.

`c-SEA-4`, 242.873489: 12 candidates, costs 10 (42019), 15 (41863), 27
(42416), 28 (42626, 42556, 42486), 38, 41, 42, 48, 48, 56. The first four
were called; 42626 won the tie at 28.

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
- Each peon appears at a free point next to the burrow, searched from the
  burrow's centre. All four came out at the same point (9232, 8048).
- A peon that carries something gets the order 852017 and brings it to the
  nearest building that takes it: 42019 (7 lumber) and 41863 (10 lumber) to
  the War Mill, 42416 and 42626 (10 gold each) to the Great Hall.
- The melee AI's next hand-out of work (SPEC-0029) gives them new orders on
  the way as to any worker.
- A computer player's peon with no order checks 0.02 s after its last order
  ended whether there is something to repair (SPEC-0056). Here the burrow
  was damaged (591.96 of 600), so all four went back to it with order
  852024.

## Edge cases

- An alarm from another building renews the timer too, if the call for
  help reaches the burrow and the enemy is in the burrow's range (War Mill
  43266 at 246.536850).
- An enemy in the alarm range but not in the attack range does nothing to
  the timer (42894 at 245.873489, 823.9 away).

## Open questions

- A peon with an empty load, an idle candidate and a burrow of a
  user-controlled player were not seen. The idle-first rule was only read.
- A new call within the 10 s (test 4 with less than 5.0 s left and a free
  place) was not seen.
- Whether the peons share the exit point because gathering workers do not
  block each other is a guess.

## Sources

`AbilityData.slk`, `UnitWeapons.slk`; replay `c-SEA-4` read in the running
game.

## Verification

Vectors in `game-data/1.27b/replays/`:

- `c-SEA-4.burrow41919-events-242.87-259.21.tsv`: every event of the burrow
  and its peons, with candidates, costs, timers, hits and loads;
- `c-SEA-4.burrow41919-records-242.87-259.21.tsv`: the records by kind;
- `c-SEA-4.burrow41919-peons-tracks-242.63-260.29.tsv`: the walks.
