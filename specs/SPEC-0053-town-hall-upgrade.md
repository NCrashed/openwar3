---
id: SPEC-0053
title: Town hall upgrade by the computer
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (replay c-SEA-4 read in the running game: script calls, the hall's type and records)"]
---

## Behaviour

A computer player upgrades its town hall through its script's
`SetProduce` with the upgraded type, as for any unit. In `c-SEA-4` the
Undead computer upgrades its Necropolis (`unpl`, unit 42703) to Halls of
the Dead (`unp1`) at 187.429276. No other hall upgrade is started by any
computer player in 150 .. 210 (no `SetProduce` of `hkee`, `ostr`,
`etoa` or `unp2`).

### Data

`UnitBalance.slk` (1.27b patch): `unpl` 255 gold, 0 lumber, build time
100, life 1500; `unp1` 575 gold, 210 lumber, build time 140, life 1750.
The upgrade's duration and price as the game applies them were not read
(most likely the build time of `unp1` and the difference of the two
costs, 320 gold and 210 lumber).

### The order

At 187.429276 (queue 187.433319) the Undead script thread calls
`SetProduce(1, 'ugho', -1)` (result 1), then `GetUnitCount('unp1')` = 0,
`GetUnitCount('unp2')` = 0, then `SetProduce(1, 'unp1', -1)`, result 1.
No worker is ordered: the hall itself takes the upgrade.

Records in that call, after the Crypt's ghoul training (43026 `usep`:
order, task action, its training's continuous part and threshold
listener, order, task):

1. on the Necropolis (42703): order 83042, task action 83043;
2. the upgrade-in-progress ability: 83044, 83045 (the second with a
   value part);
3. on the hall as `unp1`: the sight change 83046, an attack ability
   83047, the upgrade time 83048 (falls by 1 per second) and its done
   alarm 83049, order 83050, task 83051.

At the end of the tick 83043, 83042, 83051 and 83050 are freed, after
the Crypt's 83037, 83036, 83041 and 83040. 83044 .. 83049 stay; 83046
goes 3.0 s later.

The parts of step 3 in general, in the order they are taken:

1. **Night regeneration**, only at night and only for a new type with
   `regenType` `night`: `regenHP` per second, no end. The old type's one
   is freed at the end of the tick.
2. **Sight change**, always: (new radius - old radius) / 3 per second
   for 3.0 s, with `sight` by day and `nsight` at night. It is taken
   also when both are equal (rate 0) and is freed after 3.0 s.
3. **Attack ability**, for `unp1` (`unpl` has no weapon, `unp1` has
   one). Most likely only when the old type has none: the Tree of Life
   has one and takes none.
4. The upgrade time and its done alarm, then the order and the task.

| | Necropolis 42703, 187.429276 (day) | Tree of Life 43000, 283.599457 (night) |
|---|---|---|
| order, task | 83042, 83043 | 114619, 114620 |
| upgrade ability and its value | 83044, 83045 | 114621, 114622 |
| night regeneration | none | 114623 (0.5 per second) |
| sight change | 83046 (900 -> 1200, 100 per second) | 114624 (600 -> 600, 0) |
| attack ability | 83047 | none |
| upgrade time, done alarm | 83048, 83049 | 114625, 114626 |
| order, task | 83050, 83051 | 114627, 114628 |

The sight change is freed at 190.429367 and 286.599548. At the end of the
tree's tick its regeneration from dusk (87525) is freed too, and 97511,
held by the tree since 233.597382 (kind not read).

### While it upgrades

- The hall's type id is `unp1` from that tick on (187.434265); its own
  order stays empty.
- The script's counts from the next pass (188.097885):
  `GetUnitCount('unp1')` = 1, `GetUnitCountDone('unp1')` = 0,
  `GetUnitCount('unpl')` = 0, `GetUnitCountDone('unpl')` = 0. So the
  hall in upgrade counts as one `unp1` not done, and no longer as a
  `unpl`.
- Not read: whether it still trains or takes deliveries, its life and
  food, and the cost taken.

### Completion

Not reached by 210 (a 140 s upgrade would end at about 327.4). Not read.

## Edge cases

- `SetProduce` of the next hall type upgrades the existing hall; no
  build order and no worker.

## Sources

`UnitBalance.slk` (1.27b patch). Read in the running game for `c-SEA-4`:
every `SetProduce`, `GetUnitCount`, `GetUnitCountDone` and
`GetTownUnitCount` call with a hall type, with result and script
thread, 150 .. 210; the Necropolis's type id, order and flags per
change; the records of 187.429276.

## Verification

- `c-SEA-4` at 187.429276: the two `SetProduce` calls and the records
  above; the counts at 188.097885.
- Test map: a computer player with enough resources upgrading its hall
  to the end; log the counts, the type id, life, training and the
  records at the start and at completion.
