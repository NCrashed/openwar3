---
id: SPEC-0048
title: Target rating
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (ratings read in the running game, test maps and replays)"]
---

## Behaviour

Whenever a unit chooses among enemies, it computes a **rating key** for
each candidate and takes the candidate with the highest key; between
equal keys the strictly nearer one wins, a tie keeping the current
target or the one found first (SPEC-0019, "Target rating"). This covers:
- acquisition checks;
- checks while attacking;
- the comparison of a call's attacker with the current target.

The key is a list of parts compared in order, from the most to the
least important. Each part is either a yes/no part (yes ranks higher)
or a small number (higher ranks higher). A unit that cannot attack the
candidate at all gives it no key (it is not a candidate).

Who rates matters:
- **Every unit** uses the common parts (list A).
- **Units of computer players**, the neutral hostile creeps included,
  also use list B, and list C except the creeps of level 6 or below.
  In `c-SEA-4` (all players computers) every unit of the four races and
  every neutral hostile creep carried the state that turns these lists
  on; the neutral passive objects (gold mines, critters, fountains,
  waygates), a tower under construction and peasants inside a mine did
  not. The player units read in `c-RZJ-1` (the Archmage) used list A
  only. So most likely the state is "controlled by the computer"; a
  human player's unit has not been read with this test.
  - List C's life and range parts (16, 21, 25, 26) are skipped while a
    game-wide AI option is set (it was clear in every game read; not
    identified). Part 31 was not read.
