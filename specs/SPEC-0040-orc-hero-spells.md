---
id: SPEC-0040
title: Chain lightning, war stomp, mirror image, healing wave
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (script test maps, generator states and positions read in the running game)"]
---

## Behaviour

Level 1 to 3 of four orc hero spells, cast by script orders on targets
in range. Data: `Units\AbilityData.slk`; `castpt` of the casters
(`Custom_V1\Units\UnitWeapons.slk`): far seer and shadow hunter 0.3 s,
tauren chieftain 0.47 s, blademaster 0.3 s. Ticks are counted from the
order (tick `o`). Targets were footmen of `Player(15)` (not paused).

### Chain lightning (`AOcl`, order `chainlightning`, unit)

- The first target takes `DataA` (85) 0.25 s (50 ticks) after the cast
  point (`o + 110`), then the lightning jumps to another unit every
  0.25 s, each jump doing `1 - DataC` (0.85) of the previous one:
  85.00, 72.25, 61.41 (to the units 144 and 172 apart), up to `DataB`
  (4) targets, within `Area` (500) of the last one.
- It jumps to the nearest unit not hit yet (centre to centre from the
  unit just hit). Test RYO (level 3: 180, `DataB` 8, six footmen): the
  order was the nearest unhit unit at every jump (158, 158, 234, 156
  and 389 away), with 180.00, 153.00, 130.05, 110.54, 93.96, 79.87.

### War stomp (`AOws`, order `stomp`, no target)

- At the cast point (`o + 94`) every enemy ground unit within `Area`
  (250) takes `DataA` (25) and is stunned for `Dur` (3 s; heroes
  `HeroDur` 2 s): order 851973 from that tick, back to 0 603 ticks
  later (as the stuns of SPEC-0037). When the stun ended, each unit had
  a damage event of 0.00 from the caster.
