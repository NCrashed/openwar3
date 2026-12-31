//! The Town Portal scroll of a computer player's hero (SPEC-0027, "An enemy at the
//! base: the hero uses a Town Portal").
//!
//! PROVISIONAL: built from one use (c-SEA-4: Blademaster 43647 from 268.119232 to
//! 273.277649, SPEC-0057); the units that go with the hero are not built.

use super::movement::{self, CELL};
use super::{Object, State, table};
use ow3_math::mul;

/// The scroll, its ability and the order that uses it.
const SCROLL: i32 = i32::from_be_bytes(*b"stwp");
pub(super) const ABILITY: i32 = i32::from_be_bytes(*b"AItp");
pub(super) const ORDER: i32 = 852_008;
/// The least path of the hero to the enemy and the least part of it saved.
const FAR: u32 = 60;
const SAVED: u32 = 150;
/// The iteration limits of the two path searches.
const HERO_LIMIT: u32 = 5000;
const HALL_LIMIT: u32 = 200;

/// A use of the scroll: the hero, its scroll and the hall it goes to.
#[derive(Clone, Copy, Debug)]
pub(super) struct Use {
    hero: u32,
    hall: u32,
}

/// The scroll hero `h` carries.
fn scroll_of(state: &State, h: u32) -> Option<u32> {
    state.items.iter().copied().find(|i| {
        matches!(state.objects.get(i), Some(Object::Item(i))
            if i.type_id == SCROLL && i.carried_by == Some(h) && i.charges > 0)
    })
}

/// The length of the high-level path between two places of the world; the building
/// `hall` it starts at does not block it.
fn path(
    state: &mut State,
    hall: Option<u32>,
    from: [u32; 2],
    to: [u32; 2],
    limit: u32,
) -> Option<u32> {
    let footprint = hall
        .and_then(|h| state.unit(Some(h)))
        .and_then(|u| u.footprint.as_ref())
        .map(|f| (f.red().to_vec(), f.green().to_vec()));
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let cells = |p: [u32; 2]| movement::relative(p, min).map(|x| mul(x, CELL));
    let (from, to) = (cells(from), cells(to));
    let grid = state.grid.as_mut()?;
    if let Some((red, green)) = &footprint {
        grid.stamp(red, green, false);
    }
    let found = crate::path::high_level_path_cost(grid, from, to, 0, limit);
    if let Some((red, green)) = &footprint {
        grid.stamp(red, green, true);
    }
    found.map(|(_, cost)| cost)
}

/// Whether the hero of attack captain `key` goes to the enemy at `at` by its scroll.
pub(super) fn tried(state: &mut State, key: i32, at: [u32; 2]) -> Option<Use> {
    let owner = key % table::ATTACK_CAPTAIN;
    let members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    // A target that is a worker, a hall or a haunted mine is not left.
    let kept = members.iter().any(|&h| {
        table::attack_target_of(state, h)
            .and_then(|t| state.unit(Some(t)))
            .is_some_and(|t| {
                t.type_id == i32::from_be_bytes(*b"ugol")
                    || state
                        .data
                        .units
                        .get(&t.type_id)
                        .is_some_and(|d| d.worker || d.classes.iter().any(|c| c == "townhall"))
            })
    });
    if kept {
        return None;
    }
    let hero = members.iter().copied().find(|&h| {
        state.unit(Some(h)).is_some_and(|u| {
            u.alive
                && u.illusion.is_none()
                && u.casting.is_none()
                && crate::data::is_hero(u.type_id)
        }) && scroll_of(state, h).is_some()
    })?;
    let from = movement::position_of(state, hero)?;
    let far = path(state, None, from, at, HERO_LIMIT)?;
    if far < FAR {
        return None;
    }
    let mut best: Option<(u32, u32)> = None;
    for hall in super::ai_town_halls(state, owner) {
        let Some(place) = state
            .unit(Some(hall))
            .filter(|u| u.alive && u.construction.is_none())
            .map(|u| [u.x, u.y])
        else {
            continue;
        };
        if let Some(cost) = path(state, Some(hall), place, at, HALL_LIMIT)
            && best.is_none_or(|(_, b)| cost < b)
        {
            best = Some((hall, cost));
        }
    }
    let (hall, near) = best?;
    // PROVISIONAL: the last condition, on the time saved at the walk speed of the
    // slowest member, is left out: with 0.7 as its limit it forbids the use seen.
    (far.saturating_sub(near) >= SAVED).then_some(Use { hero, hall })
}

