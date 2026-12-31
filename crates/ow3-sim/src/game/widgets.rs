//! Units, destructables and items as placeholders until they are
//! specified, and their death events (SPEC-0009).
//!
//! A death runs the triggers registered for it as an event: each enabled
//! trigger whose conditions hold runs its actions, and an action that
//! sleeps lets the code that caused the death go on (SPEC-0005). A unit
//! starts with the hit points of its type, and a type the game data does
//! not know gives `null` (without game data every type is accepted, with 1
//! hit point). `SetDestructableLife(d, 0)` kills.
//!
//! Life and mana of units, their regeneration, facing and position follow
//! SPEC-0013: life set to 0.405 or less kills, and the maxima cannot be
//! set.
//!
//! PROVISIONAL, listed in specs/QUESTIONS.md: `KillUnit` has no killing
//! unit; setting the hit points of a destructable to less than 0 kills
//! like 0; life regeneration limited to night, day or blight never runs.

use std::cell::RefCell;
use std::rc::Rc;

use ow3_jass::semantics::Value;
use ow3_jass::vm::{NativeFn, Vm};

use ow3_math::{add, floor, mul, sub};

use crate::data::{RegenType, UnitType, is_hero};

use super::{
    Context, Destructable, Item, Object, Regenerating, State, Unit, converted, facing,
    fire_trigger, handle, integer, real, string, test_boolexpr,
};

const EVENT_PLAYER_UNIT_DEATH: i32 = 20;
/// `PLAYER_STATE_RESOURCE_FOOD_CAP` and `PLAYER_STATE_RESOURCE_FOOD_USED`.
const FOOD_CAP: i32 = 4;
pub(super) const FOOD_USED: i32 = 5;
/// The game generator the alarm of a new building draws (SPEC-0026).
const ALARM: usize = 21;
/// The game generator a new creep that can sleep draws (hub #15).
pub(super) const SLEEP_DRAW: usize = 37;
/// The game generator of a critter's wander point (hub #15).
const WANDER: usize = 8;
/// 0.5 as a bit pattern of a real.
const HALF_SECOND: u32 = 0x3F00_0000;
/// 1.2 as a bit pattern of a real: the timer of the objects a building
/// frees after its creation (SPEC-0024).
const BUILDING_OBJECTS: u32 = 0x3F99_999A;
const EVENT_UNIT_DAMAGED: i32 = 52;
const EVENT_UNIT_ACQUIRED_TARGET: i32 = 60;
const EVENT_UNIT_DEATH: i32 = 53;
const EVENT_UNIT_HERO_LEVEL: i32 = 78;
const EVENT_PLAYER_HERO_LEVEL: i32 = 41;
const EVENT_WIDGET_DEATH: i32 = 89;
const UNIT_STATE_LIFE: i32 = 0;
const UNIT_STATE_MAX_LIFE: i32 = 1;
const UNIT_STATE_MANA: i32 = 2;
const UNIT_STATE_MAX_MANA: i32 = 3;
const UNIT_TYPE_HERO: i32 = 0;
const UNIT_TYPE_DEAD: i32 = 1;
const UNIT_TYPE_STRUCTURE: i32 = 2;
const UNIT_TYPE_GIANT: i32 = 9;
const UNIT_TYPE_SUMMONED: i32 = 10;
const UNIT_TYPE_UNDEAD: i32 = 14;
const UNIT_TYPE_MECHANICAL: i32 = 15;
const UNIT_TYPE_PEON: i32 = 16;
const UNIT_TYPE_SAPPER: i32 = 17;
const UNIT_TYPE_TOWNHALL: i32 = 18;
const UNIT_TYPE_ANCIENT: i32 = 19;
const UNIT_TYPE_TAUREN: i32 = 20;
const UNIT_TYPE_SLEEPING: i32 = 23;
/// Hit points of a unit when there is no game data: 1.0.
const UNKNOWN_LIFE: u32 = 0x3F80_0000;
/// Life at or below which a unit dies: 0.405 (SPEC-0013).
const DEATH_LIFE: f32 = 0.405;
const FOUR: u32 = 0x4080_0000;
const QUARTER: u32 = 0x3E80_0000;
/// Sign bit of a real.
const SIGN: u32 = 0x8000_0000;
/// How far `SetUnitPosition` keeps a unit from the world's edges: 32.0.
const EDGE: u32 = 0x4200_0000;

/// A trigger registered for an event, kept in [`State`].
#[derive(Clone, Debug)]
pub enum Registration {
    /// `TriggerRegisterUnitEvent`.
    Unit { trigger: u32, unit: u32, event: i32 },
    /// `TriggerRegisterPlayerUnitEvent`.
    PlayerUnit {
        trigger: u32,
        player: i32,
        event: i32,
        filter: Option<u32>,
    },
    /// `TriggerRegisterPlayerEvent`.
    Player {
        trigger: u32,
        player: i32,
        event: i32,
    },
    /// `TriggerRegisterGameStateEvent`: the state, the comparison's
    /// `limitop` and its value (bits of a real).
    GameState {
        trigger: u32,
        game_state: i32,
        op: i32,
        value: u32,
    },
    /// `TriggerRegisterTimerExpireEvent`.
    TimerExpire { trigger: u32, timer: u32 },
    /// `TriggerRegisterDeathEvent` of a unit, destructable or item.
    Death { trigger: u32, widget: u32 },
    /// `TriggerRegisterEnterRegion` (`enter`) and
    /// `TriggerRegisterLeaveRegion` (SPEC-0049).
    Region {
        trigger: u32,
        region: u32,
        enter: bool,
        filter: Option<u32>,
    },
}

fn unit_mut(state: &mut State, h: Option<u32>) -> Option<&mut Unit> {
    match state.objects.get_mut(&h?)? {
        Object::Unit(unit) => Some(unit),
        _ => None,
    }
}

fn destructable_mut(state: &mut State, h: Option<u32>) -> Option<&mut Destructable> {
    match state.objects.get_mut(&h?)? {
        Object::Destructable(d) => Some(d),
        _ => None,
    }
}

fn item(state: &State, h: Option<u32>) -> Option<&Item> {
    match state.objects.get(&h?)? {
        Object::Item(item) => Some(item),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub(super) enum Attribute {
    Strength,
    Agility,
    Intelligence,
}

impl Unit {
    /// An attribute with the bonuses of the items it carries.
    fn attribute(&self, attribute: Attribute) -> i32 {
        match attribute {
            Attribute::Strength => self.strength,
            Attribute::Agility => self.agility,
            Attribute::Intelligence => self.intelligence,
        }
    }

    /// The part of it that items give.
    fn attribute_bonus(&self, attribute: Attribute) -> i32 {
        let [agility, intelligence, strength] = self.item_bonus;
        match attribute {
            Attribute::Strength => strength,
            Attribute::Agility => agility,
            Attribute::Intelligence => intelligence,
        }
    }
}

/// Sets an attribute of hero `h` (SPEC-0013, "Hero attributes"). Gives the
/// life to set through [`set_unit_life`] when the hero dies of it.
pub(super) fn set_attribute(
    state: &mut State,
    h: Option<u32>,
    attribute: Attribute,
    value: i32,
) -> Option<u32> {
    state.unit(h).filter(|u| u.alive && is_hero(u.type_id))?;
    let u = unit_mut(state, h)?;
    let old = match attribute {
        Attribute::Strength => std::mem::replace(&mut u.strength, value),
        Attribute::Agility => std::mem::replace(&mut u.agility, value),
        Attribute::Intelligence => std::mem::replace(&mut u.intelligence, value),
    };
    if old == value {
        return None;
    }
    // The regeneration of the attribute: its new part added to the running
    // rate, its old part taken off 0.0001 s later (SPEC-0033).
    let (added, removed) = (
        crate::data::attribute_regen(value),
        crate::data::attribute_regen(old),
    );
    let shift = |state: &mut Regenerating, per_point: i32, least: f32| {
        let change = ow3_math::i2r(per_point * (value - old));
        let moved = add(state.value(), change);
        state.max = add(state.max, change);
        let moved = if f32::from_bits(moved) < least {
            least.to_bits()
        } else {
            moved
        };
        state.set(moved);
        state.change_rate(added, removed);
    };
    match attribute {
        Attribute::Strength => {
            if f32::from_bits(add(u.life.max, ow3_math::i2r(25 * (value - old)))) <= 0.0 {
                // The life becomes the new max life, and the hero dies.
                u.life.max = add(u.life.max, ow3_math::i2r(25 * (value - old)));
                return Some(u.life.max);
            }
            shift(&mut u.life, 25, 1.0);
        }
        Attribute::Intelligence => {
            shift(&mut u.mana, 15, 0.0);
        }
        Attribute::Agility => {}
    }
    // The running cooldown follows the new attack speed (SPEC-0034).
    if matches!(attribute, Attribute::Agility)
        && let Some(h) = h
    {
        let now = state.event_time.unwrap_or_else(|| state.timers.time());
        super::attack::agility_changed(state, h, old, now);
    }
    None
}

/// Sets an attribute of hero `h` as an item's bonus or a value not `permanent`
/// does: life with strength and mana with intelligence keep their part of the
/// maximum, a whole number, the life at least 1 (SPEC-0034, "Items with
/// attribute bonuses"; c-SEA-4: the Crypt Lord's 730.358 of 750 to 779 of 800
/// at 235.070206).
fn set_attribute_by_part(
    state: &mut State,
    h: Option<u32>,
    attribute: Attribute,
    value: i32,
) -> Option<u32> {
    let (life, mana) = state.unit(h).map(|u| (u.life, u.mana))?;
    let old = [(life.value(), life.max), (mana.value(), mana.max)];
    let dies = set_attribute(state, h, attribute, value);
    if dies.is_some() {
        return dies;
    }
    let part = |(value, max): (u32, u32), new: u32| {
        ow3_math::floor(add(mul(ow3_math::div(value, max), new), 0.5f32.to_bits()))
    };
    let u = unit_mut(state, h).filter(|u| u.alive)?;
    match attribute {
        Attribute::Strength if u.life.max != old[0].1 => {
            let life = part(old[0], u.life.max);
            u.life.set(if f32::from_bits(life) < 1.0 {
                1.0f32.to_bits()
            } else {
                life
            });
        }
        Attribute::Intelligence if u.mana.max != old[1].1 && f32::from_bits(old[1].1) > 0.0 => {
            u.mana.set(part(old[1], u.mana.max));
        }
        _ => {}
    }
    None
}

/// Day turned into night or back: units whose `regenHP` applies only at
/// night go on at their new rate. `ran`: the running clock brought it, no
/// script's setting.
pub(super) fn night_changed(state: &mut State, ran: bool) {
    if state.night {
        state.night_at = state.move_clock;
    }
    let asleep = super::creeps::night_changed(state, ran);
    if ran && state.night {
        super::table::night_fell(state, &asleep);
    }
    let night = state.night;
    for i in 0..state.units.len() {
        let h = state.units[i];
        let Some(Object::Unit(u)) = state.objects.get(&h) else {
            continue;
        };
        let Some(data) = state.data.units.get(&u.type_id) else {
            continue;
        };
        if u.alive && u.type_id == MOON_WELL {
            let rate = mana_rate(data, u.type_id, night);
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.mana.retarget(rate);
            }
            continue;
        }
        if !u.alive || data.regen_type != RegenType::Night {
            continue;
        }
        let rate = life_rate(data, hero_part(u.type_id, u.strength), night);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.life.retarget(rate);
        }
    }
}

/// The time a unit with Shadowmeld takes to hide after dusk.
const NIGHT_FADE: f32 = 2.5;

/// The ticks from the end or start of a unit's order to its Shadowmeld's timer
/// (0.01 s), and those of a fade begun by one (`DataA1` of `Ashm`, 1.5 s).
const IDLE_CHECK: u64 = 2;
/// Those from an order to the end of the 0.5 s its 0.01 s event starts.
const ORDER_CHECK: u64 = 102;
/// Read on 14 fades, 1.49858 s each: in the 301st tick, after its updates when
/// it has them (c-SEA-4: 106805 .. 106812 at 262.007019, after the walks freed
/// at the update of 262.005737).
const IDLE_FADE: u64 = 301;
/// The same length as the bits of a time.
pub(super) const FADE_TIME: u32 = 1.5_f32.to_bits();

/// Whether unit `h` has Shadowmeld.
pub(super) fn has_shadowmeld(state: &State, h: u32) -> bool {
    let ability = i32::from_be_bytes(*b"Ashm");
    state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .is_some_and(|t| t.abilities.contains(&ability))
}

/// The fade of a unit with Shadowmeld that became idle at night (SPEC-0017,
/// "Hiding at night").
#[derive(Clone, Debug)]
pub(super) struct IdleFade {
    /// The tick it starts at.
    start: u64,
    /// The tick it ends at.
    end: u64,
    /// Its fade part and done alarm, once started.
    parts: Vec<u32>,
    /// Whether an order cut it short.
    cut: bool,
}

/// Whether unit `h`, with Shadowmeld, has nothing to do; `None` for any other
/// and for a holding one, whose fades are `State::hold_fades`.
fn idle_hider(state: &State, h: u32) -> Option<bool> {
    let u = state.unit(Some(h)).filter(|u| u.alive && !u.holding)?;
    has_shadowmeld(state, h).then(|| {
        u.attack.is_none()
            && u.attack_move.is_none()
            // One arrived whose body still turns is idle (c-SEA-4: the Keeper at
            // 218.898834, its fade at 218.908813).
            && u.movement.is_none_or(|m| m.arrived && m.order == super::movement::Order::Point)
            && u.casting.is_none()
            && u.harvest.is_none()
    })
}

/// The units with Shadowmeld whose last order ended in the tick before this
/// one start to fade 0.01 s after it, at night; those given an order in it end
/// theirs 0.01 s after (c-SEA-4: archer 40021's order ended at 217.247269,
/// 92173 and 92174 at 217.257248; ordered at 217.596542, both freed at
/// 217.606613).
/// Not before the 0.5 s of its last order have run (archer 40844, ordered at
/// 218.000000 and idle at 218.479706, at 218.509644).
/// PROVISIONAL: by the ticks, not the timers' times; an attack or a hit during
/// a fade is not read, nor a unit's first idle state.
pub(super) fn idle_fades_seen(state: &mut State) {
    let tick = state.ticks - 1;
    let now: Vec<(u32, bool, u64)> = state
        .units
        .iter()
        .filter_map(|&h| {
            let given = state.unit(Some(h))?.movement.map_or(0, |m| m.given);
            Some((h, idle_hider(state, h)?, given))
        })
        .collect();
    let mut seen = std::collections::BTreeMap::new();
    for (h, idle, given) in now {
        let before = state.idle_hiders.get(&h).copied();
        let (last, at) = before.map_or((given, 0), |(_, last, at)| (last, at));
        let (last, at) = if given != 0 && given != last {
            (given, tick)
        } else {
            (last, at)
        };
        seen.insert(h, (idle, last, at));
        if before.is_none_or(|(was, _, _)| was == idle) {
            continue;
        }
        if idle && state.night {
            let start = (tick + IDLE_CHECK).max(at + ORDER_CHECK);
            state.idle_fades.insert(
                h,
                IdleFade {
                    start,
                    end: start + IDLE_FADE,
                    parts: Vec::new(),
                    cut: false,
                },
            );
        } else if !idle && let Some(f) = state.idle_fades.get_mut(&h) {
            if tick + IDLE_CHECK < f.end {
                f.end = tick + IDLE_CHECK;
                f.cut = true;
            }
        }
    }
    state.idle_hiders = seen;
}

/// The fades starting or cut short in this tick (`idle_fades_seen`), or at its
/// end (`over`) those that ran their whole length.
pub(super) fn idle_fades_due(state: &mut State, over: bool) {
    let tick = state.ticks;
    let mut fades = std::mem::take(&mut state.idle_fades);
    fades.retain(|_, f| {
        if f.end <= tick && f.cut != over {
            for e in std::mem::take(&mut f.parts) {
                state.table.defer(e, "Shadowmeld: fade");
            }
            return false;
        }
        if f.start == tick && !over {
            f.parts = state.table.take_n(state.table.now, 2, "Shadowmeld: fade");
        }
        true
    });
    state.idle_fades = fades;
}

/// Whether unit `h` has hidden at night: an idle one with Shadowmeld, its
/// fade of 2.5 s since dusk over (SPEC-0017, "Hiding at night").
/// One idle later in the night has its own (`idle_fades_seen`).
pub(super) fn hides_at_night(state: &State, h: u32) -> bool {
    let faded = add(state.night_at, NIGHT_FADE.to_bits());
    state.night
        && f32::from_bits(state.move_clock) >= f32::from_bits(faded)
        && !state.idle_fades.contains_key(&h)
        && state.unit(Some(h)).is_some_and(|u| {
            let ability = i32::from_be_bytes(*b"Ashm");
            u.attack.is_none()
                && u.movement.is_none()
                && state
                    .data
                    .units
                    .get(&u.type_id)
                    .is_some_and(|t| t.abilities.contains(&ability))
        })
}

/// The Moon Well.
pub(super) const MOON_WELL: i32 = i32::from_be_bytes(*b"emow");

