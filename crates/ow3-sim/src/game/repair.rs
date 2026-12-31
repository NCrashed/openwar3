//! Repair, and the workers of a computer player that start it by themselves
//! (SPEC-0056).
//!
//! PROVISIONAL: the pass of the computer player's own repairer (rule 2) knows no
//! unit but a building as a target, nor a worker with Restore or Renew; not built
//! is the automatic use for a user's worker (off until switched on) and
//! for Restore and Renew, nor mechanical units and allied buildings as targets.

use std::collections::{BTreeMap, BTreeSet};

use ow3_math::{add, div, mul, sub};

use super::{Object, State, movement};

/// The time from the loss of the last order to the check.
const FIRST: u32 = 0.02f32.to_bits();
/// The time to the next check when nothing was found.
const AGAIN: u32 = 3.0f32.to_bits();
/// The period of the repair pass of a computer player.
const PASS: u32 = 2.0f32.to_bits();
/// The life a unit misses at least before the pass takes it.
const PASS_MISSING: f32 = 10.0;
/// The least search range of a computer player's worker.
const LEAST_RANGE: f32 = 600.0;

/// The checks and the repairs under way.
#[derive(Clone, Debug, Default)]
pub(super) struct Repairs {
    /// The workers known to have no order.
    idle: BTreeSet<u32>,
    /// The checks in the order in which their timers started: queue time, worker.
    checks: Vec<(u32, u32)>,
    /// The workers at work on a finished building.
    works: BTreeMap<u32, Work>,
    /// The computer players' repairers, and how many repair passes ran.
    repairers: BTreeMap<i32, u32>,
    passes: u32,
}

impl Repairs {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        self.checks
            .iter_mut()
            .for_each(|c| super::wrap::back(&mut c.0, by));
        for w in self.works.values_mut() {
            for t in [&mut w.gold, &mut w.lumber].into_iter().flatten() {
                super::wrap::back(&mut t.0, by);
            }
        }
        // The passes come at the even seconds of the queue.
        let gone = real(by) / real(PASS);
        self.passes = self.passes.saturating_sub(gone as u32);
    }
}

impl Repairs {
    /// Whether worker `h` is at work on a finished building.
    pub(super) fn at_work(&self, h: u32) -> bool {
        self.works.contains_key(&h)
    }
}

/// One worker's repair.
#[derive(Clone, Copy, Debug)]
struct Work {
    building: u32,
    /// The life a second that it adds.
    rate: u32,
    /// The queue times of its next unit of gold and of lumber, with the time
    /// between two.
    gold: Option<(u32, u32)>,
    lumber: Option<(u32, u32)>,
}

fn real(bits: u32) -> f32 {
    f32::from_bits(bits)
}

/// The Repair ability (`Arep`, `Ahrp`) of a living worker of a computer player.
fn ability_of(state: &State, h: u32) -> Option<i32> {
    let u = state.unit(Some(h)).filter(|u| u.alive)?;
    state
        .setup
        .slots
        .get(u.owner as usize)
        .filter(|s| s.controller == super::players::CONTROL_COMPUTER)?;
    let codes = [b"Arep", b"Ahrp"].map(|c| i32::from_be_bytes(*c));
    state
        .data
        .units
        .get(&u.type_id)?
        .abilities
        .iter()
        .copied()
        .find(|a| {
            state
                .data
                .abilities
                .get(a)
                .is_some_and(|d| codes.contains(&d.code))
        })
}

/// Whether worker `h` has no order.
fn has_no_order(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        !u.hidden
            && u.movement.is_none_or(|m| !m.ordered())
            && u.attack.is_none()
            && u.casting.is_none()
            && !super::harvest::paid_working(state, h)
            && !state.units.iter().any(|&b| {
                state
                    .unit(Some(b))
                    .and_then(|b| b.construction.as_ref())
                    .is_some_and(|c| c.builder == h && !c.alone)
            })
    })
}

/// Worker `h` may have lost its last order at queue time `at`: its check comes
/// 0.02 s later (SPEC-0056, "Rule 1"; c-SEA-4: peons 41863 and 42019 at
/// 258.677887, ordered at 258.697784). A new order stops the timer.
pub(super) fn watch(state: &mut State, h: u32, at: u32) {
    if ability_of(state, h).is_none() {
        return;
    }
    if !has_no_order(state, h) {
        if state.repairs.idle.remove(&h) {
            state.repairs.checks.retain(|c| c.1 != h);
        }
    } else if state.repairs.idle.insert(h) {
        state.repairs.checks.push((add(at, FIRST), h));
    }
}

/// `watch` for all the units, at the end of the tick.
pub(super) fn watch_all(state: &mut State) {
    let at = add(state.move_clock, crate::timers::TICK);
    for h in state.units.clone() {
        watch(state, h, at);
    }
}

