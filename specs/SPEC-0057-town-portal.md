---
id: SPEC-0057
title: Scroll of Town Portal
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (replay c-SEA-4 read in the running game)"]
---

## Behaviour

The item `stwp` has the ability `AItp`. Order 852008, which is the use of the
item in the first slot, whatever the item (another item: "Computer heroes use a
healing salve", SPEC-0027). One case was read in the
running game: `c-SEA-4`, Blademaster 43647, ordered at 268.119232 on Great Hall
42305 at (8768, 8640), arriving at 273.277649. "Read" below marks a rule taken
from the game without a case.

| Field | Value | Meaning |
|---|---|---|
| `Cast1` | 5 | length of the channel, seconds |
| `Area1` | 1100 | units within this distance of the hero go with it |
| `DataA1` | 90 | most units moved, the hero included |
| `DataB1` | 1 | 1: every unit is placed from the goal point; 0: units keep their places relative to the hero |
| `Rng1` | 99999 | so the hero never walks to cast |
| `targs1` | structure, vulnerable, invulnerable | |

### The order

- Target unit: a finished town hall (any building of the town hall class) of the
  player or an ally. Another unit, or a hall under construction, is refused
  (read).
- Target point: the nearest such hall to the point is the goal (read).
- At the order the hero's walk ends at once: its place is moved on to the time of
  the order and its velocity is 0.
- It turns to the hall at its turn rate, 0.6 per update for the Blademaster,
  from the next update on. The channel starts at the first update at which the
  heading is within the usual tolerance of the direction (SPEC-0018). In the case
  the direction is 0.5572: five updates turn the hero by 0.6 each up to 0.522520,
  and the sixth (268.278412) starts the channel. The heading is not corrected any
  more.

### The channel

- Length `Cast1`: 268.278412 .. 273.277649.
- While it lasts the hero is invulnerable, and it is held: it neither moves nor
  turns.
- Its order stays 852008. An order of the AI captain in this time is put behind
  it as the one waiting order; a newer one replaces it. In the case 851974
  (268.119232 and again 268.248566), then 851988 and 851986 on the captain unit,
  both at 269.000000.
- The item stays until the end. It is used up at the arrival, by its one charge,
  and goes away with its ability.
- At the end the target is tested again. When the hall is gone, another hall is
  looked for; without one the spell is cancelled (read).
- Two effects are made at the start; they live 10.0 s.

### Who is moved

Read, with only the hero in range in the case. A unit within `Area1` of the hero
is moved when it

- has the same owner as the hero (units of allies stay);
- is no building, can move, and is not invulnerable;
- is not in a portal of its own;
- is not gathering, building or in a mine at that moment.

They are ordered by: the hero's own unit type first, then heroes, then the
higher level, then the nearer to the hero, then the unit number. The first
`DataA1` - 1 go with the hero.

### The arrival

At the end of the channel, all in that event:

1. The hero is placed first, then the others in their order.
2. With `DataB1` = 1 each unit takes the first free place of a search in rings
   round the hall's centre cell, for its own size: ring `n` is the border of the
   square of cells centre +- `n`, bottom side first, going counter-clockwise from
   (left + 1, bottom), as for a unit placed at a point (SPEC-0041). The unit
   stands at the centre of the cell. In the case the centre cell is (658, 654)
   and the hero needs 3 x 3 cells; the hall closes columns 652 .. 663, rows
   648 .. 659. The first free cell is (665, 647), the last of the bottom side of
   ring 7: (9008, 8432).
3. The heading does not change (0.522520).
4. The hero can be hit again and is let go; the order 852008 ends and the item
   is used up.
5. The waiting order starts at once. In the case it is 851986 on the captain
   unit: the hero is within reach of it, so it only turns, 0.6 per update from
   273.287598 on, to 5.144795 at 273.347290, and stands.

In step 4 the hero announces itself to the units within 1100 of its new place
(SPEC-0019, "A unit that can be attacked again"), before its waiting order starts.
Of the six enemies near it, all attacking Orc Burrow 41919, ghoul 42894 takes the
hero in that event, three keep the burrow and two are too far away (vector
`c-SEA-4.arrival43647-told-273.277649.tsv`).

The end of order 852008 starts an acquisition check of the hero in 0.01 s, but the
waiting order, a plain move to the captain unit, starts in the same event and
cancels it. The hero takes no target until the captain's next order (274.0).

### Random numbers and sight

Neither the order, the channel start nor the arrival draws from the script
generator. No sight given to the player was found: the hero sees from its new
place after the arrival.

## Edge cases

- Mass Teleport (`AHmt`) uses the same steps with its own data (range 700, 24
  units, length in `DataB`, 3 s) (read).

## Open questions

1. What besides the end of the channel stops it: a stop order, a stun, the
   hero's removal. The hero cannot be hit during it.
2. Moving other units with the hero, and their orders after it: no case seen.
3. When the game counts the charge down within the arrival event.

## Sources

`c-SEA-4` read in the running game; `Units\AbilityData.slk`.

## Verification

- `game-data/1.27b/replays/c-SEA-4.town-portal-43647-268.05-273.60.tsv`: the
  hero's place, velocity, heading and order.
- `game-data/1.27b/replays/c-SEA-4.town-portal-43647-records.tsv`: records taken
  and freed, with their kinds.
- `game-data/1.27b/replays/c-SEA-4.arrival43647-told-273.277649.tsv`: the enemies
  near the arrival, their distances and choices.
- When the AI uses it: SPEC-0027, "An enemy at the base".
