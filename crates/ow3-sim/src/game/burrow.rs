//! The Orc Burrow and the peons it calls (SPEC-0055), and the repeated alarm
//! of the computer players' buildings that calls them (SPEC-0026, "The later
//! alarm checks").

use super::movement::{self, Order};
use super::{Object, State, harvest, table};
use ow3_math::{add, div, mul, sub};
use std::collections::BTreeMap;

const BURROW: i32 = i32::from_be_bytes(*b"otrb");
const PEON: i32 = i32::from_be_bytes(*b"opeo");
/// The order a called peon has (`board`).
const ORDER_BOARD: i32 = 852_043;
/// `Aalr`: the period and range of a building's alarm.
const ALARM_PERIOD: f32 = 3.0;
const ALARM_RANGE: f32 = 800.0;
/// The period of a building's fire check and the parts of its life below which it
/// burns in the first, second and third stage.
const FIRE_PERIOD: f32 = 1.8;
const FIRE_STAGES: [f32; 3] = [0.75, 0.5, 0.25];
/// The range within which an attacked unit's call for help reaches the burrow.
const CALL_RANGE: f32 = 900.0;
/// `Abun`: the places.
const PLACES: usize = 4;
/// `Abtl`: the range of the call, the stand-down time and the time left from
/// which a new call is made.
const PEON_RANGE: f32 = 2000.0;
const STAND_DOWN: f32 = 10.0;
const CALL_AGAIN: f32 = 5.0;
/// The path cost limit of a called peon.
const COST_LIMIT: u32 = 384;
/// The range a peon enters within, before both collision sizes (`Rng1`).
const BOARD_RANGE: f32 = 120.0;
/// The first acquisition check after the first peon enters or a target is
/// lost, and the first swing after an acquisition.
const CHECK_AFTER: f32 = 0.01;
const SWING_AFTER: f32 = 0.1;
/// The period of the checks without a target and with one.
const CHECK_IDLE: f32 = 0.5;
const CHECK_TARGET: f32 = 1.0;
/// The life of the kept records of the burrow's own order.
const CALL_KEPT: f32 = 0.51;

/// A burrow: its passengers in the order of their places and the expiry of its
/// stand-down timer.
#[derive(Clone, Debug, Default)]
pub(super) struct Burrow {
    pub(super) inside: Vec<u32>,
    stand_down: Option<u32>,
    /// The queue time its Battle Stations order ends; it takes no target before.
    order_end: Option<u32>,
    /// The passengers' records.
    passengers: Vec<u32>,
    battle: Battle,
}

impl Burrow {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        super::wrap::back_opt(&mut self.stand_down, by);
        super::wrap::back_opt(&mut self.order_end, by);
        super::wrap::back_opt(&mut self.battle.check, by);
        super::wrap::back_opt(&mut self.battle.cooldown, by);
        super::wrap::back_opt(&mut self.battle.swing, by);
        super::wrap::back_opt(&mut self.battle.launch, by);
    }
}

/// The attack of a burrow with peons inside. All times are queue times.
#[derive(Clone, Debug, Default)]
struct Battle {
    /// The next acquisition check.
    check: Option<u32>,
    target: Option<u32>,
    /// The end of the cooldown.
    cooldown: Option<u32>,
    /// The start of the first swing at a target taken after the cooldown.
    swing: Option<u32>,
    /// The damage point of the swing under way.
    launch: Option<u32>,
    /// The attack's records kept to the loss of the target, and those of the
    /// target itself.
    order: Vec<u32>,
    aim: Vec<u32>,
}

/// What comes next in a burrow's attack.
#[derive(Clone, Copy)]
enum Step {
    Launch,
    Swing,
    Check,
}

impl Battle {
    /// The earliest step.
    fn next(&self) -> Option<(u32, Step)> {
        // A swing waits for the cooldown.
        let swing = match (self.swing, self.cooldown) {
            (Some(s), Some(c)) if real(c) > real(s) => Some(c),
            (Some(s), _) => Some(s),
            (None, c) => c,
        };
        [
            self.launch.map(|t| (t, Step::Launch)),
            swing.map(|t| (t, Step::Swing)),
            self.check.map(|t| (t, Step::Check)),
        ]
        .into_iter()
        .flatten()
        .min_by(|a, b| real(a.0).total_cmp(&real(b.0)))
    }
}

pub(super) type Burrows = BTreeMap<u32, Burrow>;

/// Whether peon `peon` sits in a burrow.
pub(super) fn holds(state: &State, peon: u32) -> bool {
    state.burrows.values().any(|b| b.inside.contains(&peon))
}

fn real(bits: u32) -> f32 {
    f32::from_bits(bits)
}

fn collision(state: &State, h: u32) -> f32 {
    state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(0.0, |t| real(t.collision))
}

