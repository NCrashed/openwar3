---
id: SPEC-0034
title: Hero attributes and what they give
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (script test maps, values read by JASS natives, damage events)"]
---

## Behaviour

A hero has three attributes, strength (STR), agility (AGI) and
intelligence (INT), one of which is its primary attribute (`Primary` of
`Units\UnitBalance.slk`). The constants are in `Units\MiscGame.txt`
(`StrHitPointBonus` 25, `StrAttackBonus` 1.0, `IntManaBonus` 15,
`AgiDefenseBonus` 0.30, `AgiDefenseBase` -2, `AgiAttackSpeedBonus`
0.02, `StrRegenBonus` 0.05, `IntRegenBonus` 0.05).

**Which data.** The values come from the game data set of the map
(SPEC-0015, "Which copy"): the test maps, which have no melee flag,
use `Custom_V1\Units\UnitBalance.slk` and `Custom_V1\Units\UnitWeapons.slk`
of `War3Patch.mpq`, not `Units\UnitBalance.slk` of that archive (the
melee data). The two differ for heroes: the blademaster has `AGI` 23 in
`Custom_V1` and 24 in the melee copy, the death knight `def` 2 against 1;
the game used 23 and 2.

### Attributes by level

At level `L` an attribute is `floor(base + plus * (L - 1))`, with `base`
the fields `STR`, `AGI`, `INT` and `plus` the fields `STRplus`,
`AGIplus`, `INTplus`. The hero has `L` unspent skill points if none were
spent (`GetHeroSkillPoints`: 1 at level 1, 10 at level 10). Measured
for the paladin (22 + 2.7, 13 + 1.5, 17 + 1.8), the blademaster (18 + 2,
23 + 1.75, 16 + 2.25), the archmage (14 + 1.8, 17 + 1, 19 + 3.2) and the
death knight (23 + 2.7, 12 + 1.5, 17 + 1.8) at levels 1 to 10 set with
`SetHeroLevel`: all 120 values follow the formula (paladin STR 22, 24,
27, 30, 32, 35, 38, 40, 43, 46).

### Life, mana, armor

- Maximum life = `HP` + `StrHitPointBonus` x STR (paladin: 100 + 25 x 22
  = 650 at level 1, 1250 at level 10 with STR 46).
- Maximum mana = `manaN` + `IntManaBonus` x INT (paladin 255 with INT
  17; archmage 705 at level 10 with INT 47); a new or levelled hero's
  mana was at its maximum.
- Armor = `def` + `AgiDefenseBonus` x AGI + `AgiDefenseBase` (paladin
  2 + 0.3 x 13 - 2 = 3.9). Measured through the damage of
  `UnitDamageTarget(..., 100.0, true, false, ATTACK_TYPE_NORMAL,
  DAMAGE_TYPE_NORMAL, ...)`, which is 100 x 0.75 / (1 + 0.06 x armor)
  for a hero (0.75: the spells attack type against hero armor in the
  custom data set, SPEC-0015): 60.778 for the paladin at level 1 (armor
  3.9), 51.090 at level 10 (7.8), 57.960 for the blademaster (4.9),
  63.238 for the archmage (3.1), 61.678 for the death knight (3.6); all
  40 values agree to the printed four decimals.

### Attack

- Damage of a hit = primary attribute x `StrAttackBonus` + `dmgplus1` +
  the dice (`dice1` of `sides1`, SPEC-0015), before armor. Measured
  against paused peasants (armor 0): paladin level 1 (STR 22, 2 x 6)
  24 to 33, level 10 (STR 46) 50 to 54; blademaster (AGI 23, 2 x 12)
  33 to 43; archmage (INT 19, 2 x 4) 21 to 25; death knight (STR 23,
  2 x 6) 27 to 34; all within the ranges of the formula.
- The time between hits is `cool1 / (1 + AgiAttackSpeedBonus x AGI)`:
  paladin 2.2 s with AGI 13 -> 1.746 s, 349 or 350 ticks between swings
  (measured), 289/290 at level 10 (AGI 26); blademaster 1.77 s ->
  242/243 (AGI 23) and 201/202 (AGI 38); archmage 2.13 s -> 318 (AGI 17)
  and 280/281 (AGI 26); death knight 2.33 s -> 375/376 (AGI 12) and
  310/311 (AGI 25).
