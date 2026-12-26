---
id: SPEC-0054
title: Graveyard corpses
status: draft
reference_version: 1.27b
analysts: ["analyst workspace (replay c-SEA-4 read in the running game, test maps GYD1..GYD3)"]
---

## Behaviour

The Graveyard (`ugrv`) has the ability `Agyd`, which makes ghoul corpses
around it. Data of `AbilityData.slk`:

| field | value | meaning |
| --- | --- | --- |
| `Cool` | 15 | time between two corpses, seconds |
| `DataA` | 5 | most corpses held, and the number of places |
| `DataB` | 200 | radius of the circle of gravestones (display) |
| `DataC` | 250 | radius of the circle of corpses |
| `UnitID` | `ugho` | unit type of the corpse |

### When

- One timer of `Cool` seconds runs at a time. It starts when the
  construction ends, so the first corpse comes 15.0 s after the end. In
  `c-SEA-4` Graveyard 42187, started at 140.032837, is finished at
  220.032837 (`bldtm` 80) and makes its first corpse at 235.035278.
- A Graveyard created complete (`CreateUnit`) makes its first corpse at
  once, before the first tick of the game after it, then one every 15 s.
- Each expiry makes one corpse. If the Graveyard then holds fewer than
  `DataA`, the timer starts again; if it holds `DataA`, the timer stops.
- When a corpse is lost, its place is free at once.
  - If the timer is running, it goes on unchanged.
  - If it was stopped (the Graveyard was full), a full 15 s starts at
    that moment. `c-SEA-4`: full at 295.035522, a corpse taken at
    303.464875, the next one made at 318.467815.
- A damaged or a paused Graveyard makes corpses as usual (GYD1). Its
  player's units play no part.

### What

- A unit of type `UnitID`, owned by `Player(15)` (neutral passive),
  whoever owns the Graveyard. It is dead from the start (life 0).
- No death event and no decay event run when it is made. The event of
  entering a region runs, with the corpse as the unit.
- It uses no food of either player and is not in `GetPlayerUnitCount`
  nor in the Graveyard owner's typed count. `GroupEnumUnitsOfPlayer` of
  `Player(15)` and `GroupEnumUnitsInRect` do find it.
- It does not decay while the Graveyard holds it: corpses made at 0 were
  still there at 220 s.

### Where

- The places are numbered 0 .. `DataA` - 1. The corpse takes the free
  place with the lowest number. With the Graveyard's centre (cx, cy):

      angle = 2 * pi * i / DataA
      x = cx + DataC * sin(angle)
      y = cy + DataC * cos(angle)

  So place 0 is north of the centre and the numbers go clockwise. The
  Graveyard's own facing plays no part.
- If the place is blocked, the corpse goes to a free point near it, as
  a created unit does (GYD1: place 1 beside a farm, (272, 2992) instead
  of (237.76, 2957.25); GYD3: beside standing skeletons).
- The facing is 0.
- No draw chooses the place or the facing.

`c-SEA-4`, centre (8064, 4096):

| time | unit | place | x | y |
| --- | --- | --- | --- | --- |
| 235.035278 | 35721 | 0 | 8064.000 | 4345.998 |
| 250.034088 | 3860 | 1 | 8301.764 | 4173.254 |
| 265.035126 | 38212 | 2 | 8210.945 | 3893.745 |
| 280.032837 | 38568 | 3 | 7917.053 | 3893.745 |
| 295.035522 | 37902 | 4 | 7826.234 | 4173.254 |
| 318.467815 | 39113 | 0 | 8064.000 | 4345.998 |

### Random numbers

- Game generator 2 (SPEC-0007) is drawn once, as for every unit made
  with a weapon: after the record of the attack ability (offset 14
  below), before the next one.
- One more draw, between offsets 12 and 13, is of a generator that is
  not one of the game's 45 and belongs to the display (a guess from
  what draws it).
- The script generator is not drawn.

### Internal objects (SPEC-0024)

Every corpse takes 27 records, all of them the corpse's own. The six
corpses of `c-SEA-4` agree in number, order and frees. The table is in
`c-SEA-4.graveyard42187-corpse-records.tsv`. In short:

- offset 0 the unit, 1 its position, 2 and 3 its region, 4 .. 8 movement
  values, 9 a position helper, 10 the blight regeneration, 11 and 12 a
  change of the regeneration, 13 move, 14 attack, 15 Cannibalize, 16 a
  helper, 17 lumber harvest, 18 inventory, 19 and 20 events of the
  creation, 21 the Graveyard's hold on the corpse, 22 .. 26 events of
  becoming a corpse.
- Ten are freed 0.0001 s later, in this order of offsets: 20, 19, 22,
  26, 25, 24, 11, 16, 12, 23.
- The other 17 stay. Offset 21 is freed 0.0001 s after the corpse is
  taken into use. The other 16 stay longer; their end was not read.

The Graveyard's timer takes no record.

### Losing a corpse

- **Use.** Cannibalize (SPEC-0051), Raise Dead and Carrion Beetles
  (SPEC-0041) find these corpses like others, as an automatic cast and
  by an order on the corpse. The place is free from the moment the
  corpse is taken into use: for Cannibalize when the ghoul begins to
  eat, for the other two at the effect. The decay event runs then. The
  corpse itself disappears at the effect of Raise Dead and of the
  beetles, and at the end of the meal for Cannibalize.
- **Death or removal of the Graveyard.** Its corpses are let go at once:
  the decay event runs for each, before the Graveyard's death event, and
  they are gone 90 s later (`DecayTime` 2 + `BoneDecayTime` 88 of
  `MiscData.txt`).
- `RemoveUnit` of a corpse frees its place at once.

## Edge cases

- A place freed while the timer runs is filled at the next expiry if it
  has the lowest free number: GYD1, places 0 .. 2 used, place 0 freed at
  39 s, the corpse of 45 s goes to place 0.

## Open questions

1. When the 16 lasting records are freed after the corpse is used.
2. Which corpse is taken when several are in reach.

## Sources

- `Units\AbilityData.slk`, `Units\UnitBalance.slk`, `Units\MiscData.txt`
  of 1.27b.
- Replay `c-SEA-4`, 220 .. 335 s, read in the running game under Wine,
  2026-12-26: `c-SEA-4.graveyard42187-corpses-220-335.tsv`.
- Test maps GYD1 (five Graveyards, 220 s), GYD2 and GYD3 (uses of the
  corpses), 2026-12-26: `c-GYD.graveyard-events.tsv`.

## Verification

1. A Graveyard created by script at (0, 0) makes corpses at 0, 15, 30,
   45 and 60 s at (0, 250), (237.76, 77.25), (146.95, -202.25),
   (-146.95, -202.25) and (-237.76, 77.25), then none.
2. Remove one corpse of a full Graveyard: the next comes 15 s later in
   the same place.
3. Kill a Graveyard with three corpses: three decay events at once, the
   corpses are gone 90 s later.
