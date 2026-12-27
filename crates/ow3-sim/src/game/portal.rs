//! The Town Portal scroll of a computer player's hero (SPEC-0027, "An enemy at the
//! base: the hero uses a Town Portal").
//!
//! PROVISIONAL: the order, the turn and the channel are concluded from the records of
//! one use (c-SEA-4: Blademaster 43647 from 268.119232 to 273.277649); who else goes
//! with the hero and the places at the arrival are not read.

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
    let members = state.table.captain_members.get(&key).cloned().unwrap_or_default();
    // A target that is a worker, a hall or a haunted mine is not left.
    let kept = members.iter().any(|&h| {
        table::attack_target_of(state, h)
            .and_then(|t| state.unit(Some(t)))
            .is_some_and(|t| {
                t.type_id == i32::from_be_bytes(*b"ugol")
                    || state.data.units.get(&t.type_id).is_some_and(|d| {
                        d.worker || d.classes.iter().any(|c| c == "townhall")
                    })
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
    state.table.attack_targets.remove(&key);
    state.table.attack_next.remove(&key);
    state.ai_attack_targets.remove(&key);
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

/// The scroll's time is over: the hero stands by the hall and the scroll is used up.
/// PROVISIONAL: the free place nearest to the hall's centre; the units round the hero
/// stay behind.
pub(super) fn arrived(state: &mut State, hero: u32, hall: u32) {
    let Some(at) = movement::position_of(state, hall) else {
        return;
    };
    let place = super::widgets::agent_place(state, at);
    let min = [state.world_bounds[0], state.world_bounds[1]];
    if let Some(Object::Unit(u)) = state.objects.get_mut(&hero) {
        [u.x, u.y] = place;
        u.rel = Some(movement::relative(place, min));
        if let Some(m) = u.movement.as_mut() {
            m.origin = movement::relative(place, min);
            m.velocity = [0, 0];
        }
    }
    let Some(item) = scroll_of(state, hero) else {
        return;
    };
    let used_up = match state.objects.get_mut(&item) {
        Some(Object::Item(i)) => {
            i.charges -= 1;
            i.charges <= 0
        }
        _ => false,
    };
    if used_up {
        state.items.retain(|&i| i != item);
        if let Some(Object::Item(i)) = state.objects.remove(&item) {
            table::scroll_used(state, i.held, i.objects);
        }
    }
}