/// The mana regeneration of a unit of `data`: a Moon Well has its own at
/// night only (SPEC-0017, "Night regeneration").
fn mana_rate(data: &UnitType, type_id: i32, night: bool) -> u32 {
    if type_id == MOON_WELL && !night {
        0
    } else {
        data.mana_regen
    }
}

/// The part of a hero's life regeneration from `strength`; 0 for others.
fn hero_part(type_id: i32, strength: i32) -> u32 {
    if is_hero(type_id) {
        crate::data::attribute_regen(strength)
    } else {
        0
    }
}

/// The life regeneration of a unit of `data` with a hero's strength part
/// `hero_part`, by day or at `night`.
pub(super) fn life_rate(data: &UnitType, hero_part: u32, night: bool) -> u32 {
    match data.regen_type {
        RegenType::Always => add(data.life_regen, hero_part),
        RegenType::Night if night => add(data.life_regen, hero_part),
        _ => hero_part,
    }
}

/// `CreateUnit` and its kin: a unit that is not a building and whose
/// footprint at the snapped point overlaps another unit's is moved to the
/// centre of the first cell of a ring search round its own cell where it
/// overlaps none and the cells are passable for its move type (SPEC-0013,
/// "Occupied ground").
pub(super) fn create_unit_by_script(
    state: &mut State,
    owner: i32,
    type_id: i32,
    at: [u32; 3],
) -> Option<u32> {
    let snap = |v: u32| mul(floor(mul(v, FOUR)), QUARTER);
    let (x, y) = off_other_units(state, type_id, [snap(at[0]), snap(at[1])]);
    let h = create_unit(state, owner, type_id, [x, y, at[2]])?;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.guard_point = [at[0], at[1]];
    }
    // It enters the regions at the place it stands (SPEC-0049).
    super::regions::test_unit(state, h);
    let now = state.timers.time();
    super::graveyard::started(state, h, now, false);
    Some(h)
}

/// Where a new unit of `type_id` at the snapped point `at` stands
/// (`create_unit_by_script`).
pub(super) fn off_other_units(state: &State, type_id: i32, at: [u32; 2]) -> (u32, u32) {
    ring_place(state, type_id, at, None)
}

/// Unit `h` placed again where it stands by the rule of a new unit on
/// occupied ground, the other units standing counted (SPEC-0029, "Placed
/// again at a delivery and at a mine exit"; c-SEA-1: peon 11229 at
/// 128.960861 next to the Blademaster, to (8976, 8912)).
/// Workers in the gathering cycle do not count, other units do, walking too.
pub(super) fn placed_again(state: &State, h: u32) -> Option<(u32, u32)> {
    let u = state.unit(Some(h))?;
    Some(ring_place(state, u.type_id, [u.x, u.y], Some(h)))
}

fn ring_place(state: &State, type_id: i32, at: [u32; 2], except: Option<u32>) -> (u32, u32) {
    let Some(t) = state.data.units.get(&type_id).filter(|t| !t.building) else {
        return (at[0], at[1]);
    };
    // A new unit also needs passable cells for its move type (SPEC-0013,
    // "Occupied ground"; c-SEA-4: sea turtle 40878 made at (-1931.9,
    // 3610.8) with closed cells under its footprint, standing at (-1904,
    // 3632)), and so does a worker placed again (c-SEA-4: peasant 43481 at
    // 49.346096, ring cell (657, 76) closed by its town hall).
    // PROVISIONAL: read for this amphibious one; flying and floating units
    // are not tested.
    let terrain = match t.move_type.as_str() {
        "amph" => state.amphibious.as_ref(),
        "foot" | "horse" => state.grid.as_ref(),
        _ => None,
    };
    ring_place_on(
        state,
        crate::path::size_class(t.collision),
        at,
        except,
        terrain,
        except.is_none(),
    )
}

/// Where a melee AI's town marker stands: its point placed as a unit of
/// size class 0 (SPEC-0021, "Town markers of the melee AI"; c-SEA-2: the
/// Human mine marker off peasant 12064, (8896, -9888) -> (8944, -9840)).
pub(super) fn marker_place(state: &State, at: [u32; 2]) -> [u32; 2] {
    let (x, y) = ring_place_on(state, 0, at, None, None, false);
    [x, y]
}

/// Where a captain's agent is put by a member at `at`: the same search, on
/// cells the pathing map leaves open (c-SEA-4: (9200, 5136) by ghoul 42460 at
/// 201.430161, the three cells east of it closed by the altar).
pub(super) fn agent_place(state: &State, at: [u32; 2]) -> [u32; 2] {
    let (x, y) = ring_place_on(state, 0, at, None, state.grid.as_ref(), false);
    [x, y]
}

/// Where a unit of a Mirror Image stands whose point on the circle is `at`: the first free
/// cell of the same search from ring 2 on, the point's own cell and ring 1 left out. On
/// open ground that is the cell (-1, -2) from the point's, the formula of SPEC-0040
/// (c-SEA-4: (8432, 7536) and (8176, 7472) at 305.274770, grunts 43590 and 38455 on the
/// cells before them).
/// PROVISIONAL: the first ring is read for the Blademaster's size only.
pub(super) fn mirror_place(state: &State, type_id: i32, at: [u32; 2]) -> [u32; 2] {
    let class = state
        .data
        .units
        .get(&type_id)
        .map_or(0, |t| crate::path::size_class(t.collision));
    let (x, y) = ring_place_from(state, class, at, None, state.grid.as_ref(), true, 2);
    [x, y]
}

fn ring_place_on(
    state: &State,
    class: u8,
    at: [u32; 2],
    except: Option<u32>,
    terrain: Option<&crate::path::Grid>,
    new_unit: bool,
) -> (u32, u32) {
    ring_place_from(state, class, at, except, terrain, new_unit, 0)
}

/// The search from ring `first` on; ring 0 is the place itself, kept as it is when free.
fn ring_place_from(
    state: &State,
    class: u8,
    at: [u32; 2],
    except: Option<u32>,
    terrain: Option<&crate::path::Grid>,
    new_unit: bool,
    first: i32,
) -> (u32, u32) {
    use crate::path::{occupied_cells, size_class};
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let cells = |p: [u32; 2]| super::follow::to_cells(super::movement::relative(p, min));
    let mut taken = std::collections::BTreeSet::new();
    for &o in &state.units {
        let Some(Object::Unit(u)) = state.objects.get(&o) else {
            continue;
        };
        let Some(d) = state.data.units.get(&u.type_id) else {
            continue;
        };
        // (Nor a worker that started a walk, turning in place still: c-SEA-1,
        // peon 11229 for 11089 at 161.273666; a footman walking to its captain
        // counts: c-SEA-4, 42667 at 43481's delivery of 133.820755.)
        // One on its way to its work or back whose walk has not searched yet
        // does not count either; one with a plain move does (c-SEA-4: ghoul
        // 33702 at 42830's delivery of 159.432495, moved; c-SEA-4:
        // peasant 33135 at the delivery of 144.264038, not moved).
        // PROVISIONAL: the worker as what sets them apart is a guess.
        // A builder on its way counts at its last commit (c-SEA-4: farm
        // builder 33659 at 43481's delivery of 49.346096).
        // PROVISIONAL: read on this one; why builders, open.
        let builder = u
            .movement
            .is_some_and(|m| matches!(m.order, super::movement::Order::Build { .. }));
        let walking = except.is_some()
            && !builder
            && u.harvest.is_some()
            && (u.movement.is_some_and(|m| {
                m.velocity != [0, 0]
                    || matches!(m.order, super::movement::Order::Work { .. })
                        && !super::harvest::delivered(state, o)
                    // One stopped has no walk, whatever path it left (c-SEA-4: peon
                    // 41863 at 42019's delivery of 258.677887).
                    || state.paths.contains_key(&o)
            }));
        if Some(o) != except && !walking && u.alive && !u.hidden && !d.building {
            // One walking past a worker placed again covers the cells it is on now
            // (SPEC-0029; c-SEA-4: headhunter 43593 at (8501.20, 8781.74) at
            // peon 43261's delivery of 234.770828).
            let at = match u.movement {
                Some(m) if except.is_some() && !builder && m.velocity != [0, 0] => {
                    super::follow::to_cells(m.position(state.move_clock))
                }
                _ => cells([u.x, u.y]),
            };
            taken.extend(occupied_cells(at, size_class(d.collision)));
        }
    }

    // A new unit meets the captains' standing agents, one cell each (SPEC-0041,
    // "The beetle's place and facing"; c-SEA-4: beetle 43808 at (10256, 7600) at
    // 238.557953, the first tries on the Undead agent at (10279.03, 7591.59)).
    // PROVISIONAL: read for a beetle, taken for every unit made.
    if new_unit {
        for agent in state.captain_agents.values().filter(|a| !a.on_its_way()) {
            taken.extend(occupied_cells(
                super::follow::to_cells(agent.place_at(state.move_clock)),
                0,
            ));
        }
    }
    // A worker placed again also meets the melee AI's town markers
    // (SPEC-0021; c-SEA-4: peasant 43689 at 85.676124 on the Human back
    // marker's cell (644, 87)).
    if except.is_some() {
        taken.extend(state.town_markers.iter().copied());
    }
    let free = |c: [u32; 2]| {
        occupied_cells(c, class)
            .iter()
            .all(|k| !taken.contains(k) && terrain.is_none_or(|g| g.passable(k.0, k.1)))
    };
    let here = cells(at);
    if first == 0 && free(here) {
        return (at[0], at[1]);
    }
    let (cx, cy) = (
        f32::from_bits(floor(here[0])) as i32,
        f32::from_bits(floor(here[1])) as i32,
    );
    // The centre of cell `c` on one axis, in cells and in world units.
    let centre = |c: i32| add(ow3_math::i2r(c), 0.5f32.to_bits());
    for n in first.max(1)..=64 {
        let (l, r, b, t) = (cx - n, cx + n, cy - n, cy + n);
        let ring = ((l + 1)..=r)
            .map(|i| (i, b))
            .chain(((b + 1)..=t).map(|j| (r, j)))
            .chain((l..r).rev().map(|i| (i, t)))
            .chain((b..t).rev().map(|j| (l, j)));
        for (i, j) in ring {
            let c = [centre(i), centre(j)];
            if free(c) {
                let world = |v: u32, m: u32| add(mul(v, 0x4200_0000), m);
                return (world(c[0], min[0]), world(c[1], min[1]));
            }
        }
    }
    (at[0], at[1])
}

/// Creates a unit of `type_id` for `owner`, or `None` for a type the game
/// data does not know.
pub(super) fn create_unit(
    state: &mut State,
    owner: i32,
    type_id: i32,
    at: [u32; 3],
) -> Option<u32> {
    let data = if state.data.units.is_empty() {
        UnitType {
            hp: UNKNOWN_LIFE,
            ..UnitType::default()
        }
    } else {
        state.data.units.get(&type_id)?.clone()
    };
    // Life regenerates at `regenHP` when the type's condition holds, plus
    // a hero's strength part (SPEC-0013). PROVISIONAL: the conditions `day`
    // and `blight` never hold yet.
    let mut life = Regenerating::full(data.hp, life_rate(&data, data.hero_life_regen, state.night));
    let mut mana = Regenerating::full(data.max_mana, mana_rate(&data, type_id, state.night));
    mana.set(data.start_mana);
    // A hero's regeneration starts 0.0001 s after it is created.
    life.delayed = is_hero(type_id);
    mana.delayed = is_hero(type_id);
    // Positions snap to a quarter (SPEC-0013), a building's to the grid
    // of its pathing texture, which it puts in the grid (SPEC-0022).
    let snap = |v: u32| mul(floor(mul(v, FOUR)), QUARTER);
    let facing = facing::from_degrees(at[2]);
    let ((x, y), footprint) =
        super::obstacles::place_building(state, type_id, snap(at[0]), snap(at[1]), facing);
    // The phase of its acquisition checks, from the generator of the
    // damage dice (SPEC-0019).
    let acquire_phase = if data.weapon.is_some() {
        state.game_random[crate::random::ATTACK_DICE].fraction()
    } else {
        super::NO_PHASE
    };
    // A creep that can sleep made in the map's loading draws game generator
    // 37 once, after its phase (hub #15, c-SCC-1: 192 creeps of the map's
    // start, not ngh1; none for those the tests make in play).
    // PROVISIONAL: what the draw is for, and its condition, are not read.
    if owner == super::creeps::CREEPS && data.can_sleep && state.ticks == 0 {
        state.game_random[SLEEP_DRAW].step();
    }
    // A building's alarm ability draws game generator 21 once (SPEC-0026).
    //
    // PROVISIONAL: measured for a farm started by a worker; every building
    // made is taken to have the ability (c-RTP-1, whose script makes a
    // barracks and farms, matches only so).
    // Its output is the delay from the making to the first alarm check
    // (SPEC-0026, "First alarm check"; c-SCC-1: the gold mine of call 692
    // drew 0xFC638E2B, its check at 0.777776).
    let step = data
        .building
        .then(|| add(state.timers.time(), state.game_random[ALARM].fraction()));
    // A hero draws the script generator once (c-SAK-1: E of the turn
    // checksum changes with the heroes made at 1.0 s; a Mirror Image's
    // units too).
    // PROVISIONAL: taken to be the choice of its proper name.
    if is_hero(type_id) {
        state.random.fraction();
    }
    // So does a critter: the wait to its first wander (hub #15, c-SCC-1: the
    // 31 nsea of the map's start, the only units drawing it there).
    // PROVISIONAL: read for nsea alone; taken for the critters' race.
    let wander = (data.race == "critters").then(|| add(state.timers.time(), critter_wait(state)));
    let unit = Unit {
        owner,
        type_id,
        x,
        y,
        facing,
        turn: None,
        attack: None,
        movement: None,
        attack_move: None,
        acquire_phase,
        // The first check expires 0.5 x s after the creation, counted on
        // the timer queue (SPEC-0019).
        next_acquire: add(state.timers.time(), mul(acquire_phase, HALF_SECOND)),
        acquire_seq: 0,
        after_death: false,
        idle_periodic: None,
        checks_off: false,
        guard_return: None,
        target_taken: None,
        call_cells: Vec::new(),
        call_until: 0,
        remembered: None,
        paused: false,
        unpaused_at: None,
        script_invulnerable: false,
        upgrading: None,
        strength: data.strength,
        agility: f32::from_bits(data.agility) as i32,
        intelligence: data.intelligence,
        item_bonus: [0; 3],
        xp: 0,
        level: i64::from(is_hero(type_id)),
        skills: Vec::new(),
        spent: 0,
        ready: Vec::new(),
        casting: None,
        proc_counters: Vec::new(),
        procced: None,
        stunned_until: None,
        rooted_until: None,
        stun_back: None,
        stun_dropped_acquired: false,
        holding: false,
        attack_removed: false,
        acquire_range: None,
        move_slow: None,
        // (One made in the map's init counts from the first tick, whose clock
        // is also 0: c-SCC-1, the creeps' auras first given at 0.5 s.)
        aura_setup: Some(state.ticks.max(1)),
        aura_q: None,
        aura_order: {
            state.aura_setups += 1;
            state.aura_setups
        },
        slowed_until: None,
        buffs: Vec::new(),
        aura_learned: None,
        invulnerable_until: None,
        wind_walk: None,
        avatar: None,
        raised: false,
        illusion: None,
        stunner: None,
        zero_hit: None,
        weapon_ready: 0,
        cooldown_end: 0,
        cooldown_seq: 0,
        cooldown_target: 0,
        backswing_end: 0,
        orient_interp: data.orient_interp,
        life,
        mana,
        blight_regen_active: false,
        rel: None,
        alive: true,
        died_at: None,
        hidden: false,
        user_data: 0,
        // A gold mine holds `DataA` of its ability `Agld` (SPEC-0029).
        resources: data
            .abilities
            .iter()
            .filter_map(|a| state.data.abilities.get(a))
            .find(|a| a.code == i32::from_be_bytes(*b"Agld"))
            .map_or(0, |a| f32::from_bits(a.data[0]) as i32),
        harvest: None,
        home: [x, y],
        guard_point: [x, y],
        creep: super::creeps::born(state, owner, type_id),
        orders: super::queue::Queue::default(),
        footprint: footprint.map(Box::new),
        construction: None,
        queue: None,
        rally: None,
        shown_order: None,
        region_test: Default::default(),
        entries: Default::default(),
    };
    let h = state.create(Object::Unit(Box::new(unit)));
    state.units.push(h);
    super::creeps::join_group(state, h);
    // Its player's record of its type: one more made, one more alive
    // (SPEC-0024, "Game sum G").
    type_record(state, owner, type_id, |q| {
        q[1] += 1;
        q[4] += 1;
    });
    // A unit uses its food, a building gives its food (SPEC-0027).
    //
    // PROVISIONAL: measured only with trained units and finished
    // buildings; units made by a script are taken to count the same.
    let (key, food) = if data.building {
        (FOOD_CAP, data.food_made)
    } else {
        (FOOD_USED, data.food_used)
    };
    if food != 0 {
        *state.setup.player_states.entry((owner, key)).or_default() += food;
    }
    // A building frees objects of its own by a timer of 1.2 s from its
    // creation (SPEC-0024, measured for a town hall made by a script).
    // PROVISIONAL: only town halls (barracks and farms of c-RTP-1 change
    // nothing then), and not one a worker starts (c-RSN-1).
    if data.building && data.classes.iter().any(|c| c == "townhall") {
        let expiry = add(state.timers.time(), BUILDING_OBJECTS);
        state.objects_change_at(expiry, h);
    }
    if let Some(at) = step {
        state.building_steps.push((at, h));
        super::burrow::fire_started(state, h);
    }
    if let Some(at) = wander {
        state.critters.insert(h, (at, false));
    }
    // Every non-building with blight regeneration checks the ground 2.0 s
    // after it is made. A later unit born on existing blight already starts
    // its continuous rate during completion; the check then observes no
    // inactive-to-active transition and makes no second rate part (hub #15,
    // c-SEA-1 turn 172). The map's initial units precede the starting blight
    // and activate at their delayed checks instead.
    if data.regen_type == crate::data::RegenType::Blight && !data.building {
        let active_at_birth = state.ticks != 0 && on_blight(state, h);
        if active_at_birth && let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.life.show(data.life_regen);
            u.blight_regen_active = true;
        }
        let at = add(state.timers.time(), 2.0f32.to_bits());
        state.blight_checks.push((at, h));
    }
    // It sees at once (SPEC-0032).
    super::fog::born(state, h);
    super::cast::cannibalize_armed(state, h);
    Some(h)
}

