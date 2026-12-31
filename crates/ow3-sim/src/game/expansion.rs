//! The melee AI's expansions (SPEC-0030, "The melee AI's expansions").

use std::collections::BTreeSet;

use super::{State, ai_town_halls, ai_town_mine, harvest, movement};

/// A place needs more gold than this.
const LEAST_GOLD: i32 = 600;
/// How far from the start a place may be, in a straight line.
const FARTHEST: f32 = 20000.0;
/// A hall of the player or an ally this near to the mine takes the place.
const HALL_NEAR: f32 = 1200.0;
/// The units looked at round the mine: enemies of a place, the foe.
const UNITS_NEAR: f32 = 1500.0;
/// The two mines of one place are nearer to each other than this.
const PAIR_NEAR: f32 = 1000.0;
/// How long a choice is kept.
const KEPT_FOR: f32 = 10.0;

/// The expansion place an AI has chosen.
#[derive(Clone, Copy, Debug)]
pub(super) struct Choice {
    /// Its number in the list of places.
    place: i32,
    mine: u32,
    /// The world clock of the tick it was made in.
    made: u32,
}

impl Choice {
    /// Its time moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        super::wrap::back(&mut self.made, by);
    }
}

/// The squared distance of two places.
fn squared(a: [u32; 2], b: [u32; 2]) -> f32 {
    let (dx, dy) = (
        f32::from_bits(a[0]) - f32::from_bits(b[0]),
        f32::from_bits(a[1]) - f32::from_bits(b[1]),
    );
    dx * dx + dy * dy
}

fn at(state: &State, h: u32) -> Option<[u32; 2]> {
    state.unit(Some(h)).map(|u| [u.x, u.y])
}

fn near(state: &State, h: u32, point: [u32; 2], range: f32) -> bool {
    at(state, h).is_some_and(|p| squared(p, point) <= range * range)
}

/// The blocks freed round the mine for the searches: this far from its centre block.
const FREED: i32 = 4;

/// The iterations and the length of the high-level path from `a` to `b` with
/// iteration limit `limit`, as in `GetCreepCamp`, the blocks round `mine` free
/// ("The blocks round the mine").
/// PROVISIONAL: up to 9 off the lengths of c-SEA-4 (93 for 96, 502 for 507): some blocks
/// near the Night Elf town are closed in the game and free here.
fn path(
    state: &mut State,
    a: [u32; 2],
    b: [u32; 2],
    mine: [u32; 2],
    limit: u32,
) -> Option<(u32, u32)> {
    let world = [state.world_bounds[0], state.world_bounds[1]];
    let cells = |p: [u32; 2]| {
        movement::relative(p, world).map(|c| ow3_math::mul(c, (1.0f32 / 32.0).to_bits()))
    };
    let (a, b, mine) = (cells(a), cells(b), cells(mine));
    state.grid.as_mut()?.with_free_blocks(mine, FREED, |grid| {
        crate::path::high_level_path_cost(grid, a, b, 1, limit)
    })
}

/// The gold mine places of the map, each its one or two mines: those with one mine
/// first, each kind in the order the mines were made.
/// PROVISIONAL: the order is concluded from the list of c-SEA-4; it decides ties and
/// the limits of the searches only.
fn places(state: &State) -> Vec<Vec<u32>> {
    let mut places: Vec<Vec<u32>> = Vec::new();
    for &h in &state.units {
        if !harvest::is_any_mine(state, h) {
            continue;
        }
        let pair = places.iter_mut().find(|p| {
            p.len() == 1 && at(state, p[0]).is_some_and(|point| near(state, h, point, PAIR_NEAR))
        });
        match pair {
            Some(place) => place.push(h),
            None => places.push(vec![h]),
        }
    }
    places.sort_by_key(Vec::len);
    places
}

