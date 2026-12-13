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

- About every 0.5 s (seen at 171.000 and 171.500, queue times 171.003
  and 171.502), the ability of each such creep is handed units near it.
  It is handed only units that are new in that range since the
  previous run: troll 40642 got 42830 and 43414 at 171.0, then 42460
  and 42894 at 171.5.
- The range was not read exactly. Units were handed at 630.05 and
  659.10 from the creep's centre. 42460 was not handed at 171.0, when
  it was about 135 farther away.

### The decision

For each unit handed, a cast request is made when all of these hold:

1. the creep belongs to a neutral player (player number 12 or more);
2. the spell is ready (cooldown over, able to cast now);
3. the creep is attacking: its attack has a current target. At 171.0
   the trolls had not acquired yet (they acquired at 171.028381), so no
   request was made;
4. the unit is not an ally of the creep.

No draw is made. Requests go into a queue of the neutral player's
computer AI. That queue is carried out a moment later in its own
event: at 171.503387, after the requests of 171.502396. The creep is
ordered at the first request. At 171.5 two requests were queued for
40642, for 42460 and then 42894; it was ordered to ensnare 42460. Why
42460 was handed before 42894 was not read. The rating rule of
SPEC-0048 (row 18, "not ensnared") is for target choice of attacks,
not for this.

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
- **The walk** goes to cast range (500).
- **The missile** is launched at 173.198868, 1.70 s after the order.
  It flies at 1500 and homes. It arrives at 173.498245, 0.30 s later.
  The launch takes the missile's records (four parts and the missile).
- **The buff**: on arrival the ground Ensnare buff (`Beng`) goes on the
  target, for 10 s on a non-hero (5 s on a hero, from the data). Its
  records (33, from 173.498245) are in the vector.
  - Expected from the data: the target cannot move and air units come
    down (`Bena`). Not read here.
  - Units with the buff rank lower in target choice (SPEC-0048, row
    18).
- **After the cast** the creep goes back to fighting as after any spell
  order; when exactly was not read. Its next Ensnare is possible 10 s
  later.

## Edge cases

- Only the trapper that was already attacking cast. Its camp mate
  40672 had its units handed at 171.0, before the camp acquired, and
  was not handed new units after that up to 176.6, so it did not cast.

## Open questions

1. The radius of the range event and its exact period and phase.
2. The order of the units handed in one event (42460 before 42894).
3. The exact use of `DataA`, `DataB` and `DataC`.
4. When the creep takes up its attack again after the cast.
5. Whether the spell check at hits and calls ever casts Ensnare (on a
   target without a weapon).

## Sources

- Replay `c-SEA-4` (game-data/1.27b/replays), read in the running game
  under Wine, 2026-12-13: the spell's checks at every event 170.9 ..
  176.6, the computer AI's queue and order, and every record of the
  cast.

## Verification

1. `c-SEA-4`: troll 40642 is ordered to ensnare ghoul 42460 at
   171.502396 (queue 171.503387). Missile at 173.198868, buff at
   173.498245.
2. Vector `c-SEA-4.creep-ensnare-171-176.tsv`: every unit handed to the
   trappers' Ensnare, with the test results.
