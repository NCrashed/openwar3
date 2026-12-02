# Measured fits

A fit is code that reproduces what a replay or vector showed without a
rule behind it: a measured delay or offset, a special case for one
situation, or a record order read from one example. Fits are allowed
while they keep the tests honest, but each one is a question we have not
asked yet. When an analyst answer gives the rule, the fit goes, and
often more than one test that leaned on it starts to match by itself.

Fits are marked in the code:

- `PROVISIONAL:` in a comment: the rule is inferred or read from too few
  cases.
- `hub #N` in a comment: the behaviour was taken from a measured note
  rather than a spec.

To list them:

```sh
grep -rn "PROVISIONAL" crates/ow3-sim/src
grep -rn "hub #" crates/ow3-sim/src
```

State as of December 2026: 425 `PROVISIONAL` comments and about 300
`hub #` references in `ow3-sim`, most of them in the mechanics of the
test maps, which match their replays.

## The melee AI game c-SEA-1

These are the fits on the current front, the melee AI game `c-SEA-1`
(three computer players, 180 s). Each row names where the fit lives and
the question that would replace it with a rule. All 1794 turns of the
game match; these fits hold that match up.

### Buildings of the AI

| Fit | Where | Question |
| --- | --- | --- |
| The delay from an accepted building plan to the construction start, per building type: Crypt 250 ticks, Altar of Storms 280, Altar of Elders 298, Ancient of War 304, Moon Well 461, Altar of Darkness 1220, Orc Burrow 787 and 1007 | `movement::ai_build_order` | Is the start a fixed delay from the order or the builder's arrival at its site (the Crypt's 1.25 s fits both)? |
| The building sites, as offsets from the town hall per type | `movement::ai_build_order` | How does the AI choose the site (`SetProduce` and the placement search)? |
| The builder's facing at the start: measured constants for the Altars of Storms and of Elders | `movement::start_buildings` | Does every builder keep the heading of its walk, as the Crypt's and the Altar of Darkness' do? |
| The look-ahead of a path from an AI order passes the buildings' red cells | `follow::decide` (`ai_reassigned`) | Does a building's red part stop the look-ahead of every unit, and why not these? |
| The construction records of the AI's Undead, Orc and Night Elf buildings (`ai_constructing`, `ai_supply_constructing`, `ai_wisp_constructing`, `ai_ancient_constructing`) | `table::construction_rest`, `table::ai_supply_construction_started`, `table::construction_finished` | The records of a construction start and finish per race, as a rule. |

### Workers of the AI

