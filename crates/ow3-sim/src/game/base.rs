//! The enemy the AI of a computer player keeps at its base and the captains
//! it sends there (SPEC-0027, "An enemy at the base: which captain goes").

use super::movement;
use super::{State, follow, table};
use ow3_math::{add, mul, sub};
use std::collections::BTreeMap;

/// The range round the enemy in which the strength is summed and the strength
/// above which the attack captain goes too.
const STRENGTH_RANGE: f32 = 1200.0;
const SERIOUS: i32 = 8;
/// A building with less than this part of its life is serious by itself.
const LIFE_PART: f32 = 0.6;
/// The attack captain goes with this many members, or this near its home.
const ATTACK_MEMBERS: usize = 3;
const HOME_RANGE: f32 = 710.633_5;
/// The speed of an agent without members: 0.49 cells per update.
const FREE_SPEED: f32 = 522.6667;
/// The range of a call for help, before the collision size of the reached unit.
const CALL_RANGE: f32 = 900.0;
/// The Siege attack type.
const SIEGE: i32 = 3;
/// The iterations of the path search that compares two enemies.
const PATH_LIMIT: u32 = 5000;
/// The runs of the defense captain's timer after which it drops its target.
const DROP_RUNS: u32 = 3;

/// What the AI of one player knows of its base.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Base {
    /// The enemy it keeps.
    kept: Option<u32>,
    /// A report came since the last pass.
    reported: bool,
    /// The target the defense captain took from it and the runs of its timer
    /// since the last report.
    target: Option<u32>,
    runs: u32,
}

pub(super) type Bases = BTreeMap<i32, Base>;

fn real(bits: u32) -> f32 {
    f32::from_bits(bits)
}

fn distance(a: [u32; 2], b: [u32; 2]) -> f32 {
    let (dx, dy) = (sub(a[0], b[0]), sub(a[1], b[1]));
    real(add(mul(dx, dx), mul(dy, dy))).sqrt()
}

fn place(state: &State, h: u32) -> Option<[u32; 2]> {
    state.unit(Some(h)).map(|u| [u.x, u.y])
}

/// The place of the agent of captain `key` now.
pub(super) fn agent_place(state: &State, key: i32) -> Option<[u32; 2]> {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    state
        .captain_agents
        .get(&key)
        .map(|a| movement::absolute(a.place_at(state.move_clock), min))
}

/// Whether the AI of `player` keeps an enemy at its base.
pub(super) fn keeps_enemy(state: &State, player: i32) -> bool {
    state.bases.get(&player).is_some_and(|b| b.kept.is_some())
}

/// The enemy the AI of `player` keeps.
pub(super) fn kept_by(state: &State, player: i32) -> Option<u32> {
    state.bases.get(&player)?.kept
}

/// Where attack captain `key` goes on to at its home when its target `dead` is gone and
/// there is no next one: to the enemy the AI keeps, the unit of `AttackMoveKill` or the
/// home (SPEC-0027, "The target is gone while the captain is at its home"; c-SEA-4: the
/// Orc captain, 160.7 from its home, to troll 35672 at 295.622498). None away from home.
/// PROVISIONAL: a defense captain whose members attack goes home as before; away from
/// home the tests that keep a captain there are not built.
pub(super) fn goal_at_home(state: &State, key: i32, dead: u32) -> Option<[u32; 2]> {
    let player = key.checked_sub(table::ATTACK_CAPTAIN).filter(|&p| p >= 0)?;
    let home = table::captain_home(state, key)?;
    if distance(agent_place(state, key)?, home) > HOME_RANGE {
        return None;
    }
    let named = state.ai_attack_targets.get(&key).copied().flatten();
    [kept_by(state, player), named]
        .into_iter()
        .flatten()
        .filter(|&t| t != dead && state.unit(Some(t)).is_some_and(|u| u.alive))
        .find_map(|t| movement::position_at_order(state, t))
        .or(Some(home))
}

/// The target the defense captain of `player` took from what the AI knows.
pub(super) fn target_of(state: &State, player: i32) -> Option<u32> {
    state.bases.get(&player)?.target
}