fn distance(state: &State, a: u32, b: u32) -> f32 {
    match (state.unit(Some(a)), state.unit(Some(b))) {
        (Some(a), Some(b)) => {
            let (dx, dy) = (sub(a.x, b.x), sub(a.y, b.y));
            real(add(mul(dx, dx), mul(dy, dy))).sqrt()
        }
        _ => f32::INFINITY,
    }
}

/// Whether a unit of this type is a burrow: its checks are its own
/// (`battles_before`), none with nobody inside (SPEC-0055, "The attack by the
/// number of peons").
pub(super) fn is_burrow(type_id: i32) -> bool {
    type_id == BURROW
}

/// Whether a unit of this type is a peon, which a burrow takes.
pub(super) fn is_peon(type_id: i32) -> bool {
    type_id == PEON
}

/// Whether `h` is a burrow with no peon inside: its attack is off (SPEC-0055).
pub(super) fn is_unarmed(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| is_burrow(u.type_id))
        && state.burrows.get(&h).is_none_or(|b| b.inside.is_empty())
}

/// The target of burrow `h`.
pub(super) fn target(state: &State, h: u32) -> Option<u32> {
    state.burrows.get(&h).and_then(|b| b.battle.target)
}

/// The attack speed factor with `inside` peons.
fn factor(inside: usize) -> u32 {
    (1.0 + inside as f32).to_bits()
}

/// The steps of the burrows' attacks due in this tick before queue time
/// `before` (all without it), in the order of their times.
///
/// PROVISIONAL: a check comes ahead of the other units' checks of the tick.
pub(super) fn battles_before(state: &mut State, before: Option<u32>) {
    let end = add(state.move_clock, crate::timers::TICK);
    // Bounded: a step sets its own timer on.
    for _ in 0..64 {
        let first = state
            .burrows
            .iter()
            .filter_map(|(&h, b)| b.battle.next().map(|(at, step)| (at, step, h)))
            .filter(|&(at, ..)| real(at) <= real(end) && before.is_none_or(|b| real(at) < real(b)))
            .min_by(|a, b| real(a.0).total_cmp(&real(b.0)));
        let Some((at, step, h)) = first else {
            return;
        };
        if state.unit(Some(h)).is_none_or(|u| !u.alive) {
            state.burrows.remove(&h);
            continue;
        }
        match step {
            Step::Check => checked(state, h, at),
            Step::Swing => swung(state, h, at),
            Step::Launch => {
                let target = target(state, h);
                if let Some(b) = state.burrows.get_mut(&h) {
                    b.battle.launch = None;
                }
                if let Some(target) = target {
                    super::attack::burrow_launch(state, h, target, at);
                }
            }
        }
    }
}

/// An acquisition check of burrow `h`: a target taken makes the attack's ten
/// records, the last one transient; a better one than the present the two of
/// the target (c-SEA-4: 101437 .. 101446 at 243.717224, 101583, 101584 at
/// 244.216187).
fn checked(state: &mut State, h: u32, at: u32) {
    let tick = state.table.now;
    let current = target(state, h);
    let period = if current.is_some() {
        CHECK_TARGET
    } else {
        CHECK_IDLE
    };
    let found = movement::standing_target(state, h, current);
    let (mut order, mut aim) = (Vec::new(), Vec::new());
    if found.is_some() {
        if current.is_some() {
            aim = state.table.take_n(tick, 2, "burrow: target");
        } else {
            order = state.table.take_n(tick, 10, "burrow: attack");
            if let Some(e) = order.pop() {
                state.table.defer(e, "burrow: attack");
            }
            aim = order.split_off(6);
        }
    }
    let Some(b) = state.burrows.get_mut(&h) else {
        return;
    };
    let battle = &mut b.battle;
    battle.check = Some(add(at, period.to_bits()));
    if found.is_none() {
        return;
    }
    battle.target = found;
    let old = std::mem::replace(&mut battle.aim, aim);
    if current.is_none() {
        battle.order = order;
    }
    // A change before the first swing starts its time anew (c-SEA-4: 43213 for
    // 43414 at 272.367340, the swing at 272.466827).
    if current.is_none() || battle.swing.is_some() {
        battle.swing = Some(add(at, SWING_AFTER.to_bits()));
    }
    for e in old.into_iter().rev() {
        state.table.defer(e, "burrow: target");
    }
}

