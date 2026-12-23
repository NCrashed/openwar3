---
id: SPEC-0051
title: Ghoul Cannibalize used by the computer
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (replay c-SEA-4 read in the running game: orders, life values and records)"]
---

## Behaviour

This spec covers Cannibalize (`Acan`) as the Undead computer player's
ghouls (`ugho`) use it in `c-SEA-4`, 160 .. 210. It is an autocast
ability: the computer never orders it through its script. The ghoul
orders itself when a trigger below fires.

### Data

`Acan` (`AbilityData.slk`, 1.27b patch):

| field | value | use |
|---|---|---|
| targets | ground, dead, organic | a corpse |
| cast range | 50 | the ghoul walks to the corpse first |
| duration | 33 | longest channel |
| cooldown, cost, cast time | 0 | |
| `DataA` | 10 | life healed per second |
| `DataB` | 800 | radius of the corpse search |

The ability needs its research (`Ruac`). In `c-SEA-4` the Undead
player's finished at 185.43: the checks of 185.428436 found the ability
not available, the one of 185.433426 found it available.

### Order

The order is 852188 (`cannibalize`), a target order on a corpse. It
replaces the ghoul's current order (for an attack-group member, the
group's attack), so the attack's records end with it as for any new
order.

### When the ghoul orders itself

Three orders in `c-SEA-4` 160 .. 210 (vector
`c-SEA-4.cannibalize-160-210.tsv`):

| time | ghoul | life then | how | before |
|---|---|---|---|---|
| 186.246735 | 43329 | about 102 / 330 | the arrival of troll 40642's Ensnare missile on it, before the buff | group attack on 40642 |
| 187.134888 | 42830 | below 147 / 330 | the arrival of a troll attack missile on it | group attack |
| 197.428482 | 43329 | about 102 / 330 | its own timer event, while it had no order | none (its Ensnare had ended) |

**The check.** The same check runs from two sources (every check
185.43 .. 199.0: vector `c-SEA-4.cannibalize-checks-185-199.tsv`):

- **The timer.** Each ghoul of the computer has one, period 2.0 s,
  repeating. It starts at the unit's creation (the end of its training;
  0.0 for a ghoul placed on the map) with the first expiry 2.0 s later.
  Nothing restarts it: no order, hit, Ensnare or cast. No random number
  is drawn. 43329 was created at 97.429558 (queue 97.429665), so its
  timer expires at queue 99.4297, 101.4297, ..., 197.429657. Whether a
  human player's ghouls have the timer was not read.