/// The defense captain of `player` took another target by its own checks.
pub(super) fn target_changed(state: &mut State, player: i32) {
    if let Some(base) = state.bases.get_mut(&player) {
        base.target = None;
    }
}

/// The AI's own pass at each even whole second, before the captains' timers: it
/// allows one more report and forgets the kept enemy unless the defense
/// captain has a target (c-SEA-4: Orc at 249.999161, Human at 247.998322).
pub(super) fn passed(state: &mut State, second: f32) {
    if second % 2.0 != 0.0 {
        return;
    }
    let targets = &state.table.attack_targets;
    for (player, base) in &mut state.bases {
        base.reported = false;
        if base.target.is_none() && !targets.contains_key(player) {
            base.kept = None;
        }
    }
}

/// The defense captains' own 1.0 s timers: one without a target takes the kept
/// enemy, one with it drops it after three runs without a report (c-SEA-4: Orc,
/// ghoul 42830 from 242.998718 to 248.996246).
/// PROVISIONAL: the count that waits for a member's cooldown is not built.
pub(super) fn defense_timers(state: &mut State) {
    let mut dropped = Vec::new();
    for (&player, base) in &mut state.bases {
        if base.target.is_none() {
            base.target = base.kept;
            base.runs = 0;
        } else {
            base.runs += 1;
            if base.runs >= DROP_RUNS {
                base.target = None;
                dropped.push(player);
            }
        }
    }
    for player in dropped {
        target_gone(state, player);
    }
}

/// The defense captain of `player` lost its target: within 500 of its home it
/// gets a group order to the enemy the AI keeps, or to the home (SPEC-0027, "The
/// target is gone while the captain is at its home").
/// PROVISIONAL: the unit of `AttackMoveKill` is not asked.
fn target_gone(state: &mut State, player: i32) {
    if home_tried(state, player) {
        return;
    }
    let kept = state.bases.get(&player).and_then(|b| b.kept);
    let Some(goal) = kept
        .and_then(|k| place(state, k))
        .or_else(|| state.ai_captains.get(&player).copied())
    else {
        return;
    };
    if alone(state, player) {
        walk(state, player, goal);
    } else {
        super::attack_group_ordered(state, player, goal, None);
    }
}

fn alone(state: &State, player: i32) -> bool {
    state
        .table
        .captain_members
        .get(&player)
        .is_none_or(Vec::is_empty)
}

/// The defense captain of `player` tries to go home: farther than 500 and
/// without members its agent is put there and gets a walk that only turns it
/// (c-SEA-4: Orc 103721 .. 103724 at 252.558838). Whether it was put there.
/// PROVISIONAL: a captain with members stays where it is.
fn home_tried(state: &mut State, player: i32) -> bool {
    let (Some(&home), Some(at)) = (state.ai_captains.get(&player), agent_place(state, player))
    else {
        return false;
    };
    if distance(at, home) <= HOME_RANGE || !alone(state, player) {
        return false;
    }
    walk(state, player, home);
    follow::agent_put_home(state, player, home);
    true
}

/// The agent of the defense captain of `player`, without members, walks to
/// `goal`: its walk, the helper freed at once, and the group, freed at the next
/// update. The walk it had goes at its next update.
fn walk(state: &mut State, player: i32, goal: [u32; 2]) {
    let Some(from) = agent_place(state, player) else {
        return;
    };
    follow::agent_order(state, player, player, from, goal, FREE_SPEED.to_bits());
    let tick = state.table.now;
    let old = table::captain_agent_walk(state, player);
    let pair = state.table.attack_pairs.remove(&player).unwrap_or_default();
    for w in [old, pair] {
        if !w.is_empty() {
            state.table.agent_walks_gone.push((player, w));
        }
    }
    let group = state.table.take(tick, "captain: movement group");
    let next = movement::next_update_tick(state);
    state.table.late_frees.push((next, group));
}