/// Burrow `h`, hit by `attacker` at `at`, takes it at once when it has peons inside,
/// no target and no order running; its next check stays (SPEC-0055; c-SEA-4: ghoul
/// 43414 at 272.357391, 110340 .. 110349).
pub(super) fn hit(state: &mut State, h: u32, attacker: u32, at: u32) {
    let end = add(state.move_clock, crate::timers::TICK);
    let free = state.burrows.get(&h).is_some_and(|b| {
        !b.inside.is_empty()
            && b.battle.target.is_none()
            && b.order_end.is_none_or(|t| real(t) <= real(end))
    });
    let seen = state
        .unit(Some(h))
        .filter(|u| u.alive)
        .is_some_and(|u| super::fog::unit_visible(state, attacker, u.owner));
    if !free || !seen || !in_range(state, h, attacker) {
        return;
    }
    let tick = state.table.now;
    let mut order = state.table.take_n(tick, 10, "burrow: attack");
    if let Some(e) = order.pop() {
        state.table.defer(e, "burrow: attack");
    }
    let aim = order.split_off(6);
    if let Some(b) = state.burrows.get_mut(&h) {
        b.battle.target = Some(attacker);
        b.battle.order = order;
        b.battle.aim = aim;
        b.battle.swing = Some(add(at, SWING_AFTER.to_bits()));
    }
}

/// The weapon's `seconds` at the attack speed of burrow `h`.
fn paced(state: &State, h: u32, seconds: u32) -> u32 {
    let inside = state.burrows.get(&h).map_or(0, |b| b.inside.len());
    div(seconds, factor(inside))
}

/// The cooldown of burrow `h` ends, or its first swing at a target starts: with
/// the target in range it swings, else it loses it (c-SEA-4: 43213 at
/// 245.423676).
fn swung(state: &mut State, h: u32, at: u32) {
    if let Some(b) = state.burrows.get_mut(&h) {
        b.battle.cooldown = None;
        b.battle.swing = None;
    }
    let Some(target) = target(state, h) else {
        return;
    };
    let Some(owner) = state.unit(Some(h)).map(|u| u.owner) else {
        return;
    };
    if !in_range(state, h, target) || !super::fog::unit_visible(state, target, owner) {
        target_lost(state, h, at);
        return;
    }
    let Some((cooldown, point)) = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .and_then(|t| t.weapon.as_ref())
        .map(|w| (w.cooldown, w.damage_point))
    else {
        return;
    };
    let (cooldown, point) = (paced(state, h, cooldown), paced(state, h, point));
    if let Some(b) = state.burrows.get_mut(&h) {
        b.battle.cooldown = Some(add(at, cooldown));
        b.battle.launch = Some(add(at, point));
    }
}

/// Burrow `h` loses its target at queue time `at`: its attack's records go, the
/// next check comes 0.01 s later.
fn target_lost(state: &mut State, h: u32, at: u32) {
    let Some(b) = state.burrows.get_mut(&h) else {
        return;
    };
    let battle = &mut b.battle;
    battle.target = None;
    battle.launch = None;
    battle.swing = None;
    battle.check = Some(add(at, CHECK_AFTER.to_bits()));
    let mut old = std::mem::take(&mut battle.order);
    old.append(&mut battle.aim);
    for e in old.into_iter().rev() {
        state.table.defer(e, "burrow: attack");
    }
}

/// Unit `dead` died: the burrows that attack it lose it, and the AI that knows it
/// at its base forgets it.
pub(super) fn target_died(state: &mut State, dead: u32) {
    let at = state.event_time.unwrap_or_else(|| state.timers.time());
    let burrows: Vec<u32> = state
        .burrows
        .iter()
        .filter(|(_, b)| b.battle.target == Some(dead))
        .map(|(&h, _)| h)
        .collect();
    for h in burrows {
        target_lost(state, h, at);
    }
    super::base::enemy_died(state, dead);
}

/// Whether `enemy` is within the attack range of burrow `h`.
fn in_range(state: &State, h: u32, enemy: u32) -> bool {
    let range = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .and_then(|t| t.weapon.as_ref())
        .map_or(0.0, |w| real(w.range));
    distance(state, h, enemy) <= range + collision(state, h) + collision(state, enemy)
}

/// The first alarm check of building `h` ran in this tick: the later ones come
/// every 3.0 s on the clock of the world, from the tick's own time.
pub(super) fn alarm_started(state: &mut State, h: u32) {
    state
        .alarms
        .push((add(state.move_clock, ALARM_PERIOD.to_bits()), h));
}

/// Building `h` was made: its fire checks come every 1.8 s from then on.
pub(super) fn fire_started(state: &mut State, h: u32) {
    let at = add(state.timers.time(), FIRE_PERIOD.to_bits());
    state.fire_checks.push((at, h));
}

