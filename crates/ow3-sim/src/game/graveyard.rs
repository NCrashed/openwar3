//! The ghoul corpses a Graveyard makes round itself (SPEC-0054).

use super::{Object, State, widgets};
use ow3_math::{add, mul, sub};
use std::collections::BTreeMap;

const ABILITY: i32 = i32::from_be_bytes(*b"Agyd");
const NEUTRAL_PASSIVE: i32 = 15;
const TWO_PI: f32 = 6.283_185_5;

/// The corpses a finished Graveyard holds, by place, each with its hold's
/// record, and the queue time of the next one, none while it is full.
#[derive(Clone, Debug)]
pub(super) struct Graveyard {
    next: Option<u32>,
    places: Vec<Option<(u32, u32)>>,
}

impl Graveyard {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        super::wrap::back_opt(&mut self.next, by);
    }
}

pub(super) type Graveyards = BTreeMap<u32, Graveyard>;

/// What `Agyd` says: the time between two corpses, their type and the
/// radius of their circle.
struct Numbers {
    cooldown: u32,
    unit_id: i32,
    places: usize,
    radius: u32,
}

fn numbers(state: &State, type_id: i32) -> Option<Numbers> {
    let t = state.data.units.get(&type_id)?;
    if !t.abilities.contains(&ABILITY) {
        return None;
    }
    let a = state.data.abilities.get(&ABILITY)?;
    let level = a.per_level.first()?;
    Some(Numbers {
        cooldown: level.cooldown,
        unit_id: level.unit_id,
        places: f32::from_bits(level.data[0]) as usize,
        radius: level.data[2],
    })
}

/// Building `h`, if it is a Graveyard, starts making corpses at queue time
/// `q`: the first one `Cool` later after a construction, at once when it is
/// created complete.
pub(super) fn started(state: &mut State, h: u32, q: u32, built: bool) {
    let Some(n) = state.unit(Some(h)).and_then(|u| numbers(state, u.type_id)) else {
        return;
    };
    let next = if built { add(q, n.cooldown) } else { q };
    state.graveyards.insert(
        h,
        Graveyard {
            next: Some(next),
            places: vec![None; n.places],
        },
    );
}

/// The corpses due in this tick before queue time `before` (all without
/// it), in the order of their times.
pub(super) fn corpses_before(state: &mut State, before: Option<u32>) {
    let end = add(state.move_clock, crate::timers::TICK);
    let mut due: Vec<(u32, u32)> = state
        .graveyards
        .iter()
        .filter_map(|(&h, g)| g.next.map(|q| (q, h)))
        .filter(|&(q, _)| {
            f32::from_bits(q) <= f32::from_bits(end)
                && before.is_none_or(|b| f32::from_bits(q) < f32::from_bits(b))
        })
        .collect();
    due.sort_by(|a, b| f32::from_bits(a.0).total_cmp(&f32::from_bits(b.0)));
    for (q, h) in due {
        state.table_at(q);
        corpse_due(state, h, q);
        state.table.now = state.ticks;
    }
}

/// Graveyard `h` makes the corpse due at `q` at its free place of the lowest
/// number and starts its timer again unless it is full.
fn corpse_due(state: &mut State, h: u32, q: u32) {
    let Some((type_id, x, y)) = state.unit(Some(h)).map(|u| (u.type_id, u.x, u.y)) else {
        state.graveyards.remove(&h);
        return;
    };
    let (Some(n), Some(i)) = (
        numbers(state, type_id),
        state
            .graveyards
            .get(&h)
            .and_then(|g| g.places.iter().position(Option::is_none)),
    ) else {
        return;
    };
    let angle = ow3_math::div(
        mul(TWO_PI.to_bits(), (i as f32).to_bits()),
        (n.places as f32).to_bits(),
    );
    // Counted from the corner of the world, whose larger numbers round it down
    // (c-SEA-4: 4345.998 for 4096 + 250).
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let place = |c: u32, min: u32, off: u32| add(add(sub(c, min), off), min);
    let at = [
        place(x, min[0], mul(n.radius, ow3_math::natives::sin(angle))),
        place(y, min[1], mul(n.radius, ow3_math::natives::cos(angle))),
    ];
    let corpse = corpse_made(state, n.unit_id, at);
    if let Some(g) = state.graveyards.get_mut(&h) {
        g.places[i] = corpse;
        g.next = g
            .places
            .iter()
            .any(Option::is_none)
            .then(|| add(q, n.cooldown));
    }
}