const EVENT_PLAYER_UNIT_SUMMON: i32 = 47;
const EVENT_UNIT_SUMMON: i32 = 84;

/// Runs the triggers of `EVENT_PLAYER_UNIT_SUMMON` for the units summoned
/// in this tick, for the summoned unit's player, then `EVENT_UNIT_SUMMON`
/// of the summoner (SPEC-0044). The filter sees the summoner as
/// `GetFilterUnit`; in the actions `GetTriggerUnit` is the summoned unit,
/// or the summoner in the unit event (probe c-SAM).
///
/// PROVISIONAL: the order of the two events in the tick.
pub(super) fn summons(vm: &mut Vm, state: &Rc<RefCell<State>>) {
    let queued = std::mem::take(&mut state.borrow_mut().summons);
    for (summoner, summoned) in queued {
        let (registrations, owner) = {
            let mut state = state.borrow_mut();
            // A Mirror Image's stand-in is gone by its event (c-SAK-1:
            // 7297): the summoner's owner.
            let Some(owner) = state
                .unit(Some(summoned))
                .or(state.unit(Some(summoner)))
                .map(|u| u.owner)
            else {
                continue;
            };
            let owner_handle = state.player_handle(owner);
            (state.events.clone(), (owner, owner_handle))
        };
        super::begin_event(state);
        for registration in &registrations {
            if let Registration::PlayerUnit {
                trigger,
                player,
                event: e,
                filter,
            } = *registration
                && e == EVENT_PLAYER_UNIT_SUMMON
                && player == owner.0
            {
                let filter_context = Context {
                    filter_unit: Some(summoner),
                    triggering_player: Some(owner.1),
                    event_id: Some(EVENT_PLAYER_UNIT_SUMMON),
                    ..Context::default()
                };
                if test_boolexpr(vm, state, filter, filter_context) {
                    let context = Context {
                        event_id: Some(EVENT_PLAYER_UNIT_SUMMON),
                        triggering_player: Some(owner.1),
                        triggering_unit: Some(summoned),
                        triggering_widget: Some(summoned),
                        summoned_unit: Some(summoned),
                        summoning_unit: Some(summoner),
                        ..Context::default()
                    };
                    fire_trigger(vm, state, trigger, context);
                }
            }
        }
        super::end_event(state);
        super::begin_event(state);
        for registration in &registrations {
            if let Registration::Unit {
                trigger,
                unit,
                event: EVENT_UNIT_SUMMON,
            } = *registration
                && unit == summoner
            {
                let context = Context {
                    event_id: Some(EVENT_UNIT_SUMMON),
                    triggering_unit: Some(summoner),
                    triggering_widget: Some(summoner),
                    summoned_unit: Some(summoned),
                    summoning_unit: Some(summoner),
                    ..Context::default()
                };
                fire_trigger(vm, state, trigger, context);
            }
        }
        super::end_event(state);
        // A Mirror Image's missile to its place (SPEC-0024).
        super::table::mirror_arrived(&mut state.borrow_mut(), summoned);
    }
}

/// Changes player `owner`'s record of `type_id` (SPEC-0024, "Game sum
/// G"), made at the end of the list if it has none: `q0` 2147483647 (no
/// limit), `q6` 8, the rest 0. A player's list starts with `hrtt`, `otbk`
/// and `uske` (25 for `uske`'s `q0`). Players 12 to 15 have none.
pub(super) fn type_record(
    state: &mut State,
    owner: i32,
    type_id: i32,
    change: impl FnOnce(&mut [u32; 7]),
) {
    if !(0..12).contains(&owner) {
        return;
    }
    // q6 is 4 for a building, 8 for a unit (c-RXI-1: the town hall), 2 for
    // a research (c-SEA-4: Ruac at 155.430817).
    let building = state.data.units.get(&type_id).is_some_and(|t| t.building);
    let research = state.data.upgrades.contains_key(&type_id);
    let list = state
        .type_records
        .entry(owner)
        .or_insert_with(super::start_records);
    let k = match list.iter().position(|(t, _)| *t == type_id) {
        Some(k) => k,
        None => {
            list.push((
                type_id,
                [
                    2_147_483_647,
                    0,
                    0,
                    0,
                    0,
                    0,
                    if research {
                        2
                    } else if building {
                        4
                    } else {
                        8
                    },
                ],
            ));
            list.len() - 1
        }
    };
    change(&mut list[k].1);
}

/// `SetPlayerTechMaxAllowed` of `owner` for `type_id`: its type record's
/// `q0` is the limit, the record made if there is none, with `q6` 0 for
/// an id that is no unit type (hub #15, c-SCC-1 turn 1: the melee hero
/// limits, `HERO` 3 0 0 0 0 0 0 and the 24 heroes 1 0 0 0 0 0 8).
pub(super) fn tech_limit(state: &mut State, owner: i32, type_id: i32, limit: i32) {
    if !(0..12).contains(&owner) {
        return;
    }
    let q6 = match state.data.units.get(&type_id) {
        Some(t) if t.building => 4,
        Some(_) => 8,
        None => 0,
    };
    let list = state
        .type_records
        .entry(owner)
        .or_insert_with(super::start_records);
    match list.iter_mut().find(|(t, _)| *t == type_id) {
        Some((_, q)) => q[0] = limit as u32,
        None => list.push((type_id, [limit as u32, 0, 0, 0, 0, 0, q6])),
    }
}

/// `PLAYER_STATE_RESOURCE_GOLD`.
const GOLD: i32 = 1;

/// The game generator of the kills' gold bounties.
const BOUNTY: usize = 0;

pub(super) const EVENT_PLAYER_UNIT_CONSTRUCT_START: i32 = 26;
const EVENT_PLAYER_UNIT_CONSTRUCT_FINISH: i32 = 28;
/// `EVENT_PLAYER_UNIT_CONSTRUCT_CANCEL`.
const EVENT_PLAYER_UNIT_CONSTRUCT_CANCEL: i32 = 27;

/// The construction-cancel event of `building` (c-SCA-1, hub #14): its
/// owner's player unit triggers, their objects taken with the cancel's.
pub(super) fn construction_cancelled(vm: &mut Vm, state: &Rc<RefCell<State>>, building: u32) {
    let (registrations, owner) = {
        let mut state = state.borrow_mut();
        let Some(owner) = state.unit(Some(building)).map(|u| u.owner) else {
            return;
        };
        let owner_handle = state.player_handle(owner);
        (state.events.clone(), (owner, owner_handle))
    };
    let event = EVENT_PLAYER_UNIT_CONSTRUCT_CANCEL;
    for registration in &registrations {
        if let Registration::PlayerUnit {
            trigger,
            player,
            event: e,
            filter,
        } = *registration
            && e == event
            && player == owner.0
        {
            let filter_context = Context {
                filter_unit: Some(building),
                triggering_player: Some(owner.1),
                event_id: Some(event),
                ..Context::default()
            };
            if test_boolexpr(vm, state, filter, filter_context) {
                let context = Context {
                    event_id: Some(event),
                    triggering_player: Some(owner.1),
                    triggering_unit: Some(building),
                    triggering_widget: Some(building),
                    ..Context::default()
                };
                let was = std::mem::replace(&mut state.borrow_mut().quiet_events, true);
                fire_trigger(vm, state, trigger, context);
                state.borrow_mut().quiet_events = was;
            }
        }
    }
}

/// Runs the triggers of the player unit events of buildings started and
/// finished in this tick (SPEC-0026), queued as `(finished, building)`.
/// The filter sees the building as `GetFilterUnit`.
///
/// PROVISIONAL: the unit events of a building (`EVENT_UNIT_CONSTRUCT_*`)
/// are not run.
pub(super) fn constructions(vm: &mut Vm, state: &Rc<RefCell<State>>) {
    let queued = std::mem::take(&mut state.borrow_mut().constructions);
    for (finished, building) in queued {
        let event = if finished {
            EVENT_PLAYER_UNIT_CONSTRUCT_FINISH
        } else {
            EVENT_PLAYER_UNIT_CONSTRUCT_START
        };
        let (registrations, owner) = {
            let mut state = state.borrow_mut();
            let Some(owner) = state.unit(Some(building)).map(|u| u.owner) else {
                continue;
            };
            let owner_handle = state.player_handle(owner);
            (state.events.clone(), (owner, owner_handle))
        };
        for registration in &registrations {
            if let Registration::PlayerUnit {
                trigger,
                player,
                event: e,
                filter,
            } = *registration
                && e == event
                && player == owner.0
            {
                let filter_context = Context {
                    filter_unit: Some(building),
                    triggering_player: Some(owner.1),
                    event_id: Some(event),
                    ..Context::default()
                };
                if test_boolexpr(vm, state, filter, filter_context) {
                    let context = Context {
                        event_id: Some(event),
                        triggering_player: Some(owner.1),
                        triggering_unit: Some(building),
                        triggering_widget: Some(building),
                        ..Context::default()
                    };
                    // Their objects are taken with the construction's
                    // (`table::construction_started`, `construction_finished`).
                    let was = std::mem::replace(&mut state.borrow_mut().quiet_events, true);
                    fire_trigger(vm, state, trigger, context);
                    state.borrow_mut().quiet_events = was;
                }
            }
        }
        // The rest of a start, after its triggers (`movement::start_construction`).
        if !finished {
            let mut s = state.borrow_mut();
            let pending = std::mem::take(&mut s.pending_starts);
            let (now, later): (Vec<_>, Vec<_>) = pending.into_iter().partition(|p| p.1 == building);
            s.pending_starts = later;
            for (h, b, turning) in now {
                super::table::construction_rest(&mut s, h, b, turning);
            }
        }
    }
}

/// Runs the triggers registered for the death of `widget` (SPEC-0009):
/// first the widget death registrations, then the player unit events of
/// its owner, then its unit events, each kind in the order registered.
///
/// The filter of a player unit event sees the killing unit as
/// `GetFilterUnit`, the owner as `GetTriggerPlayer` and the event and
/// trigger of the thread in which the unit died; without a killing unit
/// the filter is not called and the trigger fires.
pub(super) fn died(vm: &mut Vm, state: &Rc<RefCell<State>>, widget: u32, killer: Option<u32>) {
    let (registrations, owner, dying_thread) = {
        let mut state = state.borrow_mut();
        // A dead destructable blocks by its texture of death, a dead
        // building no more (SPEC-0022).
        super::obstacles::died(&mut state, widget);
        super::follow::target_felled(&mut state, widget);
        // A destructable's pathing parts go at once (c-RYP-1: tree 2 at
        // 50.03; c-SEA-4: tree 20899's 20903 .. 20905 at the ghoul's hit of
        // 44.878551, before the deferred run).
        if let Some(parts) = state.table.destructable_paths.remove(&widget) {
            for e in parts {
                let tick = state.table.now;
                state.table.free(tick, e, "destructable: pathing");
            }
        }
        // The heroes near a dying unit take its experience (SPEC-0033).
        if state.unit(Some(widget)).is_some() {
            super::heroes::death(&mut state, widget);
        }
        let owner = state.unit(Some(widget)).map(|u| u.owner);
        // Its food is freed (SPEC-0027): the food used of a unit, the food
        // of a finished building.
        let food = state.unit(Some(widget)).and_then(|u| {
            let t = state.data.units.get(&u.type_id)?;
            match (t.building, u.construction.is_none()) {
                (true, true) => Some((FOOD_CAP, t.food_made)),
                (true, false) => None,
                (false, _) => Some((FOOD_USED, t.food_used)),
            }
        });
        if let (Some(owner), Some((key, food))) = (owner, food)
            && food != 0
        {
            *state.setup.player_states.entry((owner, key)).or_default() -= food;
        }
        let owner_handle = owner.map(|id| state.player_handle(id));
        let dying_thread = state.context;
        (state.events.clone(), owner.zip(owner_handle), dying_thread)
    };
    // The levels its experience gave, then the last frees of its death
    // (SPEC-0034, SPEC-0024; c-SAK-1: ogre 13 at 6052).
    hero_levels(vm, state);
    super::table::death_rest(&mut state.borrow_mut());
    let unit = owner.is_some().then_some(widget);
    let base = Context {
        triggering_widget: Some(widget),
        triggering_unit: unit,
        killing_unit: killer,
        ..Context::default()
    };
    for registration in &registrations {
        if let Registration::Death { trigger, widget: w } = *registration
            && w == widget
        {
            let context = Context {
                event_id: Some(EVENT_WIDGET_DEATH),
                ..base
            };
            fire_trigger(vm, state, trigger, context);
        }
    }
    for registration in &registrations {
        if let Registration::PlayerUnit {
            trigger,
            player,
            event: EVENT_PLAYER_UNIT_DEATH,
            filter,
        } = *registration
            && let Some((id, player_handle)) = owner
            && id == player
        {
            let passes = match killer {
                None => true,
                Some(killer) => {
                    let filter_context = Context {
                        filter_unit: Some(killer),
                        triggering_player: Some(player_handle),
                        event_id: dying_thread.event_id,
                        triggering_trigger: dying_thread.triggering_trigger,
                        ..Context::default()
                    };
                    test_boolexpr(vm, state, filter, filter_context)
                }
            };
            if passes {
                let context = Context {
                    event_id: Some(EVENT_PLAYER_UNIT_DEATH),
                    triggering_player: Some(player_handle),
                    ..base
                };
                fire_trigger(vm, state, trigger, context);
            }
        }
    }
    // A unit event, with its own object (SPEC-0024, "Event objects"; c-SBL-1:
    // 1305 at kobold 3's death).
    super::begin_event(state);
    for registration in &registrations {
        if let Registration::Unit {
            trigger,
            unit: u,
            event: EVENT_UNIT_DEATH,
        } = *registration
            && u == widget
        {
            let context = Context {
                event_id: Some(EVENT_UNIT_DEATH),
                ..base
            };
            fire_trigger(vm, state, trigger, context);
        }
    }
    super::end_event(state);
    super::table::death_after(&mut state.borrow_mut());
    // Queues waiting for food go on (SPEC-0027).
    if let Some((owner, _)) = owner {
        super::training::food_freed(vm, state, owner);
    }
}

/// Runs the level events of the heroes that gained levels: for each level
/// the `EVENT_UNIT_HERO_LEVEL` triggers of the hero, then the
/// `EVENT_PLAYER_HERO_LEVEL` triggers of its owner whose filter passes
/// with the hero as `GetFilterUnit` (SPEC-0034).
///
/// PROVISIONAL: the order of the two kinds, and of these events against
/// the death events of the unit whose experience gave the level.
pub(super) fn hero_levels(vm: &mut Vm, state: &Rc<RefCell<State>>) {
    loop {
        let (h, registrations, owner) = {
            let mut s = state.borrow_mut();
            if s.leveled.is_empty() {
                return;
            }
            let h = s.leveled.remove(0);
            // Its parts of the level first, then its events, hero by hero
            // (c-SAK-1: the Mountain King and the Blademaster at 6052).
            if let Some(k) = s.level_parts.iter().position(|&p| p == h) {
                s.level_parts.remove(k);
                super::table::level_changed(&mut s, h);
            }
            // A computer player's hero then learns the skills its AI chooses
            // (SPEC-0035; c-SEA-4: the Crypt Lord at 234.616150, 98042 and 98043
            // after the parts of the level 98040, 98041).
            super::heroes::ai_learns(&mut s, h);
            let owner = s.unit(Some(h)).map(|u| u.owner);
            let owner = owner.map(|id| (id, s.player_handle(id)));
            (h, s.events.clone(), owner)
        };
        let context = Context {
            triggering_unit: Some(h),
            triggering_widget: Some(h),
            ..Context::default()
        };
        super::begin_event(state);
        for registration in &registrations {
            if let Registration::Unit {
                trigger,
                unit,
                event: EVENT_UNIT_HERO_LEVEL,
            } = *registration
                && unit == h
            {
                let context = Context {
                    event_id: Some(EVENT_UNIT_HERO_LEVEL),
                    ..context
                };
                fire_trigger(vm, state, trigger, context);
            }
        }
        super::end_event(state);
        super::begin_event(state);
        for registration in &registrations {
            if let Registration::PlayerUnit {
                trigger,
                player,
                event: EVENT_PLAYER_HERO_LEVEL,
                filter,
            } = *registration
                && let Some((id, player_handle)) = owner
                && id == player
            {
                let filter_context = Context {
                    filter_unit: Some(h),
                    triggering_player: Some(player_handle),
                    event_id: Some(EVENT_PLAYER_HERO_LEVEL),
                    ..Context::default()
                };
                if test_boolexpr(vm, state, filter, filter_context) {
                    let context = Context {
                        event_id: Some(EVENT_PLAYER_HERO_LEVEL),
                        triggering_player: Some(player_handle),
                        ..context
                    };
                    fire_trigger(vm, state, trigger, context);
                }
            }
        }
        super::end_event(state);
    }
}