/// The checks due before `before` (all of this tick without it), in the order of
/// their times.
pub(super) fn checks_due(state: &mut State, before: Option<u32>) {
    let end = add(state.move_clock, crate::timers::TICK);
    let is_due = |q: u32| real(q) <= real(end) && before.is_none_or(|b| real(q) < real(b));
    let (mut due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.repairs.checks)
        .into_iter()
        .partition(|&(q, _)| is_due(q));
    state.repairs.checks = later;
    due.sort_by(|a, b| real(a.0).total_cmp(&real(b.0)));
    for (q, h) in due {
        let Some(ability) = ability_of(state, h) else {
            state.repairs.idle.remove(&h);
            continue;
        };
        if !has_no_order(state, h) {
            state.repairs.idle.remove(&h);
            continue;
        }
        match target_for(state, h, ability) {
            Some(building) => {
                state.table_at(q);
                movement::repair_order(state, h, building);
                state.table.now = state.ticks;
                state.repairs.idle.remove(&h);
            }
            None => state.repairs.checks.push((add(q, AGAIN), h)),
        }
    }
}

/// The repair passes of the computer players due before `before` (all of this tick
/// without it), at every even second of the timer queue (SPEC-0056, "Rule 2";
/// c-SEA-4: peon 42556, waiting at its mine, sent to burrow 41919 at 263.995483).
pub(super) fn passes_due(state: &mut State, before: Option<u32>) {
    let end = add(state.move_clock, crate::timers::TICK);
    loop {
        let q = mul((state.repairs.passes as f32 + 1.0).to_bits(), PASS);
        if real(q) > real(end) || before.is_some_and(|b| real(q) >= real(b)) {
            return;
        }
        state.repairs.passes += 1;
        let players: Vec<i32> = state
            .setup
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.controller == super::players::CONTROL_COMPUTER)
            .map(|(p, _)| p as i32)
            .collect();
        for player in players {
            pass(state, player, q);
        }
    }
}

/// The repair pass of computer player `player` at queue time `q`.
/// The kept repairer stays while it has no order or gathers. One in a burrow is
/// forgotten and the pass ends (c-SEA-4: 42556 at 271.999237). A new one is looked
/// for newest first (43345 at 273.998932, back with its lumber).
/// PROVISIONAL: what it does when the player cannot pay, and with a repairer in
/// its mine, is not read; neither gets an order here.
fn pass(state: &mut State, player: i32, q: u32) {
    let kept = state.repairs.repairers.get(&player).copied();
    if kept.is_some_and(|h| movement::repaired_by(state, h).is_some()) {
        return;
    }
    let own = |h: u32| {
        ability_of(state, h).is_some() && state.unit(Some(h)).is_some_and(|u| u.owner == player)
    };
    let gathers = |h: u32| super::harvest::gathers(state, h) || super::harvest::returning(state, h);
    let hidden = |h: u32| state.unit(Some(h)).is_some_and(|u| u.hidden);
    if kept.is_some_and(|h| own(h) && super::burrow::holds(state, h)) {
        state.repairs.repairers.remove(&player);
        return;
    }
    let repairer = kept
        .filter(|&h| own(h) && (has_no_order(state, h) || gathers(h)))
        .or_else(|| {
            state.units.iter().rev().copied().find(|&h| {
                own(h)
                    && !hidden(h)
                    && (has_no_order(state, h) || gathers(h) || movement::walks_to_point(state, h))
            })
        });
    let Some(h) = repairer else {
        state.repairs.repairers.remove(&player);
        return;
    };
    state.repairs.repairers.insert(player, h);
    let mut best: Option<(f32, u32)> = None;
    for &b in state.units.iter().rev() {
        let Some(t) = state
            .unit(Some(b))
            .filter(|t| t.alive && !t.hidden && t.owner == player && t.construction.is_none())
        else {
            continue;
        };
        let repairs = state
            .data
            .units
            .get(&t.type_id)
            .is_some_and(|k| k.building && real(k.repair_time) > 0.0);
        let life = real(t.life.value());
        if repairs && real(t.life.max) - life > PASS_MISSING && best.is_none_or(|(l, _)| life < l) {
            best = Some((life, b));
        }
    }
    if let Some((_, building)) = best
        && state.unit(Some(h)).is_some_and(|u| !u.hidden)
    {
        state.table_at(q);
        movement::repair_order_by_ai(state, h, building);
        state.table.now = state.ticks;
        state.repairs.idle.remove(&h);
        state.repairs.checks.retain(|c| c.1 != h);
    }
}

/// The nearest building of its player that worker `h` can repair within its
/// range, the acquisition range and at least 600, to the building's edge.
fn target_for(state: &State, h: u32, ability: i32) -> Option<u32> {
    let u = state.unit(Some(h))?;
    let range = real(state.data.units.get(&u.type_id)?.acquire).max(LEAST_RANGE);
    let human = state.data.abilities.get(&ability)?.code == i32::from_be_bytes(*b"Ahrp");
    let has = |kind: i32| {
        state
            .setup
            .player_states
            .get(&(u.owner, kind))
            .copied()
            .unwrap_or(0)
    };
    let (gold, lumber) = (has(super::harvest::GOLD), has(super::harvest::LUMBER));
    let mut best: Option<(f32, u32)> = None;
    for &b in &state.units {
        let Some(t) = state.unit(Some(b)) else {
            continue;
        };
        let Some(kind) = state.data.units.get(&t.type_id) else {
            continue;
        };
        if !t.alive
            || t.owner != u.owner
            || !kind.building
            || real(kind.repair_time) <= 0.0
            || t.construction.is_some() && !human
            || real(sub(t.life.max, t.life.value())) < 1.0
            || kind.repair_gold > 0 && gold < 1
            || kind.repair_lumber > 0 && lumber < 1
        {
            continue;
        }
        let (dx, dy) = (sub(t.x, u.x), sub(t.y, u.y));
        let far = real(add(mul(dx, dx), mul(dy, dy))).sqrt() - real(kind.collision);
        if far <= range && best.is_none_or(|(d, _)| far < d) {
            best = Some((far, b));
        }
    }
    best.map(|(_, b)| b)
}

