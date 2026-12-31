//! Casting abilities (SPEC-0035, SPEC-0037), and stuns.
//!
//! An order of the ability's order string on a target in range (`Rng`
//! of the ability's level plus both collision sizes, the range test of
//! SPEC-0019) starts the cast at once; out of range the caster first
//! walks into range (`game::movement`, `Order::Cast`). An ability without
//! a target starts at once. The effect comes `castpt` after the start:
//! the mana is paid then and the cooldown starts there. The order stays
//! `castbsw` after the effect, then ends. An order while the cooldown
//! runs, or without the mana, does nothing.
//!
//! The effects: Holy Light heals a friendly unit by `DataA`; storm bolt
//! launches a homing missile that does `DataA` of spell damage and stuns
//! for `Dur` (`HeroDur` for heroes); thunder clap does `DataA` to the
//! enemy ground units within `Area` and slows their attacks by `DataD`
//! for `Dur`. A stunned unit stands, does not attack and its order reads
//! 851973; its order comes back 0.01 s after the end of its duration.
//!
//! PROVISIONAL: turning before a cast, the reaction delay and what
//! interrupts a cast are open (SPEC-0035); the slow of movement by
//! thunder clap is not measured and not done.

use std::cell::RefCell;
use std::rc::Rc;

use ow3_jass::vm::Vm;
use ow3_math::natives::{cos, sin};
use ow3_math::{add, div, mul, sub};

use super::movement::{self, CELL};
use super::{Object, State};
use crate::data::is_hero;

/// What an ability is cast on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Aim {
    Friend,
    Enemy,
    Nothing,
    /// A point on the ground (SPEC-0043).
    Point,
}

/// The abilities that can be cast, by their order string: the base
/// ability, the order id and what it is cast on.
const ABILITY_ORDERS: [(&str, [u8; 4], i32, Aim); 30] = [
    ("ensnare", *b"Aens", 852_106, Aim::Enemy),
    ("blizzard", *b"AHbz", 852_089, Aim::Point),
    ("waterelemental", *b"AHwe", 852_097, Aim::Nothing),
    ("divineshield", *b"AHds", 852_090, Aim::Nothing),
    ("shockwave", *b"AOsh", 852_125, Aim::Enemy),
    ("holybolt", *b"AHhb", 852_092, Aim::Friend),
    ("thunderbolt", *b"AHtb", 852_095, Aim::Enemy),
    ("thunderclap", *b"AHtc", 852_096, Aim::Nothing),
    ("windwalk", *b"AOwk", 852_129, Aim::Nothing),
    ("mirrorimage", *b"AOmi", 852_123, Aim::Nothing),
    ("stomp", *b"AOws", 852_127, Aim::Nothing),
    ("chainlightning", *b"AOcl", 852_119, Aim::Enemy),
    ("healingwave", *b"AOhw", 852_501, Aim::Friend),
    ("frostnova", *b"AUfn", 852_226, Aim::Enemy),
    ("manaburn", *b"AEmb", 852_179, Aim::Enemy),
    ("deathcoil", *b"AUdc", 852_100, Aim::Enemy),
    ("entanglingroots", *b"AEer", 852_171, Aim::Enemy),
    ("flamestrike", *b"AHfs", 852_488, Aim::Point),
    ("impale", *b"AUim", 852_555, Aim::Point),
    ("fanofknives", *b"AEfk", 852_526, Aim::Nothing),
    ("carrionswarm", *b"AUcs", 852_218, Aim::Point),
    ("shadowstrike", *b"AEsh", 852_527, Aim::Enemy),
    ("earthquake", *b"AOeq", 852_121, Aim::Point),
    ("whirlwind", *b"AOww", 852_128, Aim::Nothing),
    ("avatar", *b"AHav", 852_086, Aim::Nothing),
    ("resurrection", *b"AHre", 852_094, Aim::Nothing),
    ("animatedead", *b"AUan", 852_217, Aim::Nothing),
    ("deathanddecay", *b"AUdd", 852_221, Aim::Point),
    ("starfall", *b"AEsf", 852_183, Aim::Nothing),
    ("tranquility", *b"AEtq", 852_184, Aim::Nothing),
];

/// The time from the end of a stun to its order coming back (0.01 s).
const STUN_BACK: u32 = 0x3C23_D70A;

/// Ticks a summon lives over its duration (SPEC-0044).
const SUMMON_OVER: u64 = 6;

/// The order id a stunned unit reads (SPEC-0037).
pub const ORDER_STUNNED: i32 = 851_973;

/// A cast in progress, or the ability a unit walks to cast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Casting {
    pub(super) order_id: i32,
    ability: i32,
    level: i32,
    target: Option<u32>,
    /// The ticks of the effect and of the end of the order; `None` while
    /// the caster walks into range.
    pub(super) effect_at: Option<u64>,
    end_at: u64,
    /// The queue time of the effect: the start's time plus the cast point.
    pub(super) effect_q: u32,
    /// It ends with its channel, by a timer of that, not by its backswing.
    channels: bool,
    /// The point of a point spell.
    pub(super) point: Option<[u32; 2]>,
}

impl Casting {
    /// A walk or turn to `target` to use an item's `ability` on it.
    pub(super) fn of_item(ability: i32, order_id: i32, target: u32) -> Casting {
        Casting {
            order_id,
            ability,
            level: 1,
            target: Some(target),
            effect_at: None,
            end_at: 0,
            effect_q: 0,
            channels: false,
            point: None,
        }
    }
}

/// The ability of unit `h` that order `name` casts: the ability, its
/// level, the order id and what it is cast on.
fn ability_for(state: &State, h: u32, name: &str) -> Option<(i32, i32, i32, Aim)> {
    let &(_, base, order_id, aim) = ABILITY_ORDERS
        .iter()
        .find(|(n, _, _, _)| n.eq_ignore_ascii_case(name))?;
    let base = i32::from_be_bytes(base);
    let u = state.unit(Some(h))?;
    let data = state.data.units.get(&u.type_id)?;
    data.abilities
        .iter()
        .chain(&data.hero_abilities)
        .copied()
        .filter(|&a| a == base || state.data.abilities.get(&a).is_some_and(|d| d.code == base))
        .map(|a| (a, super::heroes::ability_level(state, u, a)))
        .find(|&(_, level)| level > 0)
        .map(|(a, level)| (a, level, order_id, aim))
}

/// The numbers of level `level` of `ability`.
fn numbers(state: &State, ability: i32, level: i32) -> crate::data::AbilityLevel {
    state
        .data
        .abilities
        .get(&ability)
        .and_then(|a| a.per_level.get((level - 1).max(0) as usize))
        .copied()
        .unwrap_or_default()
}

/// The reach in cells of `h`'s cast on `target`: the ability's range plus
/// both collision sizes.
pub(super) fn reach(state: &State, h: u32, target: u32) -> Option<u32> {
    let c = state.unit(Some(h))?.casting?;
    let range = numbers(state, c.ability, c.level).range;
    let collision = |x: u32| {
        state
            .unit(Some(x))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(0, |t| t.collision)
    };
    Some(mul(add(add(range, collision(h)), collision(target)), CELL))
}

/// Whether `h` is within the reach of its cast on `target`, standing at `at`.
fn within(state: &State, h: u32, target: u32, at: [u32; 2]) -> bool {
    let (Some(u), Some(reach)) = (state.unit(Some(h)), reach(state, h, target)) else {
        return false;
    };
    let (dx, dy) = (mul(sub(at[0], u.x), CELL), mul(sub(at[1], u.y), CELL));
    f32::from_bits(add(mul(dx, dx), mul(dy, dy))) <= f32::from_bits(mul(reach, reach))
}

/// Whether `h` may cast `ability` of `level` now: not cooling down, with
/// the mana, not stunned.
fn ready(state: &State, h: u32, ability: i32, level: i32) -> bool {
    let tick = state.ticks;
    let Some(u) = state.unit(Some(h)) else {
        return false;
    };
    let cooling = u.ready.iter().any(|&(a, at)| a == ability && at > tick);
    let mana = f32::from_bits(u.mana.value());
    !cooling && mana >= numbers(state, ability, level).cost as f32 && !stunned(state, h)
}

/// Order `name` of unit `h` on `target`: `None` when it is not the order
/// of an ability, else whether the unit took it.
pub(super) fn order(state: &mut State, h: u32, name: &str, target: u32) -> Option<bool> {
    let known = ABILITY_ORDERS
        .iter()
        .any(|(n, _, _, _)| n.eq_ignore_ascii_case(name));
    let Some((ability, level, order_id, aim)) = ability_for(state, h, name) else {
        return known.then_some(false);
    };
    // The same spell again before the effect of its cast is taken and
    // changes nothing (as for a point spell, SPEC-0043; c-RZJ-1: the
    // Paladin's Holy Light ordered again at 2001, effect at 2033).
    // PROVISIONAL: measured for Blizzard; whatever the new target.
    if state
        .unit(Some(h))
        .and_then(|u| u.casting)
        .is_some_and(|c| c.ability == ability && c.effect_at.is_none_or(|e| e > state.ticks))
    {
        super::table::spell_ordered_again(state);
        return Some(true);
    }
    let owner = state.unit(Some(h))?.owner;
    let fits = state.unit(Some(target)).is_some_and(|t| {
        t.alive
            && match aim {
                Aim::Friend => !movement::enemies(state, owner, t.owner),
                Aim::Enemy => movement::enemies(state, owner, t.owner),
                Aim::Nothing | Aim::Point => false,
            }
    });
    if !fits || !ready(state, h, ability, level) {
        return Some(false);
    }
    end_wind_walk(state, h, ability);
    end_hold(state, h);
    let casting = Casting {
        order_id,
        ability,
        level,
        target: Some(target),
        effect_at: None,
        end_at: 0,
        effect_q: 0,
        channels: false,
        point: None,
    };
    let set = |state: &mut State| {
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.casting = Some(casting);
        }
    };
    set(state);
    let reach = reach(state, h, target).unwrap_or(0);
    let (here, there) = (
        movement::position_of(state, h)?,
        movement::position_of(state, target)?,
    );
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let tick = state.ticks;
    let in_range = movement::in_range(
        movement::relative(here, min),
        movement::relative(there, min),
        reach,
    );
    // In range and turned within 0.2 to the target, the cast starts at once
    // (SPEC-0035, verification 2); else the unit first stops and turns to
    // it, and the cast starts when turned (c-RZH-1: the Storm Bolt).
    if in_range && movement::turned_to(state, h, there) {
        movement::stop(state, h);
        set(state);
        state.table.cast_at_once = true;
        super::table::spell_ordered(state, h, false);
        start(state, h, tick);
    } else if in_range {
        // A walker stops where it is (c-RZJ-1: the Paladin's Holy Light
        // at 7802, a stop commit in that tick).
        movement::freeze_now(state, h);
        movement::stop(state, h);
        set(state);
        if !movement::cast_order(state, h, target, order_id) {
            return Some(false);
        }
        set(state);
        // Turning to the target is a new goal with a walk (c-SAK-1: 2501).
        super::table::spell_ordered(state, h, true);
    } else {
        // Out of range a walker also stops at the order and walks on from
        // its next update (c-SAK-1: the Mountain King's Storm Bolt at 500,
        // standing 502 to 505).
        movement::freeze_now(state, h);
        if movement::cast_order(state, h, target, order_id) {
            set(state);
            super::table::spell_ordered(state, h, true);
        } else {
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.casting = None;
            }
            return Some(false);
        }
    }
    Some(true)
}

/// Order `name` of unit `h` without a target: `None` when it is not the
/// order of such an ability, else whether the unit took it.
pub(super) fn immediate_order(state: &mut State, h: u32, name: &str) -> Option<bool> {
    let (ability, level, order_id, aim) = ability_for(state, h, name)?;
    if aim != Aim::Nothing || !ready(state, h, ability, level) {
        return Some(false);
    }
    // The objects of a cast ordered without a target come before the end
    // of a Wind Walk (c-SAK-1: the Blademaster's Mirror Image at 7101).
    // PROVISIONAL: read for Mirror Image only.
    let code = base_code(state, ability);
    if ![*b"AHds", *b"AOwk", *b"AOww"].contains(&code.to_be_bytes()) {
        super::table::immediate_ordered(state, h);
    }
    end_wind_walk(state, h, ability);
    // Divine Shield takes effect in the tick of the order, with no cast
    // time, and the caster is left with no order (SPEC-0045; c-RZJ-1:
    // the Paladin at 4801).
    if base_code(state, ability) == i32::from_be_bytes(*b"AHds") {
        let order = super::table::divine_shield_ordered(state, h);
        movement::stop(state, h);
        let c = Casting {
            order_id,
            ability,
            level,
            target: None,
            effect_at: None,
            end_at: 0,
            effect_q: 0,
            channels: false,
            point: None,
        };
        let mut deferred = Vec::new();
        effect(state, h, &c, &mut deferred);
        // No target check of his runs until his next order (SPEC-0045, "The
        // Paladin's own target checks"; c-RZJ-1: none from 4802 to 4901).
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.attack_move = None;
            u.checks_off = true;
        }
        // The order goes after the effect and the attackers' objects.
        state.table.defer(order, "script immediate order");
        return Some(true);
    }
    // Bladestorm as well: its effect in the order's tick, the attack the
    // hero had ending, the order freed after the effect's objects
    // (c-SBW-1: the Blademaster at 4.499912, hub #10).
    if code == i32::from_be_bytes(*b"AOww") {
        let order = super::table::divine_shield_ordered(state, h);
        movement::stop(state, h);
        // His attack order ends with it: no goal at his backswing's end
        // (c-SBW-1: none at 4.68).
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.movement = None;
        }
        let c = Casting {
            order_id,
            ability,
            level,
            target: None,
            effect_at: None,
            end_at: 0,
            effect_q: 0,
            channels: false,
            point: None,
        };
        let mut deferred = Vec::new();
        effect(state, h, &c, &mut deferred);
        // No target check of his own until a hit or an order (c-SBW-1: his
        // acquisition at 4.73, after a kobold's hit).
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.checks_off = true;
        }
        state.table.defer(order, "script immediate order");
        return Some(true);
    }
    // Wind Walk too, ending the order the unit had (SPEC-0040; c-SAK-1:
    // the Blademaster's attack-move ended at 400).
    // PROVISIONAL: refused while it lasts (c-SAK-1: the script's orders
    // between 400 and 4400 were not accepted, the next at 4501 was).
    let lasts = state
        .unit(Some(h))
        .and_then(|u| u.wind_walk)
        .is_some_and(|w| w.on(state.ticks));
    if base_code(state, ability) == i32::from_be_bytes(*b"AOwk") && lasts {
        return Some(false);
    }
    if base_code(state, ability) == i32::from_be_bytes(*b"AOwk") {
        // A walker stops with a commit (c-SAK-1: the Blademaster at 4501).
        movement::freeze_now(state, h);
        movement::stop(state, h);
        let c = Casting {
            order_id,
            ability,
            level,
            target: None,
            effect_at: None,
            end_at: 0,
            effect_q: 0,
            channels: false,
            point: None,
        };
        let mut deferred = Vec::new();
        effect(state, h, &c, &mut deferred);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.attack_move = None;
        }
        return Some(true);
    }
    movement::stop(state, h);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.casting = Some(Casting {
            order_id,
            ability,
            level,
            target: None,
            effect_at: None,
            end_at: 0,
            effect_q: 0,
            channels: false,
            point: None,
        });
    }
    let tick = state.ticks;
    start(state, h, tick);
    Some(true)
}

/// Order `name` of unit `h` on the point `at`: `None` when it is not the
/// order of a point spell, else whether the unit took it. In range and
/// turned within 0.2 to the point the cast starts at once; else the unit
/// walks into range and turns to it (SPEC-0043, as SPEC-0035 for a unit).
///
/// PROVISIONAL: the reach of a point spell is taken as its range (c-RZJ-1:
/// the Archmage 826 from the point walked on at 517).
pub(super) fn point_order(state: &mut State, h: u32, name: &str, at: [u32; 2]) -> Option<bool> {
    let (ability, level, order_id, aim) = ability_for(state, h, name)?;
    if aim != Aim::Point || !ready(state, h, ability, level) {
        return Some(false);
    }
    end_wind_walk(state, h, ability);
    // The same spell again while its cast runs to the effect is taken and
    // changes nothing, whatever its point; during the channel it is
    // refused (SPEC-0043, edge cases; c-RZJ-1: blizzard ordered again at
    // 600).
    if let Some(c) = state
        .unit(Some(h))
        .and_then(|u| u.casting)
        .filter(|c| c.ability == ability)
        && let Some(e) = c.effect_at
    {
        if e > state.ticks {
            // It takes one object, kept (c-RZJ-1: the Blizzard ordered
            // again at 3.0).
            super::table::spell_ordered_again(state);
            return Some(true);
        }
        if state.ticks < c.end_at {
            return Some(false);
        }
    }
    end_hold(state, h);
    let casting = Casting {
        order_id,
        ability,
        level,
        target: None,
        effect_at: None,
        end_at: 0,
        effect_q: 0,
        channels: false,
        point: Some(at),
    };
    let set = |state: &mut State| {
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.casting = Some(casting);
            // Its attack-move ends with the order (c-SEA-4: the Blood Mage's
            // second Flame Strike, no walk after 191.670456).
            u.attack_move = None;
        }
    };
    let here = movement::position_of(state, h)?;
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let in_range = movement::in_range(
        movement::relative(here, min),
        movement::relative(at, min),
        mul(numbers(state, ability, level).range, CELL),
    );
    let tick = state.ticks;
    if in_range && movement::turned_to(state, h, at) {
        movement::stop(state, h);
        set(state);
        // Its objects before the cast's start (SPEC-0024).
        super::table::spell_point_ordered(state, h, true);
        start(state, h, tick);
        flame_mover(state, h, ability);
        return Some(true);
    } else {
        if in_range {
            movement::stop(state, h);
        }
        if !movement::cast_point_order(state, h, order_id, at) {
            return Some(false);
        }
        set(state);
    }
    // Its objects (SPEC-0024; c-RZJ-1: the Blizzard order of 2.5).
    super::table::spell_point_ordered(state, h, false);
    // Walking to it, its Flame Strike's mover comes 0.01 s after the cast
    // starts (c-SEA-4: the Blood Mage, start 181.162399, mover 181.172287).
    state.flame_pending.insert(h);
    Some(true)
}

/// A Flame Strike's order makes a point mover 0.01 s after it, aimed at
/// the point to arrive in the caster's cast point; its five objects go
/// 5.0 s after the arrival (c-SBH-1: 2.51, freed at 7.81).
/// PROVISIONAL: what the mover is for is not read.
fn flame_mover(state: &mut State, h: u32, ability: i32) {
    if base_code(state, ability) != i32::from_be_bytes(*b"AHfs") {
        return;
    }
    let Some(u) = state.unit(Some(h)) else {
        return;
    };
    let owner = u.owner;
    let point = state.data.units.get(&u.type_id).map_or(0, |t| t.cast_point);
    let q = add(
        state.event_time.unwrap_or_else(|| state.timers.time()),
        0.01f32.to_bits(),
    );
    let at = tick_of(state, q);
    state.bounces.push(Bounce {
        caster: h,
        owner,
        kind: BounceKind::Mover,
        target: h,
        at,
        amount: 0,
        factor: point,
        left: 1,
        area: 0.0,
        hit: Vec::new(),
        point: [0, 0],
        q,
        times: [0; 3],
    });
}

/// An order of a spell on a unit or a point ends a hold position, one
/// without a target keeps it (c-SBJ-1: the Crypt Lord after Impale runs
/// from his attackers; c-SBK-1: the Warden after Fan of Knives does not).
fn end_hold(state: &mut State, h: u32) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.holding = false;
    }
}

/// The reach in cells of `h`'s cast on a point (`point_order`).
pub(super) fn point_reach(state: &State, h: u32) -> u32 {
    let Some(u) = state.unit(Some(h)) else {
        return 0;
    };
    let range = u
        .casting
        .map_or(0, |c| numbers(state, c.ability, c.level).range);
    mul(range, CELL)
}

/// Blizzard (SPEC-0043): wave `k` of `DataA` falls `180 + 200 * (k - 1)`
/// ticks after the effect; the channel ends 21 ticks after the last one.
const FIRST_WAVE: u64 = 180;
const WAVE_EVERY: u64 = 200;
const CHANNEL_AFTER: u64 = 21;

/// The waves of a channeled point spell of `h`, `since` ticks after its
/// effect: every unit nearer the point than `Area` plus its collision
/// takes `min(DataB, DataF / n)` of the `n` units hit, a building
/// `DataD` of it (SPEC-0043).
///
/// PROVISIONAL: paused units take every wave; whether buildings count in
/// `n` and whether the caster is hit are open.
fn waves(s: &State, h: u32, c: &Casting, since: u64, deferred: &mut Vec<Deferred>) {
    let base = s
        .data
        .abilities
        .get(&c.ability)
        .map_or(c.ability, |a| a.code);
    if &base.to_be_bytes() != b"AHbz" {
        return;
    }
    let n = numbers(s, c.ability, c.level);
    let count = f32::from_bits(n.data[0]) as u64;
    if since < FIRST_WAVE || (since - FIRST_WAVE) % WAVE_EVERY != 0 {
        return;
    }
    if (since - FIRST_WAVE) / WAVE_EVERY >= count {
        return;
    }
    let Some(point) = c.point else {
        return;
    };
    let hit: Vec<(u32, bool)> = s
        .units
        .iter()
        .filter_map(|&o| {
            let Some(Object::Unit(u)) = s.objects.get(&o) else {
                return None;
            };
            let t = s.data.units.get(&u.type_id)?;
            if !u.alive || u.hidden {
                return None;
            }
            let (dx, dy) = (sub(u.x, point[0]), sub(u.y, point[1]));
            let reach = add(n.area, t.collision);
            let near =
                f32::from_bits(add(mul(dx, dx), mul(dy, dy))) < f32::from_bits(mul(reach, reach));
            near.then_some((o, t.building))
        })
        .collect();
    if hit.is_empty() {
        return;
    }
    // In the grid order of the pass (SPEC-0019; c-RZJ-1: the wave of 15.7,
    // footman 5 hit third).
    let order = movement::call_order(s, hit.iter().map(|h| h.0).collect());
    let hit: Vec<(u32, bool)> = order
        .into_iter()
        .filter_map(|o| hit.iter().find(|h| h.0 == o).copied())
        .collect();
    let order_hit: Vec<u32> = hit.iter().map(|h| h.0).collect();
    let share = div(n.data_f, ow3_math::i2r(hit.len() as i32));
    let each = if f32::from_bits(share) < f32::from_bits(n.data[1]) {
        share
    } else {
        n.data[1]
    };
    // The wave's queue time, the effect's plus its ticks (c-RZJ-1:
    // 4.139997, 180 ticks after the effect of 3.239998).
    let wave_q = add(c.effect_q, (since as f32 * 0.005).to_bits());
    let any = !hit.is_empty();
    for (target, building) in hit {
        // Each unit hit takes the wave's short buff, taken off 0.99 s on.
        deferred.push(Deferred::BlizzardHit {
            target,
            end: add(wave_q, BLIZZARD_BUFF),
        });
        deferred.push(Deferred::Damage {
            caster: h,
            target,
            amount: if building { mul(each, n.data_d) } else { each },
            call: Some((point, n.area)),
            slow: None,
            at: Some(wave_q),
            fog: None,
            later_calls: true,
        });
    }
    // A wave that hits makes or restarts the caster's fog modifier (1757).
    if any && let Some(Deferred::Damage { fog, .. }) = deferred.last_mut() {
        *fog = Some((h, wave_q));
    }
    // Each unit hit responds, then one call for the wave (as a
    // Shockwave's step; c-RZJ-1: the wave of 15.699999).
    if any {
        deferred.push(Deferred::Calls {
            caster: h,
            targets: order_hit,
            centre: point,
            area: n.area,
            at: wave_q,
        });
    }
}