/// Kills a living unit: it reads life 0 and stops regenerating, and the
/// triggers of its death run before this returns.
pub(super) fn kill_unit(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    h: Option<u32>,
    killer: Option<u32>,
) {
    let killed = unit_killed(&mut state.borrow_mut(), h, killer);
    if let (true, Some(h)) = (killed, h) {
        died(vm, state, h, killer);
    }
}

/// The death of a living unit without its triggers, which `died` runs. Whether it died.
pub(super) fn unit_killed(state: &mut State, h: Option<u32>, killer: Option<u32>) -> bool {
    let killed = {
        let tick = state.ticks;
        match unit_mut(state, h) {
            Some(unit) if unit.alive => {
                unit.alive = false;
                unit.died_at = Some(tick);
                unit.life.base = 0;
                unit.life.rate = 0;
                unit.mana.rate = 0;
                true
            }
            _ => false,
        }
    };
    if let (true, Some(h)) = (killed, h) {
        // The gold bounty of the kill is rolled first, `bountydice` dice of
        // `bountysides` on game generator 0 (c-SAK-1: kobold 9 at 13.759973,
        // 1d3).
        // The killer's player gets their sum and the fixed part, whole
        // (c-SEA-4: the Human computer's 6 and 7 gold between the build passes
        // of 191.77 and 195.76).
        // PROVISIONAL: that no upkeep is taken off is read on these two.
        // Only a creep killed by a player rolls it: none for a kill by the
        // creeps (c-SAK-1: footman 7 at 23.82), of the killer's own unit
        // (c-RZJ-1: footman 5 in the Archmage's Blizzard at 15.70) or of
        // another player's (c-RXR-1: a footman killed by player 1 at
        // 11.799021).
        let paid = {
            let s = &*state;
            let owner = s.unit(Some(h)).map(|u| u.owner);
            owner == Some(super::creeps::CREEPS)
                && s.unit(killer)
                    .is_some_and(|k| k.owner != super::creeps::CREEPS)
        };
        // An unfinished building leaves the construction count; a finished
        // unit leaves the alive count (SPEC-0026, type records). The killer's
        // player gains a kill (SPEC-0024, "Game sum G"). Mirror Image copies
        // change none.
        {
            let s = &mut *state;
            let dead = s
                .unit(Some(h))
                .filter(|u| u.illusion.is_none() && !u.raised)
                .map(|u| (u.owner, u.type_id, u.construction.is_some()));
            let by = s.unit(killer).map(|k| k.owner);
            if let Some((owner, type_id, constructing)) = dead {
                type_record(s, owner, type_id, |q| {
                    q[if constructing { 2 } else { 4 }] -= 1;
                });
                if let Some(p) = by.filter(|&p| p < 12 && p != owner) {
                    type_record(s, p, type_id, |q| q[5] += 1);
                }
            }
        }
        if paid {
            let s = &mut *state;
            let (plus, dice, sides) = s
                .unit(Some(h))
                .and_then(|u| s.data.units.get(&u.type_id))
                .map_or((0, 0, 0), |t| {
                    (t.bounty_plus, t.bounty_dice, t.bounty_sides)
                });
            let mut gold = plus;
            if sides > 0 {
                for _ in 0..dice.max(0) {
                    gold += s.game_random[BOUNTY].integer(1, sides);
                }
            }
            if let Some(p) = s.unit(killer).map(|k| k.owner) {
                *s.setup.player_states.entry((p, GOLD)).or_default() += gold;
            }
        }
        // The attackers' objects and new goals come before the death's own
        // (SPEC-0024; c-SAK-1: kobold 8 at 3185).
        state.table.dying = Some(h);
        super::table::captain_member_target_died(state, h);
        super::table::captain_target_died(state, h);
        // Then the workers sent to repair it and the peons inside it (SPEC-0055, "The
        // burrow dies with peons inside").
        super::repair::building_died(state, h);
        super::burrow::died(state, h);
        // A defense captain and the burrows that have it as their target are told
        // before the others (c-SEA-4: beetle 43808 at 256.170807).
        let base = super::base::is_target(state, h);
        if base {
            super::burrow::target_died(state, h);
        }
        super::movement::target_died(state, h);
        super::table::target_died(state, h);
        if !base {
            super::burrow::target_died(state, h);
        }
        super::table::unit_died(state, h);
        super::graveyard::ended(state, h);
    }
    killed
}

/// `SetUnitState(u, UNIT_STATE_LIFE, life)` and `SetWidgetLife` of a unit
/// (SPEC-0013): limited to the maximum, and 0.405 or less kills, by
/// `killer` if there is one.
fn set_unit_life(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    h: Option<u32>,
    life: u32,
    killer: Option<u32>,
) {
    if f32::from_bits(life) <= DEATH_LIFE {
        kill_unit(vm, state, h, killer);
        return;
    }
    let mut state = state.borrow_mut();
    if let Some(u) = unit_mut(&mut state, h)
        && u.alive
    {
        u.life.set(life);
    }
}

/// `UnitDamageTarget` (SPEC-0015) of a unit, destructable or item.
///
/// Destructables and items take the full amount times the multiplier of
/// their armor type, without armor value. A destructable at 0 life dies
/// as with `SetDestructableLife`; an item at 0 life runs its death
/// triggers, without a killing unit, and stays.
pub(super) fn damage_widget(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    source: Option<u32>,
    target: Option<u32>,
    amount: u32,
    attack_type: i32,
    damage_type: i32,
) -> bool {
    // The armor type, life and kind of a target that is not a unit.
    let other = {
        let s = state.borrow();
        if s.unit(source).is_none() {
            return false;
        }
        match target.and_then(|h| s.objects.get(&h)) {
            Some(Object::Unit(_)) => None,
            Some(Object::Destructable(d)) if d.alive => {
                let armor = s.data.destructable_armor.get(&d.type_id).copied().flatten();
                Some((armor, d.life, true))
            }
            Some(Object::Item(i)) => {
                let armor = s.data.item_armor.get(&i.type_id).copied().flatten();
                Some((armor, i.life, false))
            }
            _ => return false,
        }
    };
    let Some((armor_type, life, destructable)) = other else {
        return damage_unit(vm, state, source, target, amount, attack_type, damage_type);
    };
    let damage = state
        .borrow()
        .combat
        .damage(amount, 0, armor_type, attack_type, damage_type);
    let left = sub(life, damage);
    if destructable {
        set_destructable_life(vm, state, target, left);
    } else {
        // An item at 0 life runs its death triggers and stays (SPEC-0015).
        let died_now = {
            let mut s = state.borrow_mut();
            match target.and_then(|h| s.objects.get_mut(&h)) {
                Some(Object::Item(item)) => {
                    item.life = if f32::from_bits(left) < 0.0 { 0 } else { left };
                    f32::from_bits(life) > 0.0 && f32::from_bits(item.life) <= 0.0
                }
                _ => false,
            }
        };
        if let (true, Some(item)) = (died_now, target) {
            died(vm, state, item, None);
        }
    }
    true
}

/// Runs the `EVENT_UNIT_ACQUIRED_TARGET` triggers of the units that found
/// a target at their check (SPEC-0019), unit by unit in the order of the
/// acquisitions, each unit's in the order registered.
pub(super) fn acquired(vm: &mut Vm, state: &Rc<RefCell<State>>, units: &[u32]) {
    acquired_with(vm, state, units, true);
}

/// `EVENT_UNIT_DROP_ITEM` and `EVENT_UNIT_USE_ITEM`.
const EVENT_UNIT_DROP_ITEM: i32 = 85;
const EVENT_UNIT_USE_ITEM: i32 = 87;

/// Fires unit `h`'s triggers registered for unit event `event`, as one
/// event with its objects.
fn unit_event(vm: &mut Vm, state: &Rc<RefCell<State>>, h: u32, event: i32) {
    let registrations = state.borrow().events.clone();
    super::begin_event(state);
    for registration in &registrations {
        if let Registration::Unit {
            trigger,
            unit,
            event: e,
        } = *registration
            && unit == h
            && e == event
        {
            let context = Context {
                event_id: Some(event),
                triggering_unit: Some(h),
                triggering_widget: Some(h),
                ..Context::default()
            };
            fire_trigger(vm, state, trigger, context);
        }
    }
    super::end_event(state);
}

/// What a used item does.
#[derive(Clone, Copy)]
enum ItemEffect {
    /// Heals its user at once by this much (AIhe).
    Heal(u32),
    /// A lasting effect on its target for this many seconds (base AIrg, as
    /// Healing Salve's AIrl).
    Lasting(u32),
}

/// `UnitUseItem` of a hero carrying a potion (c-SBQ-1 at 9.0, hub #2): the
/// use order's objects, the heal at once (`DataA` of its ability), the use
/// event, and for the last charge the drop event and the item gone with
/// its objects; the hero's attack ends, its acquisition check 0.01 s later.
/// PROVISIONAL: only an item whose ability heals (base AIhe, as AIh1); the
/// cooldown timers have no objects and are not kept.
fn use_item(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    h: u32,
    item: u32,
    target: Option<u32>,
) -> bool {
    // (What the item does: a heal at once, or a lasting effect, Healing
    // Salve's AIrl, on the target for its duration.)
    let effect = {
        let s = state.borrow();
        let Some(Object::Item(i)) = s.objects.get(&item) else {
            return false;
        };
        if i.carried_by != Some(h) || i.charges <= 0 {
            return false;
        }
        s.data
            .item_abilities
            .get(&i.type_id)
            .into_iter()
            .flatten()
            .find_map(|a| {
                let d = s.data.abilities.get(a)?;
                let level = d.per_level.first();
                if d.code == i32::from_be_bytes(*b"AIhe") {
                    Some(ItemEffect::Heal(level.map_or(0, |l| l.data[0])))
                } else if d.code == i32::from_be_bytes(*b"AIrg") {
                    Some(ItemEffect::Lasting(level.map_or(0, |l| l.duration)))
                } else {
                    None
                }
            })
    };
    let Some(effect) = effect else {
        return false;
    };
    let on = target.unwrap_or(h);
    let rest = {
        let mut s = state.borrow_mut();
        let parts = if target.is_some() { 11 } else { 9 };
        let rest = super::table::item_used(&mut s, h, parts);
        match effect {
            ItemEffect::Heal(heal) => {
                if let Some(Object::Unit(u)) = s.objects.get_mut(&on) {
                    let life = add(u.life.value(), heal);
                    u.life.set(life);
                }
            }
            ItemEffect::Lasting(duration) => {
                super::table::item_effect(&mut s, on, item, duration);
            }
        }
        if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
            // Its attack ends with its order.
            u.attack = None;
            u.movement = None;
        }
        if let Some(Object::Item(i)) = s.objects.get_mut(&item) {
            i.charges -= 1;
        }
        rest
    };
    unit_event(vm, state, h, EVENT_UNIT_USE_ITEM);
    let used_up =
        matches!(state.borrow().objects.get(&item), Some(Object::Item(i)) if i.charges <= 0);
    if used_up {
        unit_event(vm, state, h, EVENT_UNIT_DROP_ITEM);
    }
    let mut s = state.borrow_mut();
    let gone = if used_up {
        s.items.retain(|&i| i != item);
        match s.objects.remove(&item) {
            Some(Object::Item(i)) => Some((i.held, i.objects)),
            _ => None,
        }
    } else {
        None
    };
    super::table::item_used_end(&mut s, rest, gone);
    let at = add(s.timers.time(), super::movement::AFTER_DEATH);
    if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
        u.next_acquire = at;
    }
    true
}

/// The heroes that dropped an item at their updates of this tick: the item
/// lies at the point, the first of the order's kept parts goes, the drop
/// event, then the item's objects on the hero, the order's rest, and its
/// walk is given up (c-SBR-1 at 9.629385).
pub(super) fn items_dropped(vm: &mut Vm, state: &Rc<RefCell<State>>) {
    let dropped = std::mem::take(&mut state.borrow_mut().dropped);
    for (h, item, point) in dropped {
        let held = {
            let mut s = state.borrow_mut();
            let held = match s.objects.get_mut(&item) {
                Some(Object::Item(i)) => {
                    i.carried_by = None;
                    [i.x, i.y] = point;
                    std::mem::take(&mut i.held)
                }
                _ => Vec::new(),
            };
            super::table::item_drop_first(&mut s, h);
            carried_attributes(&mut s, h, item, -1);
            held
        };
        unit_event(vm, state, h, EVENT_UNIT_DROP_ITEM);
        let mut s = state.borrow_mut();
        for o in held.into_iter().rev() {
            s.table.defer(o, "item ability");
        }
        super::table::item_picked_end(&mut s, h);
    }
}

/// `EVENT_UNIT_PICKUP_ITEM`.
/// A hero its captain sent for an item picks it up in its own step: the
/// records of the pick-up and the captain's group attack after it come at
/// once, before the walks visited later in the batch (SPEC-0027, "Heroes
/// take items"; c-SEA-4: the Crypt Lord at 178.038803). Its pick-up event
/// is left to `items_picked`.
pub(super) fn captain_items_picked(s: &mut State) {
    let (now, later): (Vec<_>, Vec<_>) =
        std::mem::take(&mut s.picked_up)
            .into_iter()
            .partition(|&(h, _)| {
                s.unit(Some(h))
                    .is_some_and(|u| u.entries.captain_item.is_some())
            });
    s.picked_up = later;
    for (h, item) in now {
        taken_up(s, h, item);
        // With the captain on its way home it follows it.
        if super::table::captain_item_picked_home(s, h) {
            s.picked_events.push(h);
            continue;
        }
        // The group attack again, to the place of the enemy it would take.
        let point = super::movement::acquirable(s, h)
            .and_then(|t| super::movement::position_of(s, t))
            .or_else(|| s.unit(Some(h)).map(|u| [u.x, u.y]))
            .unwrap_or_default();
        super::table::captain_item_picked(s, h, point);
        let at = add(s.update_time, super::movement::AFTER_DEATH);
        if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
            u.next_acquire = at;
        }
        s.picked_events.push(h);
    }
}

/// Hero `h` picks up `item`: one with `powerup` is used at once and dies, its
/// attributes the hero's for good (SPEC-0034, "Attribute tomes and other items
/// used at the pick-up"; c-SEA-4: the Blood Mage's tin2 at 204.498779, mana
/// 36.885 of 285 to 41 of 315). Returns whether it was used.
/// PROVISIONAL: only the abilities of attributes (`AIim` and its kin, agility,
/// intelligence and strength in `DataA` to `DataC`) are applied; strength as
/// `SetHeroStr` does.
fn used_at_pick_up(s: &mut State, h: u32, item: u32) -> bool {
    let Some(Object::Item(i)) = s.objects.get(&item) else {
        return false;
    };
    let type_id = i.type_id;
    if !s.data.powerups.contains(&type_id) || !s.unit(Some(h)).is_some_and(|u| u.alive) {
        return false;
    }
    let gains = item_attributes(s, type_id, &[*b"AIim", *b"AIsm", *b"AIam", *b"AIxm"]);
    attributes_gained(s, h, gains, false);
    if let Some(Object::Item(i)) = s.objects.get_mut(&item) {
        i.life = 0;
    }
    super::table::powerup_used(s, h);
    true
}

/// The agility, intelligence and strength (`DataA` to `DataC`) that the
/// abilities of items of `type_id` with one of `codes` give.
fn item_attributes(s: &State, type_id: i32, codes: &[[u8; 4]]) -> [i32; 3] {
    let mut gains = [0i32; 3];
    for a in s.data.item_abilities.get(&type_id).into_iter().flatten() {
        if let Some(d) = s.data.abilities.get(a)
            && codes.contains(&d.code.to_be_bytes())
            && let Some(l) = d.per_level.first()
        {
            for (g, v) in gains.iter_mut().zip(l.data) {
                *g += ow3_math::r2i(v);
            }
        }
    }
    gains
}

/// The armor the items unit `h` carries give: `DataA` of their `AIde` abilities
/// (SPEC-0034, "Items with an armor bonus"; c-SEA-4: the Crypt Lord's ring of
/// protection, 2 from 178.038803).
pub(super) fn item_armor(s: &State, h: Option<u32>) -> u32 {
    let mut armor = 0;
    if h.is_none() {
        return armor;
    }
    for object in s.objects.values() {
        let Object::Item(i) = object else {
            continue;
        };
        if i.carried_by != h {
            continue;
        }
        for a in s.data.item_abilities.get(&i.type_id).into_iter().flatten() {
            if let Some(d) = s.data.abilities.get(a)
                && d.code.to_be_bytes() == *b"AIde"
                && let Some(l) = d.per_level.first()
            {
                armor = ow3_math::add(armor, l.data[0]);
            }
        }
    }
    armor
}

