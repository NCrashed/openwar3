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
| `DataB` | 800 | most likely the most life one cast can heal (not reached here) |

Whether a research is needed was not read. The Undead computer's
ghouls had the ability in use from 186.246735.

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

So the ghoul checks the autocast when it is hit by a missile, and on a
timer while it is idle. All three ghouls were below their maximum life.
The trolls hit the ghouls many times from 171.0 on, and none of those
hits gave an order up to 186.2: at every one of them the check did not
even read the ghoul's life (the computer-unit move-away test of
SPEC-0027 ran instead). Its life test runs only when its search finds a
usable corpse:

- a body is a corpse only when the dead unit's death time has passed
  (`UnitData` `death`, 3 s for the ice trolls). 40672 died at about
  183.05 (life 25.0 at 183.048386), so its corpse counts from about
  186.05; the hits at 181.82, 182.94 and 184.53 came before;
- a corpse already targeted by another unit's cast does not count:
  35748's corpse (dead 177.569778) lay near 42830 at its hit of
  181.406799 (life 234 / 330), but the Crypt Lord had ordered Carrion
  Beetles on it at 181.06 (SPEC-0041; removed at 181.531540).

When the check orders Cannibalize at a hit, the move-away test does not
follow (187.134888: life 147 < 150 would have qualified).

How the corpse is chosen: here the only corpse near was 40672's. At
186.246735 it was about 320 from 43329, so the search area is at least
that wide. The exact area, and the choice between several corpses,
were not read.

Not read: whether a melee hit also triggers the check (all three
triggers are a missile's arrival or the idle timer), the idle timer's
period, and whether an attack-group member's own attack keeps it from
the idle check.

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

At the end of the tick go 82479, the two task actions and the task
order parameters of the order, the ability target, the task target
and the order target's transients (see the vector), as for an attack
order's start.

### Channel and heal

- The ghoul walks to the corpse (cast range 50) and then heals 10 life
  per second while it stays on it. 43329's order at 197.428482: life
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
- An idle ghoul with life below maximum and a corpse nearby orders
  itself on its timer (43329, 197.428482).

## Sources

`AbilityData.slk` (1.27b patch MPQ). Read in the running game for
`c-SEA-4` (orders of every unit 160 .. 210, the records of 186.246735,
and the life values of 42830, 43329 and troll 40672 175 .. 210).

## Verification

- `c-SEA-4`: the three orders at the times above, with their records;
  42830 at full life at 208.540375 and its order change in that tick.
- Vectors: `c-SEA-4.cannibalize-160-210.tsv`,
  `c-SEA-4.ensnare-hit-43329-186.246735-records.tsv`.
- Test map (to settle the open points): an Undead computer with two
  damaged ghouls, one corpse at 200 and one at 600; hit one ghoul with
  a melee unit and the other with a ranged unit; leave a third idle.
  Log every 852188 order and its target.