/// Attack captain `key` changes to the place `at` of the enemy: its home, its targets
/// cleared, its agent put there.
pub(super) fn captain_moved(state: &mut State, key: i32, at: [u32; 2]) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let clock = state.move_clock;
    state.ai_captains.insert(key, at);
    // Its home moves there (c-SEA-4: that of the Orc captain, (9162.9531, 8041.7637)
    // since 268.119232, 160.7 from its agent at 295.622498).
    state.captain_homes.insert(key, at);
    state.table.attack_targets.remove(&key);
    state.table.attack_next.remove(&key);
    state.ai_attack_targets.remove(&key);
    // The unit its script named too (c-SEA-4: the Orc captain moved at 268.119232 has
    // no order at 292.000000 from nmrm 36371).
    state.ai_attack_held.remove(&key);
    let spot = super::widgets::agent_place(state, at);
    if let Some(agent) = state.captain_agents.get_mut(&key) {
        agent.origin = movement::relative(spot, min);
        agent.since = clock;
        agent.velocity = [0, 0];
    }
}

/// The hero is ordered to use its scroll: it stops, turns to the hall and starts at
/// its update after that.
pub(super) fn ordered(state: &mut State, u: Use) {
    let Use { hero, hall } = u;
    movement::freeze_now(state, hero);
    let casting = super::cast::Casting::of_item(ABILITY, ORDER, hall);
    if !movement::cast_order(state, hero, hall, ORDER) {
        return;
    }
    if let Some(Object::Unit(u)) = state.objects.get_mut(&hero) {
        u.casting = Some(casting);
    }
    table::portal_ordered(state, hero);
}

/// The scroll's time is over (SPEC-0057, "The arrival"): the hero stands at the first free
/// place round the hall, its enemies near are told of it, its order ends, the scroll is
/// used up and the order that waited starts.
/// PROVISIONAL: the units round the hero stay behind.
pub(super) fn arrived(state: &mut State, hero: u32, hall: u32) {
    let Some(at) = movement::position_of(state, hall) else {
        return;
    };
    let Some((type_id, heading, now)) = state.unit(Some(hero)).map(|u| {
        (
            u.type_id,
            u.movement.map_or(u.facing, |m| m.heading),
            u.casting.map_or(state.move_clock, |c| c.effect_q),
        )
    }) else {
        return;
    };
    let (x, y) = super::widgets::off_other_units(state, type_id, at);
    movement::end_cast_at(state, hero, now);
    let min = [state.world_bounds[0], state.world_bounds[1]];
    if let Some(Object::Unit(u)) = state.objects.get_mut(&hero) {
        [u.x, u.y] = [x, y];
        u.rel = Some(movement::relative([x, y], min));
        u.facing = heading;
        u.movement = None;
    }
    let order = table::portal_order_over(state, hero);
    state.arriving = Some(hero);
    movement::announced(state, hero, now);
    state.arriving = None;
    table::portal_watches(state, hero);
    let (mut held, objects) = scroll_used_up(state, hero).unwrap_or_default();
    if let Some(watch) = held.pop() {
        state.table.defer(watch, "item ability");
    }
    for e in order {
        state.table.defer(e, "portal: order end");
    }
    table::portal_order_starts(state, hero);
    table::scroll_used(state, held, objects);
}

/// One charge of the scroll of `hero` is used; with the last it goes: the records on the
/// hero and its own.
fn scroll_used_up(state: &mut State, hero: u32) -> Option<(Vec<u32>, Vec<u32>)> {
    let item = scroll_of(state, hero)?;
    let Some(Object::Item(i)) = state.objects.get_mut(&item) else {
        return None;
    };
    i.charges -= 1;
    if i.charges > 0 {
        return None;
    }
    state.items.retain(|&i| i != item);
    match state.objects.remove(&item) {
        Some(Object::Item(i)) => Some((i.held, i.objects)),
        _ => None,
    }
}