/// Hero `h` has reached `item`: it is used at once or goes into the
/// inventory.
fn taken_up(s: &mut State, h: u32, item: u32) {
    if used_at_pick_up(s, h, item) {
        return;
    }
    if let Some(Object::Item(i)) = s.objects.get_mut(&item) {
        i.carried_by = Some(h);
    }
    super::table::item_picked(s, h, item);
    carried_attributes(s, h, item, 1);
}

/// Hero `h` took up `item` (`sign` 1) or lost it (-1): the attributes of its
/// `AIab` abilities count while it is carried, apart from the hero's own
/// (SPEC-0034, "Items with attribute bonuses").
/// PROVISIONAL: a dead hero's loss of an item changes nothing.
fn carried_attributes(s: &mut State, h: u32, item: u32, sign: i32) {
    let Some(Object::Item(i)) = s.objects.get(&item) else {
        return;
    };
    let gains = item_attributes(s, i.type_id, &[*b"AIab"]).map(|g| g * sign);
    if gains == [0; 3]
        || !s
            .unit(Some(h))
            .is_some_and(|u| u.alive && is_hero(u.type_id))
    {
        return;
    }
    if let Some(u) = unit_mut(s, Some(h)) {
        for (bonus, gain) in u.item_bonus.iter_mut().zip(gains) {
            *bonus += gain;
        }
    }
    attributes_gained(s, h, gains, true);
    super::table::item_attributes_changed(s, h);
}

/// Hero `h` gets `gains` of agility, intelligence and strength, those of an
/// item it `carried` or of a tome.
/// PROVISIONAL: a tome's strength adds its difference to the life.
fn attributes_gained(s: &mut State, h: u32, gains: [i32; 3], carried: bool) {
    let kinds = [
        Attribute::Agility,
        Attribute::Intelligence,
        Attribute::Strength,
    ];
    for (attribute, gain) in kinds.into_iter().zip(gains).filter(|g| g.1 != 0) {
        let Some(old) = s.unit(Some(h)).map(|u| u.attribute(attribute)) else {
            break;
        };
        if carried || matches!(attribute, Attribute::Intelligence) {
            set_attribute_by_part(s, Some(h), attribute, old + gain);
        } else {
            set_attribute(s, Some(h), attribute, old + gain);
        }
    }
}

const EVENT_UNIT_PICKUP_ITEM: i32 = 86;

/// The heroes that picked up an item at their updates of this tick: the
/// item goes into the hero's inventory, its ability object comes, then the
/// hero's pick-up event, the order's end and its walk given up; its
/// acquisition check comes 0.01 s later (c-SBQ-1: the claws at 3.119970,
/// the check at 3.129970).
pub(super) fn items_picked(vm: &mut Vm, state: &Rc<RefCell<State>>) {
    // Those of `captain_items_picked` have their records already.
    let done = std::mem::take(&mut state.borrow_mut().picked_events);
    let picked = std::mem::take(&mut state.borrow_mut().picked_up);
    let registrations = state.borrow().events.clone();
    let all = done
        .into_iter()
        .map(|h| (h, None))
        .chain(picked.into_iter().map(|(h, item)| (h, Some(item))));
    for (h, item) in all {
        if let Some(item) = item {
            let mut s = state.borrow_mut();
            taken_up(&mut s, h, item);
        }
        super::begin_event(state);
        for registration in &registrations {
            if let Registration::Unit {
                trigger,
                unit,
                event: EVENT_UNIT_PICKUP_ITEM,
            } = *registration
                && unit == h
            {
                let context = Context {
                    event_id: Some(EVENT_UNIT_PICKUP_ITEM),
                    triggering_unit: Some(h),
                    triggering_widget: Some(h),
                    ..Context::default()
                };
                fire_trigger(vm, state, trigger, context);
            }
        }
        super::end_event(state);
        if item.is_none() {
            continue;
        }
        let mut s = state.borrow_mut();
        super::table::item_picked_end(&mut s, h);
        let at = add(s.update_time, super::movement::AFTER_DEATH);
        if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
            u.next_acquire = at;
        }
    }
}

/// `acquired` for the units that took a target at a call: their objects
/// were taken at the call (`table::call_answered`).
pub(super) fn acquired_at_call(vm: &mut Vm, state: &Rc<RefCell<State>>, units: &[u32]) {
    state.borrow_mut().quiet_events = true;
    acquired_with(vm, state, units, false);
    state.borrow_mut().quiet_events = false;
}

pub(super) fn acquired_with(vm: &mut Vm, state: &Rc<RefCell<State>>, units: &[u32], objects: bool) {
    if units.is_empty() {
        return;
    }
    let registrations = state.borrow().events.clone();
    for &h in units {
        super::begin_event(state);
        for registration in &registrations {
            if let Registration::Unit {
                trigger,
                unit,
                event: EVENT_UNIT_ACQUIRED_TARGET,
            } = *registration
                && unit == h
            {
                let context = Context {
                    event_id: Some(EVENT_UNIT_ACQUIRED_TARGET),
                    triggering_unit: Some(h),
                    triggering_widget: Some(h),
                    ..Context::default()
                };
                fire_trigger(vm, state, trigger, context);
            }
        }
        super::end_event(state);
        // The objects of the attack it takes (SPEC-0024, "Acquisition").
        // A check that only recorded a target takes no attack's objects.
        let recorded = {
            let mut st = state.borrow_mut();
            let k = st.record_only.iter().position(|&r| r == h);
            k.map(|k| st.record_only.remove(k)).is_some()
        };
        if objects && !recorded {
            super::table::acquired(&mut state.borrow_mut(), h);
        }
    }
}

/// `UnitDamageTarget` of a unit (SPEC-0015): the damage after armor and
/// the attack type, the `EVENT_UNIT_DAMAGED` triggers of the target while
/// it still has its old life, then the damage taken from the life it has
/// after them, which may kill it with `source` as the killer. False
/// without a source or a living target.
///
/// PROVISIONAL: ethereal and magic immune units are treated like the
/// others.
fn damage_unit(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    source: Option<u32>,
    target: Option<u32>,
    amount: u32,
    attack_type: i32,
    damage_type: i32,
) -> bool {
    let (damage, registrations) = {
        let state = state.borrow();
        let (Some(_), Some(unit)) = (state.unit(source), state.unit(target)) else {
            return false;
        };
        // Made invulnerable by the script: the hit is made, for no damage
        // (c-SBS-1 at 8.084644, the damage event shows 0).
        let scripted = unit.script_invulnerable && unit.invulnerable_until.is_none();
        if !unit.alive
            || (!scripted && target.is_some_and(|t| super::cast::invulnerable(&state, t)))
        {
            return false;
        }
        let amount = if scripted { 0 } else { amount };
        let data = state
            .data
            .units
            .get(&unit.type_id)
            .cloned()
            .unwrap_or_default();
        let armor = if is_hero(unit.type_id) {
            state
                .combat
                .hero_armor(data.armor, ow3_math::i2r(unit.agility))
        } else {
            data.armor
        };
        // Devotion aura (SPEC-0038).
        let armor = ow3_math::add(armor, super::auras::armor(&state, unit));
        // Items that give armor (SPEC-0034).
        let armor = ow3_math::add(armor, item_armor(&state, target));
        // Spiked Carapace (SPEC-0041).
        let armor = match super::heroes::carapace(&state, unit) {
            Some((_, more)) => ow3_math::add(armor, more),
            None => armor,
        };
        let damage = state
            .combat
            .damage(amount, armor, data.armor_type, attack_type, damage_type);
        // An illusion deals its factor of damage and takes its own
        // (SPEC-0040; c-SAK-1: the image's hits 0, hits on it doubled).
        let damage = match state.unit(source).and_then(|u| u.illusion) {
            Some(i) => ow3_math::mul(damage, i.dealt),
            None => damage,
        };
        let damage = match unit.illusion {
            Some(i) => ow3_math::mul(damage, i.taken),
            None => damage,
        };
        (damage, state.events.clone())
    };
    let Some(target) = target else {
        return false;
    };
    super::begin_event(state);
    for registration in &registrations {
        if let Registration::Unit {
            trigger,
            unit,
            event: EVENT_UNIT_DAMAGED,
        } = *registration
            && unit == target
        {
            let context = Context {
                event_id: Some(EVENT_UNIT_DAMAGED),
                triggering_unit: Some(target),
                triggering_widget: Some(target),
                event_damage: Some(damage),
                damage_source: source,
                ..Context::default()
            };
            fire_trigger(vm, state, trigger, context);
        }
    }
    super::end_event(state);
    let life = state
        .borrow()
        .unit(Some(target))
        .filter(|u| u.alive)
        .map(|u| u.life.value());
    if let Some(life) = life {
        // A fatal hit's call is answered in full before the death.
        if f32::from_bits(sub(life, damage)) <= 0.0 {
            super::movement::call_step_left(&mut state.borrow_mut());
        }
        set_unit_life(vm, state, Some(target), sub(life, damage), source);
        // A computer unit may move away from its attacker (SPEC-0027).
        if f32::from_bits(damage) > 0.0
            && let Some(attacker) = source
        {
            super::table::poison_hit(&mut state.borrow_mut(), target, attacker);
            super::movement::flee_test(&mut state.borrow_mut(), target, attacker, life);
        }
        super::movement::call_step_left(&mut state.borrow_mut());
    }
    true
}

/// A coordinate as the engine stores it, relative to the world's lower
/// left corner `min` (SPEC-0013).
fn world_relative(v: u32, min: u32) -> u32 {
    sub(add(v, min ^ SIGN), min ^ SIGN)
}

/// `v` kept inside `min + 32 ..= max - 32`, as `SetUnitPosition` does.
fn inside(v: u32, min: u32, max: u32) -> u32 {
    let (low, high) = (add(min, EDGE), sub(max, EDGE));
    if f32::from_bits(low) > f32::from_bits(high) {
        v
    } else if f32::from_bits(v) < f32::from_bits(low) {
        low
    } else if f32::from_bits(v) > f32::from_bits(high) {
        high
    } else {
        v
    }
}

/// Sets the hit points of a living destructable; 0 or less kills it and
/// runs its death events (SPEC-0009). PROVISIONAL: also for values below 0
/// and for `SetWidgetLife`.
pub(super) fn set_destructable_life(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    h: Option<u32>,
    life: u32,
) {
    let killed = {
        let mut state = state.borrow_mut();
        let tick = state.ticks;
        match destructable_mut(&mut state, h) {
            Some(d) if d.alive => {
                if f32::from_bits(life) < f32::from_bits(d.life) {
                    d.hit_at = Some(tick);
                }
                if f32::from_bits(life) <= 0.0 {
                    d.alive = false;
                    d.life = 0;
                    d.died_at = Some(tick);
                    true
                } else {
                    d.life = life;
                    false
                }
            }
            _ => false,
        }
    };
    if let (true, Some(h)) = (killed, h) {
        died(vm, state, h, None);
    }
}
/// Unit `h` changes owner to player `to`, without an event yet: the food of a
/// living unit goes with it (c-SCF-1: a defeated player's food 0/0, hub
/// #15).
pub(super) fn owner_changed(state: &mut State, h: u32, to: i32) {
    let Some(u) = state.unit(Some(h)) else {
        return;
    };
    let from = u.owner;
    if from == to {
        return;
    }
    let food = state.data.units.get(&u.type_id).and_then(|t| {
        match (u.alive, t.building, u.construction.is_none()) {
            (false, _, _) | (true, true, false) => None,
            (true, true, true) => Some((FOOD_CAP, t.food_made)),
            (true, false, _) => Some((FOOD_USED, t.food_used)),
        }
    });
    if let Some((key, food)) = food
        && food != 0
    {
        *state.setup.player_states.entry((from, key)).or_default() -= food;
        *state.setup.player_states.entry((to, key)).or_default() += food;
    }
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.owner = to;
    }
    // Every real change of owner ends the unit's order: it stands (c-SCG,
    // hub #15).
    // PROVISIONAL: its objects and the change-owner event are not read.
    super::movement::stop(state, h);
}

pub(super) fn register_event(state: &Rc<RefCell<State>>, registration: Registration) -> Value {
    let mut state = state.borrow_mut();
    state.events.push(registration);
    Value::Handle(Some(state.create(Object::Event)))
}