/// The fire checks due in this tick ("On Fire", SPEC-0024): a building whose stage
/// changed takes a record, the one of the stage before going at the end of the tick
/// (c-SEA-4: burrow 41919, made at 35.8185, below three quarters of its life from
/// 266.27 and burning from 268.014771, 108870; below a half from 269.42 and in the
/// second stage from 269.815491, 109390 for it; the third from 275.217651).
/// PROVISIONAL: the limits and the end of a fire by repair are concluded from these;
/// a building under construction does not burn.
pub(super) fn fires_due(state: &mut State) {
    let end = add(state.move_clock, crate::timers::TICK);
    let mut due = Vec::new();
    for (at, h) in &mut state.fire_checks {
        if real(*at) <= real(end) {
            due.push((*at, *h));
            *at = add(*at, FIRE_PERIOD.to_bits());
        }
    }
    if due.is_empty() {
        return;
    }
    due.sort_by(|a, b| real(a.0).total_cmp(&real(b.0)));
    let mut gone = Vec::new();
    for (_, h) in due {
        let Some(u) = state.unit(Some(h)).filter(|u| u.alive) else {
            gone.push(h);
            continue;
        };
        let (life, max) = (real(u.life.value()), real(u.life.max));
        let stage = if u.construction.is_some() {
            0
        } else {
            FIRE_STAGES
                .iter()
                .filter(|&&part| life < part * max)
                .count()
        };
        let before = u.entries.fire.map_or(0, |(stage, _)| stage);
        if stage == before {
            continue;
        }
        let tick = state.table.now;
        let made = (stage > 0).then(|| (stage, state.table.take(tick, "building: fire")));
        let old = match state.objects.get_mut(&h) {
            Some(Object::Unit(u)) => std::mem::replace(&mut u.entries.fire, made),
            _ => None,
        };
        if let Some((_, e)) = old {
            state.table.defer(e, "building: fire");
        }
    }
    state.fire_checks.retain(|(_, h)| !gone.contains(h));
}

/// The alarm checks due in this tick, in the order of their times, after its
/// queue timers (SPEC-0026, "The later alarm checks"; c-SEA-4: Orc burrow 41919
/// at 242.873489, q 242.873978, on ghoul 42830).
pub(super) fn alarms_due(state: &mut State) {
    let end = add(state.move_clock, crate::timers::TICK);
    let due = |at: u32| real(at) <= real(end);
    if !state.alarms.iter().any(|&(at, _)| due(at)) {
        return;
    }
    let (mut now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.alarms)
        .into_iter()
        .partition(|&(at, _)| due(at));
    state.alarms = later;
    now.sort_by(|a, b| real(a.0).total_cmp(&real(b.0)));
    for (at, h) in now {
        if state.unit(Some(h)).is_none_or(|u| !u.alive) {
            state.alarm_lists.remove(&h);
            continue;
        }
        state.alarms.push((add(at, ALARM_PERIOD.to_bits()), h));
        let enemies = new_enemies(state, h);
        // The frees given up earlier in the tick come before what it makes (c-SEA-4:
        // 104296 at 254.869125, before the check of 254.873489).
        if !enemies.is_empty() {
            let tick = state.table.now;
            state.table.flush_due(tick);
        }
        for &enemy in &enemies {
            told(state, h, enemy, end, at);
        }
        if let Some(&enemy) = enemies.first() {
            // The captains' agents stop at the check's own time (c-SEA-4: the
            // Orc one at (4586.117, 6173.354) at 242.873489, 0.0045 s after its
            // update).
            let before = state.captain_second.replace(at);
            super::base::alarmed(state, h, enemy);
            state.captain_second = before;
        }
    }
}

/// The stand-down timers due in this tick before queue time `before` (all without
/// it), in the order of their times.
pub(super) fn stand_downs_before(state: &mut State, before: Option<u32>) {
    let end = add(state.move_clock, crate::timers::TICK);
    let mut due: Vec<(u32, u32)> = state
        .burrows
        .iter()
        .filter_map(|(&h, b)| b.stand_down.map(|at| (at, h)))
        .filter(|&(at, _)| real(at) <= real(end) && before.is_none_or(|b| real(at) < real(b)))
        .collect();
    due.sort_by(|a, b| real(a.0).total_cmp(&real(b.0)));
    for (_, h) in due {
        if let Some(b) = state.burrows.get_mut(&h) {
            b.stand_down = None;
        }
        if state.unit(Some(h)).is_some_and(|u| u.alive) {
            stood_down(state, h);
        }
    }
}

/// Burrow `h` gives itself Stand Down (852113): its peons come out and go to
/// deliver what they carry, its attack is off (SPEC-0055, "Standing down";
/// c-SEA-4: 105433 .. 105618 at 256.538910).
fn stood_down(state: &mut State, h: u32) {
    let tick = state.table.now;
    let now = state.move_clock;
    let parts = state.table.take_n(tick, 11, "burrow: stand down");
    // What its attack held goes between (c-SEA-4: 109604, 107146 .. 107138, then
    // 109613 .. 109609 at 270.875122).
    state.table.defer(parts[1], "burrow: stand down");
    if target(state, h).is_some() {
        target_lost(state, h, now);
    }
    for k in [10, 9, 8, 7, 6] {
        state.table.defer(parts[k], "burrow: stand down");
    }
    let Some(b) = state.burrows.get_mut(&h) else {
        return;
    };
    let inside = std::mem::take(&mut b.inside);
    let passengers = std::mem::take(&mut b.passengers);
    // The rest of the cooldown runs on at the empty burrow's pace.
    b.battle = Battle {
        cooldown: b
            .battle
            .cooldown
            .map(|end| add(now, mul(sub(end, now), factor(inside.len())))),
        ..Battle::default()
    };
    placed_outside(state, h, &inside);
    for (&peon, record) in inside.iter().zip(passengers) {
        put_out(state, peon, record, None);
    }
    let end = state.table.take_n(tick, 3, "burrow: order end");
    state.table.defer(end[1], "burrow: order end");
    for k in [5, 4, 3, 2, 0] {
        state.table.defer(parts[k], "burrow: stand down");
    }
    for k in [2, 0] {
        state.table.defer(end[k], "burrow: order end");
    }
}