/// A Blizzard's shard sets, made at its effect and again every 1.0 s of
/// its timer: a shuffle of the 6 wave indices by 5 draws of the script
/// generator, then 13 of game generator 4 for the shards' offsets
/// (c-RZJ-1 at 3.24, 4.24, ... 8.24: one set per wave, 0.9 s before its
/// hits). PROVISIONAL: the values are not used here, only drawn.
fn blizzard_shards(s: &mut State) {
    for _ in 0..5 {
        s.random.step();
    }
    for _ in 0..13 {
        s.game_random[4].step();
    }
}

/// How long a Blizzard wave's buff stays on a unit it hits (0.99 s).
const BLIZZARD_BUFF: u32 = 0x3F7D_70A4;

/// The cast of `h` starts in tick `tick`: the effect `castpt` later.
pub(super) fn start(state: &mut State, h: u32, tick: u64) {
    super::table::cast_started(state, h);
    if state.flame_pending.remove(&h)
        && let Some(c) = state.unit(Some(h)).and_then(|u| u.casting)
    {
        flame_mover(state, h, c.ability);
    }
    let Some(u) = state.unit(Some(h)) else {
        return;
    };
    let (point, backswing) = state
        .data
        .units
        .get(&u.type_id)
        .map_or((0, 0), |t| (t.cast_point, t.cast_backswing));
    // Fan of Knives has no cast point: its effect comes in the order's
    // tick (SPEC-0041; c-SBK-1: 4.499912).
    let knives = u.casting.is_some_and(|c| {
        state
            .data
            .abilities
            .get(&c.ability)
            .map_or(c.ability, |a| a.code)
            == i32::from_be_bytes(*b"AEfk")
    });
    // Avatar too, and its order ends with the effect (c-SBV-1: 4.499912).
    let avatar = u
        .casting
        .is_some_and(|c| base_code(state, c.ability) == i32::from_be_bytes(*b"AHav"));
    let knives = knives || avatar;
    // A Town Portal scroll's is its own cast time (c-SEA-4: 5.0 s from 268.278412).
    let portal = u.casting.filter(|c| c.ability == super::portal::ABILITY);
    let point = portal.map_or(point, |c| numbers(state, c.ability, c.level).cast);
    let point = if knives { 0 } else { point };
    // A cast point between ticks lands in the tick that holds it (SPEC-0041:
    // the death knight's 0.452, 90.4 ticks, at `o + 91`).
    let exact = f64::from(f32::from_bits(point)) * 200.0;
    let effect = if knives {
        tick
    } else if portal.is_some() {
        // The tick that holds its queue time, the drift of the clock counted
        // (c-SEA-4: 273.277649).
        let end = add(
            state.event_time.unwrap_or_else(|| state.timers.time()),
            point,
        );
        tick_of(state, end)
    } else if exact - exact.floor() > 0.01 {
        tick + exact.ceil() as u64
    } else {
        tick + super::attack::ticks(point)
    };
    // A channel ends after its last wave (SPEC-0043).
    let channel = u.casting.and_then(|c| {
        let base = state
            .data
            .abilities
            .get(&c.ability)
            .map_or(c.ability, |a| a.code);
        (&base.to_be_bytes() == b"AHbz")
            .then(|| {
                let waves = f32::from_bits(numbers(state, c.ability, c.level).data[0]) as u64;
                FIRST_WAVE + WAVE_EVERY * waves.saturating_sub(1) + CHANNEL_AFTER
            })
            // A Flame Strike's order ends at its landing (SPEC-0039).
            .or_else(|| {
                (&base.to_be_bytes() == b"AHfs")
                    .then(|| super::attack::ticks(numbers(state, c.ability, c.level).cast))
            })
            .or_else(|| (avatar || portal.is_some()).then_some(0))
            // A Cannibalize lasts at most its Dur, ending earlier at full life
            // (SPEC-0051).
            .or_else(|| {
                (&base.to_be_bytes() == b"Acan")
                    .then(|| super::attack::ticks(numbers(state, c.ability, c.level).duration))
            })
            // A Tranquility's Dur (c-SBY-1: 30 s, hub #11).
            .or_else(|| {
                (&base.to_be_bytes() == b"AEtq")
                    .then(|| super::attack::ticks(numbers(state, c.ability, c.level).duration))
            })
            // A Starfall's Dur (c-SBY-1: 45 s, hub #11).
            .or_else(|| {
                (&base.to_be_bytes() == b"AEsf")
                    .then(|| super::attack::ticks(numbers(state, c.ability, c.level).duration))
            })
            // A Death and Decay's Dur + 0.1 (c-SBX-1: 35.1 s).
            .or_else(|| {
                (&base.to_be_bytes() == b"AUdd").then(|| {
                    super::attack::ticks(add(
                        numbers(state, c.ability, c.level).duration,
                        0.1f32.to_bits(),
                    ))
                })
            })
            // An Earthquake's channel lasts Dur from its effect (c-SBW-1: 25 s).
            .or_else(|| {
                (&base.to_be_bytes() == b"AOeq")
                    .then(|| super::attack::ticks(numbers(state, c.ability, c.level).duration))
            })
            // An Impale's at its wave's time (DataB) + 0.1 after its effect
            // (c-SBJ-1: 0.4 s, 7.299809).
            .or_else(|| {
                (&base.to_be_bytes() == b"AUim").then(|| {
                    let wave = numbers(state, c.ability, c.level).data[1];
                    super::attack::ticks(add(wave, 0.1f32.to_bits()))
                })
            })
    });
    let effect_q = add(
        state.event_time.unwrap_or_else(|| state.timers.time()),
        point,
    );
    let end = effect + channel.unwrap_or_else(|| super::attack::ticks(backswing));
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(c) = u.casting.as_mut()
    {
        c.effect_at = Some(effect);
        c.effect_q = effect_q;
        c.channels = channel.is_some();
        c.end_at = end;
    }
}

/// Unit `h` is stunned for `duration` seconds from the queue time `at`, or
/// longer if it already is (SPEC-0037): it stops at once. The stun ends
/// on a timer of the queue, and its order comes back on a timer of 0.01 s
/// from that expiry, in the tick whose end that time does not pass.
pub(super) fn stun(state: &mut State, h: u32, source: u32, duration: u32, at: u32, impact: bool) {
    let back = add(add(at, duration), STUN_BACK);
    let (mut tick, mut clock) = (state.ticks, state.move_clock);
    while f32::from_bits(back) > f32::from_bits(add(clock, crate::timers::TICK)) {
        clock = add(clock, crate::timers::TICK);
        tick += 1;
    }
    // The tick its end passes, for the objects of the stun (SPEC-0024).
    let end = add(at, duration);
    let (mut end_tick, mut clock) = (state.ticks, state.move_clock);
    while f32::from_bits(end) > f32::from_bits(add(clock, crate::timers::TICK)) {
        clock = add(clock, crate::timers::TICK);
        end_tick += 1;
    }
    // Dead of the hit: only the objects kept to the stun's end.
    if state.unit(Some(h)).is_some_and(|u| !u.alive) {
        super::table::stunned_dead(state, h, end_tick);
        return;
    }
    // A swing under way is lost: its hit never comes (c-RZH-1: creep 8,
    // swinging at footman 5 when the bolt of 4.715 stunned it; c-SAK-1:
    // gnoll 11 at the bash of 15.748).
    let clock = f32::from_bits(state.move_clock);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && u.attack.is_some_and(|a| {
            f32::from_bits(a.swing_q) <= clock
                && a.hit_at.is_some_and(|t| f32::from_bits(t) > clock)
        })
    {
        u.stun_dropped_acquired = u.attack.is_some_and(|a| a.order_id == 0);
        u.attack = None;
    }
    // The stun clears an acquired target: the attack record and the chase
    // go, the walk is given up, and the unit is idle at its order's return
    // (c-SBI-1: War Stomp's four creeps at 4.970000; c-SAK-1: kobold 10 at
    // 3.695). Not a target that is the stunner itself (c-SAK-1: creep 1048701
    // on the Mountain King, bashed at 8552, kept him; PROVISIONAL: inferred
    // from the rows).
    let acquired = state.unit(Some(h)).is_some_and(|u| {
        u.attack
            .is_some_and(|a| a.order_id == 0 && a.target != source)
            || u.movement.is_some_and(|m| {
                matches!(m.order, movement::Order::Attack { target } if target != source)
                    && m.order_id() == 0
                    && m.ordered()
            })
    });
    if acquired {
        super::table::walk_dropped(state, h);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.stun_dropped_acquired = true;
            u.attack = None;
            u.movement = None;
        }
    }
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && u.stunned_until.is_none_or(|t| t <= tick)
    {
        u.stunned_until = Some(tick);
        u.stun_back = Some(back);
        u.stunner = Some(source);
    }
    if state
        .unit(Some(h))
        .is_some_and(|u| u.stunned_until == Some(tick))
    {
        super::table::stun_ticks(state, h, end_tick, tick, end);
    }
    // A missile's impact at the end of the tick stops it where it is then
    // (c-SAK-1: gnoll 16 at the bolt of 2615); a melee hit, at the start of
    // the tick (c-RXD-1: worker 5's bash).
    movement::stand_still(state, h, impact.then_some(at));
    // Its order goes on after the stun with a new path (c-RXD-1: worker 5
    // stunned in 4337, new path at its update of 4741).
    state.drop_path(h);
}

/// A shockwave under way (SPEC-0047): from `origin` along `direction`,
/// started at tick `start`, the units it hit.
#[derive(Clone, Debug, PartialEq)]
pub struct Wave {
    caster: u32,
    owner: i32,
    origin: [u32; 2],
    direction: [u32; 2],
    start: u64,
    /// The queue time of its start, the effect's.
    start_q: u32,
    /// Its objects, freed as a missile's after its last step.
    objects: Vec<u32>,
    /// The radius of its circle, its first distance and its length.
    area: u32,
    length: u32,
    amount: u32,
    hit: Vec<u32>,
}

/// The wave moves 105 every 20 ticks (1050 a second) and has a last
/// update at its end (SPEC-0047).
const WAVE_EVERY_TICKS: u64 = 20;
/// 0.1 s, the wave's step on its timer.
const WAVE_STEP_TIME: u32 = 0x3DCC_CCCD;
const WAVE_STEP: f32 = 105.0;
const WAVE_SPEED: f32 = 1050.0;

/// The tick of the last update of `w`, counted from its start: its
/// length at its speed (800 -> 152).
fn wave_end(w: &Wave) -> u64 {
    (f32::from_bits(w.length) / WAVE_SPEED * 200.0) as u64
}

/// Creep `h` casts its spell `ability` of `level` on `target` without
/// moving (SPEC-0047): the effect and the end of the order come after its
/// cast point and backswing. Not turned within 0.2 to the target, it first
/// turns and starts at the update at which it is (SPEC-0035; c-RZJ-1: the
/// Ogre Lord ordered at 2423, turned at 2425, started at 2431).
pub(super) fn creep_cast(state: &mut State, h: u32, ability: i32, level: i32, target: u32) {
    let order_id = ABILITY_ORDERS
        .iter()
        .find(|(_, b, _, _)| i32::from_be_bytes(*b) == base_code(state, ability))
        .map_or(0, |o| o.2);
    let casting = Casting {
        order_id,
        ability,
        level,
        target: Some(target),
        effect_at: None,
        end_at: 0,
        effect_q: 0,
        channels: false,
        point: None,
    };
    let set = |state: &mut State| {
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.casting = Some(casting);
        }
    };
    let turned =
        movement::position_of(state, target).is_some_and(|at| movement::turned_to(state, h, at));
    movement::stop(state, h);
    set(state);
    // Its order's objects (SPEC-0024), after the order's own walk start
    // (the walk is kept to the cast's start).
    if turned {
        super::table::creep_spell_ordered(state, h, true);
        let tick = state.ticks;
        start(state, h, tick);
    } else if movement::cast_order(state, h, target, order_id) {
        set(state);
        super::table::creep_spell_ordered(state, h, false);
    }
}

/// Creep `h` is ordered to cast Ensnare `ability` on `target`, walking into
/// its cast range first when it is not turned to it (SPEC-0050, "The cast").
pub(super) fn creep_ensnare(state: &mut State, h: u32, ability: i32, target: u32) {
    // Its event comes after the tick's 0.0001 s batch (c-SEA-4: troll 40672
    // at 182.000565, after the frees of 182.000092).
    // Not those of a hit at the tick's own clock (c-SEA-4: 102507 of 248.292709
    // goes with the order's own frees).
    let tick = state.table.now;
    let kept = std::mem::take(&mut state.table.impact_frees);
    state.table.flush_due_but(tick, &kept);
    state.table.impact_frees = kept;
    // Its update in this tick makes no test of the cast: the walk's first
    // cluster update does (SPEC-0050).
    state.cast_tests_from.insert(h, state.ticks + 1);
    // It forgets the attacker of the calls before: after the cast its check
    // takes no remembered enemy (c-SEA-4: troll 40642 at 173.722778).
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.remembered = None;
    }
    // The spell takes no hero: the order ends at its start, the attack before it
    // given up with its swing under way, its check's timer left as it runs
    // (SPEC-0050, "An order on a hero ends at once"; c-SEA-4: troll 40034 on Crypt
    // Lord 43213 at 221.857681, its check of 1.0 s at 221.871582).
    if state
        .unit(Some(target))
        .is_some_and(|t| crate::data::is_hero(t.type_id))
    {
        state.cast_tests_from.remove(&h);
        super::table::creep_ensnare_refused(state, h);
        movement::halt(state, h);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(m) = u.movement.take()
        {
            u.facing = m.heading;
        }
        return;
    }
    let casting = Casting {
        order_id: 852_106,
        ability,
        level: 1,
        target: Some(target),
        effect_at: None,
        end_at: 0,
        effect_q: 0,
        channels: false,
        point: None,
    };
    let turned =
        movement::position_of(state, target).is_some_and(|at| movement::turned_to(state, h, at));
    movement::stop(state, h);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.casting = Some(casting);
    }
    // The target's place after its update of this tick: the creep AI's event
    // comes after it (c-SEA-4: ghoul 42460 at (10445.32, 5755.79) for troll
    // 40642 at 171.502396).
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let clock = add(state.move_clock, crate::timers::TICK);
    let at = state
        .unit(Some(target))
        .and_then(|u| {
            u.movement
                .map(|m| movement::absolute(m.position(clock), min))
        })
        .or_else(|| movement::position_of(state, target));
    // In range and turned to it the cast starts with the order, with no walk
    // (c-SEA-4: 35710 on 39552 at 220.360794).
    if turned
        && let Some(at) = at
        && within(state, h, target, at)
    {
        // Its attack is over with the order: after the cast it acquires as an
        // idle one, with a reaction delay (c-SEA-4: 35710 at 221.378677, its
        // walk at 221.508408).
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(m) = u.movement.take()
        {
            u.facing = m.heading;
        }
        super::table::creep_ensnare_ordered(state, h, true);
        let tick = state.ticks;
        start(state, h, tick);
        return;
    }
    if let Some(at) = at
        && movement::cast_order_at(state, h, target, 852_106, at)
    {
        // Its first update is in this tick (c-SEA-4: troll 40642 searching
        // and turning at 171.502396).
        movement::ordered_before_update(state, h);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.casting = Some(casting);
        }
    }
    super::table::creep_ensnare_ordered(state, h, false);
}

/// Whether creep spell `ability` of `h` can be cast now (SPEC-0047,
/// "Ready").
pub(super) fn creep_ready(state: &State, h: u32, ability: i32, level: i32) -> bool {
    ready(state, h, ability, level) && state.unit(Some(h)).is_some_and(|u| u.casting.is_none())
}

/// The shockwave of `h` on `target` starts (SPEC-0047, "The wave").
fn shockwave(
    s: &mut State,
    h: u32,
    target: u32,
    n: &crate::data::AbilityLevel,
    start_q: u32,
    objects: Vec<u32>,
) {
    let (Some(u), Some(t)) = (s.unit(Some(h)), s.unit(Some(target))) else {
        return;
    };
    let (dx, dy) = (sub(t.x, u.x), sub(t.y, u.y));
    let length = ow3_math::natives::sqrt(add(mul(dx, dx), mul(dy, dy)));
    if f32::from_bits(length) <= 0.0 {
        return;
    }
    let wave = Wave {
        caster: h,
        owner: u.owner,
        origin: [u.x, u.y],
        direction: [div(dx, length), div(dy, length)],
        start: s.ticks,
        start_q,
        objects,
        area: n.area,
        length: n.data[2],
        amount: n.data[0],
        hit: Vec::new(),
    };
    s.waves.push(wave);
}

/// The updates of the shockwaves in this tick: each enemy nearer the
/// centre than the circle's radius plus its own collision, not hit yet,
/// takes the damage.
fn shockwaves(s: &mut State, deferred: &mut Vec<Deferred>) {
    let tick = s.ticks;
    let mut waves = std::mem::take(&mut s.waves);
    for w in &mut waves {
        let since = tick - w.start;
        let last = wave_end(w);
        let distance = if since == last {
            add(w.area, w.length)
        } else if since % WAVE_EVERY_TICKS == 0 && since < last {
            add(
                w.area,
                (WAVE_STEP * (since / WAVE_EVERY_TICKS) as f32).to_bits(),
            )
        } else {
            continue;
        };
        let centre = [
            add(w.origin[0], mul(w.direction[0], distance)),
            add(w.origin[1], mul(w.direction[1], distance)),
        ];
        // The step's queue time, the effect's plus its ticks (c-RZJ-1:
        // 3.937711, 40 ticks after the effect of 3.737711).
        // (Summed 0.1 s step by step, as the wave's timer: c-RZJ-1's steps
        // at 12.709924, 12.809923, 12.909923, 13.009922, 13.109921.)
        let step_q = if since % WAVE_EVERY_TICKS == 0 {
            (0..since / WAVE_EVERY_TICKS).fold(w.start_q, |q, _| add(q, WAVE_STEP_TIME))
        } else {
            add(w.start_q, (since as f32 * 0.005).to_bits())
        };
        let mut any = false;
        let mut restarts = Vec::new();
        let mut calls = Vec::new();
        let mut fresh = Vec::new();
        for &o in &s.units {
            let Some(Object::Unit(u)) = s.objects.get(&o) else {
                continue;
            };
            // Nor an invulnerable one (c-RZJ-1: the Paladin under Divine
            // Shield at 32.405407).
            if !super::attack::standing(s, o) {
                continue;
            }
            if !u.alive || u.hidden || !movement::enemies(s, w.owner, u.owner) {
                continue;
            }
            let collision = s.data.units.get(&u.type_id).map_or(0, |t| t.collision);
            let (dx, dy) = (sub(u.x, centre[0]), sub(u.y, centre[1]));
            let reach = add(w.area, collision);
            let covered =
                f32::from_bits(add(mul(dx, dx), mul(dy, dy))) < f32::from_bits(mul(reach, reach));
            // A unit hit already is only covered again: its hit buff
            // starts again (c-RZJ-1: the Paladin's, restarted at 4.037711,
            // 4.137711 and 4.237710).
            if covered && w.hit.contains(&o) {
                restarts.push((w.caster, o, step_q));
                continue;
            }
            if covered {
                fresh.push(o);
            }
        }
        // The new hits in the grid order of the pass (SPEC-0019; c-RZJ-1:
        // footman 5, footman 2, the Paladin, footman 4 at 12.709924).
        for o in movement::call_order(s, fresh) {
            w.hit.push(o);
            any = true;
            deferred.push(Deferred::ShockwaveHit {
                caster: w.caster,
                target: o,
                at: step_q,
            });
            // The calls of the step's hits come after all of them
            // (c-RZJ-1: the second Shockwave's first step, 12.708868).
            deferred.push(Deferred::Damage {
                caster: w.caster,
                target: o,
                amount: w.amount,
                call: Some((centre, w.area)),
                slow: None,
                at: Some(step_q),
                fog: None,
                later_calls: true,
            });
            calls.push(o);
        }
        // A step that hits makes or restarts the caster's fog modifier,
        // after its last damage and before the calls of that hit (c-RZJ-1:
        // 1693 at 3.937711).
        if any && let Some(Deferred::Damage { fog, .. }) = deferred.last_mut() {
            *fog = Some((w.caster, step_q));
        }
        if !calls.is_empty() {
            deferred.push(Deferred::Calls {
                caster: w.caster,
                targets: calls,
                centre,
                area: w.area,
                at: step_q,
            });
        }
        // Its end of travel (its length at its speed from the effect, not
        // the step's tick) is its impact as a missile's (c-RZJ-1: the Ogre
        // Lord's first, 3.737711 + 0.761905, its objects freed at
        // 9.504406).
        if since == last {
            let travel = (f32::from_bits(w.length) / WAVE_SPEED).to_bits();
            super::table::missile_hit(s, &w.objects, add(w.start_q, travel));
        }
        // In the order of the grid the area pass visits (SPEC-0019).
        let order = movement::call_order(s, restarts.iter().map(|r| r.1).collect());
        for o in order {
            if let Some(&(caster, _, at)) = restarts.iter().find(|r| r.1 == o) {
                super::table::shockwave_covered(s, caster, o, at);
            }
        }
    }
    waves.retain(|w| tick - w.start < wave_end(w));
    s.waves = waves;
}

/// Whether unit `h` is invulnerable now (SPEC-0045).
/// A Wind Walk (SPEC-0040): the tick its fade ends and the unit is
/// invisible, the clock of that end, the tick it ends, and its speed
/// bonus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindWalk {
    fade: u64,
    fade_clock: u32,
    until: u64,
    bonus: u32,
}

impl WindWalk {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        super::wrap::back(&mut self.fade_clock, by);
    }
}

impl WindWalk {
    /// Whether it lasts at `tick`.
    pub(super) fn on(&self, tick: u64) -> bool {
        tick < self.until
    }

    /// Whether the unit is invisible at `tick`.
    pub(super) fn invisible(&self, tick: u64) -> bool {
        self.fade <= tick && tick < self.until
    }
}

/// Whether unit `h` walks invisible (SPEC-0040, Wind Walk).
pub(super) fn wind_walking(state: &State, h: u32) -> bool {
    let tick = state.ticks;
    state
        .unit(Some(h))
        .and_then(|u| u.wind_walk)
        .is_some_and(|w| w.invisible(tick))
}

/// The speed factor of unit `h`'s Wind Walk, while it lasts.
pub(super) fn wind_walk_speed(state: &State, h: u32) -> Option<u32> {
    let tick = state.ticks;
    let w = state.unit(Some(h))?.wind_walk?;
    w.on(tick).then(|| add(0x3F80_0000, w.bonus))
}

/// Unit `h` orders another spell: its Wind Walk ends (c-SAK-1: the
/// Blademaster's at his Mirror Image order of 7102).
fn end_wind_walk(state: &mut State, h: u32, ability: i32) {
    let tick = state.ticks;
    if base_code(state, ability) != i32::from_be_bytes(*b"AOwk")
        && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(w) = u.wind_walk.as_mut()
        && w.on(tick)
    {
        w.until = tick;
    } else {
        return;
    }
    super::table::wind_walk_ended(state, h);
}

pub(super) fn invulnerable(state: &State, h: u32) -> bool {
    let tick = state.ticks;
    state
        .unit(Some(h))
        .and_then(|u| u.invulnerable_until)
        .is_some_and(|t| tick < t)
        || state.unit(Some(h)).is_some_and(|u| u.script_invulnerable)
        // A hero in the channel of its Town Portal (SPEC-0057).
        || state
            .unit(Some(h))
            .and_then(|u| u.casting)
            .is_some_and(|c| c.order_id == super::portal::ORDER && c.effect_at.is_some())
}

/// The base code of `ability`.
fn base_code(state: &State, ability: i32) -> i32 {
    state
        .data
        .abilities
        .get(&ability)
        .map_or(ability, |a| a.code)
}

/// Whether unit `h` is stunned now.
pub(super) fn stunned(state: &State, h: u32) -> bool {
    let tick = state.ticks;
    state
        .unit(Some(h))
        .and_then(|u| u.stunned_until)
        .is_some_and(|t| tick < t)
        // A rooted unit neither moves nor attacks either (c-SBK-1: the ogre).
        || (state
                .unit(Some(h))
                .and_then(|u| u.rooted_until)
                .is_some_and(|t| tick < t))
}