#[allow(unused_braces)]
pub(super) fn register(add: &mut impl FnMut(&str, NativeFn), state: &Rc<RefCell<State>>) {
    // Units.
    native!(
        add,
        state,
        "native CreateUnit takes player id, integer unitid, real x, real y, real face returns unit",
        |vm, state, args| {
            let mut s = state.borrow_mut();
            let Some(owner) = s.player_id(handle(&args[0])) else {
                return Ok(Some(Value::Handle(None)));
            };
            let at = [real(&args[2]), real(&args[3]), real(&args[4])];
            let h = create_unit_by_script(&mut s, owner, integer(&args[1]), at);
            if let Some(h) = h {
                super::table::unit_made(&mut s, h);
                super::harvest::computer_worker_made(&mut s, h);
            }
            drop(s);
            // The filters of its regions run before the call returns
            // (SPEC-0049).
            super::regions::dispatch(vm, state);
            Ok(Some(Value::Handle(h)))
        }
    );
    native!(
        add,
        state,
        "native CreateBlightedGoldmine takes player id, real x, real y, real face returns unit",
        |vm, state, args| {
            let mut s = state.borrow_mut();
            let Some(owner) = s.player_id(handle(&args[0])) else {
                return Ok(Some(Value::Handle(None)));
            };
            let at = [real(&args[1]), real(&args[2]), real(&args[3])];
            // The gold mine it holds is made first: its draw of generator 21
            // for its first step, of a neutral mine that takes nothing (hub
            // #15, c-SCC-1: 0.801666 before the haunted mine's 0.785854).
            s.game_random[ALARM].fraction();
            let h = create_unit_by_script(&mut s, owner, i32::from_be_bytes(*b"ugol"), at);
            if let Some(h) = h {
                // It holds a gold mine's gold (SPEC-0029; c-SDA-1: 12500 on
                // bare ground).
                let gold = s
                    .data
                    .units
                    .get(&i32::from_be_bytes(*b"ngol"))
                    .and_then(|t| {
                        t.abilities
                            .iter()
                            .filter_map(|a| s.data.abilities.get(a))
                            .find(|a| a.code == i32::from_be_bytes(*b"Agld"))
                    })
                    .map_or(0, |a| f32::from_bits(a.data[0]) as i32);
                if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
                    u.resources = gold;
                }
                super::table::blighted_mine_made(&mut s, h);
                super::harvest::computer_worker_made(&mut s, h);
            }
            drop(s);
            super::regions::dispatch(vm, state);
            Ok(Some(Value::Handle(h)))
        }
    );
    native!(
        add,
        state,
        "native CreateUnitByName takes player whichPlayer, string unitname, real x, real y, real face returns unit",
        |vm, state, args| {
            let mut s = state.borrow_mut();
            let owner = s.player_id(handle(&args[0]));
            let type_id = string(&args[1]).and_then(|n| s.data.unit_id(n));
            let (Some(owner), Some(type_id)) = (owner, type_id) else {
                return Ok(Some(Value::Handle(None)));
            };
            let at = [real(&args[2]), real(&args[3]), real(&args[4])];
            let h = create_unit_by_script(&mut s, owner, type_id, at);
            if let Some(h) = h {
                super::table::unit_made(&mut s, h);
                super::harvest::computer_worker_made(&mut s, h);
            }
            drop(s);
            super::regions::dispatch(vm, state);
            Ok(Some(Value::Handle(h)))
        }
    );
    native!(
        add,
        state,
        "constant native UnitId takes string unitIdString returns integer",
        |vm, state, args| {
            let id = string(&args[0]).and_then(|n| state.borrow().data.unit_id(n));
            Ok(Some(Value::Integer(id.unwrap_or(0))))
        }
    );
    native!(
        add,
        state,
        "constant native UnitId2String takes integer unitId returns string",
        |vm, state, args| {
            let state = state.borrow();
            // SPEC-0009: "" for an unknown type and for a custom hero.
            let name = state.data.unit_name(integer(&args[0])).unwrap_or("");
            Ok(Some(Value::string(name)))
        }
    );
    native!(
        add,
        state,
        "native KillUnit takes unit whichUnit returns nothing",
        |vm, state, args| {
            kill_unit(vm, state, handle(&args[0]), None);
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native RemoveUnit takes unit whichUnit returns nothing",
        |vm, state, args| {
            let unit = handle(&args[0]);
            let mut state = state.borrow_mut();
            if let Some(h) = unit
                && matches!(state.objects.get(&h), Some(Object::Unit(_)))
            {
                let now = state.event_time.unwrap_or_else(|| state.timers.time());
                super::graveyard::corpse_lost(&mut state, h, now);
                super::graveyard::ended(&mut state, h);
                super::table::unit_removed(&mut state, h);
                super::obstacles::died(&mut state, h);
                state.objects.remove(&h);
                state.units.retain(|&u| u != h);
            }
            Ok(None)
        }
    );
    for (declaration, field) in [
        (
            "constant native GetUnitX takes unit whichUnit returns real",
            (|u: &Unit| u.x) as fn(&Unit) -> u32,
        ),
        (
            "constant native GetUnitY takes unit whichUnit returns real",
            |u: &Unit| u.y,
        ),
        (
            "constant native GetUnitFacing takes unit whichUnit returns real",
            |u: &Unit| facing::to_degrees(u.facing),
        ),
    ] {
        native!(add, state, declaration, |vm, state, args| {
            let value = state.borrow().unit(handle(&args[0])).map_or(0, field);
            Ok(Some(Value::Real(value)))
        });
    }
    native!(
        add,
        state,
        "constant native GetUnitTypeId takes unit whichUnit returns integer",
        |vm, state, args| {
            let id = state
                .borrow()
                .unit(handle(&args[0]))
                .map_or(0, |u| u.type_id);
            Ok(Some(Value::Integer(id)))
        }
    );
    native!(
        add,
        state,
        "constant native GetOwningPlayer takes unit whichUnit returns player",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            let owner = state.unit(handle(&args[0])).map(|u| u.owner);
            Ok(Some(Value::Handle(owner.map(|id| state.player_handle(id)))))
        }
    );
    native!(
        add,
        state,
        "constant native GetUnitState takes unit whichUnit, unitstate whichUnitState returns real",
        |vm, state, args| {
            let state = state.borrow();
            let value = match (state.unit(handle(&args[0])), handle(&args[1])) {
                (Some(u), Some(s)) => match s as i32 {
                    UNIT_STATE_LIFE if u.alive => u.life.value(),
                    UNIT_STATE_MAX_LIFE => u.life.max,
                    UNIT_STATE_MANA => u.mana.value(),
                    UNIT_STATE_MAX_MANA => u.mana.max,
                    _ => 0,
                },
                _ => 0,
            };
            Ok(Some(Value::Real(value)))
        }
    );
    // Heroes (SPEC-0009): by the first character of the type's code.
    native!(
        add,
        state,
        "constant native IsHeroUnitId takes integer unitId returns boolean",
        |vm, state, args| { Ok(Some(Value::Boolean(is_hero(integer(&args[0]))))) }
    );
    // Hero attributes (SPEC-0013, "Hero attributes"): a change takes
    // effect at once, `permanent` or not. Strength moves max life by 25 a
    // point and the life by as much, to no less than 1, and restarts the
    // life regeneration 0.0001 s later at the new rate; a max life of 0
    // or less kills the hero inside the call. Intelligence moves max mana
    // by 15 a point and the mana by as much, to no less than 0, and
    // restarts mana regeneration the same way (PROVISIONAL: inferred).
    // Agility is kept for `GetHeroAgi` (PROVISIONAL: armor and damage
    // still come from the type).
    for (declaration, attribute) in [
        (
            "native SetHeroStr takes unit whichHero, integer newStr, boolean permanent returns nothing",
            Attribute::Strength,
        ),
        (
            "native SetHeroAgi takes unit whichHero, integer newAgi, boolean permanent returns nothing",
            Attribute::Agility,
        ),
        (
            "native SetHeroInt takes unit whichHero, integer newInt, boolean permanent returns nothing",
            Attribute::Intelligence,
        ),
    ] {
        native!(add, state, declaration, |vm, state, args| {
            let h = handle(&args[0]);
            // The own value: the items' bonus stays on top (SPEC-0034).
            let dies = {
                let mut s = state.borrow_mut();
                let bonus = s.unit(h).map_or(0, |u| u.attribute_bonus(attribute));
                let value = integer(&args[1]) + bonus;
                if matches!(args[2], Value::Boolean(false)) {
                    set_attribute_by_part(&mut s, h, attribute, value)
                } else {
                    set_attribute(&mut s, h, attribute, value)
                }
            };
            if let Some(life) = dies {
                set_unit_life(vm, state, h, life, None);
            }
            Ok(None)
        });
    }
    for (declaration, attribute) in [
        (
            "native GetHeroStr takes unit whichHero, boolean includeBonuses returns integer",
            Attribute::Strength,
        ),
        (
            "native GetHeroAgi takes unit whichHero, boolean includeBonuses returns integer",
            Attribute::Agility,
        ),
        (
            "native GetHeroInt takes unit whichHero, boolean includeBonuses returns integer",
            Attribute::Intelligence,
        ),
    ] {
        native!(add, state, declaration, |vm, state, args| {
            let value = state.borrow().unit(handle(&args[0])).map_or(0, |u| {
                let own = !matches!(args[1], Value::Boolean(true));
                u.attribute(attribute) - if own { u.attribute_bonus(attribute) } else { 0 }
            });
            Ok(Some(Value::Integer(value)))
        });
    }
    // A hero starts with 1 skill point when its type has hero data, with
    // 0 when it is made from another type (SPEC-0009), and gains one a
    // level (SPEC-0034), less those spent (SPEC-0035).
    native!(
        add,
        state,
        "native GetHeroSkillPoints takes unit whichHero returns integer",
        |vm, state, args| {
            let state = state.borrow();
            let points = state
                .unit(handle(&args[0]))
                .map_or(0, |u| super::heroes::skill_points(&state, u));
            Ok(Some(Value::Integer(points)))
        }
    );
    native!(
        add,
        state,
        "constant native IsUnitType takes unit whichUnit, unittype whichUnitType returns boolean",
        |vm, state, args| {
            let state = state.borrow();
            let unit = state.unit(handle(&args[0]));
            let data = unit.and_then(|u| state.data.units.get(&u.type_id));
            let class = |name: &str| data.is_some_and(|t| t.classes.iter().any(|c| c == name));
            // PROVISIONAL: the types beyond hero and dead follow the
            // type's data (`isbldg` and the classes of `type`), and
            // sleeping a creep's sleep (SPEC-0030); the others are false.
            let answer = match handle(&args[1]).map(|t| t as i32) {
                Some(UNIT_TYPE_HERO) => unit.is_some_and(|u| is_hero(u.type_id)),
                Some(UNIT_TYPE_DEAD) => unit.is_some_and(|u| !u.alive),
                Some(UNIT_TYPE_STRUCTURE) => data.is_some_and(|t| t.building),
                Some(UNIT_TYPE_GIANT) => class("giant"),
                Some(UNIT_TYPE_SUMMONED) => class("summoned"),
                Some(UNIT_TYPE_UNDEAD) => class("undead"),
                Some(UNIT_TYPE_MECHANICAL) => class("mechanical"),
                Some(UNIT_TYPE_PEON) => class("peon"),
                Some(UNIT_TYPE_SAPPER) => class("sapper"),
                Some(UNIT_TYPE_TOWNHALL) => class("townhall"),
                Some(UNIT_TYPE_ANCIENT) => class("ancient"),
                Some(UNIT_TYPE_TAUREN) => class("tauren"),
                Some(UNIT_TYPE_SLEEPING) => unit.is_some_and(|u| u.creep.sleeping),
                _ => false,
            };
            Ok(Some(Value::Boolean(answer)))
        }
    );
    native!(
        add,
        state,
        "constant native GetPlayerTypedUnitCount takes player whichPlayer, string unitName, boolean includeIncomplete, boolean includeUpgrades returns integer",
        |vm, state, args| {
            let state = state.borrow();
            let owner = state.player_id(handle(&args[0]));
            let type_id = string(&args[1]).and_then(|n| state.data.unit_id(n));
            let count = state
                .units
                .iter()
                .filter_map(|&u| state.unit(Some(u)))
                .filter(|u| u.alive && Some(u.owner) == owner && Some(u.type_id) == type_id)
                .count();
            Ok(Some(Value::Integer(count as i32)))
        }
    );

    // A `common.ai` native that maps may declare and call (SPEC-0001).
    native!(
        add,
        state,
        "native UnitAlive takes unit id returns boolean",
        |vm, state, args| {
            let alive = state
                .borrow()
                .unit(handle(&args[0]))
                .is_some_and(|u| u.alive);
            Ok(Some(Value::Boolean(alive)))
        }
    );

    // Hit points of units, destructables and items.
    native!(
        add,
        state,
        "native GetWidgetLife takes widget whichWidget returns real",
        |vm, state, args| {
            let state = state.borrow();
            let life = match handle(&args[0]).and_then(|h| state.objects.get(&h)) {
                Some(Object::Unit(u)) if u.alive => u.life.value(),
                Some(Object::Destructable(d)) => d.life,
                Some(Object::Item(i)) => i.life,
                _ => 0,
            };
            Ok(Some(Value::Real(life)))
        }
    );
    native!(
        add,
        state,
        "native SetWidgetLife takes widget whichWidget, real newLife returns nothing",
        |vm, state, args| {
            let h = handle(&args[0]);
            let life = real(&args[1]);
            let is_unit = state.borrow().unit(h).is_some();
            if is_unit {
                set_unit_life(vm, state, h, life, None);
            } else {
                set_destructable_life(vm, state, h, life);
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native GetDestructableLife takes destructable d returns real",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            let life = destructable_mut(&mut state, handle(&args[0])).map_or(0, |d| d.life);
            Ok(Some(Value::Real(life)))
        }
    );
    native!(
        add,
        state,
        "native GetDestructableMaxLife takes destructable d returns real",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            let life = destructable_mut(&mut state, handle(&args[0])).map_or(0, |d| d.max_life);
            Ok(Some(Value::Real(life)))
        }
    );
    native!(
        add,
        state,
        "native SetDestructableLife takes destructable d, real life returns nothing",
        |vm, state, args| {
            set_destructable_life(vm, state, handle(&args[0]), real(&args[1]));
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native KillDestructable takes destructable d returns nothing",
        |vm, state, args| {
            let h = handle(&args[0]);
            let killed = {
                let mut state = state.borrow_mut();
                let tick = state.ticks;
                match destructable_mut(&mut state, h) {
                    Some(d) if d.alive => {
                        d.alive = false;
                        d.life = 0;
                        d.died_at = Some(tick);
                        true
                    }
                    _ => false,
                }
            };
            if let (true, Some(h)) = (killed, h) {
                died(vm, state, h, None);
            }
            Ok(None)
        }
    );

    // More about units: creation at a location, position, owner, state
    // and data kept for scripts. PROVISIONAL: positions are not limited
    // to the map, `SetUnitState` changes hit points but never kills, and
    // `changeColor` of `SetUnitOwner` is ignored.
    native!(
        add,
        state,
        "native CreateUnitAtLoc takes player id, integer unitid, location whichLocation, real face returns unit",
        |vm, state, args| {
            let mut s = state.borrow_mut();
            let owner = s.player_id(handle(&args[0]));
            let at = super::enumerate::location(&s, handle(&args[2]));
            let (Some(owner), Some((x, y))) = (owner, at) else {
                return Ok(Some(Value::Handle(None)));
            };
            let h = create_unit_by_script(&mut s, owner, integer(&args[1]), [x, y, real(&args[3])]);
            if let Some(h) = h {
                super::table::unit_made(&mut s, h);
                super::harvest::computer_worker_made(&mut s, h);
            }
            drop(s);
            super::regions::dispatch(vm, state);
            Ok(Some(Value::Handle(h)))
        }
    );
    native!(
        add,
        state,
        "constant native GetUnitLoc takes unit whichUnit returns location",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            let at = state.unit(handle(&args[0])).map(|u| (u.x, u.y));
            Ok(Some(Value::Handle(
                at.map(|(x, y)| state.create(Object::Location { x, y })),
            )))
        }
    );
    type Move = fn(&mut Unit, &[Value], &State);
    // The moves test the regions at once (SPEC-0049).
    let moves: [(&str, Move, bool); 5] = [
        (
            "native SetUnitX takes unit whichUnit, real newX returns nothing",
            |u, args, state| u.x = world_relative(real(&args[1]), state.world_bounds[0]),
            true,
        ),
        (
            "native SetUnitY takes unit whichUnit, real newY returns nothing",
            |u, args, state| u.y = world_relative(real(&args[1]), state.world_bounds[1]),
            true,
        ),
        (
            "native SetUnitPosition takes unit whichUnit, real newX, real newY returns nothing",
            |u, args, state| {
                let [min_x, min_y, max_x, max_y] = state.world_bounds;
                u.x = world_relative(inside(real(&args[1]), min_x, max_x), min_x);
                u.y = world_relative(inside(real(&args[2]), min_y, max_y), min_y);
            },
            true,
        ),
        (
            "native SetUnitUserData takes unit whichUnit, integer data returns nothing",
            |u, args, _| u.user_data = integer(&args[1]),
            false,
        ),
        (
            "native ShowUnit takes unit whichUnit, boolean show returns nothing",
            |u, args, _| u.hidden = args[1] != Value::Boolean(true),
            false,
        ),
    ];
    // A pause is an order of its own, with objects as a stun's order (c-SBL-1:
    // the paused creeps at the map start).
    native!(
        add,
        state,
        "native PauseUnit takes unit whichUnit, boolean flag returns nothing",
        |vm, state, args| {
            let mut s = state.borrow_mut();
            let on = args[1] == Value::Boolean(true);
            let Some(h) = handle(&args[0]) else {
                return Ok(None);
            };
            let was = s.unit(Some(h)).is_some_and(|u| u.paused);
            let tick = s.ticks;
            if let Some(u) = unit_mut(&mut s, Some(h)) {
                u.paused = on;
                if was && !on {
                    u.unpaused_at = Some(tick);
                }
            }
            if on && !was {
                super::table::paused(&mut s, h);
            }
            Ok(None)
        }
    );
    // The unit's acquisition range from now on (SPEC-0030; c-SEA-4: the
    // camp trolls placed with 200, taking ghoul 43329 only at 257.78).
    native!(
        add,
        state,
        "native SetUnitAcquireRange takes unit whichUnit, real newAcquireRange returns nothing",
        |_vm, state, args| {
            let mut s = state.borrow_mut();
            let range = real(&args[1]);
            if let Some(u) = unit_mut(&mut s, handle(&args[0])) {
                u.acquire_range = Some(range);
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native SetUnitInvulnerable takes unit whichUnit, boolean flag returns nothing",
        |vm, state, args| {
            let mut s = state.borrow_mut();
            let on = args[1] == Value::Boolean(true);
            let Some(h) = handle(&args[0]) else {
                return Ok(None);
            };
            let was = s.unit(Some(h)).is_some_and(|u| u.script_invulnerable);
            if let Some(u) = unit_mut(&mut s, Some(h)) {
                u.script_invulnerable = on;
            }
            // At its end the units in range take it first, then its object
            // goes (c-SBL-1 at 2.0 s).
            if !on && was {
                let acquired = super::movement::acquire_vulnerable(&mut s, h);
                drop(s);
                acquired_with(vm, state, &acquired, true);
                s = state.borrow_mut();
            }
            if on != was {
                super::table::invulnerable_set(&mut s, h, on);
            }
            Ok(None)
        }
    );
    for (declaration, apply, moves) in moves {
        native!(add, state, declaration, |vm, state, args| {
            let mut s = state.borrow_mut();
            let Some(h) = handle(&args[0]) else {
                return Ok(None);
            };
            if let Some(Object::Unit(mut unit)) = s.objects.get(&h).cloned() {
                apply(&mut unit, args, &s);
                if let Some(u) = unit_mut(&mut s, Some(h)) {
                    *u = *unit;
                }
                if declaration.starts_with("native SetUnitPosition ") {
                    super::table::position_set(&mut s);
                }
                if moves {
                    super::regions::test_unit(&mut s, h);
                    drop(s);
                    super::regions::dispatch(vm, state);
                }
            }
            Ok(None)
        });
    }
    native!(
        add,
        state,
        "native SetUnitFacing takes unit whichUnit, real facingAngle returns nothing",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            let Some(h) = handle(&args[0]) else {
                return Ok(None);
            };
            // The facing turns at the updates of the shared cycle
            // (SPEC-0013, SPEC-0018). A unit walking an order is not
            // affected at all; one that has arrived and still turns takes
            // the angle as its heading (PROVISIONAL: not measured).
            let first = super::movement::next_update_after(state.ticks);
            let heading = facing::from_degrees(real(&args[1]));
            if let Some(u) = unit_mut(&mut state, Some(h)) {
                if let Some(m) = u.movement.as_mut() {
                    if !m.ordered() {
                        m.heading = heading;
                    }
                    return Ok(None);
                }
                let was_turning = u.turn.is_some();
                u.turn = Some(facing::Turn::new(heading, first, u.orient_interp));
                if !was_turning {
                    state.turning.push(h);
                }
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native SetUnitPositionLoc takes unit whichUnit, location whichLocation returns nothing",
        |vm, state, args| {
            let mut s = state.borrow_mut();
            let at = super::enumerate::location(&s, handle(&args[1]));
            let h = handle(&args[0]);
            if let (Some((x, y)), Some(u)) = (at, unit_mut(&mut s, h)) {
                u.x = x;
                u.y = y;
                super::regions::test_unit(&mut s, h.expect("a unit"));
                drop(s);
                super::regions::dispatch(vm, state);
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native GetUnitUserData takes unit whichUnit returns integer",
        |vm, state, args| {
            let data = state
                .borrow()
                .unit(handle(&args[0]))
                .map_or(0, |u| u.user_data);
            Ok(Some(Value::Integer(data)))
        }
    );
    // How `whichPlayer` regards the unit's owner (SPEC-0008, "Units"):
    // `IsPlayerAlly` and `IsPlayerEnemy` with the players swapped.
    for (declaration, ally) in [
        (
            "constant native IsUnitAlly takes unit whichUnit, player whichPlayer returns boolean",
            true,
        ),
        (
            "constant native IsUnitEnemy takes unit whichUnit, player whichPlayer returns boolean",
            false,
        ),
    ] {
        native!(add, state, declaration, |vm, state, args| {
            let state = state.borrow();
            let owner = state.unit(handle(&args[0])).map(|u| u.owner);
            let player = state.player_id(handle(&args[1]));
            let result = owner
                .zip(player)
                .is_some_and(|(owner, player)| state.setup.is_ally(player, owner) == ally);
            Ok(Some(Value::Boolean(result)))
        });
    }
    // The distance minus the unit's collision size is at most the range
    // (SPEC-0006).
    native!(
        add,
        state,
        "native IsUnitInRangeXY takes unit whichUnit, real x, real y, real distance returns boolean",
        |vm, state, args| {
            let state = state.borrow();
            let near = state.unit(handle(&args[0])).is_some_and(|u| {
                let collision = state.data.units.get(&u.type_id).map_or(0, |t| t.collision);
                let (dx, dy) = (
                    ow3_math::sub(u.x, real(&args[1])),
                    ow3_math::sub(u.y, real(&args[2])),
                );
                // IEEE sqrt: the spec's boundary (969 at 1000) holds exactly.
                let distance = f32::from_bits(ow3_math::add(mul(dx, dx), mul(dy, dy)))
                    .sqrt()
                    .to_bits();
                f32::from_bits(ow3_math::sub(distance, collision)) <= f32::from_bits(real(&args[3]))
            });
            Ok(Some(Value::Boolean(near)))
        }
    );
    native!(
        add,
        state,
        "native IsUnitPaused takes unit whichUnit returns boolean",
        |vm, state, args| {
            let paused = state
                .borrow()
                .unit(handle(&args[0]))
                .is_some_and(|u| u.paused);
            Ok(Some(Value::Boolean(paused)))
        }
    );
    native!(
        add,
        state,
        "constant native IsUnitHidden takes unit whichUnit returns boolean",
        |vm, state, args| {
            let hidden = state
                .borrow()
                .unit(handle(&args[0]))
                .is_some_and(|u| u.hidden);
            Ok(Some(Value::Boolean(hidden)))
        }
    );
    native!(
        add,
        state,
        "native UnitIsSleeping takes unit whichUnit returns boolean",
        |vm, state, args| {
            let state = state.borrow();
            let asleep = handle(&args[0]).is_some_and(|h| super::creeps::sleeping(&state, h));
            Ok(Some(Value::Boolean(asleep)))
        }
    );
    native!(
        add,
        state,
        "native SetUnitOwner takes unit whichUnit, player whichPlayer, boolean changeColor returns nothing",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            let owner = state.player_id(handle(&args[1]));
            if let (Some(owner), Some(h)) = (owner, handle(&args[0])) {
                owner_changed(&mut state, h, owner);
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native SetUnitState takes unit whichUnit, unitstate whichUnitState, real newVal returns nothing",
        |vm, state, args| {
            let h = handle(&args[0]);
            let value = real(&args[2]);
            match handle(&args[1]).map(|s| s as i32) {
                Some(UNIT_STATE_LIFE) => set_unit_life(vm, state, h, value, None),
                Some(UNIT_STATE_MANA) => {
                    let mut state = state.borrow_mut();
                    if let Some(u) = unit_mut(&mut state, h)
                        && u.alive
                    {
                        u.mana.set(value);
                    }
                    if let Some(h) = h {
                        super::table::mana_set(&mut state, h);
                    }
                }
                // SPEC-0013: the maxima cannot be set.
                _ => {}
            }
            Ok(None)
        }
    );
    for (declaration, adds) in [
        (
            "native SetResourceAmount takes unit whichUnit, integer amount returns nothing",
            false,
        ),
        (
            "native AddResourceAmount takes unit whichUnit, integer amount returns nothing",
            true,
        ),
    ] {
        native!(add, state, declaration, |vm, state, args| {
            let mut state = state.borrow_mut();
            if let Some(u) = unit_mut(&mut state, handle(&args[0])) {
                let amount = integer(&args[1]);
                u.resources = if adds {
                    u.resources.wrapping_add(amount)
                } else {
                    amount
                };
            }
            Ok(None)
        });
    }
    native!(
        add,
        state,
        "native GetResourceAmount takes unit whichUnit returns integer",
        |vm, state, args| {
            let amount = state
                .borrow()
                .unit(handle(&args[0]))
                .map_or(0, |u| u.resources);
            Ok(Some(Value::Integer(amount)))
        }
    );
    for (declaration, buildings) in [
        (
            "constant native GetPlayerUnitCount takes player whichPlayer, boolean includeIncomplete returns integer",
            false,
        ),
        (
            "constant native GetPlayerStructureCount takes player whichPlayer, boolean includeIncomplete returns integer",
            true,
        ),
    ] {
        native!(add, state, declaration, |vm, state, args| {
            let state = state.borrow();
            let owner = state.player_id(handle(&args[0]));
            let count = state
                .units
                .iter()
                .filter_map(|&u| state.unit(Some(u)))
                .filter(|u| u.alive && Some(u.owner) == owner)
                // Units are those whose type is not a structure (c-SCD-1: a town
                // hall and five workers count 5).
                .filter(|u| {
                    state.data.units.get(&u.type_id).is_some_and(|t| t.building) == buildings
                })
                .count();
            Ok(Some(Value::Integer(count as i32)))
        });
    }

    // Destructables made by scripts.
    // x and y are the second and third arguments in all three.
    for (declaration, dead) in [
        (
            "native CreateDestructable takes integer objectid, real x, real y, real face, real scale, integer variation returns destructable",
            false,
        ),
        (
            "native CreateDestructableZ takes integer objectid, real x, real y, real z, real face, real scale, integer variation returns destructable",
            false,
        ),
        (
            "native CreateDeadDestructable takes integer objectid, real x, real y, real face, real scale, integer variation returns destructable",
            true,
        ),
    ] {
        native!(add, state, declaration, |vm, state, args| {
            let mut state = state.borrow_mut();
            let type_id = integer(&args[0]);
            let max_life = match state.data.destructables.get(&type_id) {
                Some(&hp) => hp,
                None if state.data.destructables.is_empty() => UNKNOWN_LIFE,
                None => return Ok(Some(Value::Handle(None))),
            };
            // The facing follows z in `CreateDestructableZ`.
            let face = if declaration.contains("real z,") {
                4
            } else {
                3
            };
            let facing = facing::from_degrees(real(&args[face]));
            let (x, y) = super::obstacles::place_destructable(
                &state,
                type_id,
                real(&args[1]),
                real(&args[2]),
                facing,
                !dead,
            );
            let died_at = dead.then_some(state.ticks);
            let h = state.create(Object::Destructable(Destructable {
                type_id,
                x,
                y,
                life: if dead { 0 } else { max_life },
                max_life,
                alive: !dead,
                facing,
                footprint: super::obstacles::Footprint::default(),
                hit_at: None,
                died_at,
            }));
            state.destructables.push(h);
            super::table::destructable_made(&mut state, h);
            super::obstacles::refresh_destructable(&mut state, h);
            Ok(Some(Value::Handle(Some(h))))
        });
    }
    native!(
        add,
        state,
        "native RemoveDestructable takes destructable d returns nothing",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            if let Some(h) = handle(&args[0])
                && matches!(state.objects.get(&h), Some(Object::Destructable(_)))
            {
                super::obstacles::gone(&mut state, h);
                state.objects.remove(&h);
                state.destructables.retain(|&d| d != h);
            }
            Ok(None)
        }
    );

    // Random item types (SPEC-0042): the list of item types with
    // `pickRandom` and the level (and class), one output of game generator
    // 35 for a non-empty list.
    native!(
        add,
        state,
        "native ChooseRandomItem takes integer level returns integer",
        |_vm, state, args| {
            let mut s = state.borrow_mut();
            Ok(Some(Value::Integer(random_item(
                &mut s,
                None,
                integer(&args[0]),
            ))))
        }
    );
    native!(
        add,
        state,
        "native ChooseRandomItemEx takes itemtype whichType, integer level returns integer",
        |_vm, state, args| {
            let mut s = state.borrow_mut();
            let kind = handle(&args[0]).map_or(8, |k| k as i32);
            Ok(Some(Value::Integer(random_item(
                &mut s,
                Some(kind),
                integer(&args[1]),
            ))))
        }
    );
    // Items.
    native!(
        add,
        state,
        "native CreateItem takes integer itemid, real x, real y returns item",
        |vm, state, args| {
            let made = make_item(
                &mut state.borrow_mut(),
                integer(&args[0]),
                [real(&args[1]), real(&args[2])],
            );
            Ok(Some(Value::Handle(made)))
        }
    );
    // A unit is given an item: made at the unit and held at once, its
    // ability and charge watch with it (SPEC-0027; c-SEA-1: the melee
    // trigger's Town Portal scroll for the Blademaster, 27211 .. 27216).
    // PROVISIONAL: a full inventory and a unit without one are not read.
    native!(
        add,
        state,
        "native UnitAddItemById takes unit whichUnit, integer itemId returns item",
        |vm, state, args| {
            let mut s = state.borrow_mut();
            let Some(unit) = handle(&args[0]).filter(|&h| s.unit(Some(h)).is_some()) else {
                return Ok(Some(Value::Handle(None)));
            };
            let at = s.unit(Some(unit)).map_or([0, 0], |u| [u.x, u.y]);
            let made = item_given(&mut s, unit, integer(&args[1]), at);
            Ok(Some(Value::Handle(made)))
        }
    );
    native!(
        add,
        state,
        "native UnitUseItem takes unit whichUnit, item whichItem returns boolean",
        |vm, state, args| {
            let (Some(h), Some(item)) = (handle(&args[0]), handle(&args[1])) else {
                return Ok(Some(Value::Boolean(false)));
            };
            Ok(Some(Value::Boolean(use_item(vm, state, h, item, None))))
        }
    );
    native!(
        add,
        state,
        "native UnitUseItemTarget takes unit whichUnit, item whichItem, widget target returns boolean",
        |vm, state, args| {
            let (Some(h), Some(item)) = (handle(&args[0]), handle(&args[1])) else {
                return Ok(Some(Value::Boolean(false)));
            };
            let target = handle(&args[2]).unwrap_or(h);
            Ok(Some(Value::Boolean(use_item(
                vm,
                state,
                h,
                item,
                Some(target),
            ))))
        }
    );
    native!(
        add,
        state,
        "native UnitDropItemPoint takes unit whichUnit, item whichItem, real x, real y returns boolean",
        |vm, state, args| {
            let (Some(h), Some(item)) = (handle(&args[0]), handle(&args[1])) else {
                return Ok(Some(Value::Boolean(false)));
            };
            let point = [real(&args[2]), real(&args[3])];
            let mut s = state.borrow_mut();
            Ok(Some(Value::Boolean(super::movement::drop_order(
                &mut s, h, item, point,
            ))))
        }
    );
    native!(
        add,
        state,
        "native RemoveItem takes item whichItem returns nothing",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            if let Some(h) = handle(&args[0])
                && let Some(Object::Item(i)) = state.objects.get(&h)
            {
                if let Some(hero) = i.carried_by {
                    carried_attributes(&mut state, hero, h, -1);
                }
                state.objects.remove(&h);
                state.items.retain(|&i| i != h);
            }
            Ok(None)
        }
    );
    // An item stays visible even at 0 life (SPEC-0015). PROVISIONAL:
    // items cannot be hidden or picked up yet.
    native!(
        add,
        state,
        "native IsItemVisible takes item whichItem returns boolean",
        |vm, state, args| {
            let visible = item(&state.borrow(), handle(&args[0])).is_some();
            Ok(Some(Value::Boolean(visible)))
        }
    );
    native!(
        add,
        state,
        "native GetItemTypeId takes item i returns integer",
        |vm, state, args| {
            let id = item(&state.borrow(), handle(&args[0])).map_or(0, |i| i.type_id);
            Ok(Some(Value::Integer(id)))
        }
    );
    // The item data's level and class of the item's type (common.j's
    // ITEM_TYPE_* order); the neutral buildings' stock reads them
    // (c-SEA-4: the item 35748 dropped, its stock update at 180.0).
    native!(
        add,
        state,
        "native GetItemLevel takes item whichItem returns integer",
        |vm, state, args| {
            let s = state.borrow();
            let level = item(&s, handle(&args[0])).and_then(|i| {
                s.data
                    .item_pool
                    .iter()
                    .find(|p| p.id == i.type_id)
                    .map(|p| p.level)
            });
            Ok(Some(Value::Integer(level.unwrap_or(0))))
        }
    );
    native!(
        add,
        state,
        "native GetItemType takes item whichItem returns itemtype",
        |vm, state, args| {
            let s = state.borrow();
            let class = item(&s, handle(&args[0])).and_then(|i| {
                s.data
                    .item_pool
                    .iter()
                    .find(|p| p.id == i.type_id)
                    .map(|p| match p.class.as_str() {
                        "Permanent" => 0,
                        "Charged" => 1,
                        "PowerUp" => 2,
                        "Artifact" => 3,
                        "Purchasable" => 4,
                        "Campaign" => 5,
                        "Miscellaneous" => 6,
                        _ => 7,
                    })
            });
            Ok(Some(super::converted(class.unwrap_or(7))))
        }
    );
    for (declaration, y) in [
        ("native GetItemX takes item i returns real", false),
        ("native GetItemY takes item i returns real", true),
    ] {
        native!(add, state, declaration, |vm, state, args| {
            let at = item(&state.borrow(), handle(&args[0])).map(|i| if y { i.y } else { i.x });
            Ok(Some(Value::Real(at.unwrap_or(0))))
        });
    }

    // Death events and their responses.
    native!(
        add,
        state,
        "native TriggerRegisterUnitEvent takes trigger whichTrigger, unit whichUnit, unitevent whichEvent returns event",
        |vm, state, args| {
            let (Some(trigger), Some(unit), Some(event)) =
                (handle(&args[0]), handle(&args[1]), handle(&args[2]))
            else {
                return Ok(Some(Value::Handle(None)));
            };
            let event = event as i32;
            Ok(Some(register_event(
                state,
                Registration::Unit {
                    trigger,
                    unit,
                    event,
                },
            )))
        }
    );
    native!(
        add,
        state,
        "native TriggerRegisterPlayerUnitEvent takes trigger whichTrigger, player whichPlayer, playerunitevent whichPlayerUnitEvent, boolexpr filter returns event",
        |vm, state, args| {
            let player = state.borrow().player_id(handle(&args[1]));
            let (Some(trigger), Some(player), Some(event)) =
                (handle(&args[0]), player, handle(&args[2]))
            else {
                return Ok(Some(Value::Handle(None)));
            };
            let registration = Registration::PlayerUnit {
                trigger,
                player,
                event: event as i32,
                filter: handle(&args[3]),
            };
            Ok(Some(register_event(state, registration)))
        }
    );
    native!(
        add,
        state,
        "native TriggerRegisterTimerExpireEvent takes trigger whichTrigger, timer t returns event",
        |vm, state, args| {
            let (Some(trigger), Some(timer)) = (handle(&args[0]), handle(&args[1])) else {
                return Ok(Some(Value::Handle(None)));
            };
            Ok(Some(register_event(
                state,
                Registration::TimerExpire { trigger, timer },
            )))
        }
    );
    native!(
        add,
        state,
        "native TriggerRegisterDeathEvent takes trigger whichTrigger, widget whichWidget returns event",
        |vm, state, args| {
            let (Some(trigger), Some(widget)) = (handle(&args[0]), handle(&args[1])) else {
                return Ok(Some(Value::Handle(None)));
            };
            Ok(Some(register_event(
                state,
                Registration::Death { trigger, widget },
            )))
        }
    );
    for declaration in [
        "constant native GetTriggerUnit takes nothing returns unit",
        "constant native GetDyingUnit takes nothing returns unit",
        "constant native GetLevelingUnit takes nothing returns unit",
        "constant native GetConstructingStructure takes nothing returns unit",
        "constant native GetConstructedStructure takes nothing returns unit",
        "constant native GetCancelledStructure takes nothing returns unit",
    ] {
        native!(add, state, declaration, |vm, state, args| {
            Ok(Some(Value::Handle(state.borrow().context.triggering_unit)))
        });
    }
    // The units of a summon event (SPEC-0044).
    native!(
        add,
        state,
        "constant native GetSummonedUnit takes nothing returns unit",
        |vm, state, args| { Ok(Some(Value::Handle(state.borrow().context.summoned_unit))) }
    );
    native!(
        add,
        state,
        "constant native GetSummoningUnit takes nothing returns unit",
        |vm, state, args| { Ok(Some(Value::Handle(state.borrow().context.summoning_unit))) }
    );
    // The unit and type of a training event (SPEC-0027).
    native!(
        add,
        state,
        "constant native GetTrainedUnit takes nothing returns unit",
        |vm, state, args| { Ok(Some(Value::Handle(state.borrow().context.trained_unit))) }
    );
    native!(
        add,
        state,
        "constant native GetTrainedUnitType takes nothing returns integer",
        |vm, state, args| {
            Ok(Some(Value::Integer(
                state.borrow().context.trained_type.unwrap_or(0),
            )))
        }
    );
    native!(
        add,
        state,
        "constant native GetIssuedOrderId takes nothing returns integer",
        |vm, state, args| {
            Ok(Some(Value::Integer(
                state.borrow().context.issued_order.unwrap_or(0),
            )))
        }
    );
    native!(
        add,
        state,
        "constant native GetKillingUnit takes nothing returns unit",
        |vm, state, args| { Ok(Some(Value::Handle(state.borrow().context.killing_unit))) }
    );
    native!(
        add,
        state,
        "native UnitDamageTarget takes unit whichUnit, widget target, real amount, boolean attack, boolean ranged, attacktype attackType, damagetype damageType, weapontype weaponType returns boolean",
        |vm, state, args| {
            let attack = handle(&args[5]).map_or(-1, |h| h as i32);
            let damage = handle(&args[6]).map_or(-1, |h| h as i32);
            if !matches!(args[4], Value::Boolean(true))
                && damage == crate::combat::DAMAGE_TYPE_NORMAL
                && let (Some(source), Some(target)) = (handle(&args[0]), handle(&args[1]))
            {
                super::attack::carapace_returns(vm, state, source, target, real(&args[2]));
            }
            let done = damage_widget(
                vm,
                state,
                handle(&args[0]),
                handle(&args[1]),
                real(&args[2]),
                attack,
                damage,
            );
            Ok(Some(Value::Boolean(done)))
        }
    );
    native!(
        add,
        state,
        "constant native GetEventDamage takes nothing returns real",
        |vm, state, args| {
            Ok(Some(Value::Real(
                state.borrow().context.event_damage.unwrap_or(0),
            )))
        }
    );
    native!(
        add,
        state,
        "constant native GetEventDamageSource takes nothing returns unit",
        |vm, state, args| { Ok(Some(Value::Handle(state.borrow().context.damage_source))) }
    );
    native!(
        add,
        state,
        "constant native GetTriggerPlayer takes nothing returns player",
        |vm, state, args| {
            Ok(Some(Value::Handle(
                state.borrow().context.triggering_player,
            )))
        }
    );
    native!(
        add,
        state,
        "constant native GetTriggerWidget takes nothing returns widget",
        |vm, state, args| {
            Ok(Some(Value::Handle(
                state.borrow().context.triggering_widget,
            )))
        }
    );
    native!(
        add,
        state,
        "constant native GetTriggerDestructable takes nothing returns destructable",
        |vm, state, args| {
            let state = state.borrow();
            let widget = state
                .context
                .triggering_widget
                .filter(|h| matches!(state.objects.get(h), Some(Object::Destructable(_))));
            Ok(Some(Value::Handle(widget)))
        }
    );
    native!(
        add,
        state,
        "constant native GetTriggerEventId takes nothing returns eventid",
        |vm, state, args| {
            Ok(Some(
                state
                    .borrow()
                    .context
                    .event_id
                    .map_or(Value::Handle(None), converted),
            ))
        }
    );
}

/// The time of the first blight check due in this tick, if any.
pub(super) fn first_blight_check(state: &State) -> Option<u32> {
    let now = f32::from_bits(add(state.move_clock, crate::timers::TICK));
    state
        .blight_checks
        .iter()
        .map(|&(at, _)| at)
        .filter(|&at| f32::from_bits(at) <= now)
        .min_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)))
}