/// The number and the first mine of the expansion place of `player`'s AI: the one kept
/// for 10.0 s, or a new choice.
fn chosen(state: &mut State, player: i32) -> Option<(i32, u32)> {
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    let gold = |state: &State, h: u32| {
        state
            .unit(Some(h))
            .filter(|u| u.alive)
            .map_or(0, |u| u.resources)
    };
    if let Some(c) = state.ai_expansions.get(&player).copied()
        && f32::from_bits(now) - f32::from_bits(c.made) < KEPT_FOR
        && gold(state, c.mine) > LEAST_GOLD
    {
        return Some((c.place, c.mine));
    }
    // The walk starts at the point half way between the AI's hall and its mine, its
    // captain's home (c-SEA-4: Night Elf (8800, -5984), Orc (9024, 8928)).
    let start = state.ai_captains.get(&player).copied()?;
    let friends: Vec<i32> = (0..12)
        .filter(|&p| p == player || state.setup.is_ally(player, p))
        .collect();
    let mut towns = BTreeSet::new();
    for &p in &friends {
        for town in 0..ai_town_halls(state, p).len() {
            towns.extend(ai_town_mine(state, p, town as i32));
        }
    }
    let mut limit = 5000;
    let (mut free, mut taken): (Option<(u32, i32, u32)>, _) = (None, None);
    let mut line: Option<(f32, i32, u32)> = None;
    for (n, mines) in places(state).into_iter().enumerate() {
        let (n, mine) = (n as i32, mines[0]);
        if mines.iter().map(|&m| gold(state, m)).sum::<i32>() <= LEAST_GOLD
            || towns
                .iter()
                .any(|&t| at(state, t).is_some_and(|p| near(state, mines[0], p, PAIR_NEAR)))
        {
            continue;
        }
        let Some(point) = at(state, mine) else {
            continue;
        };
        let distance = squared(start, point);
        if distance > FARTHEST * FARTHEST {
            continue;
        }
        let around: Vec<(i32, bool)> = state
            .units
            .iter()
            .filter_map(|&h| {
                let u = state.unit(Some(h)).filter(|u| u.alive && !u.hidden)?;
                let hall = u.type_id == i32::from_be_bytes(*b"ugol")
                    || state
                        .data
                        .units
                        .get(&u.type_id)
                        .is_some_and(|t| t.classes.iter().any(|c| c == "townhall"));
                let hall = hall && near(state, h, point, HALL_NEAR);
                near(state, h, point, UNITS_NEAR).then_some((u.owner, hall))
            })
            .collect();
        if around
            .iter()
            .any(|(owner, hall)| *hall && friends.contains(owner))
        {
            continue;
        }
        let found = path(state, start, point, point, limit);
        let Some((iterations, length)) = found else {
            if line.is_none_or(|(d, ..)| distance < d) {
                line = Some((distance, n, mine));
            }
            continue;
        };
        let enemy = around
            .iter()
            .any(|(owner, _)| (0..12).contains(owner) && !friends.contains(owner));
        let slot = if enemy {
            &mut taken
        } else {
            limit = limit.min(iterations + 100);
            &mut free
        };
        if slot.is_none_or(|(l, ..)| length < l) {
            *slot = Some((length, n, mine));
        }
    }
    let choice = free
        .or(taken)
        .map(|(_, n, mine)| (n, mine))
        .or(line.map(|(_, n, mine)| (n, mine)));
    match choice {
        Some((place, mine)) => {
            let made = state.move_clock;
            state
                .ai_expansions
                .insert(player, Choice { place, mine, made });
        }
        None => {
            state.ai_expansions.remove(&player);
        }
    }
    choice
}

/// `GetNextExpansion()` of `player`'s AI: the number of its expansion place, or -1.
pub(super) fn next_expansion(state: &mut State, player: i32) -> i32 {
    chosen(state, player).map_or(-1, |(place, _)| place)
}

/// `GetExpansionFoe()` of `player`'s AI: the unit of no friend with the shortest path to
/// the mine of its expansion place (c-SEA-4: nfrp 39366 at 292.598083, 14 against 18, 15
/// and 20).
/// PROVISIONAL: hidden units are taken to be the ones left out.
pub(super) fn expansion_foe(state: &mut State, player: i32) -> Option<u32> {
    let (_, mine) = chosen(state, player)?;
    let point = at(state, mine)?;
    let mut limit = 128;
    let mut best: Option<(u32, u32)> = None;
    for h in state.units.clone() {
        let foe = state.unit(Some(h)).is_some_and(|u| {
            u.alive
                && !u.hidden
                && u.owner != player
                && u.owner != movement::NEUTRAL_PASSIVE
                && !state.setup.is_ally(player, u.owner)
        });
        if !foe || !near(state, h, point, UNITS_NEAR) {
            continue;
        }
        let Some(from) = at(state, h) else { continue };
        let Some((iterations, length)) = path(state, point, from, point, limit) else {
            continue;
        };
        if best.is_none_or(|(l, _)| length < l) {
            best = Some((length, h));
            limit = limit.min(iterations + 32);
        }
    }
    best.map(|(_, h)| h)
}
