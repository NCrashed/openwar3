//! The enemy the AI of a computer player keeps at its base and the captains
//! it sends there (SPEC-0027, "An enemy at the base: which captain goes").

use super::movement;
use super::{State, table};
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
const HOME_RANGE: f32 = 500.0;
/// The range of a call for help, before the collision size of the reached unit.
const CALL_RANGE: f32 = 900.0;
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
fn agent_place(state: &State, key: i32) -> Option<[u32; 2]> {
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
/// PROVISIONAL: a captain without members alone, no group order is made; the
/// count that waits for a member's cooldown is not built.
pub(super) fn defense_timers(state: &mut State) {
    for base in state.bases.values_mut() {
        if base.target.is_none() {
            base.target = base.kept;
            base.runs = 0;
        } else {
            base.runs += 1;
            if base.runs >= DROP_RUNS {
                base.target = None;
            }
        }
    }
}

/// Unit `dead` died: it is kept no longer.
pub(super) fn enemy_died(state: &mut State, dead: u32) {
    for base in state.bases.values_mut() {
        if base.kept == Some(dead) {
            base.kept = None;
        }
        if base.target == Some(dead) {
            base.target = None;
        }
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
                let size = state.data.units.get(&u.type_id).map_or(0.0, |t| real(t.collision));
                u.alive && u.owner == owner && distance([u.x, u.y], at) <= CALL_RANGE + size
            })
        })
        .collect();
    let reached = movement::call_order(state, reached);
    reported(state, owner, enemy, &reached);
}

/// A call for help of a unit of the computer player `owner` against `enemy`
/// reached the units `reached`: the first building or worker among them reports
/// it to the AI. Of the reports of one period the first alone counts; an enemy
/// nearer to the defense captain than the kept one is kept, and the captains are
/// sent to its place.
/// PROVISIONAL: with one kept the nearer takes its place unless a hero is kept
/// and it is none; the attack captain's target set by an alliance and the reports
/// to allies are not built.
pub(super) fn reported(state: &mut State, owner: i32, enemy: u32, reached: &[u32]) {
    let Some(&first) = reached.iter().find(|&&h| {
        state.unit(Some(h)).is_some_and(|u| {
            u.owner == owner
                && state
                    .data
                    .units
                    .get(&u.type_id)
                    .is_some_and(|t| t.building || t.worker)
        })
    }) else {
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
    let hero = |h: u32| {
        state
            .unit(Some(h))
            .is_some_and(|u| crate::data::is_hero(u.type_id))
    };
    let taken = match kept.and_then(|k| place(state, k).map(|p| (k, p))) {
        Some((_, p)) if distance(at, captain) >= distance(p, captain) => return,
        Some((k, p)) if hero(k) && !hero(enemy) => (k, p),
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
    }
    if attacks {
        super::attack_group_ordered(state, owner + table::ATTACK_CAPTAIN, taken.1, None);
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
