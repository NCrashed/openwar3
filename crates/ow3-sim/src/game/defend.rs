//! The reaction of a computer player's footman to a hit: it orders itself
//! Defend (SPEC-0027, "Computer footmen order Defend when hit").

use super::{Object, State};
use ow3_math::add;
use std::collections::BTreeMap;

const ABILITY: i32 = i32::from_be_bytes(*b"Adef");
/// The attack type pierce.
const PIERCE: i32 = 2;
/// The time after the last hit at which Defend is ordered off.
const PAUSE: f32 = 3.0;

/// The queue times at which the footmen order Defend off, by footman.
pub(super) type Timers = BTreeMap<u32, u32>;

/// The damage factor of unit `h`'s Defend for attack type `attack_type`.
fn factor(state: &State, h: u32, attack_type: i32) -> Option<u32> {
    let u = state.unit(Some(h)).filter(|u| u.alive)?;
    let own = state.data.units.get(&u.type_id)?;
    let ability = own.abilities.iter().find_map(|a| {
        let data = state.data.abilities.get(a)?;
        (data.code == ABILITY).then_some(data)
    })?;
    (attack_type == PIERCE).then(|| ability.per_level.first().map(|l| l.data[0]))?
}

/// Attack hit of type `attack_type` on unit `h`: a computer player's unit
/// with Defend whose factor for it is not 1 orders Defend, unless its timer
/// runs, and starts the timer again.
///
/// PROVISIONAL: the order is only its record, as without the research
/// `Rhde`; Defend itself is not done.
pub(super) fn hit(state: &mut State, h: u32, attack_type: i32) {
    let computer = state
        .unit(Some(h))
        .and_then(|u| state.setup.slots.get(u.owner as usize))
        .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER);
    if !computer || factor(state, h, attack_type).is_none_or(|f| f32::from_bits(f) == 1.0) {
        return;
    }
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    let end = add(now, PAUSE.to_bits());
    if state.defend_timers.insert(h, end).is_none() {
        ordered(state);
    }
}

/// The record of an order of Defend, on or off, that is refused.
fn ordered(state: &mut State) {
    let tick = state.ticks;
    let record = state.table.take(tick, "defend: order");
    state.table.defer(record, "defend: order");
}

/// The timers that end before queue time `before` (all of this tick without
/// it), in the order of their times: each orders Defend off.
pub(super) fn ends_before(state: &mut State, before: Option<u32>) {
    let end = add(state.move_clock, crate::timers::TICK);
    let mut due: Vec<(u32, u32)> = state
        .defend_timers
        .iter()
        .map(|(&h, &q)| (q, h))
        .filter(|&(q, _)| {
            f32::from_bits(q) <= f32::from_bits(end)
                && before.is_none_or(|b| f32::from_bits(q) < f32::from_bits(b))
        })
        .collect();
    due.sort_by(|a, b| f32::from_bits(a.0).total_cmp(&f32::from_bits(b.0)));
    for (q, h) in due {
        state.defend_timers.remove(&h);
        if !matches!(state.objects.get(&h), Some(Object::Unit(u)) if u.alive) {
            continue;
        }
        state.table_at(q);
        ordered(state);
        state.table.now = state.ticks;
    }
}