/// The blight checks due in this tick before queue time `before` (all
/// without it), in order of their times: a unit with blight regeneration
/// on blight whose blight-only rate is not active starts its life
/// regeneration, with a rate part kept (hub #15, c-SCC-1: the ghoul and the
/// three acolytes at 2.0 s, in the order made). A unit whose completion
/// already activated the rate still performs the check but makes no table
/// operation (c-SEA-1 turn 172).
pub(super) fn blight_checks_before(state: &mut State, before: Option<u32>) {
    let now = add(state.move_clock, crate::timers::TICK);
    let due = |at: u32| {
        f32::from_bits(at) <= f32::from_bits(now)
            && before.is_none_or(|b| f32::from_bits(at) < f32::from_bits(b))
    };
    let mut checks: Vec<(u32, u32)> = state
        .blight_checks
        .iter()
        .copied()
        .filter(|&(at, _)| due(at))
        .collect();
    if checks.is_empty() {
        return;
    }
    state.blight_checks.retain(|&(at, _)| !due(at));
    checks.sort_by(|a, b| f32::from_bits(a.0).total_cmp(&f32::from_bits(b.0)));
    for (at, h) in checks {
        let Some((type_id, active)) = state
            .unit(Some(h))
            .filter(|u| u.alive)
            .map(|u| (u.type_id, u.blight_regen_active))
        else {
            continue;
        };
        // The test comes again every 2.0 s (SPEC-0013).
        state.blight_checks.push((add(at, 2.0f32.to_bits()), h));
        let rate = state
            .data
            .units
            .get(&type_id)
            .map_or(0, |data| data.life_regen);
        let on = on_blight(state, h);
        if on && !active {
            let tick = state.table.now;
            let e = state.table.take(tick, "unit state: rate part");
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.life.show(rate);
                u.blight_regen_active = true;
                u.entries.blight_rate = Some(e);
            }
        } else if !on && active {
            // Off blight its rate record goes (c-SEA-4: the Crypt Lord's
            // 73497 at 170.429718, tested at 170.428558).
            let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
                continue;
            };
            u.life.show(rate ^ 0x8000_0000);
            u.blight_regen_active = false;
            if let Some(e) = u.entries.blight_rate.take() {
                state.table.defer(e, "unit state: rate part");
            }
        }
    }
}