/// The attack-speed factor of `h` now: `1 - DataD` of a thunder clap that
/// slows it, if one does.
pub(super) fn attack_slow(state: &State, h: u32) -> Option<u32> {
    let tick = state.ticks;
    state
        .unit(Some(h))
        .and_then(|u| u.slowed_until)
        .filter(|&(until, _)| tick < until)
        .map(|(_, factor)| factor)
}

/// The attack-speed factor of a unit hit by frost (1 - 0.25).
const FROST_ATTACK: u32 = 0x3F40_0000;
/// How much frost slows a unit's moves.
const FROST_MOVE: u32 = 0x3F00_0000;

/// What an effect does after the borrow of the state ends.
enum Deferred {
    /// The end of an Avatar's first second: the units round the hero take
    /// it as at the end of an invulnerability (c-SBV-1 at 5.5, hub #9).
    Untargetable { hero: u32, at: u32 },
    /// The hit of a storm bolt launched next to its target.
    SpellHit {
        caster: u32,
        target: u32,
        amount: u32,
        stun: (u32, u32),
        objects: Vec<u32>,
    },
    /// The triggers of the death of an image that a new Mirror Image ended.
    ImageDied { image: u32 },
    /// The end of a channel's object, after its last wave's hits.
    ChannelEnd { caster: u32 },
    /// A War Stomp's hit: its damage, then the stun (SPEC-0040).
    StompHit {
        caster: u32,
        target: u32,
        amount: u32,
        stun: (u32, u32),
        /// The effect's queue time, from which the stun counts.
        at: u32,
    },
    /// War Stomp's own object after its hits, kept to queue time `end`.
    StompEnd { end: u32 },
    /// The calls for help of an area pass's hits, after all of them.
    Calls {
        caster: u32,
        targets: Vec<u32>,
        centre: [u32; 2],
        area: u32,
        at: u32,
    },
    /// The object a shockwave's hit takes before its damage: the wave's
    /// caster, the unit and the step's queue time.
    ShockwaveHit { caster: u32, target: u32, at: u32 },
    /// The buff a Blizzard wave puts on a unit it hits, to queue time
    /// `end`.
    BlizzardHit { target: u32, end: u32 },
    /// The place the damage after it comes from, for the move away of a
    /// unit it hits (`State::damage_from`); `None` ends it.
    DamageFrom { at: Option<[u32; 2]> },
    /// The captain's attack given again to `caster` at the end of a spell
    /// its player's AI ordered, its cast order's frees at queue time `q`
    /// (`table::captain_attack_regiven`).
    AttackRegiven { caster: u32, q: u32 },
    /// The object of a thunder clap's area pass, after its hits; with `hit`,
    /// only if one of those units lives.
    ClapArea {
        at: u32,
        first: Option<u32>,
        hit: Option<Vec<u32>>,
    },
    /// An object taken now and freed by a queue timer at `end` (`u32::MAX`:
    /// kept).
    Kept { end: u32, target: Option<u32> },
    /// A unit rooted by Entangling Roots (`table::rooted`).
    Rooted { target: u32, until: u64 },
    /// Damage of a thunder clap.
    Damage {
        caster: u32,
        target: u32,
        amount: u32,
        /// The centre and area of the spell, for its call for help
        /// (SPEC-0019, "Spell damage").
        call: Option<([u32; 2], u32)>,
        /// A thunder clap's slow, put on a target the hit leaves alive:
        /// the queue time it ends.
        slow: Option<u32>,
        /// The queue time of the hit, for what it starts (a thunder
        /// clap's effect; c-RZH-1: gnoll 11's death at 26.400000).
        at: Option<u32>,
        /// The fog modifier of an area pass whose last hit this is: its
        /// caster and the pass's queue time.
        fog: Option<(u32, u32)>,
        /// Its call comes later, with the pass's others.
        later_calls: bool,
    },
}

/// The Ensnares whose time is up before queue time `before` end, in the tick of
/// their queue time (SPEC-0050; c-SEA-4: ghoul 42460 at 183.497452).
pub(super) fn ensnares_before(s: &mut State, before: f32) {
    let tick = s.ticks;
    let ensnares: Vec<(u32, u32)> = s
        .units
        .iter()
        .filter_map(|&h| s.unit(Some(h)).map(|u| (h, u.entries.ensnare_until)))
        .filter(|&(_, q)| q != 0 && f32::from_bits(q) < before)
        .collect();
    for (h, q) in ensnares {
        s.table_at(q);
        super::table::ensnare_ended(s, h);
        s.table.now = tick;
    }
}

/// The effects and the ends of the casts of this tick.
pub(super) fn tick(vm: &mut Vm, state: &Rc<RefCell<State>>) {
    let mut deferred = Vec::new();
    {
        let mut s = state.borrow_mut();
        let s = &mut *s;
        let tick = s.ticks;
        // The Wind Walks whose last tick this is end after its script
        // timers (SPEC-0040), freeing their objects (SPEC-0024).
        let ending: Vec<u32> = s
            .units
            .iter()
            .copied()
            .filter(|&h| {
                s.unit(Some(h))
                    .and_then(|u| u.wind_walk)
                    .is_some_and(|w| w.until == tick + 1)
            })
            .collect();
        for h in ending {
            super::table::wind_walk_ended(s, h);
        }
        // Avatars whose time is up end, in the tick of their queue time.
        let next = f32::from_bits(add(s.move_clock, crate::timers::TICK));
        ensnares_before(s, next);
        // An Avatar's first second ends on its own timer (hub #9).
        let first: Vec<(u32, u32)> = s
            .units
            .iter()
            .filter_map(|&h| s.unit(Some(h)).and_then(|u| u.avatar).map(|a| (h, a[3])))
            .filter(|&(_, q)| q != 0 && f32::from_bits(q) < next)
            .collect();
        for (hero, at) in first {
            deferred.push(Deferred::Untargetable { hero, at });
            if let Some(Object::Unit(u)) = s.objects.get_mut(&hero)
                && let Some(a) = u.avatar.as_mut()
            {
                a[3] = 0;
            }
        }
        let avatars: Vec<(u32, [u32; 4])> = s
            .units
            .iter()
            .filter_map(|&h| s.unit(Some(h)).and_then(|u| u.avatar).map(|a| (h, a)))
            .filter(|(_, a)| f32::from_bits(a[0]) < next)
            .collect();
        for (h, [end, _, life, _]) in avatars {
            s.table_at(end);
            if let Some((ability, ..)) = ability_for(s, h, "avatar") {
                super::table::avatar_ended(s, h, ability);
            }
            if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
                u.avatar = None;
                u.life.max = sub(u.life.max, life);
                let now = u.life.value();
                if f32::from_bits(now) > f32::from_bits(u.life.max) {
                    let max = u.life.max;
                    u.life.set(max);
                }
            }
            s.table.now = tick;
        }
        let casting: Vec<(u32, Casting)> = s
            .units
            .iter()
            .filter_map(|&h| {
                let u = s.unit(Some(h))?;
                // One dead before its cast point casts nothing (c-SEA-4: troll 39976,
                // killed at 255.213318, its Ensnare due at 255.369).
                u.casting
                    .filter(|c| u.alive || c.effect_at.is_some_and(|e| e < tick))
                    .map(|c| (h, c))
            })
            .collect();
        bounces(s, &mut deferred);
        quakes(s);
        decays(s, &mut deferred);
        starfalls(s, &mut deferred);
        tranquilities(s);
        bladestorms(s, &mut deferred);
        cannibalize_stopped(s);
        let early = std::mem::take(&mut s.early_effects);
        let early_ends = std::mem::take(&mut s.early_ends);
        for (h, mut c) in casting {
            if c.effect_at == Some(tick) && !early.contains(&h) {
                // Its objects count in the tick of its queue time.
                s.table_at(c.effect_q);
                // A spell on a target that died ends the cast at once
                // (SPEC-0035, edge cases; c-RZJ-1: the Paladin's order
                // ended at the effect time 3227 and he acquired at 3229).
                if !effect(s, h, &c, &mut deferred) {
                    fizzled(s, h, &c);
                    continue;
                }
                // The arrival ends its order itself.
                if c.order_id == super::portal::ORDER {
                    effect_frees(s, tick);
                    continue;
                }
                // An effect may end its cast at once (`beetles_effect`).
                if let Some(k) = s.unit(Some(h)).and_then(|u| u.casting) {
                    c.end_at = k.end_at;
                }
                effect_frees(s, tick);
            }
            if let Some(e) = c.effect_at
                && tick > e
            {
                // The shard sets again at each 1.0 s of the Blizzard's timer
                // (c-RZJ-1: 4.239931).
                let since = tick - e;
                let blizzard = s
                    .data
                    .abilities
                    .get(&c.ability)
                    .is_some_and(|a| a.code == i32::from_be_bytes(*b"AHbz"));
                let count = f32::from_bits(numbers(s, c.ability, c.level).data[0]) as u64;
                if blizzard && since % WAVE_EVERY == 0 && since / WAVE_EVERY < count {
                    blizzard_shards(s);
                }
                waves(s, h, &c, since, &mut deferred);
                if c.order_id == CANNIBALIZE_ORDER
                    && tick < c.end_at
                    && let Some(end) = cannibalize_full(s, h, tick)
                {
                    c.end_at = end;
                }
                // The channel's object goes at its last wave, after the
                // wave's hits (c-RZJ-1: 1621 at 9.139997).
                if blizzard && since == FIRST_WAVE + WAVE_EVERY * count.saturating_sub(1) {
                    deferred.push(Deferred::ChannelEnd { caster: h });
                }
            }
            if cast_ends_now(s, &c, tick) && !early_ends.contains(&h) {
                if let Some(eating) = s.eating.remove(&h) {
                    cannibalize_ended(s, h, eating, tick);
                    continue;
                }
                // Its own area's hits come first: a computer player's hero
                // they send away keeps its cast order for the move to replace
                // (SPEC-0027, "Damage from an ally or from itself"; c-SEA-4:
                // the Blood Mage at 193.292084).
                let burned = deferred.iter().any(|d| {
                    matches!(d, Deferred::Damage { caster, target, .. }
                        if *caster == h && *target == h)
                }) && movement::may_flee(s, h);
                let from = s.table.timed_count();
                cast_ended(s, h, &c, tick);
                if burned {
                    super::table::cast_order_kept(s, h, from);
                    s.ai_spell_casters.remove(&h);
                } else if s.ai_spell_casters.remove(&h) {
                    let q = cast_end_q(s, &c, tick);
                    deferred.push(Deferred::AttackRegiven { caster: h, q });
                }
            }
        }
        // A wave made at an effect has its first update in that tick
        // (SPEC-0047; c-RZJ-1: the second Shockwave, effect and first hits
        // at 2543).
        shockwaves(s, &mut deferred);
        // Mirror Images: their units and missiles (SPEC-0040).
        mirrors(s);
    }
    // Summons whose time ran out die (SPEC-0044).
    let expired: Vec<u32> = {
        let mut s = state.borrow_mut();
        let tick = s.ticks;
        let next = f32::from_bits(add(s.move_clock, crate::timers::TICK));
        let (by_q, later_q): (Vec<_>, Vec<_>) = s
            .timed_life_q
            .iter()
            .partition(|(q, _)| f32::from_bits(*q) < next);
        s.timed_life_q = later_q;
        let (now, later): (Vec<_>, Vec<_>) = s.timed_life.iter().partition(|(t, _)| *t <= tick);
        s.timed_life = later;
        now.into_iter()
            .map(|(_, h)| h)
            .chain(by_q.into_iter().map(|(_, h)| h))
            .collect()
    };
    for h in expired {
        state.borrow_mut().table.expiring = Some(h);
        super::widgets::kill_unit(vm, state, Some(h), None);
        state.borrow_mut().table.expiring = None;
    }
    run_deferred(vm, state, deferred);
    let mut s = state.borrow_mut();
    s.table.now = s.ticks;
}

/// What the effects of a tick left for after the state's borrow.
fn run_deferred(vm: &mut Vm, state: &Rc<RefCell<State>>, deferred: Vec<Deferred>) {
    for d in deferred {
        match d {
            Deferred::SpellHit {
                caster,
                target,
                amount,
                stun,
                objects,
            } => super::attack::spell_hit(vm, state, caster, target, amount, stun, objects),
            Deferred::StompHit {
                caster,
                target,
                amount,
                stun,
                at,
            } => super::attack::stomp_hit(vm, state, caster, target, amount, stun, at),
            Deferred::Untargetable { hero, at } => {
                let acquired = {
                    let mut s = state.borrow_mut();
                    s.table_at(at);
                    let was = s.event_time.replace(at);
                    let acquired = super::movement::acquire_vulnerable(&mut s, hero);
                    s.event_time = was;
                    acquired
                };
                super::widgets::acquired_with(vm, state, &acquired, true);
                let mut s = state.borrow_mut();
                s.table.now = s.ticks;
            }
            Deferred::StompEnd { end } => {
                let mut s = state.borrow_mut();
                let tick = s.table.now;
                let o = s.table.take(tick, "war stomp: effect");
                s.table.free_at_q(end, o, "war stomp: effect");
            }
            Deferred::Calls {
                caster,
                targets,
                centre,
                area,
                at,
            } => {
                // Each unit hit responds, in the hit order, then one call
                // for the pass, in which a unit that took the caster in its
                // response answers again (c-RZJ-1: the second Shockwave's
                // third step, footman 7 at 12.909923).
                let mut s = state.borrow_mut();
                let previous = s.event_time.replace(at);
                let impact = Some((centre, f32::from_bits(area)));
                let alive = |s: &State, t: u32| matches!(s.objects.get(&t), Some(Object::Unit(u)) if u.alive);
                let mut took = Vec::new();
                s.victim_only = true;
                for &target in &targets {
                    if alive(&s, target) {
                        let before = movement::attack_target(&s, target);
                        movement::retaliate(&mut s, target, caster, impact);
                        if before != Some(caster)
                            && movement::attack_target(&s, target) == Some(caster)
                        {
                            took.push(target);
                        }
                    }
                }
                s.victim_only = false;
                if let Some(&first) = targets.iter().find(|&&t| alive(&s, t)) {
                    s.call_only = true;
                    s.reacquire = took;
                    movement::retaliate(&mut s, first, caster, impact);
                    s.call_only = false;
                    s.reacquire.clear();
                }
                s.event_time = previous;
            }
            Deferred::ImageDied { image } => super::widgets::died(vm, state, image, None),
            Deferred::ChannelEnd { caster } => {
                super::table::channel_ended(&mut state.borrow_mut(), caster);
            }
            Deferred::ShockwaveHit { caster, target, at } => {
                super::table::shockwave_hit(&mut state.borrow_mut(), caster, target, at);
            }
            Deferred::BlizzardHit { target, end } => {
                super::table::blizzard_hit(&mut state.borrow_mut(), target, end);
            }
            Deferred::Rooted { target, until } => {
                if let Some(Object::Unit(u)) = state.borrow_mut().objects.get_mut(&target) {
                    u.rooted_until = Some(until);
                }
                super::table::rooted(&mut state.borrow_mut(), target);
            }
            Deferred::Kept { end, target } => {
                let mut s = state.borrow_mut();
                let tick = s.table.now;
                let o = s.table.take(tick, "spell: effect");
                // One of a target goes with it if it dies first (c-SBW-1: the
                // Bladestorm step's 1420 with kobold 4 at 6.699852).
                let creation = s.table.creation_of(o);
                if let Some(Object::Unit(u)) = target.and_then(|t| s.objects.get_mut(&t)) {
                    u.entries.step_objects.push((o, creation));
                }
                // (`u32::MAX`: kept.)
                if end != u32::MAX {
                    s.table.free_at_q(end, o, "spell: effect");
                }
            }
            Deferred::AttackRegiven { caster, q } => {
                super::table::captain_attack_regiven(&mut state.borrow_mut(), caster, q);
            }
            Deferred::DamageFrom { at } => {
                state.borrow_mut().damage_from = at;
            }
            Deferred::ClapArea { at, first, hit } => {
                let mut s = state.borrow_mut();
                let alive = |h: &u32| s.unit(Some(*h)).is_some_and(|u| u.alive);
                if hit.is_none_or(|hit| hit.iter().any(alive)) {
                    super::table::clap_area(&mut s, at, first);
                }
            }
            Deferred::Damage {
                caster,
                target,
                amount,
                call,
                slow,
                at,
                fog,
                later_calls,
            } => {
                let previous = state.borrow().event_time;
                if at.is_some() {
                    state.borrow_mut().event_time = at;
                }
                super::widgets::damage_widget(vm, state, Some(caster), Some(target), amount, 0, 0);
                let mut s = state.borrow_mut();
                s.event_time = previous;
                // The slow's objects after the hit's (SPEC-0024).
                if let Some(end) = slow
                    && matches!(s.objects.get(&target), Some(Object::Unit(u)) if u.alive)
                {
                    super::table::clap_slowed(&mut s, target, end);
                }
                if let Some((caster, q)) = fog {
                    super::table::fog_pass(&mut s, caster, q, true);
                }
                // The victim and its friends answer the hit (SPEC-0019);
                // a Shockwave step's calls come after all its hits
                // (`Deferred::Calls`).
                if !later_calls
                    && matches!(s.objects.get(&target), Some(Object::Unit(u)) if u.alive)
                {
                    movement::retaliate(
                        &mut s,
                        target,
                        caster,
                        call.map(|(p, a)| (p, f32::from_bits(a))),
                    );
                }
            }
        }
    }
}

/// The cast of `h` ends at an effect on a dead target: its order ends
/// with it, the object kept for the impact first (c-RZJ-1: the Paladin's
/// Holy Light, 2850 before the order's objects at 16.128393).
fn fizzled(s: &mut State, h: u32, c: &Casting) {
    // Its check 0.01 s after the effect's queue time (c-RZJ-1: 3229).
    movement::end_cast_at(s, h, c.effect_q);
    super::table::impact_unused(s, h);
    super::table::order_ended(s, h);
}

/// The order of cast `c` of `h` ends in tick `tick` (SPEC-0024).
fn cast_ended(s: &mut State, h: u32, c: &Casting, tick: u64) {
    super::table::channel_ended(s, h);
    // Its order ends (SPEC-0024), counted by the game in the
    // tick of the end's queue time, the effect's plus the
    // ticks after it; the unit's check comes 0.01 s after that
    // time (c-RZJ-1: the Ogre Lord, end 4.247710, check
    // 4.257710).
    let end_q = cast_end_q(s, c, tick);
    movement::end_cast_at(s, h, end_q);
    s.table_at(end_q);
    // A spell without a missile kept its order's sixth for an
    // impact: it goes first (c-RZJ-1: the Holy Light's 2221 at
    // 11.829115).
    let missile = s
        .data
        .abilities
        .get(&c.ability)
        .is_some_and(|a| a.code == i32::from_be_bytes(*b"AHtb"));
    if !missile {
        super::table::impact_unused(s, h);
    }
    // A Death and Decay's area ends with its channel, its last object first
    // (c-SBX-1: 1287 at 39.996334, then the order's).
    // A Tranquility's heals end with its channel, the last unit's first:
    // its rate part, its watch, its heal; then the area's last object
    // (c-SBY-1 at 40.196224, hub #11).
    if let Some(k) = s.tranquilities.iter().position(|d| d.caster == h) {
        let d = s.tranquilities.remove(k);
        for healed in d.healed.iter().rev() {
            if let Some(Object::Unit(u)) = s.objects.get_mut(&healed.unit) {
                u.life.change_rate(0, d.heal);
            }
            s.table.defer(healed.rate, "unit state: rate part");
            s.table.defer(healed.watch, "unit state: limit watch");
            s.table.defer(healed.object, "Tranquility: heal");
        }
        s.table.defer(d.last, "Tranquility: area");
    }
    if let Some(k) = s.starfalls.iter().position(|d| d.caster == h) {
        let d = s.starfalls.remove(k);
        s.table.defer(d.last, "Starfall: area");
    }
    if let Some(k) = s.decays.iter().position(|d| d.caster == h) {
        let d = s.decays.remove(k);
        s.table.defer(d.last, "Death and Decay: area");
    }
    let from = s.table.deferred_count();
    super::table::order_ended(s, h);
    // An attack-move held aside for the cast goes on (SPEC-0041; c-SEA-4:
    // the Crypt Lord at 182.629257).
    if let Some(point) = movement::take_held_attack_point(s, h) {
        super::table::held_attack_resumed(s, h, point);
    }
    // A Flame Strike's by its cast timer at the landing, after the
    // landing's hits (c-SBH-1: 4.134939).
    if base_code(s, c.ability) == i32::from_be_bytes(*b"AHfs") {
        s.table.defer_to_q(from, end_q);
    }
    s.table.now = tick;
}

/// The queue time of the end of cast `c` in tick `tick`: the effect's
/// plus the ticks after it (SPEC-0024).
fn cast_end_q(s: &State, c: &Casting, tick: u64) -> u32 {
    // A Flame Strike's is its landing's.
    if base_code(s, c.ability) == i32::from_be_bytes(*b"AHfs") {
        return add(c.effect_q, numbers(s, c.ability, c.level).cast);
    }
    let effect = c.effect_at.unwrap_or(tick);
    let after = tick.min(c.end_at.max(effect)) - effect;
    add(c.effect_q, (after as f32 * 0.005).to_bits())
}

/// Whether cast `c` ends in this tick: the queue time of its end is reached,
/// which may lie a tick past the one counted from its effect (c-SEA-4: the Crypt
/// Lord's Carrion Beetles, ending at q 239.660828 after the updates of 239.660782).
/// A channel and a Cannibalize end in the tick of their own timers (c-SBX-1:
/// Death and Decay at 39.996334; c-SEA-4: ghoul 42830 at 208.540375).
fn cast_ends_now(s: &State, c: &Casting, tick: u64) -> bool {
    let end = add(s.move_clock, crate::timers::TICK);
    c.effect_at.is_some()
        && tick >= c.end_at
        && (c.channels
            || c.order_id == CANNIBALIZE_ORDER
            || tick > c.end_at
            || f32::from_bits(cast_end_q(s, c, tick)) <= f32::from_bits(end))
}

/// The effect of `h`'s cast if it is due at the order itself (no cast point).
pub(super) fn effect_at_order(vm: &mut Vm, state: &Rc<RefCell<State>>, h: u32) {
    let q = {
        let s = state.borrow();
        let tick = s.ticks;
        s.unit(Some(h))
            .and_then(|u| u.casting)
            .filter(|c| c.effect_at == Some(tick))
            .map(|c| c.effect_q)
    };
    // (Just above the effect's queue time.)
    if let Some(q) = q {
        effects_before(vm, state, q + 1);
    }
}

/// The effects due in this tick whose queue times come before `limit`,
/// the time of the tick's updates: they run first, as timers of the queue
/// ahead of the updates (c-RZJ-1: the Ogre Lord's Shockwave at 3.737711,
/// before the updates of 3.738891).
pub(super) fn effects_before(vm: &mut Vm, state: &Rc<RefCell<State>>, limit: u32) {
    let mut deferred = Vec::new();
    {
        let mut s = state.borrow_mut();
        let s = &mut *s;
        let tick = s.ticks;
        let due: Vec<(u32, Casting)> = s
            .units
            .iter()
            .filter_map(|&h| s.unit(Some(h)).and_then(|u| u.casting).map(|c| (h, c)))
            .filter(|(_, c)| {
                c.effect_at == Some(tick) && f32::from_bits(c.effect_q) < f32::from_bits(limit)
            })
            .collect();
        for (h, c) in due {
            s.table_at(c.effect_q);
            s.early_effects.push(h);
            if !effect(s, h, &c, &mut deferred) {
                fizzled(s, h, &c);
            }
            effect_frees(s, tick);
            s.table.now = tick;
        }
        // So do the ends of casts (c-RZJ-1: the Ogre Lord's second
        // Shockwave, its order's end before a reaction end in 2645).
        let ending: Vec<(u32, Casting)> = s
            .units
            .iter()
            .filter_map(|&h| s.unit(Some(h)).and_then(|u| u.casting).map(|c| (h, c)))
            .filter(|(h, c)| {
                cast_ends_now(s, c, tick)
                    && !s.early_ends.contains(h)
                    && f32::from_bits(cast_end_q(s, c, tick)) < f32::from_bits(limit)
            })
            .collect();
        for (h, c) in ending {
            s.early_ends.push(h);
            cast_ended(s, h, &c, tick);
        }
    }
    run_deferred(vm, state, deferred);
    let mut s = state.borrow_mut();
    s.table.now = s.ticks;
}