/// The peons `inside` burrow `h` are put down beside it.
fn placed_outside(state: &mut State, h: u32, inside: &[u32]) {
    // Each looks for its place with the others still inside: all four came out at
    // one point.
    let centre = state.unit(Some(h)).map(|u| [u.x, u.y]);
    for &peon in inside {
        if let (Some(Object::Unit(u)), Some([x, y])) = (state.objects.get_mut(&peon), centre) {
            [u.x, u.y] = [x, y];
        }
    }
    let places: Vec<Option<[u32; 2]>> = inside
        .iter()
        .map(|&p| harvest::exit_place(state, p, false, true))
        .collect();
    for (&peon, place) in inside.iter().zip(places) {
        if let (Some(Object::Unit(u)), Some([x, y])) = (state.objects.get_mut(&peon), place) {
            [u.x, u.y] = [x, y];
        }
        harvest::hide(state, peon, false);
        table::squares_entered(state, peon);
    }
}

/// Burrow `h` dies: the peons inside live and come out as at a stand down, its cells
/// still closed; its attack ends with the last of them (SPEC-0055, "The burrow dies
/// with peons inside"; c-SEA-4: 111946 .. 112061 at 276.565704).
pub(super) fn died(state: &mut State, h: u32) {
    let Some(b) = state.burrows.get_mut(&h) else {
        return;
    };
    let inside = std::mem::take(&mut b.inside);
    let passengers = std::mem::take(&mut b.passengers);
    b.stand_down = None;
    placed_outside(state, h, &inside);
    let last = inside.last().copied();
    for (&peon, record) in inside.iter().zip(passengers) {
        put_out(state, peon, record, Some((h, Some(peon) == last)));
    }
    state.burrows.remove(&h);
}

/// Peon `peon`, out of its burrow with the passenger record `record`: its place
/// part, a stop (7 records), the end of it (2), its AI's order to bring its load
/// back (13 and a walk) and that order's own (14 and a walk), of which 8 stay with
/// it.
///
/// With no load the AI sends it to the town's gold mine (16 and a walk) and the burrow
/// there again (17 and a walk), 11 of which stay with it (c-SEA-4: 109614 .. 109662).
/// Out of a burrow that dies (`dying`, with whether it is the last one) it gets the
/// first of the two orders only (c-SEA-4: 111956 .. 111974).
/// PROVISIONAL: a user's peon and one with nothing to go back to are not built; the
/// order of one with a load at the death is not read.
fn put_out(state: &mut State, peon: u32, record: u32, dying: Option<(u32, bool)>) {
    let tick = state.table.now;
    if let Some((_, work)) = state.boarding.remove(&peon) {
        harvest::work_again(state, peon, work);
    }
    table::place_taken(state, peon);
    state.table.defer(record, "burrow: passenger");
    // The attack of the burrow goes as it is empty (c-SEA-4: 110351, 110350,
    // 110345 .. 110340 after 110339).
    if let Some((h, true)) = dying
        && target(state, h).is_some()
    {
        let now = state.event_time.unwrap_or_else(|| state.timers.time());
        target_lost(state, h, now);
    }
    let stop = state.table.take_n(tick, 9, "burrow: peon's stop");
    for k in [1, 6, 5, 4, 3, 2, 0, 8, 7] {
        state.table.defer(stop[k], "burrow: peon's stop");
    }
    if harvest::carried(state, peon).is_none() {
        sent_to_gold(state, peon, dying.is_some());
        return;
    }
    let first = state.table.take_n(tick, 13, "burrow: return order");
    if !harvest::order_back(state, peon) {
        return;
    }
    table::walk_made_at_order(state, peon);
    if dying.is_some() {
        for &e in first[8..].iter().rev() {
            state.table.defer(e, "burrow: return order");
        }
        let kept = first[..8].iter().rev().copied().collect();
        for e in table::order_replaced(state, peon, kept) {
            state.table.defer(e, "burrow: old order");
        }
        return;
    }
    let second = state.table.take_n(tick, 14, "burrow: return order");
    harvest::order_back(state, peon);
    table::walk_made_at_order(state, peon);
    for k in (8..13).rev() {
        state.table.defer(first[k], "burrow: return order");
    }
    state.table.defer(second[1], "burrow: return order");
    for &e in first[..8].iter().rev() {
        state.table.defer(e, "burrow: return order");
    }
    for &e in second[9..].iter().rev() {
        state.table.defer(e, "burrow: return order");
    }
    let kept = [8, 7, 6, 5, 4, 3, 2, 0].map(|k| second[k]).to_vec();
    for e in table::order_replaced(state, peon, kept) {
        state.table.defer(e, "burrow: old order");
    }
}