/// A corpse of `type_id` made at `at` or at a free point near it: its
/// handle and the record of the Graveyard's hold.
fn corpse_made(state: &mut State, type_id: i32, at: [u32; 2]) -> Option<(u32, u32)> {
    let (x, y) = widgets::off_other_units(state, type_id, at);
    let h = widgets::create_unit(state, NEUTRAL_PASSIVE, type_id, [x, y, 0])?;
    // It counts for no player and never lives.
    widgets::type_record(state, NEUTRAL_PASSIVE, type_id, |q| {
        q[1] -= 1;
        q[4] -= 1;
    });
    let (food, death) = state
        .data
        .units
        .get(&type_id)
        .map_or((0, 0), |t| (t.food_used, t.death_time));
    if food != 0 {
        *state
            .setup
            .player_states
            .entry((NEUTRAL_PASSIVE, widgets::FOOD_USED))
            .or_default() -= food;
    }
    state.blight_checks.retain(|&(_, u)| u != h);
    let died = state.ticks.saturating_sub(super::attack::ticks(death));
    let (corpse, hold) = super::table::graveyard_corpse_made(state);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        // Its place is not snapped (c-SEA-4: 8301.764, 4173.254).
        u.x = x;
        u.y = y;
        u.alive = false;
        // Taken by the searches at once.
        u.died_at = Some(died);
        u.life.base = 0;
        u.life.rate = 0;
        u.mana.rate = 0;
        u.blight_regen_active = false;
        // It does not decay while it is held.
        u.entries.dead_corpse = Some((f32::INFINITY.to_bits(), corpse));
    }
    super::regions::test_unit(state, h);
    Some((h, hold))
}

/// Corpse `corpse` is taken into use for a meal at queue time `q`: its decay event runs,
/// five records gone at the end of the tick round the hold's (SPEC-0054, "Losing a corpse";
/// c-SEA-4: 35721 at 303.464875, 121263 .. 121267 and 98206).
/// PROVISIONAL: a corpse raised or taken by beetles has the event too, its records not read.
pub(super) fn corpse_eaten(state: &mut State, corpse: u32, q: u32) {
    if !state
        .graveyards
        .values()
        .any(|g| g.places.iter().flatten().any(|p| p.0 == corpse))
    {
        return;
    }
    let tick = state.table.now;
    let event = state.table.take_n(tick, 5, "graveyard: corpse decay");
    state.table.defer(event[3], "graveyard: corpse decay");
    corpse_lost(state, corpse, q);
    for k in [4, 2, 1, 0] {
        state.table.defer(event[k], "graveyard: corpse decay");
    }
}

/// Corpse `corpse` is taken into use, or removed, at queue time `q`: its
/// place is free, and a Graveyard that was full starts its timer.
pub(super) fn corpse_lost(state: &mut State, corpse: u32, q: u32) {
    let Some((h, i, hold)) = state.graveyards.iter().find_map(|(&h, g)| {
        let i = g
            .places
            .iter()
            .position(|p| p.is_some_and(|(c, _)| c == corpse))?;
        Some((h, i, g.places[i]?.1))
    }) else {
        return;
    };
    let cooldown = state
        .unit(Some(h))
        .and_then(|u| numbers(state, u.type_id))
        .map_or(0, |n| n.cooldown);
    if let Some(g) = state.graveyards.get_mut(&h) {
        g.places[i] = None;
        g.next.get_or_insert(add(q, cooldown));
    }
    state.table.defer(hold, "graveyard: hold");
}

/// Building `h` died or is removed: it lets its corpses go, which decay
/// from then on.
/// PROVISIONAL: the decay events are not done, the order of the records'
/// frees is not read.
pub(super) fn ended(state: &mut State, h: u32) {
    let Some(g) = state.graveyards.remove(&h) else {
        return;
    };
    let q = state.event_time.unwrap_or_else(|| state.timers.time());
    for (corpse, hold) in g.places.into_iter().flatten() {
        state.table.defer(hold, "graveyard: hold");
        super::table::graveyard_corpse_decays(state, corpse, q);
    }
}