- **Units of a computer player that runs the melee AI** (the option the
  standard melee AI scripts set at their start; never the neutral
  hostile player) also use the damage multiplier parts (12, 13, 19,
  20, 22, 24, 27, 28). For them the game-wide setting of lists D and E
  counts as 2 when it is 1, so parts 2 (D/E form), 4, 10 and 39 apply
  too. Read in `c-SEA-4` at 176.008026: the Undead ghouls' keys carry
  part 2 (damage multiplier at least 0.7), part 20 (a ghoul's normal
  attack against the trolls' medium armour, 1.5) and the Crypt Lord's
  part 22 (1.0).
- Lists D and E need that setting; it was 1 in `c-RXD-1`, `c-RZH-1`
  and `c-RZJ-1`, whose raters were creeps or units of a player
  without the melee AI.

The parts of the four lists are interleaved in one order. The table
gives that order; the "list" column says who uses a part.

### The order

| # | Part | List |
|---|---|---|
| 1 | the candidate is not rooted (no `BEer` buff) and not asleep (a sleeping creep) | B |
| 2 | big creeps: the candidate is a hero within the rater's weapon range + 150 + both collision sizes, and the rater may prefer heroes (see "Near hero" below); list D: damage multiplier at least 0.7 (0.7 itself counts: a normal attack on a building of fortified armour); list E: the candidate is a Healing Ward or a Stasis Trap (gives 2 and 6) | C, D, E |
| 3 | the candidate belongs to a non-neutral player (player number below 12) | B |
| 4 | the candidate is not a summoned unit (an illusion has this part: read) | D |
| 5 | the candidate is not attacking an enemy of the rater: it is idle, attacks the rater, or attacks an ally of the rater | A |
| 6 | as 2 for big creeps (the same rule gives both 2 and 6) | C |
| 7 | constant, equal for every candidate (three parts) | - |
| 8 | the candidate has an attack whose own disabled state is not set; a stun does not count (checked: counting stunned candidates as unable broke `c-RXD-1` and `c-RZH-1`) | A |
| 9 | as 5, but always "no" for creeps of level 6 or below | A |
| 10 | the candidate attacks an ally of the rater that has fortified armour, with a siege weapon | D |
| 11 | the candidate is a worker (peon, peasant, wisp, acolyte class) that is busy at a target: repairing, building or casting (needs a game-wide setting of 1 or more; skipped with 16) | B |
| 12 | damage multiplier at least 2.0, the candidate cannot move | big creeps, under the condition of D |
| 13 | damage multiplier at least 1.5, the candidate cannot move | as 12 |
| 14 | the candidate attacks an allied hero of the rater; an illusion of a hero is no hero here ("Illusions" below) | B |
| 15 | the candidate can hit the rater (as 31, copied up) | B |
| 16 | in range (the range test of SPEC-0019); "no" when part 2 applies (part 2 ranks higher anyway) | C |
| 17 | the rater has a poison attack and the candidate does not carry its poison buff yet (see "Poison attackers") | B |
| 18 | the candidate is not ensnared (no `Bens` buff) | B |
| 19 | damage multiplier at least 2.0, the candidate can move | as 12 |
| 20 | damage multiplier at least 1.5, the candidate can move | as 12 |
| 21 | life below 100; never for a worker (nor 25, 26) | C |
| 22 | damage multiplier at least 1.0 | as 12 |
| 23 | the candidate's level, a number 0 to 15, only for candidates of the neutral players | B |
| 24 | damage multiplier above 0.6 | as 12 |
| 25 | life below 200 | C |
| 26 | life below 300 | C |
| 27 | damage multiplier above 0.4 | as 12 |
| 28 | damage multiplier above 0.2 | as 12 |
| 29 | the candidate's armour type is not "fortified" | A |
| 30 | the candidate can move; or (for a candidate that cannot move) it is a Serpent Ward | A |
| 31 | big creeps: the candidate is in a state not identified (not simply "is a hero": the Paladin at `c-RZJ-1` 1307 did not have it) | C |
| 32 | the candidate can hit the rater (one of its weapons can target it); never for a worker, so a worker has no part 15 either | A |
| 33 | in range | A |
| 34 | slower: the candidate can move and its movement speed is below the rater's; a candidate that cannot move (other than a Serpent Ward) also gets this part | B |
| 35 | current target and in range | A |
| 36 | the candidate attacks the rater itself | A |
| 37 | the candidate attacks the rater, or an ally of the rater, or is busy with an ability with no target (a state not identified) | A |
| 38 | both the rater and the candidate are in the state of part 31 | A |
| 39 | building priority by unit type, a number (table "Building priorities") | E |

The damage multiplier parts (12, 13, 19, 20, 22, 24, 27, 28) are checked only by units of a computer player running the melee AI (see "Who rates matters"), and are skipped for creeps of level 6 or below. Parts 2 (D/E variant), 4, 10 and 39 need a game-wide setting of 2 or more (it was 1 in every game read), which counts as 2 for units of a melee-AI player.

**Near hero** (part 2 in its list C form, and part 6). The part needs the
switch "target heroes" of the rater's player, set by the AI native
`SetTargetHeroes`; a rater without that AI state also passes (read in the
rule). The distance limit is weapon range + 150 + both collision sizes.
`c-SEA-4` at 273.277649, Blademaster 43647 against Orc Burrow 41919, for
raters of the Undead computer player:

- ghoul 42894 (range 90) is 259.2 from the hero, limit 303: the hero has
  part 6, the burrow does not, and the ghoul takes the hero.
- ghouls 43414 (419.9) and 42460 (437.0) and Crypt Lord 43213 (535.6, limit
  342) are too far for part 6. The burrow then wins by part 8: the hero's
  attack is still off at that moment, because its portal order has not ended.

`c-SEA-4` at 276.000000, the Undead captain offers hero 43647 at (9000, 8271)
to its members, which attack the burrow. Ghoul 43414 is 281.4 away and takes
the hero; its running swing at the burrow gives no hit. At its own check of
275.441498 the hero was still about 329 away and it kept the burrow. 42830,
42460, 39552 and 43213 (400 and more away) keep the burrow.

In `c-RZJ-1` 1307 the Paladin at 262 from the Ogre Lord (range 100) did not get
the part, although 262 is within 330. Most likely the switch is off for the
creeps' player (a guess).

### Illusions

An illusion of a hero does not count as a hero. Two places ask for a hero:

- part 14: a candidate that attacks an illusion does not get it;
- parts 2 (list C form) and 6, near hero: an illusion as the candidate does
  not get them, at any distance.

The other parts have no test for an illusion as the candidate's target: 5, 9,
36 and 37 treat it like any other unit (read in the keys), 10 too (read in the
rule, no case seen). As a candidate an illusion has part 4.

`c-SEA-4`, image 37960 of Blademaster 43647 (all 33 comparisons with it from
281.44 to 287.60: vector `c-SEA-4.illusion-ratings-281.40-288.10.tsv`):

- 286.215973, ghoul 42894 (life 130) attacks the image and is offered to
  grunts 43590 and 38455 and headhunter 43593, whose target 42830 (life 299)
  attacks the Blademaster. All are out of range. The keys are equal up to
  part 13; 42830 has part 14, 42894 does not, so they keep 42830. Without
  part 14, 42894 would win by part 25 (life below 200).
- 285.793152, the image hits ghoul 42460, 156.5 away; the Blademaster, the
  ghoul's target, is 170.3 away. Both are within 303, but only the
  Blademaster has part 6, so the ghoul keeps him, although the image has
  parts 36 and 37 and he has not.
- 285.206177, ghoul 42894 has the image as its target and is offered the
  Blademaster 364.8 away, too far for part 6: equal keys, the nearer image
  stays.

### Building priorities

Part 39, read in the rule; only the Orc Burrow's 32 was seen in a key. A
higher number ranks higher. A type that is not listed gives 0 (or 1 when it
has one ability that was not identified).

| Number | Types |
|---|---|
| 512 | an altar (`halt`, `oalt`, `eate`, `uaod`) whose Revive is busy (guess: a hero is being revived) |
| 256 | another altar, when it is the current target and in range |
| 128 | `eden`, `utom`, `ovin`, `hvit` (the codes as the game has them; the shops `ovln` and `hvlt` are not in the list) |
| 64 | `emow` with more than 50 mana |
| 32 | `hhou`, `otrb`, `uzig`, `uzg1`, `uzg2`, and `emow` with 50 mana or less |
| 16 | `egol`, `ugol` |
| 8 | `htow`, `hkee`, `hcas`, `ogre`, `ostr`, `ofrt`, `etol`, `etoa`, `etoe`, `unpl`, `unp1`, `unp2` |
| 4 | an altar otherwise |
| 2 | `hlum`, `hwtw`, `ofor`, `edob`, `ugrv` |

### An offer refused by the unit's order

An offered enemy is rated only when the order the unit holds allows it.
The test is for units of a computer player and for creeps:

| Order held | An offer |
|---|---|
| none, attack-move or attack (851983), 851985, 851973 | is rated |
| harvest (852018) | is rated for a ghoul, refused by other workers |
| `move` (851986) | is rated for a neutral unit, refused by a player's unit |
| the AI move (851988) and every other order | is refused |

- It does not matter whether the unit has an attack target or is fighting,
  whether it is in range, or whether it is an illusion. A refusing unit
  makes no comparison and no new record. It is still alerted, as members on
  `move` are (SPEC-0027, "An attacking member keeps what it does").
- The test is a part of taking an offer, so it is the same for a captain's
  step 5, its group step, a call for help and the unit's own hit.
- The unit's own checks do not have it. A unit on 851988 that makes own
  checks (SPEC-0027, "The AI move (851988) of a member with mana") changes
  its target there by the rating.
- A unit that casts or channels refuses too (read).
- Read in the rule: some order steps that can be broken off are an exception
  and let the offer through under any order; no case seen. 851985, 851973
  and the ghoul's harvest were not seen either.

Offers recorded in `c-SEA-4` in windows between 271 and 310, each counted
once: on 851988 all 28 were refused (24 by image 37960, which had a target, 4
by headhunter 40122, no illusion, without one); on 851986 all 115, 851974 all
48, 851971 all 37, 852018 (peons) all 14. On 851983 1166 were rated and 24
refused for another reason; with no order 65 and 1.

Example 302.054910: the Orc captain offers crypt fiend 39515, which attacks
hero 43647 (part 14), to its six members, all on ghoul 43414 before. 43647, 43593, 38455, 43590 and 38423 hold 851983 and take it; 37960
holds 851988 to (6231.50, 10574.00) since 299.134399, refuses it at the call
for help, in step 5 and in the group step, and keeps 43414. Its own check of
302.629896 then gives it Crypt Lord 43213.

### The current target

At a check of a unit that has a target, the current target is rated
first and is the starting best. Each enemy found is then rated and
replaces the best when its key is higher (or equal and strictly
nearer). An enemy is skipped while it is the best, so the current
target is rated again as an ordinary candidate once another enemy has
replaced it. The unit changes target when the best at the end is not
its current target. Part 35 ("current target and in range") needs
the range test; a current target out of range does not get it.

### What decides in the cases read

- `c-SEA-4` 176.008026, ghoul 43414 (Undead computer player, melee
  AI) at its check while attacking creep 35748 (troll trapper, level 3,
  life below 200, about 233 away). Parts that are "yes" for all four
  keys below: 1, 2, 4, 5, 7, 8, 9, 15, 18, 20, 29, 30, 32, 37; part 23
  (level) is 3 for all. The rest:
  - 35748 (current target, rated first): 25 (life below 200);
  - 40672 (about 126 away, in range): 16, 33;
  - 35748 again, after 40672 became the best: 25;
  - 40642 (about 237 away): none.

  So 40672 is taken (part 16 ranks above part 25). The other members
  (42830, 43329, 42894, 33702 and the Crypt Lord) had 35748 in range:
  their current-target keys carry 16, 33 and 35 (and 36 for 43329,
  which 35748 attacks), so they kept it. The Crypt Lord's keys have
  part 22 in place of part 20.

- `c-SEA-4` 268.442566, ghoul 42894 at its check while attacking Orc Burrow
  41919 (search radius 250). The only other candidate is peon 42556, which
  repairs the burrow. It takes the peon.

  | | Parts that are "yes" |
  |---|---|
  | burrow (current target) | 1 2 3 4 5 7 8 9 14 15 16 18 22 29 32 33 34 35 37, 39 = 32 |
  | peon | 1 2 3 4 5 7 8 9 11 18 20 29 30 34, 39 = 0 |

  Parts 1 to 9 are equal, so part 11 (a worker busy repairing) decides,
  before "attacks an allied hero" (14; the burrow shoots at the Crypt Lord)
  and "in range" (16). The peon is not in range. Part 2 of the burrow is the
  damage multiplier 0.7 (normal against fortified).

- `c-SEA-4` 270.576569, ghoul 42460: the same choice, by the same part 11.
  The peon is 292.80 away (at most 250 + 31 + 16 = 297); at the check
  before, 1.0 s earlier, it was 478.97 away and was not looked at. The
  burrow is in range, has life below 300 (26) and the ghoul's swing at it
  runs since 270.288055 (hit due 0.39 s later). None of this counts: it
  takes the peon and the swing gives no hit (vectors
  `c-SEA-4.ghoul42460-checks-266.577-270.577.tsv` and
  `c-SEA-4.ghoul42460-track-266.567-271.009.tsv`).

- `c-SEA-4` 192.588547, footman 43219 (Human computer player), told by
  the call of the Blood Mage, whom murloc 36758 has just hit: 36758, out
  of range, against its current target 36788, in range and attacking
  the footman. 36758 has part 14 (it attacks an allied hero); 36788 has
  16, 33, 35 and 36. Part 14 ranks first, so the footman leaves a target
  in range for one out of range. For the same reason it keeps 36758 at
  its own check 192.608505 and when 36788 hits it at 192.828049 (vector
  `c-SEA-4.foot43219-targets-191.54-193.38.tsv`).

- `c-RZJ-1` 1019, gnoll 13 (level 1): the Water Elemental and the
  Paladin, both out of range, both attacking a creep. They are equal up
  to part 34. The elemental is slower (220 against 270), so it wins.
- `c-RZJ-1` 1851, the Archmage (a player unit): only list A counts.
  Among his in-range candidates the nearest (the Ogre Lord, 454) wins.
- `c-RZJ-1` 2352, the Ogre Lord (level 7): footmen 2 and 5 are both in
  range and both attack ogre 14. Footman 5 has life 285, which gives
  part 26 "yes", and that ranks above part 35 (footman 2 is the current
  target). Footman 2 had about 334 life.
- `c-RZJ-1` 1307, the Ogre Lord answering a call: footman 2 (244 away)
  and its current target the Paladin (262 away), both out of range, got
  equal keys. The nearer footman won.
- `c-RXD-1`, `c-RZH-1`: the raters are creeps of level 1 to 3 or player
  units, so parts 16, 21, 25, 26 and 31 (list C) do not occur.

- Structures with no attack (test maps WMA1 and WMA2, human player's
  footman as rater, vector `c-WMA.structure-targets.tsv`): a farm and a
  War Mill have parts 5, 7 and 9 only. A guard tower adds 8 and 29, a
  footman or a peasant 8, 29 and 30. Paused enemies lack part 8 and still
  win by 29 and 30. So the structure without an attack lost against all
  three, also as the current target.

### Poison attackers

Part 17 belongs to the rater: a unit whose attack poisons prefers a
target that it has not poisoned yet, also over its current target in
range (part 17 ranks above 33 and 35). So it moves on to a fresh target
when one is offered. Read in `c-SEA-4`, nightcrawler murloc 36720
(ability `ACvs`), vector `c-SEA-4.murloc-targets-189.23-192.31.tsv`:

- footman 42667 has the part at 189.240509 and 189.460052, before
  36720's first hit on it (190.248413), and no longer at 190.462967;
- 189.240509, its own check: 42667 with the part beats the Blood Mage,
  its target until then, who does not have it;
- 191.979813, a camp mate's find: footman 43219 has the part and is out
  of range; 42667, the current target in range, does not. 36720 changes
  to 43219;
- the same footman offered to murlocs 36818 and 36758 in the same event
  does not have the part, and both keep their targets.

## Edge cases

- Part 34 for a candidate that cannot move: Serpent Wards get part 30
  instead.
- A rater that is not a creep stops comparing as soon as a candidate's
  upper parts (5, 8, 9) are below those of the best found so far,
  so nothing below them changes the choice.

## Open questions

1. The unidentified candidate state in part 37.
2. The game-wide setting behind lists D and E, the AI option that
   turns off parts 11, 16, 21, 25 and 26.
3. Part 2 for big creeps: the hero rule has a further condition on
   the candidate's state that was not identified.
4. Whether a human player's units use lists B and C (expected not;
   read only with computer players in `c-SEA-4`).

## Sources

- The ratings of every candidate read in the running game: `c-RZJ-1`
  ticks 1019 (all eight creeps), 1851 (Archmage), 2352 (Ogre Lord).
- The game-wide setting and the creep AI condition read in `c-RXD-1`,
  `c-RZH-1` and `c-RZJ-1`.
- `c-SEA-4` 176.008026: the keys, current targets and search radius of
  the seven Undead members' checks, and the list state of every unit
  (vector `c-SEA-4.member-checks-176.008.tsv`).
- Constants read in the game: life bands 100, 200, 300; damage
  multiplier bands 2.0, 1.5, 1.0, 0.7, 0.6, 0.4, 0.2; near distance range
  + 150.

## Verification

1. `c-RZJ-1` 1019: creeps 13, 14, 15 switch to the elemental (part 34).
2. `c-RZJ-1` 2352: the Ogre Lord switches from footman 2 to footman 5
   (part 26).
3. `c-RXD-1` and `c-RZH-1` stay as they are (no list C parts for their
   raters).
4. `c-SEA-4` 176.008026: ghoul 43414 switches from 35748 to 40672
   (part 16); the other six members keep 35748.