/// An effect counted in the tick before `tick` frees its 0.0001 s objects
/// in that tick (c-SBJ-1: Death Coil's at 2.952, freed at 2.950074).
fn effect_frees(s: &mut State, tick: u64) {
    if s.table.now < tick {
        let now = s.table.now;
        s.table.flush(now);
    }
}

/// The effect of cast `c` of `h`; the mana is paid and the cooldown starts
/// now. `false` when the spell fizzles on a dead target.
fn effect(s: &mut State, h: u32, c: &Casting, deferred: &mut Vec<Deferred>) -> bool {
    // A spell on a unit that died before the effect does nothing and costs
    // nothing: no mana, no cooldown (c-RZJ-1: the Paladin's Holy Light on
    // footman 5, dead at 3142, effect time 3227; his next cast at 3301).
    // PROVISIONAL: measured for Holy Light only.
    // Not Cannibalize, whose target is a corpse (SPEC-0051).
    if let Some(t) = c.target
        && !s.unit(Some(t)).is_some_and(|u| u.alive)
        && c.order_id != CANNIBALIZE_ORDER
    {
        return false;
    }
    let tick = s.ticks;
    let n = numbers(s, c.ability, c.level);
    let base = s
        .data
        .abilities
        .get(&c.ability)
        .map_or(c.ability, |a| a.code);
    let seconds = |hero: bool| if hero { n.hero_duration } else { n.duration };
    let duration = |hero: bool| super::attack::ticks(seconds(hero));
    if c.order_id == CANNIBALIZE_ORDER {
        cannibalize_heals(s, h, c);
    }
    match &base.to_be_bytes() {
        b"AItp" => {
            if let Some(hall) = c.target {
                super::portal::arrived(s, h, hall);
            }
        }
        // The summon stands Area in front of the caster, placed as by
        // `CreateUnit`, and dies 12006 ticks after the effect
        // (SPEC-0044).
        // PROVISIONAL: the 6 ticks over the duration are read with a script
        // timer (SPEC-0044, open question 4).
        b"AHwe" => {
            if let Some(u) = s.unit(Some(h)) {
                let (x, y, f, owner) = (u.x, u.y, u.facing, u.owner);
                let at = [
                    add(x, mul(n.area, cos(f))),
                    add(y, mul(n.area, sin(f))),
                    super::facing::to_degrees(f),
                ];
                if let Some(e) = super::widgets::create_unit_by_script(s, owner, n.unit_id, at) {
                    // Its first acquisition check counts from the effect's queue
                    // time (SPEC-0019; c-RZJ-1: elemental 16, effect at 2.3).
                    if let Some(Object::Unit(w)) = s.objects.get_mut(&e)
                        && w.acquire_phase != super::NO_PHASE
                    {
                        w.next_acquire = add(c.effect_q, mul(w.acquire_phase, 0x3F00_0000));
                    }
                    super::table::summon_made(s, h, e, n.cost);
                    // It dies in the tick that holds the effect's queue time
                    // plus its duration (c-RZJ-1: the first, effect at
                    // 2.299991, dead at 62.298977).
                    s.timed_life_q.push((add(c.effect_q, seconds(false)), e));
                    s.summons.push((h, e));
                }
            }
        }
        // Invulnerable from the next tick for its duration (SPEC-0045); the
        // units attacking it drop it.
        // Invisible and faster for its duration (SPEC-0040, Wind Walk;
        // c-SAK-1: the Blademaster at 400, 20 s at level 1, speed 300 to
        // 330). It ends after the script timers of its last tick, whose
        // periodic timers were started earlier (SPEC-0002; c-SAK-1: the
        // order of 4401 refused, at the end's queue time 22.0).
        // PROVISIONAL: the bonus damage and the end at an attack or cast
        // are not done (no hit of his in c-SAK-1).
        // Mirror Image (SPEC-0040).
        b"AOmi" => {
            for image in mirror_image(s, h, c.ability, &n, c.effect_q) {
                deferred.push(Deferred::ImageDied { image });
            }
        }
        b"AOwk" => {
            let hero = s.unit(Some(h)).is_some_and(|u| is_hero(u.type_id));
            let until = tick + 1 + duration(hero);
            // The fade is a timer of the world clock's queue, of DataA
            // less a thousandth, firing in the first tick that reaches it
            // (SPEC-0040; c-SAK-1: 0.5994 after the casts at 2.0 and
            // 22.497225).
            // PROVISIONAL: read for DataA 0.6 only, where 0.6 * 0.999 and
            // 0.6 - 0.0006 are the same float. It fires at the end of the
            // tick before the one counted here, its frees before the turn
            // checksum of 2.6 s (c-SAK-1.parts.tsv, C = 1097).
            let fade = mul(n.data[0], 0.999f32.to_bits());
            if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
                u.wind_walk = Some(WindWalk {
                    fade: tick + super::attack::ticks(fade) - 1,
                    fade_clock: add(s.move_clock, fade),
                    until,
                    bonus: n.data[1],
                });
            }
            super::table::wind_walk_cast(s, h);
            movement::target_died(s, h);
        }
        b"AHds" => {
            let hero = s.unit(Some(h)).is_some_and(|u| is_hero(u.type_id));
            let until = tick + 1 + duration(hero);
            if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
                u.invulnerable_until = Some(until);
            }
            let at = s.timers.time();
            super::table::divine_shield_effect(s, h, at, seconds(hero));
            movement::target_died(s, h);
        }
        // Bladestorm: its effect event; every 0.2 s from it each enemy in
        // Area takes a fifth of DataA, to HeroDur (Dur for a unit) after the
        // effect (c-SBW-1: 22.00 at 4.699898, hub #10).
        b"AOww" => {
            super::table::spell_effect_event(s, h);
            let hero = s.unit(Some(h)).is_some_and(|u| is_hero(u.type_id));
            let at = s.timers.time();
            let steps = (f32::from_bits(seconds(hero)) / 0.2).round() as u32 + 2;
            s.bladestorms.push(Bladestorm {
                caster: h,
                area: n.area,
                damage: mul(n.data[0], BLADESTORM_STEP),
                next: add(at, BLADESTORM_STEP),
                // 27 steps of 0.2 s for HeroDur 5 (c-SBW-1: its end at
                // 9.899340, 5.4 s after the effect, hub #10).
                // PROVISIONAL: the count's rule from one case.
                left: steps,
                hit: false,
                end: (0..steps).fold(at, |q, _| add(q, BLADESTORM_STEP)),
            });
        }
        // Avatar (c-SBV-1): DataB more life, DataC more damage for Dur.
        // PROVISIONAL: the armor (DataA) and the spell immunity are not
        // done.
        b"AHav" => {
            super::table::avatar_effect(s, h, c.ability, c.effect_q);
            end_hold(s, h);
            let end = add(c.effect_q, seconds(true));
            if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
                u.life.max = add(u.life.max, n.data[1]);
                let life = add(u.life.value(), n.data[1]);
                u.life.set(life);
                u.avatar = Some([end, n.data[2], n.data[1], add(c.effect_q, 1.0f32.to_bits())]);
            }
        }
        // Animate Dead: its effect event, then the dead it raises for Dur
        // (c-SBX-1 at 3.449962).
        b"AUan" => {
            super::table::spell_effect_event(s, h);
            resurrection(s, h, &n, c.effect_q, true);
        }
        // Resurrection: its effect event, then the dead it brings back.
        b"AHre" => {
            super::table::spell_effect_event(s, h);
            // Its cost's watch before the dead it brings back (c-SBV-1: 1028,
            // the old 1057 freed after the effect's).
            super::table::mana_watches(s, h, n.cost);
            resurrection(s, h, &n, c.effect_q, false);
        }
        // Death and Decay: its effect event and its area's objects; its
        // first action comes after a draw 0.01 s on, then one every 1.0 s
        // to its end, Dur + 0.1 after the effect (c-SBX-1 at 4.9, hub #12).
        b"AUdd" => {
            super::table::spell_effect_event(s, h);
            if let Some(point) = c.point {
                let end = add(add(c.effect_q, n.duration), 0.1f32.to_bits());
                let last = super::table::decay_area(s, end);
                // Its first art spawn, at the effect.
                let delay = decay_spawn(s);
                s.decays.push(Decay {
                    point,
                    area: n.area,
                    share: n.data[0],
                    caster: h,
                    step: add(c.effect_q, 0.01f32.to_bits()),
                    effect: c.effect_q,
                    next: 0,
                    end,
                    last,
                    spawn: add(c.effect_q, delay),
                });
            }
        }
        // Tranquility: its effect event and its area's objects, as Death and
        // Decay's; its heals start 0.01 s on (c-SBY-1 at 10.2, hub #11).
        b"AEtq" => {
            super::table::spell_effect_event(s, h);
            let end = add(add(c.effect_q, n.duration), 0.1f32.to_bits());
            let last = super::table::decay_area(s, end);
            s.tranquilities.push(Tranquility {
                caster: h,
                area: n.area,
                heal: n.data[0],
                step: add(c.effect_q, 0.01f32.to_bits()),
                last,
                healed: Vec::new(),
            });
        }
        // Starfall: its effect event and its area's objects, as Death and
        // Decay's; its star streams start 0.01 s on, its channel ends Dur
        // + 0.1 after the effect (c-SBY-1 at 3.5, hub #11).
        b"AEsf" => {
            super::table::spell_effect_event(s, h);
            let end = add(add(c.effect_q, n.duration), 0.1f32.to_bits());
            let last = super::table::decay_area(s, end);
            s.starfalls.push(Starfall {
                caster: h,
                area: n.area,
                damage: n.data[0],
                interval: n.data[1],
                step: add(c.effect_q, 0.01f32.to_bits()),
                end,
                last,
                streams: Vec::new(),
            });
        }
        // Earthquake: its spell effect event, then its area acts from DataA
        // after the effect, every 1.0 s, to DataA before the channel's end
        // (c-SBW-1 at 3.3, hub #10).
        b"AOeq" => {
            super::table::spell_effect_event(s, h);
            if let Some(point) = c.point {
                s.quakes.push(Quake {
                    caster: h,
                    point,
                    area: n.area,
                    slow: n.data[2],
                    next: add(c.effect_q, n.data[0]),
                    stop: sub(add(c.effect_q, n.duration), n.data[0]),
                    objects: Vec::new(),
                    inside: Vec::new(),
                    leaving: Vec::new(),
                    occupied: None,
                    empty: false,
                });
            }
        }
        // The creep Shockwave (SPEC-0047).
        b"AOsh" => {
            if let Some(target) = c.target {
                let objects = super::table::shockwave_effect(s);
                shockwave(s, h, target, &n, c.effect_q, objects);
            }
        }
        b"AHhb" => {
            // Its spell effect event (c-RZJ-1: the Paladin's at 10.159946).
            super::table::spell_effect_event(s, h);
            if let Some(Object::Unit(t)) = c.target.and_then(|t| s.objects.get_mut(&t))
                && t.alive
            {
                let life = add(t.life.value(), n.data[0]);
                let life = if f32::from_bits(life) > f32::from_bits(t.life.max) {
                    t.life.max
                } else {
                    life
                };
                t.life.set(life);
            }
        }
        b"AHtb" => {
            if let Some(target) = c.target {
                let speed = s
                    .data
                    .abilities
                    .get(&c.ability)
                    .map_or(0, |a| a.missile_speed);
                let stun = (seconds(false), seconds(true));
                // Its effect event and missile objects (SPEC-0024).
                let objects = super::table::bolt_effect(s, h, n.cost);
                match super::attack::launch_spell(s, h, target, n.data[0], stun, speed, c.effect_q)
                {
                    Some(mut missile) => {
                        missile.objects = objects;
                        s.missiles.push(missile);
                    }
                    None => deferred.push(Deferred::SpellHit {
                        caster: h,
                        target,
                        amount: n.data[0],
                        stun,
                        objects,
                    }),
                }
            }
        }
        // The launch of its missile (SPEC-0050; c-SEA-4: troll 40642 at
        // 173.198868, 78144 .. 78148).
        b"Aens" => {
            let objects = super::table::bolt_effect(s, h, n.cost);
            if let Some(target) = c.target {
                let speed = s
                    .data
                    .abilities
                    .get(&c.ability)
                    .map_or(0, |a| a.missile_speed);
                let ensnare = super::attack::ENSNARE;
                if let Some(mut missile) =
                    super::attack::launch_spell(s, h, target, 0, ensnare, speed, c.effect_q)
                {
                    missile.objects = objects;
                    s.missiles.push(missile);
                }
            }
        }
        // The channel's objects; its waves come by `waves` (SPEC-0043).
        b"AHbz" => {
            super::table::blizzard_effect(s, h, n.cost);
            blizzard_shards(s);
        }
        b"AHtc" => {
            let Some(u) = s.unit(Some(h)) else {
                return true;
            };
            let (owner, x, y) = (u.owner, f32::from_bits(u.x), f32::from_bits(u.y));
            let (u_x, u_y) = (u.x, u.y);
            let area = f32::from_bits(n.area);
            // 1 - DataD: the attack-speed factor of the slowed units.
            let speed = ow3_math::sub(1.0f32.to_bits(), n.data_d);
            let now = c.effect_q;
            let hit: Vec<u32> = s
                .units
                .iter()
                .copied()
                .filter(|&o| {
                    s.unit(Some(o)).is_some_and(|t| {
                        let ground = s
                            .data
                            .units
                            .get(&t.type_id)
                            .is_some_and(|d| d.target_type.iter().any(|c| c == "ground"));
                        let (dx, dy) = (f32::from_bits(t.x) - x, f32::from_bits(t.y) - y);
                        t.alive
                            && !t.hidden
                            && ground
                            && movement::enemies(s, owner, t.owner)
                            && dx * dx + dy * dy <= area * area
                    })
                })
                .collect();
            // The spell effect's event and the watches of its cost first
            // (SPEC-0024).
            super::table::clap_effect(s, h, n.cost);
            // The units in the order of the grid of calls for help
            // (SPEC-0019; c-SBG-1: paladin 2, ogre 3, ogre 1).
            let hit = movement::call_order(s, hit);
            let centre = [u_x, u_y];
            for o in hit {
                let hero = s.unit(Some(o)).is_some_and(|t| is_hero(t.type_id));
                let until = tick + duration(hero);
                let fresh = attack_slow(s, o).is_none();
                let cooldown = super::attack::swing_cooldown(s, o);
                if let Some(Object::Unit(t)) = s.objects.get_mut(&o) {
                    t.slowed_until = Some((until, speed));
                    t.move_slow = Some(n.data[2]);
                    if fresh {
                        super::attack::slow_cooldown(t, now, speed, cooldown);
                    }
                }
                deferred.push(Deferred::Damage {
                    caster: h,
                    target: o,
                    amount: n.data[0],
                    call: Some((centre, n.area)),
                    slow: Some(ow3_math::add(now, seconds(hero))),
                    at: Some(now),
                    fog: None,
                    later_calls: false,
                });
            }
            deferred.push(Deferred::ClapArea {
                at: now,
                first: Some(h),
                hit: None,
            });
        }
        // Every enemy ground unit within Area takes DataA and is stunned for
        // Dur (heroes HeroDur) at the cast point (SPEC-0040).
        // PROVISIONAL: the order of the hits taken as Thunder Clap's, and
        // their objects as Storm Bolt's stun; neither is read.
        // The first unit is reached 0.25 s after the cast point (SPEC-0040).
        b"AOcl" => bounce(s, h, c, &n, BounceKind::Lightning),
        b"AOhw" => bounce(s, h, c, &n, BounceKind::Heal),
        // At the cast point the target takes 0, DataA and DataB, the other
        // enemies within Area of it DataA (SPEC-0041).
        // PROVISIONAL: the others' order taken as Thunder Clap's; the slow
        // is not built.
        // A homing missile launched at the cast point; an enemy takes DataA / 2
        // (SPEC-0041). PROVISIONAL: the heal of an undead friend is not
        // built.
        // A missile as Death Coil's (one timer from the launch point), its hit
        // 0.00 then DataE (SPEC-0041; c-SBO-1: 75 at 5.944808).
        // PROVISIONAL: the damage over time and the slow are not built.
        b"AEsh" => {
            if let Some(target) = c.target {
                let speed = s
                    .data
                    .abilities
                    .get(&c.ability)
                    .map_or(0, |a| a.missile_speed);
                let amount = n.data_e;
                let objects = super::table::bolt_effect(s, h, n.cost);
                match super::attack::launch_spell_missile(
                    s, h, target, amount, speed, c.effect_q, false,
                ) {
                    Some(mut missile) => {
                        missile.objects = objects;
                        s.missiles.push(missile);
                    }
                    None => deferred.push(Deferred::SpellHit {
                        caster: h,
                        target,
                        amount,
                        stun: (0, 0),
                        objects,
                    }),
                }
            }
        }
        b"AUdc" => {
            if let Some(target) = c.target {
                let speed = s
                    .data
                    .abilities
                    .get(&c.ability)
                    .map_or(0, |a| a.missile_speed);
                let amount = ow3_math::mul(n.data[0], 0.5f32.to_bits());
                // Its effect event and missile objects, as Storm Bolt's (c-SBJ-1:
                // 2.949975, freed 5.0 s after the hit).
                let objects = super::table::bolt_effect(s, h, n.cost);
                match super::attack::launch_spell_missile(
                    s, h, target, amount, speed, c.effect_q, false,
                ) {
                    Some(mut missile) => {
                        missile.objects = objects;
                        s.missiles.push(missile);
                    }
                    None => deferred.push(Deferred::SpellHit {
                        caster: h,
                        target,
                        amount,
                        stun: (0, 0),
                        objects,
                    }),
                }
            }
        }
        // PROVISIONAL: the hold of the roots is not built.
        // The effect event and the 0 hit at once, then an object kept with
        // the roots; DataA from 2 ticks on (c-SBK-1: 7.239974, kept 1413,
        // 15.00 from 1451). PROVISIONAL: the walk and the object (1414 ..
        // 1417) made after it are not built.
        b"AEer" => {
            if let Some(t) = c.target {
                super::table::clap_effect(s, h, n.cost);
                deferred.push(Deferred::Damage {
                    caster: h,
                    target: t,
                    amount: 0,
                    call: None,
                    slow: None,
                    at: None,
                    fog: None,
                    later_calls: false,
                });
                let hero = s.unit(Some(t)).is_some_and(|u| is_hero(u.type_id));
                deferred.push(Deferred::Rooted {
                    target: t,
                    until: s.ticks + duration(hero),
                });
            }
            bounce(s, h, c, &n, BounceKind::Roots);
        }
        b"AHfs" => flame_strike(s, h, c, &n),
        b"AUcb" => beetles_effect(s, h, c, &n),
        // A wave from the caster towards the point, DataA long and Area
        // wide: the enemy ground units in it are thrown up, stunned for
        // DataD and then Dur (heroes HeroDur), and take DataC when they
        // land DataD later (SPEC-0041; c-SBJ-1: the effect at 6.9, three
        // units, landing at 7.9, order back at 9.91).
        // PROVISIONAL: every unit in the wave is reached at the effect;
        // the wave's travel time is not built.
        b"AUim" => impale(s, h, c, &n),
        b"AEfk" => fan_of_knives(s, h, c, &n, deferred),
        b"AUcs" => carrion_swarm(s, h, c, &n, deferred),
        b"AUfn" => {
            let (Some(t), Some(owner)) = (c.target, s.unit(Some(h)).map(|u| u.owner)) else {
                return true;
            };
            let Some([x, y]) = s
                .unit(Some(t))
                .map(|u| [f32::from_bits(u.x), f32::from_bits(u.y)])
            else {
                return true;
            };
            let area = f32::from_bits(n.area);
            let near: Vec<u32> = s
                .units
                .iter()
                .copied()
                .filter(|&o| {
                    s.unit(Some(o)).is_some_and(|u| {
                        let (dx, dy) = (f32::from_bits(u.x) - x, f32::from_bits(u.y) - y);
                        u.alive
                            && !u.hidden
                            && movement::enemies(s, owner, u.owner)
                            && dx * dx + dy * dy <= area * area
                    })
                })
                .collect();
            // The target's 0 first, then DataA on every unit of the area,
            // the target too, each slowed after its hit as by a thunder
            // clap; the area's fog modifier, and the target's DataB last
            // (c-SBJ-1: 4.959991, slows to 8.959991, the modifier to
            // 7.964661).
            // PROVISIONAL: the slow's speeds are not built.
            let now = c.effect_q;
            super::table::clap_effect(s, h, n.cost);
            let damage = |target, amount, slow| Deferred::Damage {
                caster: h,
                target,
                amount,
                call: None,
                slow,
                at: None,
                fog: None,
                later_calls: false,
            };
            deferred.push(damage(t, 0, None));
            for o in movement::call_order(s, near) {
                let hero = s.unit(Some(o)).is_some_and(|u| is_hero(u.type_id));
                // The frost of `Units\MiscData.txt`: attacks 0.25 slower
                // (`FrostAttackSpeedDecrease`), moves 0.5 slower
                // (`FrostMoveSpeedDecrease`) (c-SBJ-1: gnoll 4's swing
                // at 5.22486).
                let fresh = attack_slow(s, o).is_none();
                let cooldown = super::attack::swing_cooldown(s, o);
                if let Some(Object::Unit(u)) = s.objects.get_mut(&o) {
                    u.slowed_until = Some((tick + duration(hero), FROST_ATTACK));
                    u.move_slow = Some(FROST_MOVE);
                    if fresh {
                        super::attack::slow_cooldown(u, now, FROST_ATTACK, cooldown);
                    }
                }
                deferred.push(damage(o, n.data[0], Some(add(now, seconds(hero)))));
            }
            deferred.push(Deferred::ClapArea {
                at: now,
                first: Some(h),
                hit: None,
            });
            deferred.push(damage(t, n.data[1], None));
        }
        // A damage event of 0 at the cast point, the burn DataB later
        // (SPEC-0041).
        // Its effect event, the 0 hit, then an object kept 1 s (c-SBK-1:
        // 2.909998, freed at 3.914951).
        b"AEmb" => {
            if let Some(t) = c.target {
                super::table::spell_effect_event(s, h);
                deferred.push(Deferred::Damage {
                    caster: h,
                    target: t,
                    amount: 0,
                    call: None,
                    slow: None,
                    at: None,
                    fog: None,
                    later_calls: false,
                });
                deferred.push(Deferred::Kept {
                    end: add(c.effect_q, 1.0f32.to_bits()),
                    target: None,
                });
            }
            bounce(s, h, c, &n, BounceKind::ManaBurn);
        }
        b"AOws" => {
            let Some(u) = s.unit(Some(h)) else {
                return true;
            };
            let (owner, x, y) = (u.owner, f32::from_bits(u.x), f32::from_bits(u.y));
            let area = f32::from_bits(n.area);
            let hit: Vec<u32> = s
                .units
                .iter()
                .copied()
                .filter(|&o| {
                    s.unit(Some(o)).is_some_and(|t| {
                        let ground = s
                            .data
                            .units
                            .get(&t.type_id)
                            .is_some_and(|d| d.target_type.iter().any(|c| c == "ground"));
                        let (dx, dy) = (f32::from_bits(t.x) - x, f32::from_bits(t.y) - y);
                        // The area reaches the unit's edge (c-SBI-1: kobold 6 at 273,
                        // collision 31, hit by the area 250).
                        let reach = area
                            + s.data
                                .units
                                .get(&t.type_id)
                                .map_or(0.0, |d| f32::from_bits(d.collision));
                        t.alive
                            && !t.hidden
                            && ground
                            && movement::enemies(s, owner, t.owner)
                            && dx * dx + dy * dy <= reach * reach
                    })
                })
                .collect();
            let stun = (seconds(false), seconds(true));
            // Its effect's event first, its own object after the hits, kept
            // Dur (c-SBI-1: 4.969878 to 7.969760).
            super::table::spell_effect_event(s, h);
            for o in movement::call_order(s, hit) {
                deferred.push(Deferred::StompHit {
                    caster: h,
                    target: o,
                    amount: n.data[0],
                    stun,
                    at: c.effect_q,
                });
            }
            deferred.push(Deferred::StompEnd {
                end: add(c.effect_q, n.duration),
            });
        }
        _ => {}
    }
    // By the clock of the tick of its effect (c-SAK-1: the Mountain King's Storm
    // Bolt at the very end of a tick, 3.039972: his mana grows from there, and his watch
    // of 75 is due at 39.508526).
    let clock = s.clock_of(c.effect_q);
    if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
        u.mana.pay(ow3_math::i2r(n.cost), clock);
        u.ready.retain(|&(a, _)| a != c.ability);
        u.ready
            .push((c.ability, tick + super::attack::ticks(n.cooldown)));
    }
    true
}