- **A hit** on the ghoul: all three hits read were a missile's arrival
  (one more check ran in the Ensnare's event after the buff). Most
  likely any damage counts.

The tests, in this order; the first that fails ends the check:

1. the ability is available (its research is done);
2. the ghoul has no order, or an order other than `move` (851986) and
   Cannibalize itself. Attack orders (the captain's too) and harvest
   orders pass;
3. its life is at most half of its maximum;
4. timer only: if its life is above a quarter of its maximum, it has no
   attack target. A hit skips this test, so a fighting ghoul between a
   quarter and a half starts at a hit (42830: nothing at its timer of
   185.997253, life 0.445; the order at the hit of 187.134888);
5. a usable corpse lies within 800 of the ghoul.

Trolls hit the ghouls many times from 171.0 on without an order: test 1
failed until 185.43.

**The corpse.** Not usable: a corpse in use by another unit (40672 while
42830 was on it, 197.428482), and for a ghoul that is held (Ensnare) any
corpse outside its cast range. A body whose death time (`UnitData`
`death`, 3 s for the ice trolls) has not passed most likely does not
count either; no case read shows it. The check only needs one usable
corpse. The order is then given without a target, and the order itself
searches again from the ghoul's place and takes the nearest corpse
(centre distance). A preference comes before the distance; it was not
identified, and both trolls' corpses were equal in it.

43329's checks before its order: 187.429276, 191.425964, 193.426804 and
195.427643 reached test 5 and found both corpses out of reach, because
it was held until 196.245941. 189.425125 stopped at test 2 (move home).
At 197.428482, the first one after the Ensnare, 40642's corpse at
(11000.32, 6071.17), 296.3 away, was usable, 40672's (320.7) in use.

When a hit's check orders Cannibalize, the move-away test does not
follow (187.134888: life 147 < 150 would have qualified).

### Records at the order

At 186.246735 (vector `c-SEA-4.ensnare-hit-43329-186.246735-records.tsv`,
block A), in the missile's arrival, before the Ensnare buff:

1. order 82478, task action 82479;
2. the Cannibalize order on the corpse: task action, two tasks, task
   order parameter, task target, ability target (the corpse first in
   its context), task order parameter, three tasks, task order
   parameter, task action, order target (82480 .. 82492);
3. the walk to the corpse: helper (freed at once), cluster, path
   (82493 .. 82495).

At 197.428482 (no Ensnare following) the same 18 records come, and one
more, an order record for the order that follows Cannibalize (851974):

| record | kind | freed |
|---|---|---|
| 86449 | order | kept |
| 86450 | task action | end of the tick |
| 86451 | task action | kept |
| 86452, 86453 | tasks | kept |
| 86454 | task order parameter | kept |
| 86455 | task target | 198.381592, after the arrival |
| 86456 | ability target | kept |
| 86457 | task order parameter | end of the tick |
| 86458 .. 86460 | tasks | end of the tick |
| 86461 | task order parameter | end of the tick |
| 86462 | task action | end of the tick |
| 86463 | order target | end of the tick |
| 86464 | walk helper | at once |
| 86465, 86466 | cluster, path | 198.411438, the update after the stop |
| 86467 | order (851974, next) | kept |

"Kept" means past 210.0, while the ghoul still cannibalizes. The
end-of-tick frees come as 86450, then 86463 down to 86457.

At the arrival (198.381500): a task action (86653, freed at the end of
the tick), the life change of 10 per second (86654, kept) and the watch
for full life (86655, kept). At the end of the tick go 86455, 86653 and
two tasks of the troll's death (83651, 83650).

In the Ensnare's case, at the end of the tick go 82479, the two task actions and the task
order parameters of the order, the ability target, the task target
and the order target's transients (see the vector), as for an attack
order's start.

### Channel and heal

- The ghoul walks to the corpse (cast range 50) and then heals 10 life
  per second while it stays on it. The life rises evenly from the
  arrival; there is no first step. 43329 (vector
  `c-SEA-4.ghoul43329-cannibalize-193-199.tsv`): order 197.428482, turns
  0.5 rad per update from 197.448440, moves from 197.568191, stops at
  198.381500 at (10890.70, 6062.75), 110.0 from the corpse's centre (118.0
  one update before); 42830 stood 112.8 from its corpse. So the range is
  measured with sizes; the exact limit was not read. 43329's order at 197.428482: life
  102.5 at 198.431396, 118.17 at 199.998138, 10.0 per second from about
  198.38. 42830 from 187.998093 (124.69) to 207.996506 (324.68): 10.0
  per second.
- The channel ends when the ghoul is at full life. 42830 reached 330.0
  at 208.540375, and its order changed in that tick (to 851986, move).
  Read only from the life values; the order change at full life was
  seen once.
- The Ensnare's stop (SPEC-0050) ends it at once: at 186.246735 the stop
  replaced the Cannibalize order in the same event, before the ghoul had
  walked.
- The corpse's fate (decay or removal at the end) was not read.

### The captain

- An attack-group ghoul whose Cannibalize is stopped by Ensnare gets
  its captain's attack again in the same event (block D of the vector
  above, SPEC-0027).
- 42830's Cannibalize from 187.134888 ran to full life (208.540375)
  while its group fought. The captain did not give it the attack again
  in between (no order change for 42830 in that time).

## Edge cases

- Ensnare's missile counts as a hit for the trigger: the Cannibalize
  order is made first, and the buff's stop ends it at once in the same
  event.
- An idle ghoul with life at most half of its maximum and a usable
  corpse within 800 orders itself at its next timer expiry (43329,
  197.428482).

## Sources

`AbilityData.slk` (1.27b patch MPQ). Read in the running game for
`c-SEA-4` (orders of every unit 160 .. 210, the records of 186.246735,
and the life values of 42830, 43329 and troll 40672 175 .. 210).

## Verification

- `c-SEA-4`: the three orders at the times above, with their records;
  42830 at full life at 208.540375 and its order change in that tick.
- Vectors: `c-SEA-4.cannibalize-160-210.tsv`,
  `c-SEA-4.cannibalize-checks-185-199.tsv`,
  `c-SEA-4.ghoul43329-cannibalize-193-199.tsv`,
  `c-SEA-4.ensnare-hit-43329-186.246735-records.tsv`.
- Test map (to settle the open points): an Undead computer with two
  damaged ghouls, one corpse at 200 and one at 600; hit one ghoul with
  a melee unit and the other with a ranged unit; leave a third idle.
  Log every 852188 order and its target.