/// Peon `peon`, put out with no load, goes to its town's gold mine (`put_out`).
fn sent_to_gold(state: &mut State, peon: u32, dying: bool) {
    let tick = state.table.now;
    let Some(owner) = state.unit(Some(peon)).map(|u| u.owner) else {
        return;
    };
    let Some(mine) = super::ai_town_mine(state, owner, 0) else {
        return;
    };
    let first = state.table.take_n(tick, 16, "burrow: gold order");
    if !harvest::sent_to_mine(state, peon, mine, false) {
        return;
    }
    table::walk_made_at_order(state, peon);
    if dying {
        for &e in first[11..].iter().rev() {
            state.table.defer(e, "burrow: gold order");
        }
        let kept = first[..11].iter().rev().copied().collect();
        for e in table::order_replaced(state, peon, kept) {
            state.table.defer(e, "burrow: old order");
        }
        return;
    }
    let second = state.table.take_n(tick, 17, "burrow: return order");
    harvest::sent_to_mine(state, peon, mine, true);
    table::walk_made_at_order(state, peon);
    for k in (11..16).rev() {
        state.table.defer(first[k], "burrow: gold order");
    }
    state.table.defer(second[1], "burrow: return order");
    for &e in first[..11].iter().rev() {
        state.table.defer(e, "burrow: gold order");
    }
    for &e in second[12..].iter().rev() {
        state.table.defer(e, "burrow: return order");
    }
    let kept = [11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 0]
        .map(|k| second[k])
        .to_vec();
    for e in table::order_replaced(state, peon, kept) {
        state.table.defer(e, "burrow: old order");
    }
}

/// The enemies the alarm of building `h` handles, in that order: of the units new in its
/// list, the last found first, the visible ones of players with a working attack
/// (SPEC-0026, "The later alarm checks"; c-SEA-4: War Mill 43266 silent at 282.536835
/// with all six in its list, Voodoo Lounge 42397 with 42460, 42830 at 282.561218).
fn new_enemies(state: &mut State, h: u32) -> Vec<u32> {
    let Some((owner, at)) = state.unit(Some(h)).map(|u| (u.owner, [u.x, u.y])) else {
        return Vec::new();
    };
    let mut list = state.alarm_lists.remove(&h).unwrap_or_default();
    let new = super::table::range_searched(state, &mut list, at, ALARM_RANGE);
    state.alarm_lists.insert(h, list);
    new.into_iter()
        .rev()
        .filter(|&o| {
            state.unit(Some(o)).is_some_and(|u| {
                u.alive
                    && !u.hidden
                    && u.owner < super::creeps::CREEPS
                    && movement::enemies(state, owner, u.owner)
                    && !u.attack_removed
                    && state
                        .data
                        .units
                        .get(&u.type_id)
                        .is_some_and(|t| t.weapon.is_some() && !t.building)
            }) && super::fog::unit_visible(state, o, owner)
        })
        .collect()
}

/// Unit `attacked` was attacked by `enemy`, or its building's alarm found it:
/// the burrows of its player that its call for help reaches call their peons
/// (SPEC-0055, "When it calls peons"). The queue time is `at`, that of the world
/// `world`.
pub(super) fn told(state: &mut State, attacked: u32, enemy: u32, at: u32, world: u32) {
    let Some(owner) = state.unit(Some(attacked)).map(|u| u.owner) else {
        return;
    };
    let burrows: Vec<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&h| {
            state.unit(Some(h)).is_some_and(|u| {
                u.alive && u.type_id == BURROW && u.owner == owner && u.construction.is_none()
            }) && (h == attacked || distance(state, h, attacked) <= CALL_RANGE)
        })
        .collect();
    for h in burrows {
        if state
            .burrows
            .get(&h)
            .is_some_and(|b| b.inside.len() >= PLACES)
            || !in_range(state, h, enemy)
        {
            continue;
        }
        let calls = state
            .burrows
            .get(&h)
            .and_then(|b| b.stand_down)
            .is_none_or(|t| real(t) - real(at) < CALL_AGAIN);
        if calls {
            peons_called(state, h, at, world);
        }
        state.burrows.entry(h).or_default().stand_down = Some(add(at, STAND_DOWN.to_bits()));
    }
}

