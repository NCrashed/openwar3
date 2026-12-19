---
id: SPEC-0052
title: Creep Venom Spears poison
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (replay c-SEA-4 read in the running game: hits, poison ticks, life values and records)"]
---

## Behaviour

The murloc nightcrawler (`nmrm`) has Venom Spears for creeps (`ACvs`,
base code `Aven`). Its attack poisons the unit it hits. This spec
covers the poison as it is seen in `c-SEA-4`, 181 .. 189: murloc 36720
on footman 41519 and on the Blood Mage 42608.

### Data

`ACvs` (`AbilityData.slk`, 1.27b patch): duration 20, hero duration 10,
`DataA` 2 (damage per second), `DataD` 1, buffs `Bpoi` and `Bpsd`,
targets air, ground, organic.

### The poisoning hit

At the attack's hit event the target gets the poison (whether before or
after the hit's damage was not read). Two records are taken in that
event: the poison's stack record,
then its damage-over-time record (41519 at 181.731125: 80635, 80636).
The Blood Mage's first poisoning (184.430511) took three: 81931,
81932, 81933. 81933 was freed at 184.759918; the other two stay.

A hit by the same murloc on a unit that is still poisoned (the Blood
Mage at 185.782700, 187.129898, 188.901215) takes no record and does
not move the tick phase. Whether it renews the duration was not read
(no poison ended in the window).

### The ticks

- The first tick comes 0.01 s (two ticks of the queue) after the hit:
  hit at queue 181.733154, tick at queue 181.743149; hit at 184.433044,
  tick at 184.443039.
- Then one tick every 1.000 s of the queue clock: 41519 at queue
  x.743149 (181.743149, 182.743149, ... 188.743149), the Blood Mage at
  x.443039 (184.443039 ... 188.443039).
- Damage per tick: 2.000 on the footman (`DataA`), 1.500 on the hero.
  The hero's damage is most likely `DataA` times 0.75 (a reduction for
  heroes, not read). Armour does not reduce it (the footman has
  armour and takes the full 2.000).
- Each tick is its own event. The life before and after it, read by
  the tick, show the damage at once.
- Some ticks take records of their own: at 187.738632 for 41519 (seven,
  with a walk: helper freed at once, cluster, path) and at 188.442169
  for the Blood Mage (five, with a walk). So a tick's damage can give
  the unit an order (most likely its reaction to being attacked, as a
  hit's damage does). Not read: which order and why at those ticks
  only.

### End

Not read here: the last tick at the end of the duration (none ended up
to 189.0), the frees of the two records, and a death by poison.

## Edge cases

- A second poisoning hit while poisoned takes no records and keeps the
  phase of the ticks.
- The ticks run on the queue clock, 1.000 s apart.

## Sources

`AbilityData.slk` (1.27b patch). Read in the running game for
`c-SEA-4`: 36720's hit events and targets, every poison tick's life
before and after, and the takes and frees of the poison's records,
181 .. 189.

## Verification

- Vector `c-SEA-4.poison-181-189.tsv`: hits, ticks with damage, records.
- The Blood Mage's life (A-sea4bmlife): poison ticks of 1.5 at 184.44,
  185.44, 186.44, and its move-away at 187.279587 at 507.257.
- Test map: a nightcrawler attacking a footman and a hero; log every
  tick until the poison ends, then hit again after the end.