/// A Mirror Image under way (SPEC-0040): the hero, the tick its units
/// appear, the numbers of its level, and once they are made, each unit
/// with the tick its missile arrives, the hero's place among them.
#[derive(Clone, Debug, PartialEq)]
pub struct Mirror {
    hero: u32,
    appear: u64,
    /// The queue time of the timer that makes the units: the effect's
    /// plus DataD; their checks count from it (SPEC-0019; c-SAK-1:
    /// 36.299999 at 7262).
    appear_q: u32,
    numbers: crate::data::AbilityLevel,
    missile_speed: u32,
    made: Vec<(u32, u64)>,
    hero_place: usize,
}

/// 1 degree in radians.
const DEGREE: u32 = 0x3C8E_FA35;

/// The places of Mirror Image round `(x, y)` with facing `f` (radians):
/// `n` points at `distance`, point `k` at `f + 90 - k * 360 / n` degrees (SPEC-0040).
fn mirror_places(x: u32, y: u32, f: u32, n: u32, distance: u32) -> Vec<[u32; 2]> {
    let i2r = ow3_math::i2r;
    (0..n)
        .map(|k| {
            let degrees = sub(i2r(90), div(i2r(k as i32 * 360), i2r(n as i32)));
            let t = add(f, mul(degrees, DEGREE));
            [add(x, mul(distance, cos(t))), add(y, mul(distance, sin(t)))]
        })
        .collect()
}

/// Mirror Image takes effect for hero `h`: hidden at once, its target
/// checks stopped, its attackers dropping it; the units come DataD later
/// (SPEC-0040; c-SAK-1: effect 7162, units 7262).
/// The images it had die first, their triggers left to the caller, who gets them
/// (c-SEA-4: 37960 at 304.774806, 121569 .. 121576 after the effect's 121568).
/// PROVISIONAL: an image is known by its owner and type.
fn mirror_image(
    s: &mut State,
    h: u32,
    ability: i32,
    n: &crate::data::AbilityLevel,
    effect_q: u32,
) -> Vec<u32> {
    let died = super::table::mirror_effect(s, h, n.cost);
    super::walking::buffs_removed(s, h);
    if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
        u.hidden = true;
        u.checks_off = true;
        // Its regeneration from the attributes stops while it is away
        // (SPEC-0040).
        u.mana.hide(crate::data::attribute_regen(u.intelligence));
        u.life.hide(crate::data::attribute_regen(u.strength));
    }
    super::shops::buyer_hidden(s, h);
    movement::stop(s, h);
    target_dropped(s, h);
    let missile_speed = s
        .data
        .abilities
        .get(&ability)
        .map_or(0, |a| a.missile_speed);
    // In the tick that holds the end of the hidden time (c-SEA-4: 275.018677 after the
    // effect of 274.516266).
    let appear_q = add(effect_q, n.data_d);
    s.mirrors.push(Mirror {
        hero: h,
        appear: tick_of(s, appear_q),
        appear_q,
        numbers: *n,
        missile_speed,
        made: Vec::new(),
        hero_place: 0,
    });
    // The captains that have it as their target are told as at its death (c-SEA-4: the
    // Undead one at 304.774806, 121594 .. 121659).
    super::table::captain_target_hidden(s, h);
    // Away from now on, for the attackers that drop it.
    super::table::hidden_target_lost(s, h);
    movement::target_died(s, h);
    died
}

/// Hero `h`, standing, has no order and no target any more; it keeps its heading.
fn target_dropped(s: &mut State, h: u32) {
    if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
        u.attack_move = None;
        if let Some(m) = u.movement.as_mut() {
            m.order = movement::Order::Point;
            m.order_id = 0;
        }
    }
}

/// The living images of hero `h`.
pub(super) fn images_of(s: &State, h: u32) -> Vec<u32> {
    let Some(hero) = s.unit(Some(h)) else {
        return Vec::new();
    };
    s.units
        .iter()
        .copied()
        .filter(|&o| {
            o != h
                && s.unit(Some(o)).is_some_and(|u| {
                    u.alive
                        && u.illusion.is_some()
                        && u.owner == hero.owner
                        && u.type_id == hero.type_id
                })
        })
        .collect()
}

/// Whether hero `h` is hidden by its Mirror Image.
pub(super) fn mirror_away(s: &State, h: u32) -> bool {
    s.mirrors.iter().any(|m| m.hero == h) && s.unit(Some(h)).is_some_and(|u| u.hidden)
}

/// Whether `player` is a computer.
fn computer(s: &State, player: i32) -> bool {
    player < super::creeps::CREEPS
        && s.setup
            .slots
            .get(player as usize)
            .is_some_and(|p| p.controller == super::players::CONTROL_COMPUTER)
}

/// Radius round a hit hero in which its enemies are counted, and their number for a
/// Mirror Image.
const ANSWER_RADIUS: f32 = 500.0;
const ANSWER_ENEMIES: usize = 3;
/// Seconds between two counts.
const ANSWER_PAUSE: f32 = 0.5;

/// A computer player's hero `h`, hit by `attacker` at `at`, answers with Mirror Image
/// before its call for help and its captain (SPEC-0040, "When a computer player's hero
/// casts it"; c-SEA-4: 43647 at 274.217804, its mana full).
/// PROVISIONAL: the cases of life and of three enemies are not read in a game, nor which
/// units the count leaves out; the answers of other spells are not built.
pub(super) fn hit_answered(s: &mut State, h: u32, attacker: u32, at: u32) {
    let real = f32::from_bits;
    let Some(u) = s
        .unit(Some(h))
        .filter(|u| u.alive && is_hero(u.type_id) && u.casting.is_none())
    else {
        return;
    };
    let owner = u.owner;
    if !computer(s, owner) || real(at) < real(u.entries.spell_answer_until) {
        return;
    }
    let (x, y, type_id) = (real(u.x), real(u.y), u.type_id);
    let full = real(u.mana.value()) >= real(u.mana.max);
    let weak = real(u.life.value()) <= real(u.life.max) * 0.5;
    let Some((ability, level, _, _)) = ability_for(s, h, "mirrorimage") else {
        return;
    };
    if !ready(s, h, ability, level)
        || !super::fog::unit_visible(s, attacker, owner)
        || !s
            .unit(Some(attacker))
            .is_some_and(|a| movement::enemies(s, owner, a.owner))
    {
        return;
    }
    if !full && !weak {
        let image = s.units.iter().any(|&o| {
            s.unit(Some(o)).is_some_and(|o| {
                o.alive && o.illusion.is_some() && o.owner == owner && o.type_id == type_id
            })
        });
        if image {
            return;
        }
        if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
            u.entries.spell_answer_until = add(at, ANSWER_PAUSE.to_bits());
        }
        let near = s
            .units
            .iter()
            .filter_map(|&o| s.unit(Some(o)))
            .filter(|o| {
                let (dx, dy) = (real(o.x) - x, real(o.y) - y);
                o.alive
                    && !o.hidden
                    && movement::enemies(s, owner, o.owner)
                    && dx * dx + dy * dy <= ANSWER_RADIUS * ANSWER_RADIUS
                    && s.data
                        .units
                        .get(&o.type_id)
                        .is_some_and(|t| t.weapon.is_some() && !t.building && !t.worker)
            })
            .count();
        if near < ANSWER_ENEMIES {
            return;
        }
    }
    s.table.ai_spell_order = true;
    let cast = immediate_order(s, h, "mirrorimage") == Some(true);
    s.table.ai_spell_order = false;
    if cast {
        s.ai_spell_casters.insert(h);
        target_dropped(s, h);
    }
}

/// The Mirror Images of this tick: their units appear, and the missiles
/// to their places arrive (SPEC-0040).
fn mirrors(s: &mut State) {
    let tick = s.ticks;
    let mut list = std::mem::take(&mut s.mirrors);
    for m in &mut list {
        if m.appear == tick {
            mirror_appear(s, m);
        }
        let arrived: Vec<(usize, u32)> = m
            .made
            .iter()
            .enumerate()
            .filter(|(_, (_, at))| *at == tick)
            .map(|(k, (unit, _))| (k, *unit))
            .collect();
        for (k, unit) in arrived {
            if k == m.hero_place {
                super::table::mirror_hero_back(s, m.hero, unit);
                mirror_hero_back(s, m.hero, unit);
                super::table::mirror_hero_stops(s, m.hero);
                s.summons.push((m.hero, unit));
            } else {
                if let Some(Object::Unit(u)) = s.objects.get_mut(&unit) {
                    u.hidden = false;
                }
                s.summons.push((m.hero, unit));
            }
        }
    }
    let last = |m: &Mirror| m.made.iter().map(|&(_, at)| at).max().unwrap_or(m.appear);
    list.retain(|m| m.appear > tick || last(m) > tick);
    s.mirrors.extend(list);
}

/// The units of Mirror Image `m` appear, all hidden: a draw of game
/// generator 12 chooses the hero's place, then for each place in order an
/// illusion of the hero is made (its own draws of generator 2 and of the
/// script generator); the one at the hero's place stands in for him until
/// his missile arrives. Each lasts `Dur` from now (SPEC-0040; c-SAK-1).
///
/// The missiles fly straight from the hero's launch point at the
/// ability's missile speed (c-SAK-1: arrivals at 7288 and 7297).
fn mirror_appear(s: &mut State, m: &mut Mirror) {
    let tick = s.ticks;
    let Some(hero) = s.unit(Some(m.hero)).filter(|u| u.alive).cloned() else {
        return;
    };
    let images = f32::from_bits(m.numbers.data[0]) as u32;
    let n = images + 1;
    let places = mirror_places(hero.x, hero.y, hero.facing, n, m.numbers.range);
    // A die of `n` sides on the raw output (SPEC-0040; c-SAK-1: 0xEA8CF3FD
    // at 7262, place 1).
    let r = s.game_random[MIRROR_PLACE].step();
    m.hero_place = ((u64::from(r) * u64::from(n)) >> 32) as usize;
    let lasts = super::attack::ticks(m.numbers.duration);
    let clock = s.move_clock;
    let facing = super::facing::to_degrees(hero.facing);
    // The missiles leave from the hero's launch point (`launchY` ahead,
    // `launchX` to the right), floored to whole units (c-SAK-1: from
    // (1227, -1)).
    let launch = {
        let [side, ahead] = s.data.units.get(&hero.type_id).map_or([0, 0], |t| t.launch);
        let (fx, fy) = (cos(hero.facing), sin(hero.facing));
        [
            ow3_math::floor(add(hero.x, add(mul(fx, ahead), mul(fy, side)))),
            ow3_math::floor(add(hero.y, sub(mul(fy, ahead), mul(fx, side)))),
        ]
    };
    for place in places {
        let place = super::widgets::mirror_place(s, hero.type_id, place);
        let Some(e) =
            super::widgets::create_unit(s, hero.owner, hero.type_id, [place[0], place[1], facing])
        else {
            continue;
        };
        // The units enter their regions where they appear, at the queue
        // time of the ability's timer (SPEC-0049). The one at the hero's
        // place too (c-SAK-1: the image 20 and the stand-in 21 at 7262).
        let now = s.event_time.replace(m.appear_q);
        super::regions::test_unit(s, e);
        s.event_time = now;
        // A copy is in no record of the game sum (SPEC-0024).
        if let Some(list) = s.type_records.get_mut(&hero.owner)
            && let Some((_, q)) = list.iter_mut().find(|(t, _)| *t == hero.type_id)
        {
            q[1] -= 1;
            q[4] -= 1;
        }
        if let Some(Object::Unit(u)) = s.objects.get_mut(&e) {
            u.hidden = true;
            // Its first check counts from the clock of this tick (c-SEA-4: 275.087932
            // and 275.194945, made at 275.018677).
            u.next_acquire = add(clock, mul(u.acquire_phase, 0x3F00_0000));
            u.illusion = Some(Illusion {
                dealt: m.numbers.data[1],
                taken: m.numbers.data[2],
            });
            u.level = 0;
            u.xp = 0;
            u.life.max = hero.life.max;
            u.life.set(hero.life.value());
            u.mana.max = hero.mana.max;
            u.mana.set(hero.mana.value());
            u.skills = hero.skills.clone();
            u.strength = hero.strength;
            u.agility = hero.agility;
            u.intelligence = hero.intelligence;
            u.item_bonus = hero.item_bonus;
        }
        s.timed_life.push((tick + lasts + SUMMON_OVER, e));
        let at = s.table.now;
        s.table_at(m.appear_q);
        // A computer player's joins its attack captain, whatever its hero's (SPEC-0027).
        if computer(s, hero.owner) {
            super::table::mirror_copy_joins(s, e, hero.owner + super::table::ATTACK_CAPTAIN);
        } else {
            super::table::mirror_copy(s, e);
        }
        s.table.now = at;
        let (dx, dy) = (
            f32::from_bits(sub(place[0], launch[0])),
            f32::from_bits(sub(place[1], launch[1])),
        );
        // Its missile moves speed x 0.005 a tick and arrives in the tick
        // it reaches the place, counted from this one.
        let step = f32::from_bits(m.missile_speed).max(1.0) * f32::from_bits(crate::timers::TICK);
        // One shorter than its first step of 0.1 s takes one tick (SPEC-0040; c-SEA-4:
        // the 64 to the image 37960).
        let way = (dx * dx + dy * dy).sqrt();
        let steps = if way < f32::from_bits(m.missile_speed) * 0.1 {
            1
        } else {
            (way / step).ceil().max(1.0) as u64
        };
        m.made.push((e, tick + steps));
    }
    let at = s.table.now;
    s.table_at(m.appear_q);
    for &(e, _) in &m.made {
        super::table::mirror_missile(s, e);
    }
    s.table.now = at;
}

/// The missile to the hero's place arrives: the hero stands there and
/// shows again, the stand-in goes, and his target checks start again with
/// 0.01 s (SPEC-0040; c-SAK-1: 7298).
fn mirror_hero_back(s: &mut State, hero: u32, stand_in: u32) {
    let now = s.move_clock;
    // Where the stand-in is now: a computer player's walks to its captain, hidden
    // (c-SEA-4: 41395 from (8880, 8304) to (8910.746, 8268.037)).
    let min = [s.world_bounds[0], s.world_bounds[1]];
    let at = s.unit(Some(stand_in)).map(|u| match u.movement {
        Some(m) if m.velocity != [0, 0] => movement::absolute(m.position(now), min),
        _ => [u.x, u.y],
    });
    if let (Some(at), Some(Object::Unit(u))) = (at, s.objects.get_mut(&hero)) {
        // The hero keeps its own heading.
        u.facing = u.movement.map_or(u.facing, |m| m.heading);
        u.movement = None;
        u.rel = Some(movement::relative(at, min));
        u.x = at[0];
        u.y = at[1];
        u.hidden = false;
        u.checks_off = false;
        u.mana.show(crate::data::attribute_regen(u.intelligence));
        u.life.show(crate::data::attribute_regen(u.strength));
        if u.acquire_phase != super::NO_PHASE {
            u.next_acquire = add(now, movement::AFTER_DEATH);
        }
    }
    // PROVISIONAL: the hero is tested at his new place as a unit
    // moved by `SetUnitPosition` (SPEC-0049 does not cover it).
    super::regions::test_unit(s, hero);
    super::obstacles::died(s, stand_in);
    s.objects.remove(&stand_in);
    s.units.retain(|&u| u != stand_in);
    // It can be attacked again (SPEC-0019; c-SEA-4: ghoul 42894 leaves burrow 41919
    // for it at 275.187805).
    s.arriving = Some(hero);
    movement::announced(s, hero, now);
    s.arriving = None;
}

/// The game generator of the hero's place among Mirror Image's places
/// (SPEC-0040).
const MIRROR_PLACE: usize = 12;

/// What makes a unit an illusion (SPEC-0040): the factors of the damage
/// it deals and takes (`DataB`, `DataC` of Mirror Image).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Illusion {
    pub dealt: u32,
    pub taken: u32,
}

/// The Wind Walk fades that end in this tick, at the start of the tick
/// before the unit updates, read at the fade timer's expiry (SPEC-0040):
/// the unit's target checks stop until its next order, and an attack it
/// has is reset and taken up again, the unit stopping where it is and
/// searching towards its target's position at its update (c-SAK-1: the
/// Blademaster at 520 and 4621).
pub(super) fn fades(state: &mut State) {
    let tick = state.ticks;
    let faded: Vec<(u32, u32)> = state
        .units
        .iter()
        .filter_map(|&h| {
            let w = state.unit(Some(h))?.wind_walk?;
            (w.fade == tick && w.on(tick)).then_some((h, w.fade_clock))
        })
        .collect();
    for (h, clock) in faded {
        // An attack under way ends and is taken up again as a new goal with
        // its walk, before the state parts of the fade go (SPEC-0024;
        // c-SAK-1: the Blademaster at 4620).
        let attacking = movement::attacks(state, h);
        if attacking {
            super::table::attack_ended_at_fade(state, h);
        }
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.checks_off = true;
        }
        state.table.at_fade = true;
        movement::regive_attack(state, h, clock);
        state.table.at_fade = false;
        if attacking {
            super::table::walk_made_at_order(state, h);
        }
        super::table::wind_walk_faded(state, h);
    }
}

/// A Chain Lightning or Healing Wave on its way (SPEC-0040): it reaches
/// `target` at tick `at` with `amount`, then jumps every 0.25 s to
/// another unit within `area` of it, each time with `factor` of the
/// amount, until `left` units are reached.
#[derive(Clone, Debug, PartialEq)]
pub struct Bounce {
    caster: u32,
    owner: i32,
    kind: BounceKind,
    target: u32,
    at: u64,
    amount: u32,
    factor: u32,
    left: u32,
    area: f32,
    hit: Vec<u32>,
    /// A Flame Strike's point and the queue time of its next hit.
    point: [u32; 2],
    q: u32,
    /// An Impale wave's time in the air, and its stun after the landing
    /// for units and heroes.
    times: [u32; 3],
}

/// What a [`Bounce`] does where it arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BounceKind {
    /// Chain Lightning's damage.
    Lightning,
    /// Healing Wave's heal.
    Heal,
    /// Mana Burn's loss of mana and as much damage, once.
    ManaBurn,
    /// Impale's damage when a thrown unit lands, once.
    Land,
    /// Impale's wave: its next point, `left` of them to come.
    Wave,
    /// Entangling Roots' damage: a 0 event, nine hits a second apart, a
    /// last 0 event.
    Roots,
    /// Flame Strike's hits on the units round its point.
    Flame,
    /// The point mover a Flame Strike's order makes 0.01 s after it.
    Mover,
    /// A Flame Strike area's timer of random delays (game generator 23).
    Flames,
}

/// How long the objects of a bounce's effect and jumps are kept: 1 s for
/// Chain Lightning, 2 s for Healing Wave (c-SBI-1).
fn bounce_life(kind: BounceKind) -> u32 {
    if kind == BounceKind::Heal {
        2.0f32
    } else {
        1.0f32
    }
    .to_bits()
}

/// Fan of Knives' effect (`b"AEfk"` in `effect`): a knife at each enemy
/// within Area, the nearest first, at most DataB / DataA of them (DataB 0:
/// no limit). Each draws on game generator 25 (its look) and 26 (its
/// speed, Missilespeed + floor(out * 100 / 2^32)), and flies from the
/// caster's centre as one timer, its objects freed 5.0 s after its hit
/// (c-SBK-1: knives at kobolds 7, 5, 6 and ogre 4, speeds 717, 788, 798,
/// 768).
/// PROVISIONAL: the 100 is a field of the missile's data not yet found;
/// whether the search sorts by distance or only came out so is not read.
fn fan_of_knives(
    s: &mut State,
    h: u32,
    c: &Casting,
    n: &crate::data::AbilityLevel,
    deferred: &mut Vec<Deferred>,
) {
    let Some(u) = s.unit(Some(h)) else {
        return;
    };
    let (owner, x, y) = (u.owner, f32::from_bits(u.x), f32::from_bits(u.y));
    let area = f32::from_bits(n.area);
    let mut near: Vec<(u32, f32)> = s
        .units
        .iter()
        .copied()
        .filter_map(|o| {
            let t = s.unit(Some(o))?;
            let (dx, dy) = (f32::from_bits(t.x) - x, f32::from_bits(t.y) - y);
            let d = dx * dx + dy * dy;
            (t.alive && !t.hidden && movement::enemies(s, owner, t.owner) && d <= area * area)
                .then_some((o, d))
        })
        .collect();
    near.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (amount, cap) = (f32::from_bits(n.data[0]), f32::from_bits(n.data[1]));
    if cap > 0.0 && amount > 0.0 {
        near.truncate((cap / amount) as usize);
    }
    super::table::clap_effect(s, h, n.cost);
    let base = s
        .data
        .abilities
        .get(&c.ability)
        .map_or(0, |a| f32::from_bits(a.missile_speed) as u32);
    for (target, _) in near {
        s.game_random[KNIFE_LOOK].step();
        let out = s.game_random[KNIFE_SPEED].step();
        let speed = base + ((u64::from(out) * 100) >> 32) as u32;
        let objects = super::table::missile_launched(s);
        let speed = (speed as f32).to_bits();
        match super::attack::launch_spell_missile(s, h, target, n.data[0], speed, c.effect_q, false)
        {
            Some(mut missile) => {
                missile.spell = Some(super::attack::KNIFE);
                missile.objects = objects;
                s.missiles.push(missile);
            }
            None => deferred.push(Deferred::SpellHit {
                caster: h,
                target,
                amount: n.data[0],
                stun: super::attack::KNIFE,
                objects,
            }),
        }
    }
}

/// Carrion Swarm's effect (`b"AUcs"` in `effect`): a wave (Missilespeed)
/// DataC long towards the point, Area wide at the caster and DataD at its
/// end; each enemy in it takes an object, then DataA, at most DataB in
/// all, the nearest along the line first; then the caster's area fog
/// modifier. The wave's five missile objects go 5.0 s after its end
/// (c-SBJ-1: the effect at 9.8, kobolds 6 and 5, objects freed at
/// 10.124302, 12.80 and 15.533394).
/// PROVISIONAL: every unit in the wave is taken at the effect, and the
/// unit's object kept 0.32 s; the wave's travel is not read.
fn carrion_swarm(
    s: &mut State,
    h: u32,
    c: &Casting,
    n: &crate::data::AbilityLevel,
    deferred: &mut Vec<Deferred>,
) {
    let (Some(point), Some(u)) = (c.point, s.unit(Some(h))) else {
        return;
    };
    let (owner, x, y) = (u.owner, f32::from_bits(u.x), f32::from_bits(u.y));
    let (dx, dy) = (f32::from_bits(point[0]) - x, f32::from_bits(point[1]) - y);
    let length = f32::from_bits(ow3_math::natives::sqrt(add(
        (dx * dx).to_bits(),
        (dy * dy).to_bits(),
    )));
    let (reach, start, end) = (
        f32::from_bits(n.data[2]),
        f32::from_bits(n.area),
        f32::from_bits(n.data_d),
    );
    let mut hit: Vec<(u32, f32)> = s
        .units
        .iter()
        .copied()
        .filter_map(|o| {
            let t = s.unit(Some(o))?;
            let (px, py) = (f32::from_bits(t.x) - x, f32::from_bits(t.y) - y);
            let (along, across) = if length > 0.0 {
                (
                    (px * dx + py * dy) / length,
                    (px * dy - py * dx).abs() / length,
                )
            } else {
                (0.0, (px * px + py * py).sqrt())
            };
            let half = (start + (end - start) * along / reach) / 2.0;
            (t.alive
                && !t.hidden
                && movement::enemies(s, owner, t.owner)
                && (0.0..=reach).contains(&along)
                && across <= half)
                .then_some((o, along))
        })
        .collect();
    hit.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (amount, cap) = (f32::from_bits(n.data[0]), f32::from_bits(n.data[1]));
    if cap > 0.0 && amount > 0.0 {
        hit.truncate((cap / amount) as usize);
    }
    super::table::clap_effect(s, h, n.cost);
    let objects = super::table::missile_launched(s);
    let speed = s
        .data
        .abilities
        .get(&c.ability)
        .map_or(0, |a| a.missile_speed);
    if f32::from_bits(speed) > 0.0 {
        let gone = add(c.effect_q, ow3_math::div(n.data[2], speed));
        super::table::missile_hit(s, &objects, gone);
    }
    for (target, _) in hit {
        deferred.push(Deferred::Kept {
            end: add(c.effect_q, 0.32f32.to_bits()),
            target: None,
        });
        deferred.push(Deferred::Damage {
            caster: h,
            target,
            amount: n.data[0],
            call: None,
            slow: None,
            at: None,
            fog: None,
            later_calls: false,
        });
    }
    deferred.push(Deferred::ClapArea {
        at: c.effect_q,
        first: Some(h),
        hit: None,
    });
}