/// Whether unit `h` stands on blight: that of the ground under its place
/// (SPEC-0013).
fn on_blight(state: &State, h: u32) -> bool {
    state
        .unit(Some(h))
        .is_some_and(|u| super::blight::blighted(state, u.x, u.y))
}

/// A critter's wait to its next wander: 5 + 5 x a fraction of one draw of
/// the script generator, in seconds (hub #15, c-SCC-1: nsea 9468's 5.026072
/// at its making).
fn critter_wait(state: &mut State) -> u32 {
    const FIVE: u32 = 0x40A0_0000;
    add(FIVE, mul(FIVE, state.random.fraction()))
}

/// The critters' wanders due in this tick before queue time `before` (all
/// without it), in order of their times: each moves to a point of the
/// square of +-250 round where it stands, from two draws of game generator
/// 8 (x, then y), and waits anew from its wander's time (hub #15, c-SCC-1:
/// nsea 9468 at 5.026072 to (6470.074, -5609.208), next at 11.106284).
///
/// PROVISIONAL: whether the centre is where it stands or its start point
/// is not read (the one wander read had not moved yet).
pub(super) fn critters_before(state: &mut State, before: Option<u32>) {
    let now = add(state.move_clock, crate::timers::TICK);
    critters_due(state, before, now);
}

/// The same, with those due by `now`.
pub(super) fn critters_due(state: &mut State, before: Option<u32>, now: u32) {
    const TWO: u32 = 0x4000_0000;
    const ONE: u32 = 0x3F80_0000;
    const REACH: u32 = 0x437A_0000;
    let mut due: Vec<(u32, u32)> = state
        .critters
        .iter()
        .filter(|&(_, &(at, _))| {
            f32::from_bits(at) <= f32::from_bits(now)
                && before.is_none_or(|b| f32::from_bits(at) < f32::from_bits(b))
        })
        .map(|(&h, &(at, _))| (at, h))
        .collect();
    due.sort_by(|a, b| f32::from_bits(a.0).total_cmp(&f32::from_bits(b.0)));
    for (at, h) in due {
        // The cooldowns ending before it come first (c-SEA-4: murloc 36720's chase
        // at q 194.002686 before nsea 40766's wander at q 194.003845).
        super::movement::cooldown_expiries(state, Some(at));
        // So do the queue's timers that free objects (c-SEA-4: a Flame Strike
        // step's 85770 .. 85772 at 195.592392 before the wander's 85856).
        state.table.queue_before(at);
        let Some(centre) = state.unit(Some(h)).filter(|u| u.alive).map(|u| [u.x, u.y]) else {
            state.critters.remove(&h);
            continue;
        };
        // One still on its wander's walk does not wander again: its next
        // wait is drawn at its arrival (c-SEA-1: nsea 9436, walking from
        // 39.626438 to 49.286129 with no draw between).
        let walking = state.critters.get(&h).is_some_and(|&(_, w)| w)
            && state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .is_some_and(|m| !super::movement::arrived(&m));
        if walking {
            state.critters.insert(h, (f32::INFINITY.to_bits(), true));
            continue;
        }
        let mut offset = || {
            let f = state.game_random[WANDER].fraction();
            mul(REACH, sub(mul(TWO, f), ONE))
        };
        let (dx, dy) = (offset(), offset());
        let point = [add(centre[0], dx), add(centre[1], dy)];
        super::movement::point_order(state, h, "move", point);
        if before == Some(state.update_time) {
            super::movement::ordered_before_update(state, h);
        }
        super::table::critter_wander_ordered(state, h);
        let next = add(at, critter_wait(state));
        state.critters.insert(h, (next, true));
    }
}

/// Critter `h` arrived from a wander in its update: its wait to the next
/// one is drawn now and runs from the update (hub #15, c-SCC-1: nsea 9468
/// stopped at 7.709964, its wait drawn there, to 15.127618).
pub(super) fn critter_arrived(state: &mut State, h: u32) {
    let next = add(state.update_time, critter_wait(state));
    state.critters.insert(h, (next, false));
}

/// The critters whose walk of a wander ended at this tick's updates wait
/// anew from then (hub #15, c-SCC-1: nsea 9468 stopped at 7.709964, its
/// wait drawn there, to 15.127618).
///
/// PROVISIONAL: that this wait replaces the one drawn at the wander is the
/// analyst's reading; the replay ends before it shows.
pub(super) fn critter_walks_ended(state: &mut State) {
    let ended: Vec<u32> = state
        .critters
        .iter()
        .filter(|&(&h, &(_, walking))| {
            walking
                && state
                    .unit(Some(h))
                    .is_some_and(|u| u.movement.is_none_or(|m| super::movement::arrived(&m)))
        })
        .map(|(&h, _)| h)
        .collect();
    for h in ended {
        let next = add(state.update_time, critter_wait(state));
        state.critters.insert(h, (next, false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_relative_coordinates() {
        let min = (-12288.0f32).to_bits();
        let max = 12288.0f32.to_bits();
        let read = |v: f32| f32::from_bits(world_relative(v.to_bits(), min));
        assert_eq!(read(-1000.3).to_bits(), 0xC47A_1340);
        assert_eq!(read(-1200.7).to_bits(), 0xC496_1668);
        assert_eq!(read(100.0), 100.0);
        let clamped = world_relative(inside(50000.0f32.to_bits(), min, max), min);
        assert_eq!(f32::from_bits(clamped), 12256.0);
        assert_eq!(
            f32::from_bits(inside((-50000.0f32).to_bits(), min, max)),
            -12256.0
        );
    }
}

/// A new item of type `type_id` at `at`: its four objects of the engine's
/// table, the item and three path-side objects (c-SBQ-1: the claws' and the
/// potion's at the map start), kept while it exists.
fn make_item(state: &mut State, type_id: i32, at: [u32; 2]) -> Option<u32> {
    if !state.data.items.is_empty() && !state.data.items.contains_key(&type_id) {
        return None;
    }
    let life = state
        .data
        .items
        .get(&type_id)
        .copied()
        .unwrap_or(UNKNOWN_LIFE);
    let tick = state.table.now;
    let objects = state.table.take_n(tick, 4, "item");
    let charges = state.data.item_uses.get(&type_id).copied().unwrap_or(0);
    let h = state.create(Object::Item(Item {
        type_id,
        x: at[0],
        y: at[1],
        life,
        carried_by: None,
        charges,
        objects,
        held: Vec::new(),
    }));
    state.items.push(h);
    Some(h)
}

/// An item of `type_id` made at `at` and held by unit `h` at once.
pub(super) fn item_given(s: &mut State, h: u32, type_id: i32, at: [u32; 2]) -> Option<u32> {
    let item = make_item(s, type_id, at)?;
    if let Some(Object::Item(i)) = s.objects.get_mut(&item) {
        i.carried_by = Some(h);
    }
    super::table::item_held(s, item);
    carried_attributes(s, h, item, 1);
    Some(item)
}

/// One charge of `item` is used; with the last it goes: its records on its hero and its
/// own.
pub(super) fn charge_used(s: &mut State, item: u32) -> Option<(Vec<u32>, Vec<u32>)> {
    let Some(Object::Item(i)) = s.objects.get_mut(&item) else {
        return None;
    };
    i.charges -= 1;
    if i.charges > 0 {
        return None;
    }
    s.items.retain(|&i| i != item);
    match s.objects.remove(&item) {
        Some(Object::Item(i)) => Some((i.held, i.objects)),
        _ => None,
    }
}

/// The time of the first critter wander due in this tick, if any.
pub(super) fn first_critter_due(state: &State) -> Option<u32> {
    let now = f32::from_bits(add(state.move_clock, crate::timers::TICK));
    state
        .critters
        .values()
        .map(|&(at, _)| at)
        .filter(|&at| f32::from_bits(at) <= now)
        .min_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)))
}

/// `ChooseRandomItem(level)` (`kind` none, by `oldLevel`) or
/// `ChooseRandomItemEx(kind, level)` (SPEC-0042, "The choice"): the item
/// types with `pickRandom` 1 and that level, of that class unless `kind`
/// is `ITEM_TYPE_ANY`, in row order; one output of game generator 35 picks
/// the index `floor(r * n / 2^32)`; 0 for an empty list, with no draw.
fn random_item(state: &mut State, kind: Option<i32>, level: i32) -> i32 {
    const GENERATOR: usize = 35;
    const CLASSES: [&str; 8] = [
        "Permanent",
        "Charged",
        "PowerUp",
        "Artifact",
        "Purchasable",
        "Campaign",
        "Miscellaneous",
        "Unknown",
    ];
    let list: Vec<i32> = state
        .data
        .item_pool
        .iter()
        .filter(|i| {
            i.pick
                && match kind {
                    None => i.old_level == level,
                    Some(k) => {
                        i.level == level
                            && (k == 8
                                || CLASSES
                                    .get(k as usize)
                                    .is_some_and(|c| i.class.eq_ignore_ascii_case(c)))
                    }
                }
        })
        .map(|i| i.id)
        .collect();
    if list.is_empty() {
        return 0;
    }
    let r = state.game_random[GENERATOR].step();
    let index = (u64::from(r) * list.len() as u64) >> 32;
    list[index as usize]
}

/// The poison ticks due in this tick (SPEC-0052, "The ticks"): each takes
/// its damage from the unit's life, by the poisoner if it kills, and the
/// next comes 1.0 s later while the poison lasts.
/// PROVISIONAL: the last tick at the poison's end, and what a tick's
/// damage makes the unit do, are not read.
pub(super) fn poison_ticks(vm: &mut Vm, state: &Rc<RefCell<State>>) {
    let due: Vec<(u32, (u32, u32, u32))> = {
        let s = state.borrow();
        let end = s.step_end;
        s.poison_ticks
            .iter()
            .filter(|(_, t)| f32::from_bits(t.0) <= f32::from_bits(end))
            .map(|(&h, &t)| (h, t))
            .collect()
    };
    for (h, (q, per, source)) in due {
        let (life, lasts) = {
            let s = state.borrow();
            let life = s.unit(Some(h)).filter(|u| u.alive).map(|u| u.life.value());
            let lasts = s
                .poisoned
                .get(&h)
                .is_some_and(|&until| f32::from_bits(q) <= f32::from_bits(until));
            (life, lasts)
        };
        let (Some(life), true) = (life, lasts) else {
            state.borrow_mut().poison_ticks.remove(&h);
            continue;
        };
        set_unit_life(vm, state, Some(h), sub(life, per), Some(source));
        // The unit answers it as a hit (SPEC-0052; c-SEA-4: footman 41519's
        // tick of 187.738632 taking murloc 36720, seven records).
        {
            let mut s = state.borrow_mut();
            if s.unit(Some(h)).is_some_and(|u| u.alive) {
                // It makes no call for help (c-SEA-4: the Blood Mage's tick of
                // 187.443039, its call at 36818's hit of 187.882950).
                let previous = s.event_time.replace(q);
                let before = super::movement::attack_target(&s, h);
                s.victim_only = true;
                super::movement::retaliate(&mut s, h, source, None);
                s.victim_only = false;
                // An attack it starts runs without a reaction delay: its walk
                // searches at its next update (c-SEA-4: footman 41519 at
                // 187.738632, walking on from 187.758591).
                if super::movement::attack_target(&s, h) != before {
                    super::movement::no_reaction(&mut s, h);
                }
                s.event_time = previous;
            }
        }
        state
            .borrow_mut()
            .poison_ticks
            .insert(h, (add(q, 1.0f32.to_bits()), per, source));
    }
}