- The backswing shrinks the same way, `backSw1 / (1 + 0.02 x AGI)`.
  Read in the game, `c-RZJ-1`: the Paladin (level 3, AGI 13 + 2 x 1.5 =
  16, `backSw1` 0.567) killed creep 9 with the hit of tick 2836. His
  backswing ended 86 ticks later (0.567 / 1.32 = 0.4295 s): at 2922 his
  acquisition check was set to 0.01 s, as after any backswing
  (SPEC-0019), and it ran at 2924.
- The damage point shrinks the same way, `dmgpt1 / (1 + 0.02 x AGI)`:
  blademaster (0.33 s, AGI 23) 45 ticks from the start of the swing to
  the damage, mountain king (0.35 s, AGI 11) 57 (tests RYB, RYC, every
  swing of four heroes; the ticks the swing start draws generator 3,
  SPEC-0036).

### Attribute tomes and other items used at the pick-up

Read in `c-SEA-4` at 204.498779: Blood Mage 42608 (level 2, STR 18, INT
19) picks up `tin2` (class `PowerUp`, `powerup` 1, ability `AItm` = code
`AIim`, INT +2). Vector `c-SEA-4.tome-pickup-204.498779.tsv`.

- An item whose data has `powerup` 1 is used in the pick-up event itself
  and never enters the inventory. This is decided before the test for a
  free slot, so a hero with a full inventory uses it too (read in the
  rule, not seen in a game). The hero must be alive and able to use
  items; if not, the item is treated like any other one.
- The item's abilities are put on the hero for this event only and
  applied. If they succeed, the item dies: life 75 -> 0. If the use is
  refused, the item keeps its life (read in the rule, not seen).
- The dead item is not removed at once. Its own records, made at the
  drop, are still held at 210.
- Changes of the hero:

| value | before | after |
|---|---|---|
| intelligence | 19 | 21 |
| maximum mana | 285 | 315 |
| mana | 36.885 | 41.0 |
| mana regeneration per s | 0.95 | 1.05 |
| damage bonus of the primary attribute | 19 | 21 |
| life, maximum life, life regeneration, armor, experience | | no change |

- **Mana keeps its fraction of the maximum, rounded to a whole number**:
  `round(mana / old maximum * new maximum)`, half up (36.885 / 285 * 315
  = 40.77 -> 41). `SetHeroInt` with `permanent` true adds the
  difference instead (SPEC-0013).
- The regeneration parts of mana (0.05 x INT) and of life (0.05 x STR)
  are both made again, life with the same rate. The old two go 0.0001 s
  later.
- No draw of the game's main generator.

### Items with attribute bonuses (`AIab`)

An item with an ability of code `AIab` gives its bonus while it is in
the inventory: `DataA` agility, `DataB` intelligence, `DataC` strength.
Read in `c-SEA-4` (vector `c-SEA-4.item-pickup-235.070206.tsv`) and in
test maps ATI1 and ATI2 (`c-ATI.attribute-items.tsv`).

`c-SEA-4`, 235.070206: Crypt Lord 43213 (level 2) picks up 41538, a
Circlet of Nobility (`cnob`, ability `AIx2`: +2 / +2 / +2).

| value | before | after |
|---|---|---|
| strength (all) | 29 | 31 |
| agility (all) | 15 | 17 |
| intelligence (all) | 15 | 17 |
| maximum life | 750 | 800 |
| life | 730.358 | 779 |
| life regeneration per s | 1.45 | 1.55 |
| maximum mana | 225 | 255 |
| mana | 225 | 255 |
| mana regeneration per s | 0.75 | 0.85 |
| armor | 7.5 | 8.1 |
| damage bonus of the primary attribute | 29 | 31 |
| attack speed bonus | 0.30 | 0.34 |

- **Own value and bonus** are kept apart: `GetHeroStr(h, false)` is the
  hero's own value, `GetHeroStr(h, true)` the sum with the bonuses.
  Several items add up (two crowns: +10).
- **The sum counts everywhere**, with the same factors as the own value:
  life, mana, both regenerations, armor, damage of the primary attribute
  and attack speed. Measured: paladin with +6 agility, 100 damage 60.778
  -> 55.887 (armor 3.9 -> 5.7) and 1.595 s between attacks instead of
  1.746; blademaster with +6 agility 1.12 s instead of 1.22; paladin
  with +6 strength hits for 31 .. 39 where the one without hits for
  24 .. 32 (before armor).
- **Display.** The part from the item is a green bonus. Paladin of level
  1 with +5 / +5 / +5: attributes "22 +5", "13 +5", "17 +5", attack
  "24 - 34 +5", armor "4 +1.5".