/// The game generators of a knife's look and speed (c-SBK-1).
const KNIFE_LOOK: usize = 25;
const KNIFE_SPEED: usize = 26;

/// Impale's effect (`b"AUim"` in `effect`).
fn impale(s: &mut State, h: u32, c: &Casting, n: &crate::data::AbilityLevel) {
    let (Some(point), Some(owner)) = (c.point, s.unit(Some(h)).map(|u| u.owner)) else {
        return;
    };
    super::table::clap_effect(s, h, n.cost);
    let mut wave = Bounce {
        caster: h,
        owner,
        kind: BounceKind::Wave,
        target: 0,
        at: s.ticks,
        amount: n.data[2],
        factor: 0,
        left: WAVE_STEPS + 1,
        area: f32::from_bits(n.data[0]),
        hit: Vec::new(),
        point,
        q: c.effect_q,
        times: [n.data_d, n.duration, n.hero_duration],
    };
    // Its first point at the effect itself.
    wave_step(s, &mut wave);
    if wave.left > 0 {
        s.bounces.push(wave);
    }
}

/// The steps of an Impale wave after its first point, 0.06 s apart, each
/// DataA / 5 further on (c-SBJ-1).
/// PROVISIONAL: the 5 steps, the 0.06 s and the first point's 125 are
/// read in the game, their data fields are not found.
const WAVE_STEPS: u32 = 5;
const IMPALE_STEP: f32 = 0.06;
const WAVE_FIRST: f32 = 125.0;

/// The next point of Impale wave `b`: the enemy ground units within 125
/// plus their collision size of it, not reached before, are thrown up:
/// stunned for the time in the air and then Dur (heroes HeroDur), taking
/// DataC when they land (SPEC-0041; c-SBJ-1: three at the effect, 6.9,
/// landing at 7.9, order back at 9.91).
fn wave_step(s: &mut State, b: &mut Bounce) {
    let k = WAVE_STEPS + 1 - b.left;
    let Some([x, y]) = s
        .unit(Some(b.caster))
        .map(|u| [f32::from_bits(u.x), f32::from_bits(u.y)])
    else {
        b.left = 0;
        return;
    };
    let (dx, dy) = (
        f32::from_bits(b.point[0]) - x,
        f32::from_bits(b.point[1]) - y,
    );
    let length = f32::from_bits(ow3_math::natives::sqrt(add(
        (dx * dx).to_bits(),
        (dy * dy).to_bits(),
    )));
    let along = WAVE_FIRST + b.area / WAVE_STEPS as f32 * k as f32;
    let (px, py) = if length > 0.0 {
        (x + dx / length * along, y + dy / length * along)
    } else {
        (x, y)
    };
    let reached: Vec<u32> = s
        .units
        .iter()
        .copied()
        .filter(|&o| {
            !b.hit.contains(&o)
                && s.unit(Some(o)).is_some_and(|t| {
                    let data = s.data.units.get(&t.type_id);
                    let ground = data.is_some_and(|d| d.target_type.iter().any(|c| c == "ground"));
                    let reach = WAVE_FIRST + data.map_or(0.0, |d| f32::from_bits(d.collision));
                    let (ex, ey) = (f32::from_bits(t.x) - px, f32::from_bits(t.y) - py);
                    t.alive
                        && !t.hidden
                        && ground
                        && movement::enemies(s, b.owner, t.owner)
                        && ex * ex + ey * ey <= reach * reach
                })
        })
        .collect();
    let now = add(b.q, (IMPALE_STEP * k as f32).to_bits());
    let ahead = movement::angle(dx.to_bits(), dy.to_bits());
    let back = add(ahead, std::f32::consts::PI.to_bits());
    let back = if f32::from_bits(back) >= std::f32::consts::TAU {
        ow3_math::sub(back, std::f32::consts::TAU.to_bits())
    } else {
        back
    };
    let [air, dur, hero_dur] = b.times;
    let landing = s.ticks + super::attack::ticks(air);
    for o in movement::call_order(s, reached) {
        b.hit.push(o);
        let hero = s.unit(Some(o)).is_some_and(|t| is_hero(t.type_id));
        super::table::stun_objects(s, b.caster, o, Vec::new());
        stun(
            s,
            o,
            b.caster,
            add(air, if hero { hero_dur } else { dur }),
            now,
            true,
        );
        if let Some(Object::Unit(t)) = s.objects.get_mut(&o) {
            t.entries.impale = true;
            // It is turned to face back along the wave: its facing and its
            // walk heading the wave's direction + pi (c-SBJ-1: kobolds 7 and 8
            // at pi after the wave of direction 0).
            t.facing = back;
            if let Some(m) = t.movement.as_mut() {
                m.heading = back;
            }
        }
        s.bounces.push(Bounce {
            caster: b.caster,
            owner: b.owner,
            kind: BounceKind::Land,
            target: o,
            at: landing,
            amount: b.amount,
            factor: 0,
            left: 1,
            area: 0.0,
            hit: Vec::new(),
            point: [0, 0],
            q: 0,
            times: [0; 3],
        });
    }
    b.left -= 1;
    let next = add(b.q, (IMPALE_STEP * (k + 1) as f32).to_bits());
    b.at = tick_of(s, next);
}

/// The next unit bounce `b` jumps to from `[x, y]`: for the lightning the
/// nearest enemy not hit yet, for the wave the most wounded friend not
/// healed yet, within its area; not an invulnerable one (c-SBM-1: the
/// paused creeps).
fn next_bounce(s: &State, b: &Bounce, [x, y]: [f32; 2]) -> Option<(u32, f32)> {
    let mut best: Option<(u32, f32)> = None;
    for &o in &s.units {
        let Some(t) = s.unit(Some(o)) else {
            continue;
        };
        if b.hit.contains(&o) || o == b.target || !t.alive || t.hidden || invulnerable(s, o) {
            continue;
        }
        let (dx, dy) = (f32::from_bits(t.x) - x, f32::from_bits(t.y) - y);
        let d2 = dx * dx + dy * dy;
        if d2 > b.area * b.area {
            continue;
        }
        let enemy = movement::enemies(s, b.owner, t.owner);
        let key = if b.kind == BounceKind::Heal {
            let missing = f32::from_bits(t.life.max) - f32::from_bits(t.life.value());
            if enemy || missing <= 0.0 {
                continue;
            }
            -missing
        } else {
            if !enemy {
                continue;
            }
            d2
        };
        if best.is_none_or(|(_, k)| key < k) {
            best = Some((o, key));
        }
    }
    best
}

/// The time between two jumps, 0.25 s.
const BOUNCE_TICKS: u64 = 50;

/// A new bounce from the effect of `c` (Chain Lightning or Healing Wave).
fn bounce(s: &mut State, h: u32, c: &Casting, n: &crate::data::AbilityLevel, kind: BounceKind) {
    // Chain Lightning's effect: its event's objects and one kept 1 s (c-SBI-1:
    // 2.879976, freed at 3.880051). PROVISIONAL: the other spells' objects.
    // Healing Wave's alike, kept 2 s (c-SBI-1: 6.899738 to 8.899607).
    if kind != BounceKind::ManaBurn && kind != BounceKind::Roots {
        super::table::spell_effect_event(s, h);
        let tick = s.table.now;
        let o = s.table.take(tick, "bounce: effect");
        let end = ow3_math::add(c.effect_q, bounce_life(kind));
        s.table.free_at_q(end, o, "bounce: effect");
    }
    let (Some(target), Some(owner)) = (c.target, s.unit(Some(h)).map(|u| u.owner)) else {
        return;
    };
    // Mana Burn reaches its unit DataB after the cast point, once.
    let (left, at) = if kind == BounceKind::ManaBurn {
        (1, s.ticks + super::attack::ticks(n.data[1]))
    } else if kind == BounceKind::Roots {
        (10, s.ticks + 2)
    } else {
        (
            f32::from_bits(n.data[1]).max(1.0) as u32,
            s.ticks + BOUNCE_TICKS,
        )
    };
    s.bounces.push(Bounce {
        caster: h,
        owner,
        kind,
        target,
        at,
        amount: n.data[0],
        factor: ow3_math::sub(1.0f32.to_bits(), n.data[2]),
        left,
        area: f32::from_bits(n.area),
        hit: Vec::new(),
        point: [0, 0],
        q: 0,
        times: [0; 3],
    });
}

/// The tick whose clock, at its end, reaches queue time `q`.
pub(super) fn tick_of(s: &State, q: u32) -> u64 {
    let (mut tick, mut clock) = (s.ticks, s.move_clock);
    while f32::from_bits(q) > f32::from_bits(add(clock, crate::timers::TICK)) {
        clock = add(clock, crate::timers::TICK);
        tick += 1;
    }
    tick
}

/// A Flame Strike from `h` at `point`: it lands `Cast` after the cast
/// point and hits the enemies within Area of it with DataA then and every
/// DataB after, `HeroDur / DataB + 1` times (SPEC-0039: 9).
///
/// PROVISIONAL: the steps are exact 0.33 s on the clock, the game's drift
/// to 67 ticks once (657) not read; the later DataC a second, the hits'
/// order and the spell's objects are not built.
fn flame_strike(s: &mut State, h: u32, c: &Casting, n: &crate::data::AbilityLevel) {
    let (Some(point), Some(owner)) = (c.point, s.unit(Some(h)).map(|u| u.owner)) else {
        return;
    };
    super::table::clap_effect(s, h, n.cost);
    let q = add(c.effect_q, n.cast);
    let at = tick_of(s, q);
    // Its cast ends by its timer at the landing (SPEC-0039; c-SEA-4: the Blood
    // Mage at 193.292084, the landing a tick after the 266 of the time).
    if let Some(Object::Unit(u)) = s.objects.get_mut(&h)
        && let Some(k) = u.casting.as_mut()
    {
        k.end_at = at;
    }
    s.bounces.push(Bounce {
        caster: h,
        owner,
        kind: BounceKind::Flame,
        target: h,
        at,
        amount: n.data[0],
        factor: n.data[1],
        left: u32::MAX,
        area: f32::from_bits(n.area),
        hit: Vec::new(),
        point,
        q,
        // The area's start (set at the landing), first phase and life;
        // the second phase's step and amount.
        times: [q, n.hero_duration, n.duration],
    });
    s.flame_second.push((h, n.data[2], n.data_d));
}

/// The game generator of a Flame Strike area's timer of random delays.
const FLAME_GENERATOR: usize = 23;

/// A firing of a Flame Strike area's timer of random delays (`Flames`):
/// its draws place flames only; the timer starts again with a delay
/// drawn last, and stops with the area (c-SBH-1, 02:10: 2n + 4 steps for
/// a count n).
fn flames_fire(s: &mut State, b: &mut Bounce) {
    // At its firing: n = 2 + two draws of 0 .. 9; past 5 one flame near
    // the centre (two draws) and n - 1; a start angle; two draws a flame;
    // then the next delay, a uniform draw.
    let g = &mut s.game_random[FLAME_GENERATOR];
    let die = |g: &mut crate::random::Random| ((u64::from(g.step()) * 10) >> 32) as u32;
    let mut n = 2 + die(g) + die(g);
    if n > 5 {
        g.step();
        g.step();
        n -= 1;
    }
    g.step();
    for _ in 0..n {
        g.step();
        g.step();
    }
    let out = g.step();
    let delay = (f32::from_bits(0x3F80_0000 | (out & 0x7F_FFFF)) - 1.0).to_bits();
    b.q = add(b.q, delay);
    // It stops with the area (`factor` holds the area's end).
    if f32::from_bits(b.q) > f32::from_bits(b.factor) {
        b.left = 0;
    } else {
        b.at = tick_of(s, b.q);
    }
}

/// The bounces that reach their units in this tick: a Chain Lightning's
/// damage, a Healing Wave's heal (never above the maximum), then the
/// next unit: for the lightning the nearest enemy not hit yet, for the
/// wave the most wounded friend not healed yet, within the area of the
/// unit just reached (SPEC-0040).
///
/// PROVISIONAL: ties keep the first unit made; "most wounded" taken as
/// the most life missing; the objects of both spells are not read.
fn bounces(s: &mut State, deferred: &mut Vec<Deferred>) {
    let tick = s.ticks;
    let mut all = std::mem::take(&mut s.bounces);
    let mut more = Vec::new();
    for b in &mut all {
        if b.at != tick {
            continue;
        }
        // Entangling Roots: 0 at 30 ticks after the cast point, DataA 2 ticks
        // later and every second, nine times, then 0 (SPEC-0041).
        if b.kind == BounceKind::Wave {
            wave_step(s, b);
            continue;
        }
        if b.kind == BounceKind::Mover {
            let objects = super::table::missile_launched(s);
            super::table::missile_hit(s, &objects, add(b.q, b.factor));
            b.left = 0;
            continue;
        }
        if b.kind == BounceKind::Flames {
            flames_fire(s, b);
            continue;
        }
        if b.kind == BounceKind::Flame {
            let [start, first, life] = b.times;
            let end = add(add(start, life), 0.01f32.to_bits());
            // At the landing the area's objects, kept, and its timer of
            // random delays (c-SBH-1: 1021 .. 1024 at 4.13).
            if b.q == start {
                let tick = s.table.now;
                let area = s.table.take_n(tick, 4, "flame strike: area");
                // Freed the last two in order, then the first two from the last
                // (c-SEA-4: 80980, 80981, 80979, 80978 at 196.799881).
                for k in [2, 3, 1, 0] {
                    s.table
                        .free_at_q(add(end, 5.0f32.to_bits()), area[k], "flame strike: area");
                }
                let flames = Bounce {
                    caster: b.caster,
                    owner: b.owner,
                    kind: BounceKind::Flames,
                    target: b.caster,
                    at: tick,
                    amount: 0,
                    factor: end,
                    left: 1,
                    area: 0.0,
                    hit: Vec::new(),
                    point: [0, 0],
                    q: start,
                    times: [0; 3],
                };
                let mut flames = flames;
                flames_fire(s, &mut flames);
                if flames.left > 0 {
                    more.push(flames);
                }
            }
            let [x, y] = b.point.map(f32::from_bits);
            // The caster's own units too (c-SEA-4: footman 43219 in the Blood
            // Mage's strike at 182.788925, its buff 80986).
            let hit: Vec<u32> = s
                .units
                .iter()
                .copied()
                .filter(|&o| {
                    s.unit(Some(o)).is_some_and(|t| {
                        let (dx, dy) = (f32::from_bits(t.x) - x, f32::from_bits(t.y) - y);
                        // Its size counts (c-SEA-4: footman 41519 at 211.69 in the
                        // area of 200 at 183.118240, collision 31).
                        // PROVISIONAL: read on this one.
                        let r = b.area
                            + s.data
                                .units
                                .get(&t.type_id)
                                .map_or(0.0, |d| f32::from_bits(d.collision));
                        t.alive && !t.hidden && dx * dx + dy * dy <= r * r
                    })
                })
                .collect();
            // The step's timer again, DataB on the clock; at the first
            // phase's end (HeroDur) it is started anew with DataD, the hits
            // then DataC (c-SBH-1: 4.00 from +3.67 to +8.67).
            let second = add(start, first);
            let mut next = add(b.q, b.factor);
            let mut switch = None;
            if f32::from_bits(b.q) < f32::from_bits(second)
                && f32::from_bits(next) > f32::from_bits(second)
                && let Some(&(_, amount, step)) =
                    s.flame_second.iter().find(|(c, _, _)| *c == b.caster)
            {
                next = add(second, step);
                switch = Some((amount, step));
            }
            // Per unit the step's object, kept the step's time less 0.01 s
            // (0.32 s, then 0.99 s), then the hit; the area's fog modifier after them
            // (c-SBH-1: footmen 3, 1, 4, 2; 1037 freed 3 s after the last
            // step).
            let kept = add(b.q, ow3_math::sub(b.factor, 0.01f32.to_bits()));
            let struck = hit.clone();
            deferred.push(Deferred::DamageFrom { at: Some(b.point) });
            for o in movement::call_order(s, hit) {
                // It goes with a unit the hit kills (c-SEA-4: murloc 36818's
                // 85151 at 193.292175).
                deferred.push(Deferred::Kept {
                    end: kept,
                    target: Some(o),
                });
                deferred.push(Deferred::Damage {
                    caster: b.caster,
                    target: o,
                    amount: b.amount,
                    call: None,
                    slow: None,
                    // The hit comes at the step's queue time (c-SEA-4: the Blood
                    // Mage's hold of 0.5 s from 200.962708, ending 201.462708).
                    at: Some(b.q),
                    fog: None,
                    later_calls: false,
                });
            }
            deferred.push(Deferred::DamageFrom { at: None });
            deferred.push(Deferred::ClapArea {
                at: b.q,
                first: Some(b.caster),
                // (c-SEA-4: the Blood Mage's of 182.788925, freed 3 s after the
                // step of 195.271820; that of 195.60 killed the one unit it
                // hit, the later ones hit none.)
                hit: Some(struck),
            });
            if let Some((amount, step)) = switch {
                b.factor = step;
                b.amount = amount;
            }
            if f32::from_bits(next) > f32::from_bits(end) {
                b.left = 0;
                s.flame_second.retain(|(c, _, _)| *c != b.caster);
            } else {
                b.q = next;
                b.at = tick_of(s, next);
            }
            continue;
        }
        if b.kind == BounceKind::Roots {
            let amount = if b.left == 11 || b.left == 1 {
                0
            } else {
                b.amount
            };
            if s.unit(Some(b.target)).is_some_and(|u| u.alive) {
                deferred.push(Deferred::Damage {
                    caster: b.caster,
                    target: b.target,
                    amount,
                    call: None,
                    slow: None,
                    at: None,
                    fog: None,
                    later_calls: false,
                });
            } else {
                b.left = 1;
            }
            b.at = tick
                + match b.left {
                    11 => 2,
                    2 => 199,
                    _ => 200,
                };
            b.left -= 1;
            continue;
        }
        let alive = s.unit(Some(b.target)).is_some_and(|u| u.alive);
        if alive {
            // The object of the jump on from this unit, kept as the effect's,
            // made before the hit or heal; none at the last (c-SBI-1: the
            // lightning at 627, 677 and 727, not 777; the wave at 1431 and
            // 1481). PROVISIONAL: a jump taken as due while units are left.
            let from = s
                .unit(Some(b.target))
                .map(|u| [f32::from_bits(u.x), f32::from_bits(u.y)]);
            let next = from.is_some_and(|p| next_bounce(s, b, p).is_some());
            if (b.kind == BounceKind::Lightning || b.kind == BounceKind::Heal) && b.left > 1 && next
            {
                let now = s.table.now;
                let o = s.table.take(now, "bounce: jump");
                let q = s.event_time.unwrap_or_else(|| s.timers.time());
                let end = ow3_math::add(q, bounce_life(b.kind));
                s.table.free_at_q(end, o, "bounce: jump");
            }
            if b.kind == BounceKind::ManaBurn {
                let mut burnt = 0;
                if let Some(Object::Unit(t)) = s.objects.get_mut(&b.target) {
                    let mana = t.mana.value();
                    burnt = if f32::from_bits(mana) < f32::from_bits(b.amount) {
                        mana
                    } else {
                        b.amount
                    };
                    t.mana.set(ow3_math::sub(mana, burnt));
                }
                deferred.push(Deferred::Damage {
                    caster: b.caster,
                    target: b.target,
                    amount: burnt,
                    call: None,
                    slow: None,
                    at: None,
                    fog: None,
                    later_calls: false,
                });
            } else if b.kind == BounceKind::Heal {
                if let Some(Object::Unit(t)) = s.objects.get_mut(&b.target) {
                    let life = add(t.life.value(), b.amount);
                    let life = if f32::from_bits(life) > f32::from_bits(t.life.max) {
                        t.life.max
                    } else {
                        life
                    };
                    t.life.set(life);
                }
            } else {
                deferred.push(Deferred::Damage {
                    caster: b.caster,
                    target: b.target,
                    amount: b.amount,
                    call: None,
                    slow: None,
                    at: None,
                    fog: None,
                    later_calls: false,
                });
            }
        }
        b.hit.push(b.target);
        b.left = b.left.saturating_sub(1);
        let Some([x, y]) = s
            .unit(Some(b.target))
            .map(|u| [f32::from_bits(u.x), f32::from_bits(u.y)])
        else {
            b.left = 0;
            continue;
        };
        let best = next_bounce(s, b, [x, y]);
        match best {
            Some((o, _)) if b.left > 0 => {
                b.target = o;
                b.at = tick + BOUNCE_TICKS;
                b.amount = ow3_math::mul(b.amount, b.factor);
            }
            _ => b.left = 0,
        }
    }
    all.retain(|b| b.left > 0);
    s.bounces.extend(all);
    s.bounces.extend(more);
}

/// A Resurrection of `h` (c-SBV-1 at 3.5): up to DataA dead units of its
/// owner, not heroes nor buildings, within Area of it, the nearest first,
/// stand up again where they lie with full life and no order.
///
/// PROVISIONAL: the order of the units is read from one case (all three
/// footmen nearest first); a tie, other players' dead and a decayed corpse
/// are not read.
fn resurrection(s: &mut State, h: u32, n: &crate::data::AbilityLevel, q: u32, animate: bool) {
    let Some(u) = s.unit(Some(h)) else {
        return;
    };
    let (owner, x, y) = (u.owner, f32::from_bits(u.x), f32::from_bits(u.y));
    let area = f32::from_bits(n.area);
    let mut dead: Vec<(f32, u32)> = s
        .units
        .iter()
        .filter_map(|&o| {
            let Some(Object::Unit(t)) = s.objects.get(&o) else {
                return None;
            };
            let d = s.data.units.get(&t.type_id)?;
            let (dx, dy) = (f32::from_bits(t.x) - x, f32::from_bits(t.y) - y);
            let far = dx * dx + dy * dy;
            (!t.alive
                && (animate || t.owner == owner)
                && !is_hero(t.type_id)
                && !d.building
                && t.entries.dead_corpse.is_some()
                && far <= area * area)
                .then_some((far, o))
        })
        .collect();
    dead.sort_by(|a, b| a.0.total_cmp(&b.0));
    let count = f32::from_bits(n.data[0]) as usize;
    let raised: Vec<u32> = dead.iter().take(count).map(|d| d.1).collect();
    for (_, t) in dead.into_iter().take(count) {
        super::graveyard::corpse_lost(s, t, q);
        if animate {
            super::table::animated(s, t);
            s.timed_life_q.push((add(q, n.duration), t));
        } else {
            super::table::resurrected(s, t);
        }
        let Some(Object::Unit(u)) = s.objects.get_mut(&t) else {
            continue;
        };
        // Raised, it is the caster's, cannot be hurt and looks for a target
        // 0.01 s after the effect (c-SBX-1: the three kobolds at 3.459962).
        // PROVISIONAL: the invulnerability is read from the log (no hits on
        // them).
        // Brought back, it checks for a target 0.01 s after the effect, on a
        // new phase (c-SBV-1: the footmen at 3.51, then every 0.5 s, hub #9).
        u.next_acquire = add(q, 0.01f32.to_bits());
        if animate {
            u.owner = owner;
            u.script_invulnerable = true;
            u.raised = true;
        }
        if animate {
            for g in &mut s.creep_groups {
                g.retain(|&m| m != t);
            }
        }
        u.alive = true;
        u.died_at = None;
        u.attack = None;
        u.movement = None;
        u.holding = false;
        let max = u.life.max;
        u.life.set(max);
        let type_id = u.type_id;
        // A raised unit counts for no player, alive or dead (c-SBX-1: G to the
        // end, hub #12). PROVISIONAL: the analyst's reading of the owner
        // change is still to come.
        if !animate {
            super::widgets::type_record(s, owner, type_id, |q| q[4] += 1);
        }
    }
    // Their check timers are started twice in the tick, the second time
    // the last first (c-SBV-1: footmen 6 and 8 at 9.009489, hub #9).
    // PROVISIONAL: the order of the second starts is inferred.
    for &t in &raised {
        s.acquire_starts += 1;
        let seq = s.acquire_starts;
        if let Some(Object::Unit(u)) = s.objects.get_mut(&t) {
            u.acquire_seq = seq;
        }
    }
}