/// The finished `building` dies: a worker on its way to repair it stops there, and
/// that of a computer player with a load is sent to bring it back, its repair order
/// waiting behind (SPEC-0056, "The building dies"; c-SEA-4: peon 43345 at
/// 276.565704, 111925 .. 111945).
/// PROVISIONAL: one at work on it or without a load is not read.
pub(super) fn building_died(state: &mut State, building: u32) {
    let workers: Vec<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&h| movement::repaired_by(state, h) == Some(building))
        .collect();
    for h in workers {
        let clock = movement::order_clock(state);
        movement::halt_at(state, h, clock);
        movement::stop(state, h);
        super::table::repair_target_died(state, h, building);
        let computer = state.unit(Some(h)).is_some_and(|u| {
            state
                .setup
                .slots
                .get(u.owner as usize)
                .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER)
        });
        if computer && super::harvest::carried(state, h).is_some() {
            super::table::repair_load_back(state, h);
        }
    }
}

/// Whether `building` is a finished one of worker `h`'s player that misses life.
pub(super) fn hurt_of_own(state: &State, h: u32, building: u32) -> bool {
    let (Some(w), Some(b)) = (state.unit(Some(h)), state.unit(Some(building))) else {
        return false;
    };
    b.alive
        && b.owner == w.owner
        && b.construction.is_none()
        && state.data.units.get(&b.type_id).is_some_and(|t| t.building)
        && real(b.life.value()) < real(b.life.max)
}

/// Worker `h` starts to repair `building`: its rate goes on the building's life,
/// the first gold and lumber are paid (SPEC-0056, "The work"; c-SEA-4: peon
/// 41863 at 260.687531, 8 life a second, the next gold 1.3393 s later).
pub(super) fn work_started(state: &mut State, h: u32, building: u32) {
    let at = state.timers.time();
    let Some(level) = ability_of(state, h)
        .and_then(|a| state.data.abilities.get(&a))
        .and_then(|a| a.per_level.first().copied())
    else {
        return;
    };
    let Some(kind) = state
        .unit(Some(building))
        .and_then(|b| state.data.units.get(&b.type_id))
    else {
        return;
    };
    let time = mul(kind.repair_time, level.data[1]);
    if real(time) <= 0.0 {
        return;
    }
    // A whole unit of cost each time.
    let step = |cost: i32| {
        let whole = mul((cost as f32).to_bits(), level.data[0]);
        (real(whole) > 0.0).then(|| (at, div(time, whole)))
    };
    let (gold, lumber) = (step(kind.repair_gold), step(kind.repair_lumber));
    let Some(Object::Unit(b)) = state.objects.get_mut(&building) else {
        return;
    };
    let rate = div(b.life.max, time);
    let changed = add(b.life.rate(), rate);
    b.life.retarget(changed);
    state.repairs.works.insert(
        h,
        Work {
            building,
            rate,
            gold,
            lumber,
        },
    );
    paid(state);
}

/// The repairs that go on pay what is due; those whose worker has another order
/// or cannot pay end, their rate taken away.
pub(super) fn paid(state: &mut State) {
    let now = state.timers.time();
    for (h, mut work) in state.repairs.works.clone() {
        let at_work = state.unit(Some(h)).is_some_and(|u| {
            u.alive
                && u.movement.is_some_and(|m| {
                    m.ordered()
                        && m.order
                            == movement::Order::Repair {
                                building: work.building,
                            }
                })
        });
        let owner = state.unit(Some(h)).map_or(0, |u| u.owner);
        let mut goes_on = at_work && hurt_of_own(state, h, work.building);
        for (due, kind) in [
            (&mut work.gold, super::harvest::GOLD),
            (&mut work.lumber, super::harvest::LUMBER),
        ] {
            while goes_on
                && let Some((at, step)) = *due
                && real(at) <= real(now)
            {
                let purse = state.setup.player_states.entry((owner, kind)).or_default();
                if *purse < 1 {
                    goes_on = false;
                    break;
                }
                *purse -= 1;
                *due = Some((add(at, step), step));
            }
        }
        if goes_on {
            state.repairs.works.insert(h, work);
            continue;
        }
        state.repairs.works.remove(&h);
        if let Some(Object::Unit(b)) = state.objects.get_mut(&work.building) {
            let rate = sub(b.life.rate(), work.rate);
            b.life.retarget(rate);
        }
        if at_work && let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.movement = None;
        }
    }
}