| Fit | Where | Question |
| --- | --- | --- |
| An acolyte is put on its haunted mine's place at its next update, the mine's first worker one update later, a produced one at once | `harvest::tick` (`paid_placements`) | Is it the turn to the mine (11537's heading already pointed at the mine's centre, 11576's was 0.85 off)? The placements at 10.23, 18.15, 36.18 and 43.50 would settle it. |
| The paid acolyte's placement records: fixed delays 0.18, 0.175, 0.085028 and 0.34999 s from the order | `table::ai_paid_placement` | What event the records are tied to. |
| The extra or fewer order records of the AI's harvest calls (`ai_harvest_extra` 7 or 4, `ai_harvest_fewer`) | `table`, `game::register_ai_natives` | The records of `HarvestGold` and `HarvestWood` per worker and target. |
| The cleanups retained across AI passes: `ai_harvest_cleanup`, `retained_harvest_cleanup`, `recycled_guard_cleanup`, `starting_harvest_cleanup`, `fill_ai_build_assignment_cleanup`, `retain_repeated_harvest_arrival` | `table` | Which object owns each of these records, so that its own event frees them. |
| The starting workers' common arrival boundary at their mine (`starting_computer_mine`, `starting_mine_at`) and the placement outside the other starting worker's route (`ai_mine_waiting`) | `harvest` | How the starting workers queue at the mine. |
| The first AI reassignment of a worker still on its game-start harvest stands it a whole update (`ai_restart`) | `movement::ai_reassigned` | Why that first order restarts the worker and later ones do not. |
| The Altar of Elders wisp 11938 waits 5 updates at 0.30 in the game; ours does not | `follow` | Which unit it waits for. |

### The AI's other objects

| Fit | Where | Question |
| --- | --- | --- |
| The records of `RecycleGuardPosition` and the recycled guard's order at 1.0 | `table::guard_position_recycled` | What order 851988 is and which timer gives it. |
| The production plan objects of the town hall (`ai_production`) and the retained records of produced workers (`ai_worker_completion_retained`) | `table` | The records of the AI's production requests, as a rule. |
| The haunted mine's record chain anchored at the first paid placement | `table` (`ai_paid_records`) | The anchors 0.279999763 and 1.089998960 offered by the analyst. |

### Heroes and the captain

| Fit | Where | Question |
| --- | --- | --- |
| A computer player's new hero stands, turned to the captain, and does not search until the AI's re-order | `State::ai_heroes_held`, `movement` | Why its first move to the captain is never searched (a point it cannot walk to?). |
| The turn in place of such a hero snaps to the last part of the angle; the game stops short of it (1.8 for 1.89) | `movement::motion` | The rule of a turn in place that ends short. |
| A hero that learned Searing Arrows takes one more order record (852174) after its captain walk | `table::ai_captain_ordered` | Which order it is (an autocast?) and which abilities give it. |
| The AI's order again at the arrival at the captain: seven records, freed among the re-order's | `table::ai_captain_arrived` | The kinds of the seven, read on the Blademaster only. |

### Workers at the mine

| Fit | Where | Question |
| --- | --- | --- |
| The standby of a worker pushed in the tick of its arrival: three records, then a walk of three, then its walk back | `harvest::standby` | What the first three records are; read on peon 11229 only. |
| The end of the walk after a standby: arrived when the update's turn of 0.6 brings the worker within 0.2 of the mine | `follow::decide` (`Shared::standby`) | The arrival test of a walk that does not touch its target. |
| A unit with a walk started does not count for a re-placement, its path found standing in for "started" | `widgets::placed_again` | Whether a gathering worker without a walk counts; whether the re-placement at a mine exit gives the same. |
| The re-placement is made at a gold delivery only | `harvest::deliver` | SPEC-0029 says a mine exit too; no exit of c-SEA-1 needed it. |

## The melee AI game c-SEA-2

`c-SEA-2` is `c-SEA-1` with a fourth computer player, Human (180 s). All
1800 turns match. The fits below came with its last 600 turns (from turn
1189 on); each was read on one case or one group. The earlier ones of
this game are marked `PROVISIONAL` in the code.

### The captain and its group

| Fit | Where | Question |
| --- | --- | --- |
| The captain's range is 800 plus 25 per member | `table::ai_captain_checks` | What sets a captain's range (read on the Human captain's 825 and 850 only). |
| Only the last member of a group order takes a walk of its own | `table::ai_captain_reorders` | Read on one group of two (the Blood Mage and footman 11951 at 119.0). |
| The captain's group pair is freed 41 ticks after the order for a Human group of one, 5 for a larger group | `table::ai_captain_reorders` | When the captain gives up its group walk. |
| A Human first member takes one record at its arrival at the captain, the others seven; the group's kept object goes with the arrival of a member after the first | `table::ai_captain_arrived` | What decides one or seven (the race, the place in the group, or other). |
| The late record of an arrival is freed at the start of its tick | `table::ai_captain_arrived`, `game.rs` | Which event frees it. |
| Only a member's partial local path suspends the hold rule of a cluster | `movement::update_clusters` | The other member states that start the 66-update countdown (SPEC-0025, open question 2). |

### Workers at the mine

| Fit | Where | Question |
| --- | --- | --- |
| A worker put on another by a push pushes that one aside in turn, one step deep | `harvest::push_aside` | How deep the chain goes, and whether a second pushed unit sees the first one's new cells. |
| A worker pushed off its mine is seen, while it stands out its 0.5 s, by the look-aheads of cycle workers | `follow::others` | Read on 12181 blocking 11329 at 123.805168. |
| A pushed worker's walk back to its mine is a new movement, first among the units of an update | `harvest::pushed_off_walks` | Read on peon 10594 at 121.541412. |
| A walk to a gold mine whose look-ahead meets one of the 8 x 8 cells around the mine's point has reached the mine | `follow::mine_entry_met` | The footprint and the cell kinds the game tests (SPEC-0022). |
| A worker pushed in the tick it reached its mine stands by only if the push takes it out of the mine's reach; else it turns to the mine and waits, its facing set to the mine | `harvest::arrive_at_mine` | Whether the reach is what decides (11229 in c-SEA-1 stood by, 1939 at 166.762253 did not). |

### Order of events in a tick

| Fit | Where | Question |
| --- | --- | --- |
| A wait start due in a tick without an update waits for the update | `harvest::at_update`, `harvest::start_waiting` | Read on peasant 2395 at 131.725113. |
| The critters' moves due before a worker's exit from its mine run first | `harvest::mines_left_before` | Read on nsea 9485 before peasant 10566 at 173.183899. |