/// An Earthquake's area (c-SBW-1, hub #10): its caster and point, Area,
/// the slow (DataC), the queue time of its next action and of its last,
/// its own five objects once it acts, and the units in it with their
/// objects.
#[derive(Clone, Debug, PartialEq)]
pub struct Quake {
    caster: u32,
    point: [u32; 2],
    area: u32,
    slow: u32,
    next: u32,
    stop: u32,
    objects: Vec<u32>,
    inside: Vec<(u32, u32)>,
    /// The units of `inside` its last action found out: they keep the slow
    /// and their object to its next action (c-SBW-1: the Blademaster out at
    /// 8.799524, his object freed at 9.799456, hub #10).
    leaving: Vec<u32>,
    /// An object it holds while units are in it, and whether it found none
    /// at its last action.
    occupied: Option<u32>,
    empty: bool,
}

/// How often an Earthquake's area acts after its first action.
const QUAKE_EVERY: f32 = 1.0;

/// The Earthquakes acting in this tick: each takes every living ground
/// unit in its area, of either side, in the grid order of calls: a unit
/// coming in is slowed by DataC, its walk made again at the new speed,
/// and takes an object; a unit gone out is no longer slowed and its object
/// goes. At its last action's time the area's objects and its units' go
/// (c-SBW-1: 3.8 to 27.8, hub #10).
///
/// PROVISIONAL: a unit counts within Area of its centre; its speed
/// back at its leaving is taken as at a slow's end; the damage to
/// buildings (DataB) is not done.
fn quakes(s: &mut State) {
    let tick = s.ticks;
    let next_clock = f32::from_bits(add(s.move_clock, crate::timers::TICK));
    let mut quakes = std::mem::take(&mut s.quakes);
    quakes.retain_mut(|q| {
        // Units dead since its last action took their objects with them.
        q.inside
            .retain(|&(o, _)| s.unit(Some(o)).is_some_and(|u| u.alive));
        while f32::from_bits(q.next) < next_clock {
            s.table_at(q.next);
            // Its last action is the one at its end: the actions run a little
            // early on the queue (c-SBW-1: 27.796334 for 27.7999, hub #10).
            if f32::from_bits(q.next) > f32::from_bits(q.stop) - 0.5 * QUAKE_EVERY {
                super::table::quake_ended(s, &q.objects, &q.inside);
                if let Some(o) = q.occupied.take() {
                    s.table.defer(o, "Earthquake: occupied");
                }
                for &(o, _) in &q.inside {
                    if let Some(Object::Unit(u)) = s.objects.get_mut(&o) {
                        u.move_slow = None;
                    }
                }
                s.table.now = tick;
                return false;
            }
            let first = q.objects.is_empty();
            if first {
                q.objects = super::table::quake_area(s);
            }
            let area = f32::from_bits(q.area);
            let (px, py) = (f32::from_bits(q.point[0]), f32::from_bits(q.point[1]));
            let now: Vec<u32> = s
                .units
                .iter()
                .copied()
                .filter(|&o| {
                    let Some(Object::Unit(u)) = s.objects.get(&o) else {
                        return false;
                    };
                    let Some(t) = s.data.units.get(&u.type_id) else {
                        return false;
                    };
                    // Area plus the unit's collision size (c-SBW-1: the Blademaster
                    // 255.1 from the centre of 250, in at 4.799891, hub #10).
                    let (dx, dy) = (f32::from_bits(u.x) - px, f32::from_bits(u.y) - py);
                    let r = area + f32::from_bits(t.collision);
                    u.alive && !u.hidden && !t.flying && dx * dx + dy * dy <= r * r
                })
                .collect();
            let gone: Vec<(u32, u32)> = q
                .inside
                .iter()
                .copied()
                .filter(|(o, _)| !now.contains(o))
                .collect();
            // A unit found out keeps its slow and object to the next action,
            // and loses them there if still out (c-SBW-1, hub #10).
            // PROVISIONAL: one back in by then keeps them, nothing made anew.
            let was_leaving = std::mem::take(&mut q.leaving);
            for (o, obj) in gone {
                if !was_leaving.contains(&o) {
                    q.leaving.push(o);
                    continue;
                }
                super::table::quake_left(s, o, obj);
                if let Some(Object::Unit(u)) = s.objects.get_mut(&o) {
                    u.move_slow = None;
                }
                q.inside.retain(|i| i.0 != o);
            }
            // The units already in it first, their slows renewed (c-SBW-1:
            // kobold 5's walk at 4.799891 before the Blademaster's object).
            if !first {
                let staying: Vec<u32> = q
                    .inside
                    .iter()
                    .map(|i| i.0)
                    .filter(|o| !q.leaving.contains(o))
                    .collect();
                for o in movement::call_order(s, staying) {
                    super::table::quake_renewed(s, o, false);
                }
            }
            let fresh: Vec<u32> = now
                .into_iter()
                .filter(|o| q.inside.iter().all(|i| i.0 != *o))
                .collect();
            for o in movement::call_order(s, fresh) {
                if let Some(Object::Unit(u)) = s.objects.get_mut(&o) {
                    u.move_slow = Some(q.slow);
                }
                let obj = super::table::quake_entered(s, o);
                q.inside.push((o, obj));
            }
            // Its object while units are in it: made after theirs, freed at the
            // second action in a row that finds none (c-SBW-1: 1215, made at
            // 3.8, freed at 10.8, the Blademaster gone at 9.8).
            // PROVISIONAL: inferred from one area.
            if !q.inside.is_empty() {
                q.empty = false;
                if q.occupied.is_none() {
                    q.occupied = Some(super::table::quake_occupied(s));
                }
            } else if q.empty {
                if let Some(o) = q.occupied.take() {
                    s.table.defer(o, "Earthquake: occupied");
                }
            } else {
                q.empty = true;
            }
            q.next = add(q.next, QUAKE_EVERY.to_bits());
        }
        s.table.now = tick;
        let _ = q.caster;
        true
    });
    s.quakes.extend(quakes);
}

/// A Death and Decay's area (c-SBX-1, hub #12): its point, Area, the share
/// of the maximum life each action takes (DataA), its caster, the queue
/// times of its first step (0 once taken), of its effect, of its next
/// action (0 until drawn) and of its end.
#[derive(Clone, Debug, PartialEq)]
pub struct Decay {
    point: [u32; 2],
    area: u32,
    share: u32,
    caster: u32,
    step: u32,
    effect: u32,
    next: u32,
    end: u32,
    /// Its last object, freed at its end.
    last: u32,
    /// The queue time of its next art spawn.
    spawn: u32,
}

/// Game generator 22, which draws the delay of a Death and Decay's first
/// action (hub #12).
const DECAY_GENERATOR: usize = 22;

/// The Deaths and Decays acting in this tick: 0.01 s after the effect a
/// draw of generator 22 gives the delay of the first action, and an
/// object kept 0.5 s from the effect; each action takes DataA of the
/// maximum life of every unit within Area of the point, of either side
/// (c-SBX-1: 16.00 of the ogre's 400 at 5.234375).
///
/// PROVISIONAL: the art pieces' draws of generator 23 and their objects of
/// the second pool are not made; the hits' buffs are not done; trees and
/// buildings are not hit.
fn decays(s: &mut State, deferred: &mut Vec<Deferred>) {
    let tick = s.ticks;
    let next_clock = f32::from_bits(add(s.move_clock, crate::timers::TICK));
    let mut decays = std::mem::take(&mut s.decays);
    decays.retain_mut(|d| {
        // Its art spawns, through its channel (c-SBX-1: 5.677326, 6.549392,
        // 6.765161, hub #12).
        while f32::from_bits(d.spawn) < next_clock
            && f32::from_bits(d.spawn) <= f32::from_bits(d.end)
        {
            let delay = decay_spawn(s);
            d.spawn = add(d.spawn, delay);
        }
        if d.step != 0 && f32::from_bits(d.step) < next_clock {
            s.table_at(d.step);
            let delay = s.game_random[DECAY_GENERATOR].fraction();
            d.next = add(d.step, delay);
            super::table::decay_step(s, add(d.effect, 0.5f32.to_bits()));
            d.step = 0;
            s.table.now = tick;
        }
        while d.next != 0 && f32::from_bits(d.next) < next_clock {
            if f32::from_bits(d.next) > f32::from_bits(d.end) {
                break;
            }
            // The units listed in the cells of the call grid its box covers,
            // with no distance test (c-SBX-1: the ogre 376 from the point, hit
            // at 5.234375, hub #12).
            // PROVISIONAL: read once.
            let area = f32::from_bits(d.area);
            let [x0, y0] = [s.world_bounds[0], s.world_bounds[1]].map(f32::from_bits);
            let (px, py) = (
                f32::from_bits(d.point[0]) - x0,
                f32::from_bits(d.point[1]) - y0,
            );
            let cell = |v: f32| (v / movement::CALL_CELL).floor() as i64;
            let (cx, cy) = (
                cell(px - area)..=cell(px + area),
                cell(py - area)..=cell(py + area),
            );
            let hit: Vec<u32> = s
                .units
                .iter()
                .copied()
                .filter(|&o| {
                    let Some(Object::Unit(u)) = s.objects.get(&o) else {
                        return false;
                    };
                    u.alive
                        && !u.hidden
                        && !invulnerable(s, o)
                        && u.call_cells
                            .iter()
                            .any(|((x, y), _)| cx.contains(x) && cy.contains(y))
                })
                .collect();
            for o in movement::call_order(s, hit) {
                let max = s.unit(Some(o)).map_or(0, |u| u.life.max);
                deferred.push(Deferred::Damage {
                    caster: d.caster,
                    target: o,
                    amount: mul(max, d.share),
                    call: None,
                    slow: None,
                    at: Some(d.next),
                    fog: None,
                    later_calls: false,
                });
            }
            d.next = add(d.next, 1.0f32.to_bits());
        }
        if f32::from_bits(d.end) < next_clock {
            s.table_at(d.end);
            s.table.now = tick;
            return false;
        }
        true
    });
    s.decays.extend(decays);
}

/// 0.2 s, the step of a Bladestorm.
const BLADESTORM_STEP: u32 = 0x3E4C_CCCD;

/// A Bladestorm (c-SBW-1, hub #10): its hero, Area, the damage of a step,
/// the queue times of its next step and of its end.
#[derive(Clone, Debug, PartialEq)]
pub struct Bladestorm {
    caster: u32,
    area: u32,
    damage: u32,
    next: u32,
    /// The steps left, the last its end.
    left: u32,
    /// Whether a step has hit yet (the first makes one more object).
    hit: bool,
    end: u32,
}

impl Bladestorm {
    /// Its hero.
    pub(super) fn hero(&self) -> u32 {
        self.caster
    }
}

/// The Bladestorms acting in this tick (c-SBW-1, hub #10): at each step
/// every living enemy within Area of the hero, in the call grid's order,
/// gets an object freed 0.01 s before the next step, then the step's
/// damage as spell damage; after the last one more object, kept.
///
/// PROVISIONAL: the units in Area taken as for Death and Decay (the call
/// grid's cells); the kept object's end (10.439348 for the first), the
/// hero's own attacks doing nothing and its end's objects are not read;
/// a step with no target makes nothing.
fn bladestorms(s: &mut State, deferred: &mut Vec<Deferred>) {
    let next_clock = f32::from_bits(add(s.move_clock, crate::timers::TICK));
    let mut list = std::mem::take(&mut s.bladestorms);
    list.retain_mut(|d| {
        while d.left > 0 && f32::from_bits(d.next) < next_clock {
            d.left -= 1;
            if d.left == 0 {
                // Its end: the hero's attack order ends (c-SBW-1: 9.899340).
                s.table_at(d.next);
                if let Some(Object::Unit(u)) = s.objects.get_mut(&d.caster) {
                    u.checks_off = false;
                }
                movement::stop(s, d.caster);
                super::table::order_ended(s, d.caster);
                s.table.now = s.ticks;
                break;
            }
            let caster = d.caster;
            let area = f32::from_bits(d.area);
            let targets: Vec<u32> = match s.unit(Some(caster)).filter(|u| u.alive) {
                Some(u) => {
                    let [x0, y0] = [s.world_bounds[0], s.world_bounds[1]].map(f32::from_bits);
                    let (px, py) = (f32::from_bits(u.x) - x0, f32::from_bits(u.y) - y0);
                    let cell = |v: f32| (v / movement::CALL_CELL).floor() as i64;
                    let (cx, cy) = (
                        cell(px - area)..=cell(px + area),
                        cell(py - area)..=cell(py + area),
                    );
                    let inside: Vec<u32> = s
                        .units
                        .iter()
                        .copied()
                        .filter(|&o| {
                            let Some(Object::Unit(u)) = s.objects.get(&o) else {
                                return false;
                            };
                            u.alive
                                && !u.hidden
                                && movement::hostile(s, caster, o)
                                && u.call_cells
                                    .iter()
                                    .any(|((x, y), _)| cx.contains(x) && cy.contains(y))
                        })
                        .collect();
                    movement::call_order(s, inside)
                }
                None => Vec::new(),
            };
            let after = sub(add(d.next, BLADESTORM_STEP), 0.01f32.to_bits());
            for &target in &targets {
                deferred.push(Deferred::Kept {
                    end: after,
                    target: Some(target),
                });
                deferred.push(Deferred::Damage {
                    caster,
                    target,
                    amount: d.damage,
                    call: None,
                    slow: None,
                    at: Some(d.next),
                    fog: None,
                    later_calls: false,
                });
            }
            // The first hitting step one more object, freed 0.54 s after
            // the end (c-SBW-1: 1241, to 10.439348).
            if !targets.is_empty() && !std::mem::replace(&mut d.hit, true) {
                deferred.push(Deferred::Kept {
                    end: add(d.end, 0.54f32.to_bits()),
                    target: None,
                });
            }
            d.next = add(d.next, BLADESTORM_STEP);
        }
        d.left > 0
    });
    s.bladestorms.extend(list);
}

/// A Tranquility's area (c-SBY-1, hub #11): its caster, Area, the heal
/// per second (DataA), the queue time of its step 0.01 s after the effect
/// (0 once taken), its last object and the units it heals.
#[derive(Clone, Debug, PartialEq)]
pub struct Tranquility {
    caster: u32,
    area: u32,
    heal: u32,
    step: u32,
    last: u32,
    healed: Vec<Healed>,
}

/// A unit a Tranquility heals: its heal's object, its life's limit watch
/// (renewed once the life is full) and its rate part.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Healed {
    unit: u32,
    object: u32,
    watch: u32,
    rate: u32,
    full: bool,
}

/// The Tranquilities acting in this tick (c-SBY-1, hub #11): at the step
/// 0.01 s after the effect each friendly unit within Area of the caster
/// gets its heal, DataA per second added to its life rate (SPEC-0013), with
/// a heal object, a limit watch on its life and a rate part; the watch is
/// made anew when the life reaches its maximum (the Priestess at
/// 38.425983, the Keeper at 40.030567).
///
/// PROVISIONAL: the units in Area are taken as for Death and Decay (the
/// call grid's cells); units entering or leaving the area later are not
/// read; the heal's object of the second pool is not made.
fn tranquilities(s: &mut State) {
    let tick = s.ticks;
    let next_clock = f32::from_bits(add(s.move_clock, crate::timers::TICK));
    let mut list = std::mem::take(&mut s.tranquilities);
    for d in &mut list {
        if d.step != 0 && f32::from_bits(d.step) < next_clock {
            s.table_at(d.step);
            let caster = d.caster;
            let at = s.unit(Some(caster)).map(|u| [u.x, u.y]);
            let area = f32::from_bits(d.area);
            let friends: Vec<u32> = match at {
                Some([x, y]) => {
                    let [x0, y0] = [s.world_bounds[0], s.world_bounds[1]].map(f32::from_bits);
                    let (px, py) = (f32::from_bits(x) - x0, f32::from_bits(y) - y0);
                    let cell = |v: f32| (v / movement::CALL_CELL).floor() as i64;
                    let (cx, cy) = (
                        cell(px - area)..=cell(px + area),
                        cell(py - area)..=cell(py + area),
                    );
                    let inside: Vec<u32> = s
                        .units
                        .iter()
                        .copied()
                        .filter(|&o| {
                            let Some(Object::Unit(u)) = s.objects.get(&o) else {
                                return false;
                            };
                            u.alive
                                && !u.hidden
                                && u.footprint.is_none()
                                && !movement::hostile(s, caster, o)
                                && u.call_cells
                                    .iter()
                                    .any(|((x, y), _)| cx.contains(x) && cy.contains(y))
                        })
                        .collect();
                    // As Starfall's, in the reverse of the call grid's order
                    // (c-SBY-1: the Priestess, then the Keeper, hub #11).
                    let mut order = movement::call_order(s, inside);
                    order.reverse();
                    order
                }
                None => Vec::new(),
            };
            for unit in friends {
                let (object, watch, rate) = super::table::tranquility_heal(s);
                if let Some(Object::Unit(u)) = s.objects.get_mut(&unit) {
                    u.life.change_rate(d.heal, 0);
                }
                d.healed.push(Healed {
                    unit,
                    object,
                    watch,
                    rate,
                    full: false,
                });
            }
            d.step = 0;
            s.table.now = tick;
        }
        for healed in &mut d.healed {
            let full = s
                .unit(Some(healed.unit))
                .is_some_and(|u| u.alive && u.life.value() == u.life.max);
            if full && !healed.full {
                healed.watch = super::table::life_watch_renewed(s, healed.watch);
                healed.full = true;
            }
        }
    }
    s.tranquilities.extend(list);
}

/// Unit `h` died: the objects of the Starfall streams at it go first among
/// its death's (c-SBY-1: 1199 with kobold 5 at 11.963993, hub #11).
pub(super) fn stream_target_died(s: &mut State, h: u32) {
    let mut freed = Vec::new();
    for d in &mut s.starfalls {
        for st in &mut d.streams {
            if st.target == h
                && let Some(o) = st.object.take()
            {
                freed.push(o);
            }
        }
    }
    for o in freed {
        s.table.defer(o, "Starfall: stream");
    }
}

/// Game generator 18, which draws a Starfall's star delays (hub #11).
const STAR_GENERATOR: usize = 18;

/// A Starfall's area (c-SBY-1, hub #11): its caster, Area, the damage of a
/// star (DataA), the interval of its streams (DataB), the queue time of
/// its step 0.01 s after the effect (0 once taken), its end and its last
/// object, and its star streams.
#[derive(Clone, Debug, PartialEq)]
pub struct Starfall {
    caster: u32,
    area: u32,
    damage: u32,
    interval: u32,
    step: u32,
    end: u32,
    last: u32,
    streams: Vec<Stream>,
}

/// A star stream: its target, the queue time of its next step and what
/// that step is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stream {
    target: u32,
    /// Its object, freed with its target's death (c-SBY-1: 1199 with
    /// kobold 5 at 11.963993).
    object: Option<u32>,
    next: u32,
    phase: StreamPhase,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum StreamPhase {
    First,
    Launch,
    Hit,
}

/// The Starfalls acting in this tick (c-SBY-1, hub #11). At the step 0.01 s
/// after the effect a stream starts for each enemy unit within Area of the
/// caster, each with its object and a draw `x` of generator 18, its first
/// step after `x`. Every step draws a new `x`: the first sets the next
/// after `T - x` (`T` the interval); a launch, its target still a living
/// enemy, sends a star that hits after `x + 0.1`, else waits `T - x` again;
/// a hit does DataA to the target from the caster and sets the next launch
/// after `T - x`.
///
/// PROVISIONAL: the units in Area are taken as for Death and Decay (the
/// call grid's cells); units entering later get no stream (not seen; they
/// would by the same notice); the star's object of the second pool is not
/// made.
fn starfalls(s: &mut State, deferred: &mut Vec<Deferred>) {
    let tick = s.ticks;
    let next_clock = f32::from_bits(add(s.move_clock, crate::timers::TICK));
    let mut starfalls = std::mem::take(&mut s.starfalls);
    starfalls.retain_mut(|d| {
        if d.step != 0 && f32::from_bits(d.step) < next_clock {
            s.table_at(d.step);
            let caster = d.caster;
            let at = s.unit(Some(caster)).map(|u| [u.x, u.y]);
            let area = f32::from_bits(d.area);
            let targets: Vec<u32> = match at {
                Some([x, y]) => {
                    let [x0, y0] = [s.world_bounds[0], s.world_bounds[1]].map(f32::from_bits);
                    let (px, py) = (f32::from_bits(x) - x0, f32::from_bits(y) - y0);
                    let cell = |v: f32| (v / movement::CALL_CELL).floor() as i64;
                    let (cx, cy) = (
                        cell(px - area)..=cell(px + area),
                        cell(py - area)..=cell(py + area),
                    );
                    let inside: Vec<u32> = s
                        .units
                        .iter()
                        .copied()
                        .filter(|&o| {
                            let Some(Object::Unit(u)) = s.objects.get(&o) else {
                                return false;
                            };
                            u.alive
                                && !u.hidden
                                && movement::hostile(s, caster, o)
                                && u.call_cells
                                    .iter()
                                    .any(|((x, y), _)| cx.contains(x) && cy.contains(y))
                        })
                        .collect();
                    // In the reverse of the call grid's order, each told it is in
                    // the area (c-SBY-1: kobold 3, kobold 5, the ogre, kobold 4,
                    // hub #11).
                    let mut order = movement::call_order(s, inside);
                    order.reverse();
                    order
                }
                None => Vec::new(),
            };
            let objects = super::table::star_streams(s, targets.len());
            for (target, object) in targets.into_iter().zip(objects) {
                let x = s.game_random[STAR_GENERATOR].fraction();
                d.streams.push(Stream {
                    target,
                    object: Some(object),
                    next: add(d.step, x),
                    phase: StreamPhase::First,
                });
            }
            d.step = 0;
            s.table.now = tick;
        }
        // A stream ends with its target's death, its object gone: no more
        // draws (c-SBY-1: turn 131's random part).
        d.streams.retain(|st| st.object.is_some());
        // The steps due, in the order of their times.
        while let Some(k) = (0..d.streams.len())
            .filter(|&k| {
                let e = f32::from_bits(d.streams[k].next);
                e < next_clock && e <= f32::from_bits(d.end)
            })
            .min_by(|&a, &b| {
                f32::from_bits(d.streams[a].next).total_cmp(&f32::from_bits(d.streams[b].next))
            })
        {
            let x = s.game_random[STAR_GENERATOR].fraction();
            let wait = sub(d.interval, x);
            let st = &mut d.streams[k];
            match st.phase {
                StreamPhase::First => {
                    st.next = add(st.next, wait);
                    st.phase = StreamPhase::Launch;
                }
                StreamPhase::Launch => {
                    let valid = s
                        .unit(Some(st.target))
                        .is_some_and(|u| u.alive && !u.hidden)
                        && movement::hostile(s, d.caster, st.target);
                    if valid {
                        st.next = add(st.next, add(x, 0.1f32.to_bits()));
                        st.phase = StreamPhase::Hit;
                    } else {
                        st.next = add(st.next, wait);
                    }
                }
                StreamPhase::Hit => {
                    if s.unit(Some(st.target)).is_some_and(|u| u.alive) {
                        deferred.push(Deferred::Damage {
                            caster: d.caster,
                            target: st.target,
                            amount: d.damage,
                            call: None,
                            slow: None,
                            at: Some(st.next),
                            fog: None,
                            later_calls: false,
                        });
                    }
                    st.next = add(st.next, wait);
                    st.phase = StreamPhase::Launch;
                }
            }
        }
        if f32::from_bits(d.end) < next_clock {
            s.table_at(d.end);
            s.table.now = tick;
            return false;
        }
        true
    });
    s.starfalls.extend(starfalls);
}