- Read in the game (`c-SBI-1`, effect at q 4.970000): the stun buffs
  end at 7.970000 (`E + Dur`), and the orders come back 0.01 s later
  with the 0.00 hits 0.02 s after the end (SPEC-0037, "The end of a
  stun, step by step"). The chieftain's own order ends at the effect +
  0.8 (`castbsw`), long before; war stomp's own object has a 3.0 s timer
  from the effect and is freed after the four stun objects. A unit is
  hit when the area of 250 reaches its edge (kobold 6 at 273 with
  collision 31 was hit).

### Mirror image (`AOmi`, order `mirrorimage`, no target)

- At the cast point (`o + 60`) the hero is hidden. 0.5 s later
  (`DataD`, `o + 160`) the hero and `DataA` images (1, 2, 3 for levels
  1 to 3) appear on `n = DataA + 1` places around the hero's position
  `(x, y)` and facing `f`: place `k` (`k = 0 .. n - 1`) is at angle
  `t_k = f + 90 - k * 360 / n` degrees (counter-clockwise from the
  x axis; so place 0 is 90 degrees to the left of the facing and the
  places follow clockwise), at distance `Rng` (128):
  `X = x + 128 cos t_k`, `Y = y + 128 sin t_k`, and the unit stands at
  `(32 floor((X - 32) / 32) + 16, 32 floor((Y - 64) / 32) + 16)`.
  All 13 places of the tests (blademasters of levels 1, 2, 3 facing 0
  and one of level 3 facing 90) follow this exactly.
- The hero takes place `k = floor(r * n / 2^32)`, `r` one output of
  game generator 12 (SPEC-0007) drawn at that moment; the images take
  the others. Four casts, four draws, all four places as this rule.
  Places are counted in the order in which they are made. `c-SAK-1`
  (read in the game): the first draw of generator 12 in that game, from
  its seed state `a = 0xC5F37156`, `b = 0x901C14D4`, gave `r =
  0xEA8CF3FD`, so with `n = 2` the hero took place 1, (1200, -176), and
  the image place 0.
  After that draw come one draw of generator 2 and one of the script
  generator for each of the `n` units placed (test RYJ, one image: two
  such pairs in the same tick).
- The images last `Dur` (60 s) and are illusions (`EVENT_PLAYER_UNIT_
  SUMMON` for each).

Step by step, read in `c-SEA-4` (Blademaster 43647 of a computer player,
level 1 of the spell, order at 274.217804; vectors
`c-SEA-4.mirror-image-tracks-274.15-277.34.tsv` and
`c-SEA-4.mirror-image-records-274.21-275.19.tsv`):

- **The order** starts the cast point (0.3 s) and ends the running attack:
  the hero has no attack target from here on. The order `stand` (851974)
  waits behind the cast. Nothing is paid yet.
- **The effect** (274.516266) takes the mana (240 -> 115), starts the
  cooldown (3.0 s) and the hidden time (0.5 s), and leaves a visual effect
  at the hero's place. The cast ends, the waiting `stand` starts. Then the
  hero is hidden and cannot be hit: every order it has at that moment ends,
  every unit that has it as its target drops it, and it takes no part in
  the movement updates.
- **While hidden** the hero regenerates without the parts from its
  attributes: life 0.25 per second (1.15 before), mana 0 (0.8 before). They
  are back at the return. Orders given in this time do nothing and make no
  records (851988 and 851986 at 275.0), and none is kept for the return.
- **The end of the hidden time** (275.018677): the draw of the place, then
  `DataA + 1` units are made, all hidden, in the order of the places. One of
  them stands in for the hero at the hero's place `k`. Each gets the hero's
  present life and mana (540.42 of 550, 115 of 240), its attributes, its
  shown facing, the image buff, and full regeneration. In the draw order
  above, the draw of generator 2 is the delay of the unit's first check for
  enemies (0.069255 s and 0.176268 s here) and the draw of the script
  generator is its hero name.
- The place formula held with the hero at (9008, 8430.505859) and the
  heading of its movement 5.312389 (the shown facing, 5.2969 .. 5.3076,
  gives the same cells): (9072, 8432) and (8880, 8304).
- **Missiles.** After the last unit one missile per unit flies from the
  hero's launch point to the unit's place, speed 1000 (`Missilespeed`), not
  following it. A unit is shown when its missile arrives. The way of 64 to
  37960 ended in the next tick (275.023651), the way of 167 to the stand-in
  after 0.167 s (275.187805). So a way below 100, the first step of 0.1 s,
  takes one tick (rule guessed from this one case).
- **The return.** When the missile for the hero's place arrives, the
  stand-in is removed and the hero is shown **where the stand-in is at that
  moment**. The units can move while hidden: this stand-in had an order of
  its captain and had walked from (8880, 8304) to (8910.746, 8268.037). A
  stand-in without an order stays, so there the hero appears on the place of
  the formula (guess; it agrees with the tests above). The hero keeps its
  own heading (5.312389), not the stand-in's.
- At the return the hero announces itself to the units around (SPEC-0019),
  gets the order `stop` (851972), and its own check for enemies runs
  0.01 s later.
- Hits of the image 37960 took no life from the target.

#### When a computer player's hero casts it

The hero answers a hit. Every time an attack hits it, before the call for
help and before its captain is told (SPEC-0027, "Computer heroes answer a
hit with a spell"), these tests run in this order:

1. there is an attacker, and the pause of this test (0.5 s, see 7) is over;
2. the spell can be cast: learnt, cooldown over, enough mana;
3. the attacker is visible to the hero's player;
4. the attacker is an enemy (creeps too);
5. mana is **full** (present = maximum): cast;
6. life is at most **half** of the maximum: cast;
7. otherwise, if an image of this hero is alive: nothing. If not, a pause
   of 0.5 s starts, in which this test does not run, and the enemies within
   **500** of the hero are counted: not dead, able to attack, no structures
   and no workers (the last two are guessed from the flags). **3** or more:
   cast.

There is no random draw, no test of the hero's order or swing, and no
switch of the AI script was seen, only that a computer controls the unit.

In `c-SEA-4` the hit at 274.217804 is the first one on a computer
Blademaster with this spell. It passed by step 5 (240 of 240). The hits at
276.108063 and 276.948730 failed at step 2 (cooldown up to 277.516, mana
115 below the cost 125). Steps 6 and 7 were read as rules, no case seen.

### Healing wave (`AOhw`, order `healingwave`, unit)

- The first target is healed `DataA` (130) 50 ticks after the cast
  point, then the wave jumps to another wounded friendly unit every
  0.25 s, each time healing `1 - DataC` (0.75) of the previous amount:
  130, 97.5, 73.12, up to `DataB` (3) targets, never above the
  target's maximum life.
- It jumps to the most wounded friendly unit within `Area` (500) of the
  unit just healed, not the nearest; units with full life are left out.
  Test RYO (level 3: 300, `DataB` 5, six footmen of 420 life with 100,
  400, 50, 300, 420 and 200): healed 100 -> 400, then the one with 50
  (not the nearer one with 400), then 200, then 300, then 400, with
  300, 225, 168.75 and the capped 119.55 and 19.49. Lowest life and
  most missing life are the same here (one unit type).
- `c-SBI-1` (read in the game): order at q 6.5, cast point 0.3 started
  at 6.599974, effect at 6.899973, cooldown 9.0, and the cast's end
  timer of 1.07 (the shadow hunter's `castbsw`) ending at 6.899973 +
  1.07 = 7.969973, where the order ends and its objects are freed (before
  war stomp's stuns ending at 7.970000).

## Edge cases

- The war stomp stun ends with a damage event of 0.00.

## Open questions

1. Ties in the jump choices (equal distance, equal wounds).
2. Shockwave, hex, serpent wards, feral spirit, wind walk,
   reincarnation, endurance aura's attack speed.
3. The placement of mirror images when a place is blocked.
4. Mirror image: steps 6 and 7 of the computer hero's test (life, count of
   enemies) in a running game, and which units the count leaves out.

## Sources

- `Units\AbilityData.slk`, `Custom_V1\Units\UnitWeapons.slk` of 1.27b.
- Test maps RYJ (all four spells) and RYK (four blademasters casting
  mirror image of levels 1, 2, 3 and 3, facing 0, 0, 0 and 90) and RYO
  (chain lightning and healing wave of level 3 among six footmen) on 1.27b
  under Wine, 2026-10-21: damage events, life, orders, units entering
  the map, and the generator states at each draw.

## Verification

1. Blademaster of level 3 at (-90, 400) facing 0 casting mirror image:
   the four units at (-112, 464), (16, 336), (-112, 208) and
   (-240, 336), the hero at place `floor(r * 4 / 2^32)` of generator 12.
2. Chain lightning on three footmen: 85, 72.25, 61.41 damage, 0.25 s
   apart, the first 110 ticks after the order.