/// Burrow `h` gives itself Battle Stations (852099): its own order's records
/// (c-SEA-4: 101050 .. 101060 at 242.873489, five of them to 243.383011), then
/// as many peons as it has places left are ordered in.
fn peons_called(state: &mut State, h: u32, at: u32, world: u32) {
    let tick = state.table.now;
    let parts = state.table.take_n(tick, 11, "burrow: call");
    for k in [1, 10, 9, 8, 7, 6] {
        state.table.defer(parts[k], "burrow: call");
    }
    let end = add(at, CALL_KEPT.to_bits());
    for k in [5, 4, 3, 2, 0] {
        state.table.free_at_q(end, parts[k], "burrow: call");
    }
    state.burrows.entry(h).or_default().order_end = Some(end);
    let places = PLACES - state.burrows.get(&h).map_or(0, |b| b.inside.len());
    for peon in candidates(state, h).into_iter().take(places) {
        boards(state, peon, h, world);
    }
}

/// The peons burrow `h` can call, in the order it takes them: idle ones first,
/// then by the cost of their high-level paths, then the newest.
fn candidates(state: &mut State, h: u32) -> Vec<u32> {
    let Some((owner, bx, by)) = state.unit(Some(h)).map(|u| (u.owner, u.x, u.y)) else {
        return Vec::new();
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let peons: Vec<(u32, bool, [u32; 2])> = state
        .units
        .iter()
        .copied()
        .filter(|&p| distance(state, p, h) <= PEON_RANGE)
        .filter_map(|p| {
            let u = state.unit(Some(p))?;
            let busy = u.movement.is_some() || u.harvest.is_some();
            (u.alive
                && !u.hidden
                && u.type_id == PEON
                && u.owner == owner
                && !state.boarding.contains_key(&p))
            .then_some((p, busy, [u.x, u.y]))
        })
        .collect();
    let goal = super::follow::to_cells(movement::relative([bx, by], min));
    let Some(grid) = state.grid.as_mut() else {
        return Vec::new();
    };
    let mut found: Vec<(bool, u32, u32)> = Vec::new();
    for (p, busy, at) in peons {
        let from = super::follow::to_cells(movement::relative(at, min));
        let cost = grid.with_free_around(goal, |g| {
            crate::path::high_level_path_cost(g, from, goal, 0, COST_LIMIT)
        });
        if let Some((_, cost)) = cost {
            found.push((busy, cost, p));
        }
    }
    // At equal cost the higher unit number (c-SEA-4: 42416 before 41863 at 271.845032).
    let number = |p: u32| {
        state
            .unit(Some(p))
            .and_then(|u| u.entries.id)
            .map_or(0, |id| id[0])
    };
    found.sort_by_key(|&(busy, cost, p)| (busy, cost, std::cmp::Reverse((number(p), p))));
    found.into_iter().map(|(_, _, p)| p).collect()
}

/// Peon `peon` is called into burrow `h`: a stop (7 records, all transient),
/// the board order (12, seven of them kept to its entry) and its walk
/// (c-SEA-4: peon 42019's 101061 .. 101082 at 242.873489). Its load and its
/// work wait for its way out.
fn boards(state: &mut State, peon: u32, h: u32, called: u32) {
    let Some(at) = state.unit(Some(h)).map(|u| [u.x, u.y]) else {
        return;
    };
    let tick = state.table.now;
    let stop = state.table.take_n(tick, 7, "burrow: peon's stop");
    let parts = state.table.take_n(tick, 12, "burrow: board order");
    let work = harvest::work_left(state, peon);
    // The building it was sent to repair, if any (SPEC-0056).
    let repaired = movement::repaired_by(state, peon);
    let (rate, repair) = table::repair_given_up(state, peon);
    // The stop leaves it where it is at the call's own time, off the ground of
    // another unit (c-SEA-4: 42416 at (8977.54, 8955.33), 42626 put to (9072, 9008)).
    movement::stop_at(state, peon, called);
    harvest::replace(state, peon);
    movement::harvest_order(state, peon, Order::Board { building: h }, ORDER_BOARD, at);
    state.boarding.insert(peon, (h, work));
    state.board_stands.remove(&peon);
    table::walk_made_at_order(state, peon);
    for e in rate {
        state.table.defer(e, "burrow: old repair");
    }
    // The last worker to leave the building takes its ability target along (c-SEA-4:
    // 106260 with peon 42626 at 260.873566).
    if let Some(b) = repaired
        && !state
            .units
            .iter()
            .any(|&w| movement::repaired_by(state, w) == Some(b))
        && let Some(e) = table::repair_target_gone(state, b)
    {
        state.table.defer(e, "burrow: old repair");
    }
    state.table.defer(stop[1], "burrow: peon's stop");
    let kept = [7, 6, 5, 4, 3, 2, 0].map(|k| parts[k]).to_vec();
    for e in table::order_replaced(state, peon, kept)
        .into_iter()
        .chain(repair)
    {
        state.table.defer(e, "burrow: old order");
    }
    for k in [6, 5, 4, 3, 2, 0] {
        state.table.defer(stop[k], "burrow: peon's stop");
    }
    state.table.defer(parts[1], "burrow: board order");
    for k in [11, 10, 9, 8] {
        state.table.defer(parts[k], "burrow: board order");
    }
}

/// The newest walk of the peons that reach their burrows in this update, by creation
/// number: they go in before the older walks go (c-SEA-4: 106943, 106944 at
/// 260.896454 before 106563, 106562).
/// PROVISIONAL: the turn a peon may still need is not looked at.
pub(super) fn newest_boarding_walk(state: &State) -> Option<u32> {
    if !state.update_now {
        return None;
    }
    let min = [state.world_bounds[0], state.world_bounds[1]];
    state
        .boarding
        .iter()
        .filter(|&(&peon, &(h, _))| {
            let Some(m) = state.unit(Some(peon)).and_then(|u| u.movement) else {
                return false;
            };
            state.unit(Some(h)).is_some_and(|b| {
                movement::in_range(
                    m.position(state.move_clock),
                    movement::relative([b.x, b.y], min),
                    mul(board_reach(state, peon, h), 32f32.to_bits()),
                )
            })
        })
        .map(|(&peon, _)| table::walk_creation(state, peon))
        .max()
}

/// The range within which peon `h` enters `building`, in cells.
pub(super) fn board_reach(state: &State, h: u32, building: u32) -> u32 {
    ((BOARD_RANGE + collision(state, h) + collision(state, building)) / 32.0).to_bits()
}

/// Peon `peon` goes into its burrow: those that attack it and the captains that have
/// it as target are told as of a death (c-SEA-4: ghouls 42894 and 42460 at 271.874878,
/// given the attack to their captain's target's place, 110192 .. 110226).
/// PROVISIONAL: a worker going into a mine or a building site is not told of.
fn lost_inside(state: &mut State, peon: u32) {
    let time = state.event_time.replace(state.update_time);
    let given = state.orders_given;
    table::captain_member_target_died(state, peon);
    table::captain_target_died(state, peon);
    movement::target_died(state, peon);
    table::target_died(state, peon);
    state.table.attack_next.retain(|_, t| *t != peon);
    state.event_time = time;
    // An order given here acts from the next update (SPEC-0018; c-SEA-4: 42894,
    // ordered at 271.874878, not turned in that update).
    for h in state.units.clone() {
        if state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .is_some_and(|m| m.given > given)
        {
            movement::rest_this_update(state, h);
        }
    }
}

/// Peon `peon` reached its burrow and goes in: it is hidden, its place's record
/// made and its order and walk given up (c-SEA-4: 42019 at 243.707245).
pub(super) fn entered(state: &mut State, peon: u32, h: u32, heading: u32) {
    if state.unit(Some(h)).is_none_or(|u| !u.alive) {
        state.boarding.remove(&peon);
        movement::stop(state, peon);
        return;
    }
    let tick = state.table.now;
    let record = state.table.take(tick, "burrow: passenger");
    let now = state.update_time;
    let b = state.burrows.entry(h).or_default();
    let old = factor(b.inside.len());
    b.inside.push(peon);
    b.passengers.push(record);
    // The rest of a cooldown is shortened in the ratio of the attack speeds.
    let new = factor(b.inside.len());
    b.battle.cooldown = b
        .battle
        .cooldown
        .map(|end| add(now, div(mul(sub(end, now), old), new)));
    if b.inside.len() == 1 {
        // A burrow still on its Battle Stations order looks for no target (c-SEA-4:
        // two peons in at 260.896454, the first acquisition at 261.393890, 0.01 s after
        // that order's end).
        let from = b.order_end.filter(|&t| real(t) > real(now)).unwrap_or(now);
        b.battle.check = Some(add(from, CHECK_AFTER.to_bits()));
    }
    // Its place part goes after the first of its order's (c-SEA-4: 101075, 57007,
    // 101074 .. 101068 at 243.707336).
    let mut old = table::order_replaced(state, peon, Vec::new());
    if let Some(e) = table::place_left(state, peon) {
        old.insert(old.len().min(1), e);
    }
    let mut old = old.into_iter();
    if let Some(e) = old.next() {
        state.table.defer(e, "burrow: board order");
    }
    lost_inside(state, peon);
    for e in old {
        state.table.defer(e, "burrow: board order");
    }
    table::walk_dropped_at_update(state, peon);
    table::stale_at_next_update(state, peon);
    state.drop_path(peon);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&peon) {
        u.movement = None;
        u.facing = heading;
    }
    harvest::hide(state, peon, true);
}