/// Game generator 23, which draws a Death and Decay's art (hub #12).
const ART_GENERATOR: usize = 23;

/// A Death and Decay's art spawn (c-SBX-1, hub #12), its draws on game
/// generator 23: two dice of 10 for the count N = 2 + d1 + d2; above 5 a
/// piece near the centre (two draws) and N - 1 on the ring, else N; the
/// ring's start angle; two draws a ring piece; the delay to the next
/// spawn, a fraction of 1. The delay. The pieces themselves are art only.
fn decay_spawn(s: &mut State) -> u32 {
    let g = &mut s.game_random[ART_GENERATOR];
    let die = |r: u32| ((u64::from(r) * 10) >> 32) as u32;
    let n = 2 + die(g.step()) + die(g.step());
    let ring = if n > 5 {
        g.step();
        g.step();
        n - 1
    } else {
        n
    };
    g.step();
    for _ in 0..ring {
        g.step();
        g.step();
    }
    g.fraction()
}

/// The Carrion Beetles ability (`AUcb`) hero `h` learned, with its level.
fn beetles_of(state: &State, h: u32) -> Option<(i32, i32)> {
    let u = state.unit(Some(h))?;
    u.skills.iter().copied().find(|&(a, level)| {
        level > 0
            && state
                .data
                .abilities
                .get(&a)
                .is_some_and(|d| d.code == i32::from_be_bytes(*b"AUcb"))
    })
}

/// Hero `h` takes a new order: its automatic Carrion Beetles check comes
/// 0.02 s later, replacing a pending one (SPEC-0041, "Carrion beetles: the
/// automatic cast"; c-SEA-4: the Crypt Lord at 178.038803, check at
/// 178.058762).
/// PROVISIONAL: the automatic cast is on for a computer player's hero only.
pub(super) fn beetles_arm(state: &mut State, h: u32) {
    // Not while the spell cools down: the check set at the cast stays
    // (c-SEA-4: the Crypt Lord's orders of 182.629 .. 183.108 after its
    // cast of 181.06, its check at 187.549026).
    let Some((ability, level)) = beetles_of(state, h) else {
        return;
    };
    if !ready(state, h, ability, level) && state.beetle_checks.contains_key(&h) {
        return;
    }
    let computer = state.unit(Some(h)).is_some_and(|u| {
        state
            .setup
            .slots
            .get(u.owner as usize)
            .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER)
    });
    if !computer {
        return;
    }
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    state.beetle_checks.insert(h, add(now, 0.02f32.to_bits()));
}

/// The automatic Carrion Beetles checks due before `before` (all of this
/// tick without it): with the ability ready and a corpse found, the hero is
/// ordered to cast on it and checks again 6.4 s on; else 3.0 s on
/// (SPEC-0041, "Carrion beetles: the automatic cast"; c-SEA-4: the Crypt
/// Lord on 35748's corpse at 181.062515).
/// PROVISIONAL: a corpse counts from its unit's death time after the death
/// (35748 not found 0.5 s after it, found 3.5 s after); the hero states and orders
/// that block it and the limit of 5 beetles are not done.
pub(super) fn beetle_checks_due(state: &mut State, before: Option<u32>) {
    let end = add(state.move_clock, crate::timers::TICK);
    let mut due: Vec<(u32, u32)> = state
        .beetle_checks
        .iter()
        .filter(|&(_, &q)| {
            f32::from_bits(q) <= f32::from_bits(end)
                && before.is_none_or(|b| f32::from_bits(q) < f32::from_bits(b))
        })
        .map(|(&h, &q)| (q, h))
        .collect();
    due.sort_by(|a, b| f32::from_bits(a.0).total_cmp(&f32::from_bits(b.0)));
    for (q, h) in due {
        state.beetle_checks.remove(&h);
        let Some((ability, level)) = beetles_of(state, h) else {
            continue;
        };
        if !state.unit(Some(h)).is_some_and(|u| u.alive) {
            continue;
        }
        // It looks as far as it does for enemies, at least 600, to the corpse's edge
        // (c-SEA-4: none at 304.219846, ghoul 42894's 869.6 away).
        let range = state
            .unit(Some(h))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(0.0, |d| f32::from_bits(d.acquire))
            .max(LEAST_CORPSE_RANGE);
        let corpse = ready(state, h, ability, level)
            .then(|| corpse_for(state, h, range.to_bits(), false))
            .flatten();
        let Some(corpse) = corpse else {
            state.beetle_checks.insert(h, add(q, 3.0f32.to_bits()));
            continue;
        };
        let Some(at) = movement::position_of(state, corpse) else {
            continue;
        };
        state.table_at(q);
        super::table::beetles_ordered(state, h);
        movement::hold_attack_move(state, h);
        let casting = Casting {
            order_id: BEETLES_ORDER,
            ability,
            level,
            target: None,
            effect_at: None,
            end_at: 0,
            effect_q: 0,
            channels: false,
            point: Some(at),
        };
        if movement::cast_point_order(state, h, BEETLES_ORDER, at)
            && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        {
            u.casting = Some(casting);
        }
        super::table::beetles_ordered_walk(state, h);
        state.table.now = state.ticks;
        // (The order re-arms the check at 0.02 s; a cast sets 6.4 s.)
        state.beetle_checks.insert(h, add(q, 6.4f32.to_bits()));
    }
}

/// The least range in which the automatic Carrion Beetles of a computer player's hero
/// look for a corpse.
const LEAST_CORPSE_RANGE: f32 = 600.0;

/// The order of Carrion Beetles (`carrionscarabs`).
const BEETLES_ORDER: i32 = 852_551;

/// The corpse nearest to hero `h` within `range` that its check can take (to the corpse's
/// edge for the beetles, `skip_targeted` false):
/// a dead unit, not a hero nor a building, its body still there and its
/// death time over.
fn corpse_for(state: &State, h: u32, range: u32, skip_targeted: bool) -> Option<u32> {
    let u = state.unit(Some(h))?;
    // For Cannibalize, not one another unit's cast is on, at it or at its
    // place (SPEC-0051; c-SEA-4: 35748's, the Crypt Lord's beetles' from
    // 181.06, passed over by ghoul 42830 at 181.406799). The beetles take
    // one a Cannibalize is on (40672's at 187.549026, ghoul 42830 on it).
    // PROVISIONAL: the asymmetry is read on these two cases.
    let targeted = |o: u32, at: [u32; 2]| {
        state.units.iter().any(|&c| {
            c != h
                && state.unit(Some(c)).is_some_and(|w| {
                    w.alive
                        && w.casting
                            .is_some_and(|k| k.target == Some(o) || k.point == Some(at))
                })
        })
    };
    let (x, y) = (f32::from_bits(u.x), f32::from_bits(u.y));
    let reach = f32::from_bits(range).max(0.0);
    let tick = state.ticks;
    state
        .units
        .iter()
        .filter_map(|&o| {
            let Some(Object::Unit(t)) = state.objects.get(&o) else {
                return None;
            };
            let d = state.data.units.get(&t.type_id)?;
            let since = t.died_at?;
            let over = since + super::attack::ticks(d.death_time) <= tick;
            let (dx, dy) = (f32::from_bits(t.x) - x, f32::from_bits(t.y) - y);
            let far = dx * dx + dy * dy;
            let edge = if skip_targeted {
                0.0
            } else {
                f32::from_bits(d.collision)
            };
            let reach = reach + edge;
            (!t.alive
                && !is_hero(t.type_id)
                && !d.building
                && t.entries.dead_corpse.is_some()
                && over
                && far <= reach * reach
                && !(skip_targeted && targeted(o, [t.x, t.y])))
            .then_some((far, o))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map(|(_, o)| o)
}

/// The effect of Carrion Beetles on the corpse at the cast's point: a
/// beetle of the caster's player made at the corpse, the corpse removed
/// (SPEC-0041; c-SEA-4: the Crypt Lord at 181.531540, beetle 39552 from
/// 35748's corpse).
/// PROVISIONAL: one beetle; the beetle's timed life, limit and the
/// captain's records for it are not done.
fn beetles_effect(s: &mut State, h: u32, c: &Casting, n: &crate::data::AbilityLevel) {
    let Some(at) = c.point else {
        return;
    };
    let corpse = s
        .units
        .iter()
        .copied()
        .filter(|&o| {
            s.unit(Some(o))
                .is_some_and(|t| !t.alive && t.entries.dead_corpse.is_some())
        })
        .min_by(|&a, &b| {
            let d = |o: u32| {
                s.unit(Some(o)).map_or(f32::INFINITY, |t| {
                    let (dx, dy) = (
                        f32::from_bits(t.x) - f32::from_bits(at[0]),
                        f32::from_bits(t.y) - f32::from_bits(at[1]),
                    );
                    dx * dx + dy * dy
                })
            };
            d(a).total_cmp(&d(b)).then(a.cmp(&b))
        });
    let Some(corpse) = corpse else {
        return;
    };
    // A corpse another unit eats makes no beetle: the order ends at once
    // (c-SEA-4: the Crypt Lord at 188.008072, ghoul 42830 on 40672's
    // corpse from 187.728653).
    // PROVISIONAL: whether the cooldown starts is not read.
    let eaten = s.units.iter().any(|&o| {
        o != h
            && s.unit(Some(o)).is_some_and(|u| {
                u.casting.is_some_and(|k| {
                    k.order_id == CANNIBALIZE_ORDER
                        && k.target == Some(corpse)
                        && k.effect_at.is_some()
                })
            })
    });
    if eaten {
        let tick = s.ticks;
        if let Some(Object::Unit(u)) = s.objects.get_mut(&h)
            && let Some(k) = u.casting.as_mut()
        {
            k.end_at = tick;
        }
        return;
    }
    let Some(owner) = s.unit(Some(h)).map(|u| u.owner) else {
        return;
    };
    // The beetle has the corpse's facing (c-SEA-4: 5.0992 of troll 35710's).
    let Some((place, facing)) = s.unit(Some(corpse)).map(|t| ([t.x, t.y], t.facing)) else {
        return;
    };
    let beetle = super::widgets::create_unit_by_script(
        s,
        owner,
        n.unit_id,
        [place[0], place[1], super::facing::to_degrees(facing)],
    );
    if let Some(beetle) = beetle {
        s.table.summon_made = true;
        super::table::unit_made(s, beetle);
        s.table.summon_made = false;
        super::table::summon_taken_up(s, h, beetle);
    }
    super::graveyard::corpse_lost(s, corpse, c.effect_q);
    super::table::beetles_corpse_removed(s, h, corpse);
    // It is a unit no more (c-SEA-4: 35748 of 181.531631 has no sight change at
    // the dusk of 200.199966).
    s.units.retain(|&u| u != corpse);
    // Its check comes again 0.02 s after the cooldown's end, the pending one
    // cancelled (c-SEA-4: 187.529068 + 0.02).
    s.beetle_checks
        .insert(h, add(add(c.effect_q, n.cooldown), 0.02f32.to_bits()));
}

/// The queue time of the first area step due in this tick (a Flame
/// Strike's damage step), if any.
pub(super) fn first_step_q(s: &State) -> Option<u32> {
    s.bounces
        .iter()
        .filter(|b| b.at == s.ticks && b.kind == BounceKind::Flame)
        .map(|b| b.q)
        .min_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)))
}

/// The research that makes Cannibalize available.
const RUAC: i32 = i32::from_be_bytes(*b"Ruac");

/// The ability of unit `h` that is a Cannibalize (`Acan`), of a computer
/// player's living unit.
fn cannibalize_of(state: &State, h: u32) -> Option<i32> {
    let u = state.unit(Some(h)).filter(|u| u.alive)?;
    let computer = state
        .setup
        .slots
        .get(u.owner as usize)
        .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER);
    let acan = i32::from_be_bytes(*b"Acan");
    state
        .data
        .units
        .get(&u.type_id)
        .filter(|_| computer)?
        .abilities
        .iter()
        .copied()
        .find(|a| state.data.abilities.get(a).is_some_and(|d| d.code == acan))
}

/// Unit `h` was made: a computer player's ghoul checks its Cannibalize
/// every 2.0 s from then on (SPEC-0051, "The check").
pub(super) fn cannibalize_armed(state: &mut State, h: u32) {
    if cannibalize_of(state, h).is_some() {
        // From the clock of the tick that its training ends in and not the
        // training's own expiry (c-SEA-4: a ghoul trained at 233.431046, at queue
        // time 233.433609).
        let from = state.engine_clock.unwrap_or(state.move_clock);
        let first = add(from, 2.0f32.to_bits());
        state.cannibalize_checks.insert(h, first);
    }
}

/// The ghouls' timer checks of Cannibalize due before `before` (all of this
/// tick without it), in the order of their times (SPEC-0051; c-SEA-4:
/// 43329, made at 97.429665, on 40642's corpse at 197.428482).
pub(super) fn cannibalize_checks_due(state: &mut State, before: Option<u32>) {
    let end = add(state.move_clock, crate::timers::TICK);
    let mut due: Vec<(u32, u32)> = state
        .cannibalize_checks
        .iter()
        .filter(|&(_, &q)| {
            f32::from_bits(q) <= f32::from_bits(end)
                && before.is_none_or(|b| f32::from_bits(q) < f32::from_bits(b))
        })
        .map(|(&h, &q)| (q, h))
        .collect();
    due.sort_by(|a, b| f32::from_bits(a.0).total_cmp(&f32::from_bits(b.0)));
    for (q, h) in due {
        if !state.unit(Some(h)).is_some_and(|u| u.alive) {
            state.cannibalize_checks.remove(&h);
            continue;
        }
        state.cannibalize_checks.insert(h, add(q, 2.0f32.to_bits()));
        if let Some((ability, corpse)) = cannibalize_corpse(state, h, true) {
            state.table_at(q);
            cannibalize(state, h, ability, corpse);
            state.table.now = state.ticks;
        }
    }
}

/// The corpse a computer player's unit with Cannibalize (`Acan`) orders
/// itself to eat at a hit or, with `timer`, at its own timer (SPEC-0051,
/// "The check"): the research done, no move nor Cannibalize under way, at
/// most half of its life left, at the timer no attack target unless at most
/// a quarter is left, and the nearest usable corpse within `DataB`, for a
/// held unit within its cast range.
/// PROVISIONAL: the preference before the distance is not identified.
pub(super) fn cannibalize_corpse(state: &State, h: u32, timer: bool) -> Option<(i32, u32)> {
    let ability = cannibalize_of(state, h)?;
    let u = state.unit(Some(h))?;
    if state
        .upgrade_levels
        .get(&(u.owner, RUAC))
        .copied()
        .unwrap_or(0)
        <= 0
    {
        return None;
    }
    let busy = u.casting.is_some_and(|c| c.order_id == CANNIBALIZE_ORDER);
    // PROVISIONAL: the AI move (851988) counts as a move here.
    if busy
        || u.movement
            .is_some_and(|m| m.order_id() == movement::ORDER_MOVE)
    {
        return None;
    }
    let (life, max) = (f32::from_bits(u.life.value()), f32::from_bits(u.life.max));
    if life > max * 0.5 {
        return None;
    }
    if timer && life > max * 0.25 && super::table::attack_target_of(state, h).is_some() {
        return None;
    }
    let n = numbers(state, ability, 1);
    let area = if super::attack::held(state, h) {
        n.range
    } else {
        n.data[1]
    };
    corpse_for(state, h, area, true).map(|c| (ability, c))
}

/// The order of Cannibalize (`cannibalize`).
pub(super) const CANNIBALIZE_ORDER: i32 = 852_188;

/// Unit `h` orders itself to Cannibalize `corpse` with `ability` at a hit or
/// its timer (SPEC-0051, "Order"; c-SEA-4: ghoul 42830 at
/// 187.134888): its order ends, the walk to the corpse starts.
pub(super) fn cannibalize(state: &mut State, h: u32, ability: i32, corpse: u32) {
    let casting = Casting {
        order_id: CANNIBALIZE_ORDER,
        ability,
        level: 1,
        target: Some(corpse),
        effect_at: None,
        end_at: 0,
        effect_q: 0,
        channels: false,
        point: None,
    };
    // At a hit before the tick's step it has moved to the tick's end (c-SEA-4:
    // ghoul 42894 at (9136.410, 7621.270) at 293.911316).
    let clock = movement::order_tick_end(state);
    movement::halt_at(state, h, clock);
    movement::stop(state, h);
    if let Some(at) = movement::position_of(state, corpse)
        && movement::cast_order_at(state, h, corpse, CANNIBALIZE_ORDER, at)
        && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
    {
        u.casting = Some(casting);
    }
    super::table::cannibalize_ordered(state, h);
}

/// A Cannibalize whose heal has started (`cannibalize_heals`).
#[derive(Clone, Copy, Debug)]
pub(super) struct Eating {
    /// The corpse, until it is used up.
    corpse: Option<u32>,
    /// The life a second.
    heal: u32,
    /// The queue time of the arrival after the life's stamp.
    lag: u32,
    /// The queue time of its order's end, once at full life.
    end_q: Option<u32>,
}

/// The times of the areas and waves of spells moved back by `by` (`wrap`).
pub(super) fn clocks_back(state: &mut State, by: u32) {
    use super::wrap::back;
    state
        .mirrors
        .iter_mut()
        .for_each(|m| back(&mut m.appear_q, by));
    state
        .waves
        .iter_mut()
        .for_each(|w| back(&mut w.start_q, by));
    state.bounces.iter_mut().for_each(|b| back(&mut b.q, by));
    for q in &mut state.quakes {
        back(&mut q.next, by);
        back(&mut q.stop, by);
    }
    for d in &mut state.decays {
        for t in [
            &mut d.step,
            &mut d.effect,
            &mut d.next,
            &mut d.end,
            &mut d.spawn,
        ] {
            back(t, by);
        }
    }
    for s in &mut state.starfalls {
        back(&mut s.step, by);
        back(&mut s.end, by);
        s.streams.iter_mut().for_each(|t| back(&mut t.next, by));
    }
    state
        .tranquilities
        .iter_mut()
        .for_each(|t| back(&mut t.step, by));
    for b in &mut state.bladestorms {
        back(&mut b.next, by);
        back(&mut b.end, by);
    }
}

impl Eating {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        super::wrap::back_opt(&mut self.end_q, by);
    }
}

/// Unit `h` at its corpse heals DataA a second (SPEC-0051, "Channel and
/// heal"; c-SEA-4: ghoul 42830 from 122.0 at 187.728653).
fn cannibalize_heals(s: &mut State, h: u32, c: &Casting) {
    let heal = n_heal(&s.data, c.ability);
    // Its stamp is the world clock at its event, that of the tick before the
    // one whose step has the event.
    let clock = if f32::from_bits(s.move_clock) > f32::from_bits(c.effect_q) {
        sub(s.move_clock, crate::timers::TICK)
    } else {
        s.move_clock
    };
    if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
        let rate = add(u.life.rate(), heal);
        u.life.retarget(rate);
        u.life.stamp = Some(clock);
        u.life.turns = 0;
    }
    s.eating.insert(
        h,
        Eating {
            corpse: c.target,
            heal,
            lag: sub(c.effect_q, clock),
            end_q: None,
        },
    );
}

/// The heal of eating unit `h` is over: its rate goes, the corpse is used up.
fn cannibalize_heal_over(s: &mut State, h: u32, eating: &mut Eating) {
    let Some(corpse) = eating.corpse.take() else {
        return;
    };
    if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
        let rate = sub(u.life.rate(), eating.heal);
        u.life.retarget(rate);
    }
    super::table::cannibalize_corpse_removed(s, h, corpse);
    s.units.retain(|&u| u != corpse);
}

/// If eating unit `h` is at full life in tick `tick`, its corpse goes and
/// its order ends 0.01 s later (SPEC-0051, "The end at full life"; c-SEA-4:
/// ghoul 42830 at 208.528641 and 208.540375). Gives the tick of that end.
fn cannibalize_full(s: &mut State, h: u32, tick: u64) -> Option<u64> {
    let mut eating = *s.eating.get(&h)?;
    let life = s.unit(Some(h))?.life;
    if eating.corpse.is_none() || life.value() != life.max {
        return None;
    }
    // The queue time of the event: the stamp and the time to the maximum, as
    // much later than the world clock as the arrival's.
    let healed = f32::from_bits(sub(life.max, life.base)) / f32::from_bits(life.rate);
    let stamp = life.stamp.map_or(s.move_clock, |t| {
        sub(t, (300.0 * life.turns as f32).to_bits())
    });
    let full = add(stamp, healed.to_bits());
    let end_q = add(add(full, eating.lag), 0.01f32.to_bits());
    let mut end = tick + 1;
    let mut covered = add(s.step_end, crate::timers::TICK);
    while f32::from_bits(covered) < f32::from_bits(end_q) {
        covered = add(covered, crate::timers::TICK);
        end += 1;
    }
    cannibalize_heal_over(s, h, &mut eating);
    eating.end_q = Some(end_q);
    s.eating.insert(h, eating);
    if let Some(Object::Unit(u)) = s.objects.get_mut(&h)
        && let Some(k) = u.casting.as_mut()
    {
        k.end_at = end;
    }
    Some(end)
}

/// The order of a Cannibalize ends, at full life or after its Dur.
fn cannibalize_ended(s: &mut State, h: u32, mut eating: Eating, tick: u64) {
    cannibalize_heal_over(s, h, &mut eating);
    let q = eating.end_q.unwrap_or(s.step_end);
    movement::end_cast_at(s, h, q);
    if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
        u.casting = None;
    }
    super::table::cannibalize_order_ended(s, h);
    s.table.now = tick;
}

/// Unit `h` died: the corpse it was eating is used up.
pub(super) fn eater_died(s: &mut State, h: u32) {
    if let Some(mut eating) = s.eating.remove(&h) {
        cannibalize_heal_over(s, h, &mut eating);
    }
}

/// The Cannibalizes ended by something else since the last tick: another
/// order, a stop, a death. Each corpse is used up too (SPEC-0051, "Other
/// ends").
/// PROVISIONAL: seen at a death only (`eater_died`); the records of the others may come
/// up to a tick late.
fn cannibalize_stopped(s: &mut State) {
    let stopped: Vec<u32> = s
        .eating
        .keys()
        .copied()
        .filter(|&h| {
            !s.unit(Some(h)).is_some_and(|u| {
                u.alive
                    && u.casting
                        .is_some_and(|c| c.order_id == CANNIBALIZE_ORDER && c.effect_at.is_some())
            })
        })
        .collect();
    for h in stopped {
        if let Some(mut eating) = s.eating.remove(&h) {
            cannibalize_heal_over(s, h, &mut eating);
        }
    }
}

/// The life a second of Cannibalize `ability` (`DataA`, SPEC-0051).
fn n_heal(data: &crate::data::ObjectData, ability: i32) -> u32 {
    data.abilities
        .get(&ability)
        .and_then(|a| a.per_level.first())
        .map_or(0, |l| l.data[0])
}

/// The unit target of `h`'s cast under way.
pub(super) fn cast_target(state: &State, h: u32) -> Option<u32> {
    state.unit(Some(h))?.casting?.target
}

/// Whether units of `type_id` are made by a spell (an ability's `UnitIDN`)
/// and not trained.
pub(super) fn is_summon_type(state: &State, type_id: i32) -> bool {
    let summoned = state
        .data
        .abilities
        .values()
        .any(|a| a.per_level.iter().any(|l| l.unit_id == type_id));
    let trained = state
        .data
        .units
        .values()
        .any(|t| t.trains.contains(&type_id));
    summoned && !trained
}