/// The agent of the defense captain of `player` arrived: its walk goes at the
/// next update, and it tries to go home. Whether it was put there.
pub(super) fn agent_arrived(state: &mut State, player: i32) -> bool {
    let next = movement::next_update_tick(state);
    let walk = state.table.agent_walks.remove(&player);
    let pair = state.table.attack_pairs.remove(&player);
    let gone: Vec<u32> = walk.into_iter().chain(pair).flatten().collect();
    let put = home_tried(state, player);
    table::captain_retreats_end(state, Some(player), None);
    // Among the walks freed there, the newest first.
    state.table.cluster_walks.extend(gone.iter().copied());
    for e in gone.into_iter().rev() {
        state.table.late_frees.push((next, e));
    }
    put
}

/// The defense captains with a target taken from what their AI knows.
pub(super) fn with_target(state: &State) -> Vec<i32> {
    let held = state.bases.iter().filter(|(_, b)| b.target.is_some());
    held.map(|(&player, _)| player).collect()
}

/// Whether a defense captain has unit `h` as the target it took from what its AI
/// knows.
pub(super) fn is_target(state: &State, h: u32) -> bool {
    state.bases.values().any(|b| b.target == Some(h))
}

/// The AI of `player` and its defense captain forget the dead unit `dead`.
pub(super) fn target_forgotten(state: &mut State, player: i32, dead: u32) {
    if let Some(base) = state.bases.get_mut(&player) {
        if base.kept == Some(dead) {
            base.kept = None;
        }
        if base.target == Some(dead) {
            base.target = None;
        }
    }
}

/// Unit `dead` died: it is kept no longer.
pub(super) fn enemy_died(state: &mut State, dead: u32) {
    let mut lost = Vec::new();
    for (&player, base) in &mut state.bases {
        if base.kept == Some(dead) {
            base.kept = None;
        }
        if base.target == Some(dead) {
            base.target = None;
            lost.push(player);
        }
    }
    for player in lost {
        table::defense_members_stopped(state, player, dead);
        target_gone(state, player);
    }
}

/// The alarm of `building` calls for help against `enemy`: the units of its
/// player it reaches report it.
pub(super) fn alarmed(state: &mut State, building: u32, enemy: u32) {
    let Some((owner, at)) = state.unit(Some(building)).map(|u| (u.owner, [u.x, u.y])) else {
        return;
    };
    let reached: Vec<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&h| {
            state.unit(Some(h)).is_some_and(|u| {
                let size = state
                    .data
                    .units
                    .get(&u.type_id)
                    .map_or(0.0, |t| real(t.collision));
                u.alive && u.owner == owner && distance([u.x, u.y], at) <= CALL_RANGE + size
            })
        })
        .collect();
    let reached = movement::call_order(state, reached);
    reported(state, owner, enemy, &reached);
}

/// Whether unit `h` reached by a call for help of `owner`'s tells its AI: a building or a
/// worker does.
pub(super) fn reports(state: &State, owner: i32, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        u.owner == owner
            && state
                .data
                .units
                .get(&u.type_id)
                .is_some_and(|t| t.building || t.worker)
    })
}

/// A call for help of a unit of the computer player `owner` against `enemy`
/// reached the units `reached`: the first building or worker among them reports
/// it to the AI. Of the reports of one period the first alone counts; an enemy
/// nearer to the defense captain than the kept one is kept, and the captains are
/// sent to its place.
/// PROVISIONAL: the attack captain's target set by an alliance and the reports
/// to allies are not built.
pub(super) fn reported(state: &mut State, owner: i32, enemy: u32, reached: &[u32]) {
    let Some(&first) = reached.iter().find(|&&h| reports(state, owner, h)) else {
        return;
    };
    let base = state.bases.entry(owner).or_default();
    base.runs = 0;
    let kept = base.kept;
    if std::mem::replace(&mut base.reported, true) {
        return;
    }
    let (Some(at), Some(captain)) = (place(state, enemy), agent_place(state, owner)) else {
        return;
    };
    let taken = match kept.and_then(|k| place(state, k).map(|p| (k, p))) {
        Some((_, p)) if distance(at, captain) >= distance(p, captain) => return,
        Some((k, p)) if !better(state, captain, (k, p), (enemy, at)) => (k, p),
        _ => (enemy, at),
    };
    if let Some(base) = state.bases.get_mut(&owner) {
        base.kept = Some(taken.0);
    }
    let attacks = serious(state, owner, first, at) && attack_captain_goes(state, owner);
    if state
        .table
        .captain_members
        .get(&owner)
        .is_some_and(|m| !m.is_empty())
    {
        super::attack_group_ordered(state, owner, taken.1, None);
        // Its captain's target is offered after the order, whoever was reported.
        let members = state
            .table
            .captain_members
            .get(&owner)
            .cloned()
            .unwrap_or_default();
        if let Some(target) = table::captain_target(state, owner)
            && let Some(point) = place(state, target)
        {
            table::formation_offered(state, owner, target, point, members);
        }
    }
    if attacks {
        let key = owner + table::ATTACK_CAPTAIN;
        // Its hero may go there by its Town Portal scroll: the captain is moved
        // first, the hero gets its order after the group (c-SEA-4: 268.119232).
        let portal = super::portal::tried(state, key, taken.1);
        if portal.is_some() {
            super::portal::captain_moved(state, key, taken.1);
        }
        super::attack_group_ordered(state, key, taken.1, None);
        if let Some(portal) = portal {
            super::portal::ordered(state, portal);
        }
    }
}