- **Life and mana keep their fraction of the maximum, rounded to a whole
  number**, at the gain and at the loss of the item:

      life = max(1, round(life / old maximum * new maximum))
      mana = round(mana / old maximum * new maximum)

  This is applied to life only if strength changes, and to mana only if
  intelligence changes (a belt of strength leaves mana as it is, with
  its fraction). Life at the moment includes the regeneration up to it.
  Examples: 301.440 of 900 -> 352 of 1050; 352.860 of 1050 -> 302 of
  900; 128.600 of 450 -> 103 of 360.
- **The loss never kills.** Where the rounding gives 0 the life becomes
  1: 0.42 of 775 -> 1 of 650. Mana may become 0: 0.30 of 330 -> 0 of
  255. The same at the gain: 0.45 of 650 -> 1 of 775.
- A gain followed by a loss does not give back the exact value: 0.42
  life becomes 1.
- The loss was tested with `UnitRemoveItem` and `RemoveItem`. A drop by
  order and a sale were not tested; they should do the same.
- **`SetHeroStr`** and its kind set the own value; the bonus stays on
  top (`SetHeroStr(h, 40, ...)` with +5: 40 and 45). How life changes
  then depends on `permanent` (SPEC-0013).
- **Level-up** with an item adds the difference to life and mana (own
  strength +3: life + 75), as without one.
- **Death.** The dead hero keeps the item and the bonus (its attributes
  and maximum life do not change), and so does the revived one:
  `ReviveHero` gives full life by the maximum with the bonus (1200 of
  1200).
- **Objects.** The pick-up takes the item's ability, then the two
  regeneration parts, mana first, then life. The two old parts are freed
  0.0001 s later. The records after them belong to the hero's next
  order.

### Items with an armor bonus (`AIde`)

An item with an ability of code `AIde` adds its `DataA` to the armor
while it is in the inventory (Ring of Protection +2: `rde1`, ability
`AId2`, 2). It is a plain addition beside the armor from agility and
from Spiked Carapace (SPEC-0041). `c-SEA-4`: Crypt Lord 43213 (`def` 0)
picks up `rde1` at 178.038803. Its armor is 4.2 at level 1 (agility 14:
2.2, + 2), 7.5 at level 2 with Spiked Carapace 1, and 8.1 with the
circlet: 0 - 2 + 0.3 * 17 + 3 + 2. The 18 hits of Orc Burrow 41919
from 261.975891 to 276.719910 (pierce, 35 .. 41 rolled) each take
`rolled / (1 + 0.06 * 8.1) * 0.5` of its life (vector
`c-SEA-4.cryptlord43213-life-253-277.tsv`). The pick-up takes one
record, the item's ability. The loss of such an item was not read.

## Edge cases

- `GetHeroStr(h, false)` and `GetHeroStr(h, true)` gave the same values
  in all tests without items; with items see "Items with attribute
  bonuses".

## Open questions

1. Regeneration of life and mana from STR and INT (`StrRegenBonus`,
   `IntRegenBonus`) and its timing.
2. (Resolved for items: "Items with attribute bonuses".) Attribute
   bonuses from other abilities.
3. (Resolved: the backswing shrinks with agility like the cooldown.)
4. Skill points and learning abilities, the ability level rule
   (`HeroAbilityLevelSkip`), and the abilities themselves.

## Sources

- `Units\MiscGame.txt`, `Custom_V1\Units\UnitBalance.slk` and
  `Custom_V1\Units\UnitWeapons.slk` of 1.27b.
- Test maps RXX (attributes, life, mana, damage taken) and RXY (four
  heroes at levels 1 and 10 attacking paused peasants, ticks of
  `EVENT_UNIT_ATTACKED` and damage events) on 1.27b under Wine,
  2026-10-21.
- Replay `c-SEA-4` at 235.070206 and test maps ATI1 and ATI2 (attribute
  items gained and lost, natives, death and revival, attack times, the
  info panel) on 1.27b under Wine, 2026-12-26.

## Verification

1. A paladin created by script and set to levels 1 to 10: STR 22, 24,
   27, 30, 32, 35, 38, 40, 43, 46; maximum life 650 to 1250.
2. A paladin of level 1 attacking a paused peasant: swings 349 or 350
   ticks apart, damage 24 to 34.
3. `UnitDamageTarget` of 100 with `ATTACK_TYPE_NORMAL` and
   `DAMAGE_TYPE_NORMAL` on a new paladin: 60.778 life lost.
4. A paladin of level 5 with life 301.44 of 900 gains `bgst` (+6
   strength): 352 of 1050. Life 0.5 and `bgst` lost: life 1.