/// Whether the AI whose defense captain's agent stands at `captain` keeps enemy `new`
/// for the farther `kept`: the higher rank, else the shorter path (c-SEA-4: ghoul
/// 42460, 31, for 42894, 41, at 284.116791).
fn better(state: &State, captain: [u32; 2], kept: (u32, [u32; 2]), new: (u32, [u32; 2])) -> bool {
    let rank = |h: u32| {
        state.unit(Some(h)).map_or(0, |u| {
            if crate::data::is_hero(u.type_id) && u.illusion.is_none() {
                2
            } else {
                let siege = |t: &crate::data::UnitType| {
                    [&t.weapon, &t.weapon2]
                        .into_iter()
                        .flatten()
                        .any(|w| w.attack_type == SIEGE)
                };
                u32::from(state.data.units.get(&u.type_id).is_some_and(siege))
            }
        })
    };
    let (old, now) = (rank(kept.0), rank(new.0));
    if old != now {
        return now > old;
    }
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let cells = |p: [u32; 2]| follow::to_cells(movement::relative(p, min));
    let cost = |to: [u32; 2]| {
        let grid = state.grid.as_ref()?;
        crate::path::high_level_path_cost(grid, cells(captain), cells(to), 0, PATH_LIMIT)
            .map(|(_, c)| c)
    };
    match (cost(kept.1), cost(new.1)) {
        (Some(old), Some(now)) => now < old,
        (None, Some(_)) => true,
        (_, None) => false,
    }
}

/// Whether an attack reported by unit `first` of `owner`, its enemy at `at`,
/// calls for the attack captain too.
fn serious(state: &State, owner: i32, first: u32, at: [u32; 2]) -> bool {
    let Some(u) = state.unit(Some(first)) else {
        return false;
    };
    if !state.data.units.get(&u.type_id).is_some_and(|t| t.building) {
        return false;
    }
    if real(u.life.value()) < LIFE_PART * real(u.life.max) {
        return true;
    }
    let strength: i32 = state
        .units
        .iter()
        .filter_map(|&h| state.unit(Some(h)))
        .filter(|e| {
            e.alive
                && !e.hidden
                && movement::enemies(state, owner, e.owner)
                && distance([e.x, e.y], at) <= STRENGTH_RANGE
        })
        .map(|e| {
            let Some(t) = state.data.units.get(&e.type_id) else {
                return 0;
            };
            if t.building {
                0
            } else if crate::data::is_hero(e.type_id) {
                (e.level as i32 + 1) / 2 + 4
            } else {
                t.level
            }
        })
        .sum();
    strength > SERIOUS
}

/// Whether the attack captain of `owner` may be sent: with members enough, or
/// near its home.
fn attack_captain_goes(state: &State, owner: i32) -> bool {
    let key = owner + table::ATTACK_CAPTAIN;
    let Some(place) = agent_place(state, key) else {
        return false;
    };
    let members = state.table.captain_members.get(&key).map_or(0, Vec::len);
    members >= ATTACK_MEMBERS
        || state
            .ai_captains
            .get(&key)
            .is_some_and(|&home| distance(place, home) <= HOME_RANGE)
}
