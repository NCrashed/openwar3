//! Workers gathering gold and lumber (SPEC-0029, Human peasant).
//!
//! A worker ordered to `harvest` a gold mine or a tree walks to it
//! (order 852018). At a mine it enters when the mine is free, stays
//! hidden for 200 ticks and comes out with the gold of a trip; at a tree
//! it hits every `Dur` seconds, one lumber a hit, until it carries a load.
//! Then it carries the load to the nearest building that takes it (order
//! 852017), delivers it to its player and goes back.
//!
//! A building, mine or drop-off, is reached when the worker's footprint
//! touches a red cell of the building's pathing texture (cells equal or
//! neighbours); a tree when the worker is within the reach of `Ahar` plus
//! its collision size.
//!
//! PROVISIONAL: "nearest" is the straight distance (SPEC-0029 open
//! question 3); waiting workers enter a busy mine in the order they
//! reached it (question 2); the next tree is the nearest living one
//! within `Area`; Human workers and buildings only (question 5).

use std::cell::RefCell;
use std::rc::Rc;

use ow3_jass::vm::Vm;
use ow3_math::{add, div, mul, sub};

use super::movement::{self, CELL, Order, relative};
use super::{Object, State};

/// The orders `harvest` and `resumeharvesting` (SPEC-0029).
pub const ORDER_HARVEST: i32 = 852_018;
pub const ORDER_RESUME_HARVESTING: i32 = 852_017;

/// The player states of gold and lumber.
pub(super) const GOLD: i32 = 1;
pub(super) const LUMBER: i32 = 2;
const GOLD_GATHERED: i32 = 15;
const LUMBER_GATHERED: i32 = 16;
/// `PLAYER_STATE_RESOURCE_FOOD_USED`.
const FOOD_USED: i32 = 5;

/// The tenths of the gold a player keeps at a delivery with `used` food
/// in use: all up to 50, 7 up to 80, 4 above (SPEC-0029, "Upkeep": 10,
/// 7 and 4 at 41, 61 and 81 food). PROVISIONAL: the borders are the
/// usual table, not measured; lumber was not tested.
pub(super) fn upkeep_tenths(used: i32) -> i32 {
    match used {
        ..=50 => 10,
        51..=80 => 7,
        _ => 4,
    }
}

/// Ticks a worker stays inside a mine (1.0 s).
const IN_MINE: u64 = 200;
/// The time a worker stays inside a mine, in seconds (1.0).
const IN_MINE_TIME: u32 = 0x3F80_0000;
/// Ticks between two updates of a unit (SPEC-0018).
const UPDATE: u64 = 6;
/// Ticks from a work start out of reach to the check that takes another
/// tree (0.5 s), and from that check to the first hit on it.
const SWITCH_CHECK: u64 = 100;
/// The radius round the current tree in which another is looked for
/// (`Area1` of `Ahar`).
const OTHER_TREES: f32 = 900.0;

/// Ability codes: harvest, the gold of a mine, the returns of gold and
/// lumber and of lumber only.
fn code(c: &[u8; 4]) -> i32 {
    i32::from_be_bytes(*c)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    Gold,
    Lumber,
}

/// A worker's gathering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Harvest {
    /// The mine or tree it works.
    target: Option<u32>,
    /// What it carries.
    carry: Option<(Resource, i32)>,
    /// The queue times of its next hit on a tree and of the walk back
    /// with a full load (SPEC-0029, "Arriving at the tree").
    next_hit: Option<u32>,
    back_at: Option<u32>,
    /// When its hit's or turn back's timer was started, by `State::chop_starts`.
    started: u64,
    /// The end of the backswing of its last hit, and of the pause after
    /// it (SPEC-0029, "When the tree is gone").
    swing_end: Option<u32>,
    pause_end: Option<u32>,
    /// The felled tree it returns to after its delivery, when it took
    /// another one at the end of its backswing.
    home: Option<u32>,
    /// The first tree felled under it since its order: a next tree taken
    /// after a delivery is costed from its point (c-SEA-4: ghoul 42830 at
    /// 88.044823, from tree 20899 felled at 44.878; c-RYP-1: peasant 0 from
    /// tree 2).
    origin: Option<u32>,
    /// Its work at a tree starts at this tick, placed again off ground
    /// another unit holds (`placed_at_work`).
    place_due: Option<u64>,
    /// The work started out of reach of its tree: the tick of the check
    /// that takes another tree (SPEC-0029, "Another tree").
    switch_at: Option<u64>,
    /// The tree held by another wisp a wisp switches from.
    wisp_switch: Option<u32>,
    /// The tick it reached that tree, turning to it from the next update on.
    wisp_held_at: u64,
    /// Out of a mine once and gathering since: its cells block only the
    /// placing of buildings (SPEC-0029, "Workers in the gathering cycle
    /// do not block each other").
    cycling: bool,
    /// The harvest's ready mark and retry counter of the arrival check at
    /// a tree (SPEC-0029, "Arriving at the tree").
    ready: bool,
    retries: u8,
    /// From its first arrival at its tree to the end of its first work:
    /// trees close their cells for its searches, its own included, and it
    /// still meets other units (SPEC-0029, "Entering the gathering cycle").
    at_tree: bool,
    /// The pace of the gold cycle (SPEC-0029): the expiry of its 10 s
    /// timer, its speed bonus, and the last trip with the bonus during it.
    pace_timer: u32,
    bonus: u32,
    last_trip: u32,
    last_bonus: u32,
    /// The common arrival boundary of an automatically ordered starting
    /// computer worker, and the queue time at which its walk reached the
    /// mine before that boundary.
    starting_computer_mine: bool,
    starting_mine_at: Option<u64>,
    starting_mine_reached: Option<u32>,
    /// Gathering from the melee AI's harvest order on: in the gathering
    /// cycle for the searches (SPEC-0029; c-SEA-1, the peons from 0.1).
    ai_gathering: bool,
    /// Its order came from its release by a finished building, and no AI
    /// pass has given it one since: the AI does not count it as a gold
    /// worker (c-SEA-1: peon 11299, released at 61.5, reassigned at 62.1).
    /// So is the order of a peon put out of a burrow with no load.
    released: bool,
    /// Re-ordered by its AI's gold call as a new worker while carrying a
    /// load it was not given gold for: it walks to its drop-off and stands
    /// there, its load kept (order 852660; c-SEA-2: Orc peon 11051 from 2.1,
    /// standing at 2.849977).
    no_deliver: bool,
    /// After that stop its load sends it to no drop-off: a gold order walks
    /// it to the mine with it (c-SEA-2: 11051 at 4.1).
    /// PROVISIONAL: what becomes of the load at the mine is not read.
    load_kept: bool,
    /// Walking to its mine again after its standby (`standby`), until it
    /// arrives: its searches close the cells of the ground kind and of the
    /// gathering kind, the mine's gathering layer closing before its
    /// footprint, so it does not touch the mine (c-SEA-1: peon 11229's
    /// search of 117.263763, round to the mine's east side).
    standby_walk: bool,
    /// Its walk after a push off its mine, made without the mine as
    /// target (SPEC-0022, "A worker's search to a gold mine").
    pushed_walk: bool,
    /// The order-parameter task of its standby's first stage, kept until
    /// it starts to wait at its mine (c-SEA-1: peon 11229's 26250, taken
    /// at 116.754044, freed after its wait record of 119.512527).
    standby_task: Option<u32>,
    /// Reached a busy mine: its pace comes at its turn's start there, its
    /// wait start or its going in at its next update (SPEC-0029, "Speed
    /// on gold trips"; c-SEA-1: peon 11229 at 119.512527).
    pace_at_wait: Option<u32>,
    /// Its pace before the one made at its arrival at a free mine, undone
    /// if its wait start there fails (`wait_failed`).
    pace_before: Option<(u32, u32, u32, u32)>,
    /// The queue time of its last hit on a tree.
    last_hit: Option<u32>,
}

impl Harvest {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        super::wrap::back_opt(&mut self.next_hit, by);
        super::wrap::back_opt(&mut self.back_at, by);
        super::wrap::back_opt(&mut self.swing_end, by);
        super::wrap::back_opt(&mut self.pause_end, by);
        super::wrap::back(&mut self.pace_timer, by);
        super::wrap::back_opt(&mut self.starting_mine_reached, by);
        super::wrap::back_opt(&mut self.pace_at_wait, by);
        super::wrap::back_opt(&mut self.last_hit, by);
        if let Some(p) = &mut self.pace_before {
            super::wrap::back(&mut p.3, by);
        }
    }
}

/// Who is inside a mine, until when, and who waits at it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mine {
    /// The worker going in or inside, the tick it goes in, and the queue
    /// time it comes out (0 until it is in): a timer of 1.0 s from the
    /// moment it went in (SPEC-0029).
    inside: Option<(u32, u64, u32)>,
    waiting: Vec<u32>,
    /// Workers that start to wait at their next update, with its tick.
    starting: Vec<(u32, u64)>,
}

impl Mine {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        if let Some(i) = &mut self.inside {
            super::wrap::back(&mut i.2, by);
        }
    }
}

/// The numbers of the harvest ability of a worker's type: gold per trip,
/// lumber per hit, lumber per trip, ticks between hits, reach and the
/// radius to look for another tree (reals as bit patterns).
#[derive(Clone, Copy, Debug)]
struct Gathering {
    gold: i32,
    per_hit: i32,
    lumber: i32,
    period: u64,
    duration: u32,
    reach: u32,
}

fn ability_of(state: &State, type_id: i32, base: i32) -> Option<&crate::data::Ability> {
    let t = state.data.units.get(&type_id)?;
    t.abilities
        .iter()
        .filter_map(|a| state.data.abilities.get(a))
        .find(|a| a.code == base)
}

fn gathering(state: &State, h: u32) -> Option<Gathering> {
    let u = state.unit(Some(h))?;
    let a = ability_of(state, u.type_id, code(b"Ahar"))?;
    let whole = |v: u32| f32::from_bits(v) as i32;
    Some(Gathering {
        gold: whole(a.data[2]),
        per_hit: whole(a.data[0]),
        lumber: whole(a.data[1]),
        period: (f64::from(f32::from_bits(a.duration)) * 200.0).round() as u64,
        duration: a.duration,
        reach: a.range,
    })
}

/// The numbers of a worker's work on trees: those of `Ahar`, or of a
/// ghoul's `Ahrl` (`DataA` lumber per hit, `DataB` the load, `Dur` the
/// time between hits; SPEC-0029, "Undead: ghouls on trees").
fn lumber_numbers(state: &State, h: u32) -> Option<Gathering> {
    gathering(state, h).or_else(|| {
        let u = state.unit(Some(h))?;
        let a = ability_of(state, u.type_id, code(b"Ahrl"))?;
        let whole = |v: u32| f32::from_bits(v) as i32;
        Some(Gathering {
            gold: 0,
            per_hit: whole(a.data[0]),
            lumber: whole(a.data[1]),
            period: (f64::from(f32::from_bits(a.duration)) * 200.0).round() as u64,
            duration: a.duration,
            reach: a.range,
        })
    })
}

/// Whether worker `h` works on trees with `Ahrl` (a ghoul).
pub(super) fn ghoul_lumber(state: &State, h: u32) -> bool {
    state
        .unit(Some(h))
        .is_some_and(|u| ability_of(state, u.type_id, code(b"Ahrl")).is_some())
}

/// Whether `h` is a unit type the AI may assign to lumber. Ghouls carry
/// `Ahar` even though their object-data worker flag is clear; wisps use
/// their separate tree-harvest ability.
pub(super) fn ai_wood_harvester(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        gathering(state, h).is_some_and(|g| g.per_hit > 0 || g.lumber > 0)
            || ability_of(state, u.type_id, code(b"Ahrl")).is_some()
            || is_wisp(state, h)
    })
}

/// Whether `h` is a gold mine.
pub(super) fn is_mine(state: &State, h: u32) -> bool {
    matches!(state.objects.get(&h), Some(Object::Unit(u))
        if u.alive && ability_of(state, u.type_id, code(b"Agld")).is_some())
}

/// Whether `h` is a gold mine, free, haunted or entangled.
pub(super) fn is_any_mine(state: &State, h: u32) -> bool {
    matches!(state.objects.get(&h), Some(Object::Unit(u))
        if u.alive
            && [b"Agld", b"Abgm", b"Aegm"]
                .into_iter()
                .any(|a| ability_of(state, u.type_id, code(a)).is_some()))
}

/// Whether `h` is a living tree.
pub(super) fn is_tree(state: &State, h: u32) -> bool {
    matches!(state.objects.get(&h), Some(Object::Destructable(d))
        if d.alive && state.data.trees.contains(&d.type_id))
}

/// Whether destructable `h` is a tree that was felled.
fn is_felled(state: &State, h: u32) -> bool {
    matches!(state.objects.get(&h), Some(Object::Destructable(d))
        if !d.alive && state.data.trees.contains(&d.type_id))
}

/// Whether building `h` takes `resource` from player `owner`.
pub(super) fn takes(state: &State, h: u32, owner: i32, resource: Resource) -> bool {
    let Some(Object::Unit(u)) = state.objects.get(&h) else {
        return false;
    };
    if !u.alive || u.owner != owner || u.construction.is_some() {
        return false;
    }
    // A return ability (base `Artn`, as `Argl` of the town hall and `Arlm`
    // of the lumber mill) takes gold when its `DataA1` is on and lumber
    // when its `DataB1` is.
    let field = match resource {
        Resource::Gold => 0,
        Resource::Lumber => 1,
    };
    ability_of(state, u.type_id, code(b"Artn"))
        .is_some_and(|a| f32::from_bits(a.data[field]) != 0.0)
}

/// Whether worker `h` can gather from `target` (a gold mine or a tree).
pub(super) fn can_harvest(state: &State, h: u32, target: u32) -> bool {
    gathering(state, h).is_some() && (is_mine(state, target) || is_tree(state, target))
        // A ghoul on lumber (`Ahrl`; c-SEA-4: ghoul 42830 at 2.1).
        || is_tree(state, target)
            && state
                .unit(Some(h))
                .is_some_and(|u| ability_of(state, u.type_id, code(b"Ahrl")).is_some())
        || pays_for(state, h, target)
        || wisp_tree(state, h, target)
}

/// Whether worker `h`, carrying something, would deliver it at `building`.
pub(super) fn can_deliver(state: &State, h: u32, building: u32) -> bool {
    let Some(u) = state.unit(Some(h)) else {
        return false;
    };
    match u.harvest.and_then(|g| g.carry) {
        Some((resource, _)) => takes(state, building, u.owner, resource),
        None => false,
    }
}

/// `harvest` on `target`: the worker walks to it. Carrying something
/// else than `target` gives, or anything to a mine, it first takes that
/// back (SPEC-0029, "New orders while carrying").
pub(super) fn order_harvest(state: &mut State, h: u32, target: u32) -> bool {
    // A wisp on a tree comes out of it first (`wisp_order_given`).
    if state.wisp_sat_from.contains_key(&h) {
        wisp_order_given(state, h);
    }
    if pays_for(state, h, target) {
        return order_paid(state, h, target);
    }
    // A worker waiting at a mine leaves its queue with its new order; it
    // starts to wait again when it arrives (c-SEA-2: peasant 12064
    // re-ordered at 2.1, waiting again from 2.159994).
    for m in state.mines.values_mut() {
        m.waiting.retain(|&w| w != h);
        m.starting.retain(|&(w, _)| w != h);
    }
    // Its waiting record goes with its old order (c-SEA-2: 12064's 13137 at
    // 2.1).
    super::table::harvest_waited(state, h);
    // A wisp walks to its tree (SPEC-0029, "Night Elf: wisps on trees").
    // PROVISIONAL: the order's objects are not read.
    if wisp_tree(state, h, target) {
        let mut g = get(state, h).unwrap_or_default();
        g.target = Some(target);
        set(state, h, Some(g));
        let Some(at) = position(state, target) else {
            return false;
        };
        return movement::harvest_order(state, h, Order::Gather { target }, ORDER_HARVEST, at);
    }
    if !can_harvest(state, h, target) {
        return false;
    }
    let mut g = state
        .unit(Some(h))
        .and_then(|u| u.harvest)
        .unwrap_or_default();
    g.target = Some(target);
    g.origin = None;
    g.next_hit = None;
    g.back_at = None;
    // Nor does its last swing go on (c-SEA-4: peon 43261, sent to gold from its
    // tree at 243.098511, takes no other tree at 243.33).
    g.swing_end = None;
    g.pause_end = None;
    g.switch_at = None;
    g.retries = 0;
    // On its way to the tree again, its cells the cycle's (SPEC-0029, "Which
    // cells a gathering worker's checks meet"; c-SEA-4: ghoul 42894, taken from
    // its captain at 190.098724, passed by ghoul 42460 at 192.438858).
    g.at_tree = false;
    g.released = state.table.ai_builder_released;
    // A melee-AI replacement starts a new paced-gathering history. The
    // first Orc peon reassigned after its automatic opening cycle therefore
    // makes its next return at ordinary speed (c-SEA-1, turn 72, hub #15).
    if state.table.ai_harvest_reassigning && is_mine(state, target) {
        g.pace_timer = 0;
        g.bonus = 0;
        g.last_trip = 0;
        g.last_bonus = 0;
    }
    set(state, h, Some(g));
    let taken = walk_to_work(state, h);
    // The order makes the objects of the walk (SPEC-0024).
    if taken && is_mine(state, target) {
        state.objects_change();
        super::table::harvest_ordered(state, h, false);
    }
    if taken && is_tree(state, target) {
        super::table::harvest_ordered(state, h, true);
    }
    taken
}

/// Worker `h`, held by an Ensnare, walks to `tree` with no harvest records
/// (`table::ensnared_wood_ordered`); whether it does.
pub(super) fn held_walk(state: &mut State, h: u32, tree: u32) -> bool {
    let mut g = get(state, h).unwrap_or_default();
    g.target = Some(tree);
    g.origin = None;
    g.next_hit = None;
    g.back_at = None;
    g.retries = 0;
    g.at_tree = false;
    g.released = false;
    set(state, h, Some(g));
    walk_to_work(state, h)
}

/// That walk ends: `h` has no work.
pub(super) fn held_walk_ended(state: &mut State, h: u32) {
    if let Some(mut g) = get(state, h) {
        g.target = None;
        set(state, h, Some(g));
    }
}

/// The first scripted gold assignment of a melee AI starts the shared
/// placement boundary of that player's automatically ordered starting
/// workers (c-SEA-1: assignment at 0.100000, arrivals at 0.570000; hub #15).
pub(super) fn ai_gold_started(state: &mut State, owner: i32, mine: u32) {
    let at = state.ticks + 93;
    let workers: Vec<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&h| {
            state.unit(Some(h)).is_some_and(|u| u.owner == owner)
                && get(state, h).is_some_and(|g| g.starting_computer_mine && g.target == Some(mine))
        })
        .collect();
    for h in workers {
        if let Some(mut g) = get(state, h) {
            g.starting_mine_at = Some(at);
            g.starting_mine_reached = None;
            set(state, h, Some(g));
        }
    }
}

/// Worker `h` with a load takes it to `building`.
pub(super) fn order_deliver(state: &mut State, h: u32, building: u32) -> bool {
    let Some(at) = position(state, building) else {
        return false;
    };
    movement::harvest_order(
        state,
        h,
        Order::Return { building },
        ORDER_RESUME_HARVESTING,
        at,
    )
}

/// `returnresources`: worker `h` takes its load to the nearest building
/// that takes it.
pub(super) fn order_back(state: &mut State, h: u32) -> bool {
    // The swing under way at its tree brings nothing (SPEC-0029; c-SEA-4: ghoul
    // 43414 taken by AddAssault at 159.432495, 0.889 after its hit).
    if let Some(mut g) = get(state, h) {
        g.next_hit = None;
        g.back_at = None;
        g.swing_end = None;
        g.pause_end = None;
        g.switch_at = None;
        set(state, h, Some(g));
    }
    walk_back(state, h)
}

fn set(state: &mut State, h: u32, g: Option<Harvest>) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.harvest = g;
    }
}

fn get(state: &State, h: u32) -> Option<Harvest> {
    state.unit(Some(h)).and_then(|u| u.harvest)
}

/// Worker `h` leaves its work for an order of another kind: it waits at no mine
/// and stands at no paying one. The work it left, with its load.
pub(super) fn work_left(state: &mut State, h: u32) -> Option<Harvest> {
    let left = get(state, h);
    state.ai_mine_waiting.remove(&h);
    for mine in state.mines.values_mut() {
        mine.waiting.retain(|&w| w != h);
        mine.starting.retain(|&(w, _)| w != h);
    }
    paid_order_given(state, h, false);
    set(state, h, None);
    left
}

/// Worker `h` leaves its work for a repair and keeps what it carries (SPEC-0056;
/// c-SEA-4: peon 43345 with 10 lumber at 273.998932).
pub(super) fn work_left_with_load(state: &mut State, h: u32) {
    let carry = work_left(state, h).and_then(|g| g.carry);
    if carry.is_some() {
        set(
            state,
            h,
            Some(Harvest {
                carry,
                ..Harvest::default()
            }),
        );
    }
}

/// Worker `h` has the work `left` again that `work_left` took from it, without
/// the pace of its gold trips (c-SEA-4: peons 42416 and 42626 at 190 from
/// 256.613525, at 181 and 175 before the burrow).
/// PROVISIONAL: which of its orders ends the pace is not read.
pub(super) fn work_again(state: &mut State, h: u32, mut left: Option<Harvest>) {
    if let Some(g) = left.as_mut() {
        g.bonus = 0;
        g.last_trip = 0;
        g.last_bonus = 0;
    }
    set(state, h, left);
}

/// Worker `h`, out of a burrow with no load, is sent to `mine`: by its AI, and by the
/// burrow's own return order (`resume`) after it (SPEC-0055, "Standing down"; c-SEA-4:
/// the four peons of 270.875031). Whether it goes.
pub(super) fn sent_to_mine(state: &mut State, h: u32, mine: u32, resume: bool) -> bool {
    if !can_harvest(state, h, mine) {
        return false;
    }
    let mut g = get(state, h).unwrap_or_default();
    g.target = Some(mine);
    g.origin = None;
    g.home = None;
    g.next_hit = None;
    g.back_at = None;
    g.swing_end = None;
    g.pause_end = None;
    g.switch_at = None;
    g.retries = 0;
    g.at_tree = false;
    g.ready = false;
    // No AI pass gave it this work: not on gold for the next one, a new worker of
    // its wood call (c-SEA-4: the four at 271.098877).
    g.released = true;
    // It passes the others on their way (SPEC-0055).
    g.ai_gathering = true;
    set(state, h, Some(g));
    let Some(at) = position(state, mine) else {
        return false;
    };
    let id = if resume {
        ORDER_RESUME_HARVESTING
    } else {
        ORDER_HARVEST
    };
    movement::harvest_order(state, h, Order::Gather { target: mine }, id, at)
}

/// Whether worker `h` gathers: on its way to its mine or tree, at work or waiting
/// there. One that brings its load home does not (c-SEA-4: at 258.0 the Orc
/// peons 42348, 42416 and 42486 bring theirs, and 42556, next in the list and on
/// its way to the mine, is the repairer from then on).
pub(super) fn gathers(state: &State, h: u32) -> bool {
    use super::movement::Order;
    get(state, h).is_some()
        && state.unit(Some(h)).is_some_and(|u| {
            u.alive
                && (paid_working(state, h)
                    || u.movement.is_some_and(|m| {
                        m.ordered() && matches!(m.order, Order::Gather { .. } | Order::Work { .. })
                    }))
        })
}

/// Whether `h` is still on its automatic game-start computer harvest before
/// the common melee-AI placement boundary.
pub(super) fn starting_computer_harvest(state: &State, h: u32) -> bool {
    get(state, h).is_some_and(|g| g.starting_computer_mine)
}

/// Where worker `h` comes out of a mine (SPEC-0029, "Where a worker comes
/// out"): `None` at its entry point when its footprint there is free,
/// else the centre of the first free cell on the rings round the entry
/// cell. Free cells are passable and not covered by the cells of the
/// units that count (`push`: a unit pushed aside by a worker that starts
/// to wait), at their last commits.
pub(super) fn exit_place(state: &State, h: u32, push: bool, ordinary: bool) -> Option<[u32; 2]> {
    place_among(state, h, push, ordinary, false)
}

/// The same for a unit at the start of its walk (SPEC-0021): the workers its AI sent
/// to gather are in the cycle too (c-SEA-4: the four peons of 271.098877 put at one
/// place, one after the other).
pub(super) fn walk_place(state: &State, h: u32) -> Option<[u32; 2]> {
    place_among(state, h, false, true, true)
}

fn place_among(state: &State, h: u32, push: bool, ordinary: bool, sent: bool) -> Option<[u32; 2]> {
    let grid = state.grid.as_ref()?;
    let u = state.unit(Some(h))?;
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let class_of = |type_id: i32| {
        state
            .data
            .units
            .get(&type_id)
            .map_or(0, |t| crate::path::size_class(t.collision))
    };
    let cells = |p: [u32; 2]| {
        let r = relative(p, min);
        [mul(r[0], CELL), mul(r[1], CELL)]
    };
    let mut taken = std::collections::BTreeSet::new();
    for &o in &state.units {
        let Some(Object::Unit(w)) = state.objects.get(&o) else {
            continue;
        };
        // Coming out, the units count as for a local search: workers of
        // the gathering cycle only while they wait (c-RXI-1 3497, c-RXD-1
        // worker 0 at 4191). Pushing aside, walking units do not count
        // (c-RXD-1 worker 1 at 4249). SPEC-0029.
        let moving = w.movement.is_some_and(|m| m.velocity != [0, 0]);
        // (Waiting from the update after its arrival: c-SDE-1, unit 3
        // arrived at 8882 left out of worker 0's exit at 8883, which it
        // pushed aside at 8889.)
        let waits = state
            .mines
            .values()
            .any(|m| m.waiting.contains(&o) && !m.starting.iter().any(|&(s, _)| s == o));
        // Off its work on another order it counts as anyone (c-SEA-4: ghouls
        // 33702 and 42830 round ghoul 43329 at 178.023834).
        let off_work = w.movement.is_some_and(|m| {
            matches!(
                m.order,
                super::movement::Order::Point | super::movement::Order::Attack { .. }
            )
        });
        // So it does on its walk back after its standby (c-SEA-4: peon 42486 in
        // (669, 666) at peon 42556's coming out of 223.169952, from (669, 667)
        // to (669, 668)).
        let cycling = w
            .harvest
            .is_some_and(|g| g.cycling || sent && g.ai_gathering)
            && !waits
            && !off_work
            && !standby_walk(state, o);
        let left_out = if push { moving } else { cycling };
        let hidden_now = state.chain_push && state.going_in == Some(o);
        // Placed later, at its first update, a worker back in the gathering
        // cycle meets workers only; placed in its exit event, with its cells
        // still of the ordinary kinds, any unit (SPEC-0029; c-SEA-4: the Orc
        // Blademaster's cell (669, 664) passed at peon 42486's coming out of
        // 183.138199, refused at peon 42416's of 185.129059).
        let worker = w.harvest.is_some() || ordinary;
        if o == h || !w.alive || left_out || w.hidden || hidden_now || !worker {
            continue;
        }
        // Its cells at its last commit.
        let at = w.movement.map_or([w.x, w.y], |m| {
            [add(m.origin[0], min[0]), add(m.origin[1], min[1])]
        });
        taken.extend(crate::path::occupied_cells(cells(at), class_of(w.type_id)));
    }
    // A captain's own agent closes the one cell it stands in (c-SEA-4: the Orc one at
    // (9200, 8016), the peons of 270.875031 put out at the next cell).
    if ordinary {
        for agent in state.captain_agents.values() {
            let r = agent.origin;
            let at = [mul(r[0], CELL), mul(r[1], CELL)];
            taken.extend(crate::path::occupied_cells(at, 0));
        }
    }
    let class = class_of(u.type_id);
    let free = |(x, y): (i32, i32)| {
        let at = [(x as f32 + 0.5).to_bits(), (y as f32 + 0.5).to_bits()];
        crate::path::occupied_cells(at, class)
            .iter()
            .all(|&(a, b)| grid.passable(a, b) && !taken.contains(&(a, b)))
    };
    let (cx, cy) = crate::path::cell_of(cells([u.x, u.y]));
    if free((cx, cy)) {
        return None;
    }
    for n in 1..=32 {
        let (l, r, b, t) = (cx - n, cx + n, cy - n, cy + n);
        // Bottom row, right column, top row and left column, round.
        let ring = (l + 1..=r)
            .map(|x| (x, b))
            .chain((b + 1..=t).map(|y| (r, y)))
            .chain((l..r).rev().map(|x| (x, t)))
            .chain((b..t).rev().map(|y| (l, y)));
        for cell in ring {
            if free(cell) {
                let world =
                    |c: i32, m: u32| (f32::from_bits(m) + (c as f32 + 0.5) * 32.0).to_bits();
                return Some([world(cell.0, min[0]), world(cell.1, min[1])]);
            }
        }
    }
    None
}

/// Whether worker `h` is in the gathering cycle, out of a mine once:
/// no unit's way sees it (SPEC-0029).
pub(super) fn passes_through(state: &State, h: u32) -> bool {
    get(state, h).is_some_and(|g| g.cycling || g.ai_gathering)
}

/// Whether worker `h` goes into its mine in this tick and has had its
/// update: it went in there, and the later updates of the tick do not see
/// it (hub #15, c-SCC-1: peon 1 walked on past peon 2 going in at 0.6).
pub(super) fn gone_in_now(state: &State, h: u32) -> bool {
    state.updated.contains(&h)
        && state
            .mines
            .values()
            .any(|m| m.inside.is_some_and(|(w, t, _)| w == h && t == state.ticks))
}

/// The workers waiting at the mines, in the order of the mines.
pub(super) fn waiting(state: &State) -> impl Iterator<Item = u32> + '_ {
    state.mines.values().flat_map(|m| m.waiting.iter().copied())
}

/// Whether a worker is in the observed initial melee-AI wait placement,
/// outside the local route of the other starting worker.
pub(super) fn initial_ai_waiting(state: &State, h: u32) -> bool {
    state.ai_mine_waiting.contains(&h)
}

/// Whether worker `h` stands at its work: it waits at a mine (from the
/// update after its arrival, when it starts to wait) or works at a tree.
/// The move checks of the updates see it, also those of workers in the
/// gathering cycle (hub #15, c-SDE-1: unit 5 at 35.908482 blocked by
/// worker 0 waiting at the mine, unit 4 at 35.53 not by it, its wait to
/// start after the update).
pub(super) fn standing_at_work(state: &State, h: u32) -> bool {
    state
        .mines
        .values()
        .any(|m| m.waiting.contains(&h) && !m.starting.iter().any(|&(s, _)| s == h))
        || at_work_on_trees(state).any(|w| w == h)
}

/// The workers working at a tree (between their hits), and to the end of
/// the backswing of their last (c-SEA-4: peasant 43689 full at 117.189,
/// in peasant 43733's search of 117.203796; with its tree felled, peon
/// (8258.56, 9004.65) in peon 43345's search of 166.582626), also of a
/// swing on a tree felled under them (c-SEA-4: the peasant at (8370.12,
/// -10302.44) in peasant 41372's search of 149.363434). One sent home from
/// its tree with part of a load walks as any worker of the cycle (c-SEA-4:
/// ghoul 42894, home for an assault, passed by 42460 at 199.369446).
pub(super) fn at_work_on_trees(state: &State) -> impl Iterator<Item = u32> + '_ {
    state.units.iter().copied().filter(move |&h| {
        get(state, h).is_some_and(|g| {
            let sent_home = || g.back_at.is_none() && returning(state, h);
            ((g.next_hit.is_some() && !sent_home() || g.back_at.is_some())
                && (g.target.is_some_and(|t| is_tree(state, t)) || g.at_tree))
                || (g.swing_end.is_some() && g.at_tree)
        })
    })
}

/// The lumber workers at their tree after arriving there, on their gather
/// order, before their first hit: walking to their work spot (SPEC-0029;
/// c-SEA-4: peasant 41372 from 168.563507) or standing there already (41372 at
/// 199.608948).
pub(super) fn before_first_hit(state: &State) -> impl Iterator<Item = u32> + '_ {
    state.units.iter().copied().filter(move |&h| {
        get(state, h).is_some_and(|g| {
            g.at_tree
                && g.next_hit.is_none()
                && g.back_at.is_none()
                && g.swing_end.is_none()
                && g.target.is_some_and(|t| is_tree(state, t))
        }) && state.unit(Some(h)).is_some_and(|u| {
            u.movement
                .is_none_or(|m| matches!(m.order, super::movement::Order::Gather { .. }))
        })
    })
}

/// Sends worker `h` to its mine or tree, or with a load from elsewhere
/// first to deliver it.
fn walk_to_work(state: &mut State, h: u32) -> bool {
    let Some(mut g) = get(state, h) else {
        return false;
    };
    // A new walk: the arrival check finds the ready mark clear.
    g.ready = false;
    set(state, h, Some(g));
    let Some(target) = g.target else {
        return false;
    };
    let mine = is_mine(state, target);
    let wrong_load = match g.carry {
        Some((Resource::Gold, _)) => true,
        // One already taking its lumber back goes on to the hall (c-SEA-4:
        // peasant 41372 sent to wood at 129.095581 on its way back).
        Some((Resource::Lumber, _)) => mine || returning(state, h),
        None => false,
    };
    if wrong_load && !g.load_kept {
        return walk_back(state, h);
    }
    let Some(at) = position(state, target) else {
        return false;
    };
    // A walk to a tree from elsewhere starts from the place set again
    // from the world position (SPEC-0029; c-SEA-4: peasant 41372 at
    // 85.766075, y 0x42831D1A -> 0x42831D1C).
    if !mine && !g.at_tree {
        place_from_world(state, h);
    }
    let taken = movement::harvest_order(state, h, Order::Gather { target }, ORDER_HARVEST, at);
    if taken && !mine {
        ghoul_check_started(state, h);
    }
    taken
}

/// The timer of a computer player's ghoul on wood (SPEC-0029, "A computer player's ghoul
/// looks for enemies while it is on wood").
#[derive(Clone, Copy)]
pub(super) struct GhoulCheck {
    /// The queue time of the next check.
    at: u32,
    /// Its place among the sleeps of the AI threads, and among the ghouls' timers.
    start: (u64, u64),
}

impl GhoulCheck {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        super::wrap::back(&mut self.at, by);
    }
}

fn ghoul_check_started(state: &mut State, h: u32) {
    if !ghoul_lumber(state, h) || !of_computer(state, h) {
        return;
    }
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    ghoul_check_set(state, h, now);
}

/// Ghoul `h`'s next check comes 1.0 s after `now`, its timer the newest.
fn ghoul_check_set(state: &mut State, h: u32, now: u32) {
    let last = state
        .ghoul_checks
        .values()
        .map(|c| c.start.1)
        .max()
        .unwrap_or(0);
    let start = (state.ai_sleeps_given, last + 1);
    let at = add(now, 1.0f32.to_bits());
    state.ghoul_checks.insert(h, GhoulCheck { at, start });
}

/// Whether ghoul `h` still works on wood. An attack or a move ends it, whatever tree it
/// had (c-SEA-4: the Undead group on the camp from 170.0).
fn on_wood(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        u.alive
            && u.attack.is_none()
            && u.casting.is_none()
            && u.movement.map_or(at_tree(state, h), |m| {
                matches!(m.order, Order::Gather { target } | Order::Work { target }
                    if is_tree(state, target))
            })
    })
}

/// The earliest check whose time satisfies `due_at` and whose ghoul stops at it: the hits
/// due before it come first (c-SEA-4: troll 38423's launch, 114829 .. 114833, then ghoul
/// 42894's stop at 284.484894).
pub(super) fn first_ghoul_stop(state: &State, due_at: impl Fn(u32) -> bool) -> Option<u32> {
    state
        .ghoul_checks
        .iter()
        .filter(|&(&h, c)| due_at(c.at) && on_wood(state, h) && movement::finds_enemy(state, h))
        .map(|(_, c)| c.at)
        .min_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)))
}

/// The ghouls' checks whose time satisfies `due_at`, those before the AI thread that wakes
/// at `thread`'s time with its number when given.
pub(super) fn ghoul_checks_due(
    state: &mut State,
    thread: Option<(u32, u64)>,
    due_at: impl Fn(u32) -> bool,
) {
    let mut due: Vec<(GhoulCheck, u32)> = state
        .ghoul_checks
        .iter()
        .map(|(&h, &c)| (c, h))
        .filter(|(c, _)| {
            due_at(c.at)
                && thread.is_none_or(|(time, order)| {
                    let (at, time) = (f32::from_bits(c.at), f32::from_bits(time));
                    at < time || at == time && c.start.0 <= order
                })
        })
        .collect();
    due.sort_by(|(a, _), (b, _)| {
        f32::from_bits(a.at)
            .total_cmp(&f32::from_bits(b.at))
            .then(a.start.cmp(&b.start))
    });
    for (check, h) in due {
        if !on_wood(state, h) {
            state.ghoul_checks.remove(&h);
            continue;
        }
        if !movement::finds_enemy(state, h) {
            ghoul_check_set(state, h, check.at);
            continue;
        }
        // It stops, and its own check comes 0.01 s later.
        state.ghoul_checks.remove(&h);
        super::widgets::critters_before(state, Some(check.at));
        super::attack::after_swing_walks(state, Some(check.at));
        state.table.queue_before(check.at);
        let outer = state.timers.enter(check.at);
        movement::stopped_at(state, h, state.move_clock);
        super::table::ghoul_stopped(state, h);
        super::table::walk_dropped(state, h);
        state.drop_path(h);
        if let Some(mut g) = get(state, h) {
            g.at_tree = false;
            g.ready = false;
            g.next_hit = None;
            g.back_at = None;
            g.swing_end = None;
            g.pause_end = None;
            g.switch_at = None;
            set(state, h, Some(g));
        }
        movement::idle_check_after(state, h, check.at);
        state.timers.enter(outer);
    }
}

/// Whether worker `h` carries its load back.
pub(super) fn returning(state: &State, h: u32) -> bool {
    state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| matches!(m.order, Order::Return { .. }))
}

/// Whether worker `h` walks back to its hall with lumber.
pub(super) fn returning_lumber(state: &State, h: u32) -> bool {
    matches!(carried(state, h), Some((Resource::Lumber, _))) && returning(state, h)
}

/// Sends worker `h` with its load to the nearest building that takes it;
/// false when there is none (it then stands).
fn walk_back(state: &mut State, h: u32) -> bool {
    let Some((resource, _)) = get(state, h).and_then(|g| g.carry) else {
        return false;
    };
    let Some(u) = state.unit(Some(h)) else {
        return false;
    };
    let (owner, from) = (u.owner, [u.x, u.y]);
    // Each by the cost of a high-level search to its centre, the first
    // with a limit of 128, each next with the best so far plus 10, taken
    // when lower (SPEC-0029, "Where the resources go"; c-SEA-4: peon 41863
    // at 173.009262, the War Mill 37, then the Great Hall 28).
    // PROVISIONAL: the newest building first; the order is not read.
    let mut best: Option<(u32, f32)> = None;
    let units: Vec<u32> = state.units.iter().rev().copied().collect();
    for b in units {
        if !takes(state, b, owner, resource) {
            continue;
        }
        let Some(at) = position(state, b) else {
            continue;
        };
        let limit = best.map_or(128.0, |(_, c)| c + 10.0);
        let Some(d) = drop_off_cost(state, h, from, at, limit) else {
            continue;
        };
        if best.is_none_or(|(_, e)| d < e) {
            best = Some((b, d));
        }
    }
    let Some((building, _)) = best else {
        movement::stop(state, h);
        return false;
    };
    let at = position(state, building).unwrap_or(from);
    movement::harvest_order(
        state,
        h,
        Order::Return { building },
        ORDER_RESUME_HARVESTING,
        at,
    )
}

fn position(state: &State, h: u32) -> Option<[u32; 2]> {
    match state.objects.get(&h)? {
        Object::Unit(u) => Some([u.x, u.y]),
        Object::Destructable(d) => Some([d.x, d.y]),
        _ => None,
    }
}

/// The squared distance of two points as a plain real.
fn squared(a: [u32; 2], b: [u32; 2]) -> f32 {
    let (dx, dy) = (sub(a[0], b[0]), sub(a[1], b[1]));
    f32::from_bits(add(mul(dx, dx), mul(dy, dy)))
}

/// Whether worker `h` at `here` (relative to the world's lower left
/// corner) has reached `target`: a building by touching a red cell of its
/// texture, a tree within reach.
pub(super) fn reached(state: &State, h: u32, here: [u32; 2], target: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    // One its AI sent home for an assault reaches its drop-off by the two
    // collision sizes (`drop_off_reached`; c-SEA-4: ghoul 43414 at
    // 161.243729).
    if state.assault_return_kept.contains_key(&h) {
        return false;
    }
    // An acolyte reaches a haunted mine within its ability's range and the
    // two collision sizes of the mine's centre (c-SDA-1: 260 to 268 for
    // 200 + 50 + 16).
    // PROVISIONAL: inferred from the distances of SPEC-0029.
    if reaches_by_distance(state, h, target) {
        let Some(m) = state.unit(Some(target)) else {
            return false;
        };
        let reach = paid_reach(state, h, target);
        return squared(here, relative([m.x, m.y], min)) <= reach * reach;
    }
    match state.objects.get(&target) {
        Some(Object::Unit(b)) => {
            let Some(footprint) = b.footprint.as_deref() else {
                return false;
            };
            let class = state
                .unit(Some(h))
                .and_then(|u| state.data.units.get(&u.type_id))
                .map_or(0, |t| crate::path::size_class(t.collision));
            let at = [mul(here[0], CELL), mul(here[1], CELL)];
            footprint.touches(&crate::path::occupied_cells(at, class))
        }
        Some(Object::Destructable(d)) => {
            let Some(g) = gathering(state, h) else {
                return false;
            };
            let collision = state
                .unit(Some(h))
                .and_then(|u| state.data.units.get(&u.type_id))
                .map_or(0, |t| t.collision);
            let reach = add(g.reach, collision);
            let tree = relative([d.x, d.y], min);
            squared(here, tree) <= f32::from_bits(mul(reach, reach))
        }
        _ => false,
    }
}

/// The deliveries due at the updates of this tick, made in the updates:
/// ahead of the walks freed after them (c-RXI-1: worker 0 at 5808 before
/// worker 5's walk given up earlier).
pub(super) fn deliveries(state: &mut State) {
    let tick = state.ticks;
    // At the worker's update: when the update batch moved a tick later, so
    // does the delivery (SPEC-0018; c-SEA-1: peon 11229 at 34.739128).
    let now = state.update_now;
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.deliveries)
        .into_iter()
        .partition(|&(_, at)| now && at <= tick);
    state.deliveries = later;
    for (h, _) in due {
        // The walk back is made, then the old one freed (SPEC-0024).
        let gold = get(state, h).is_some_and(|g| matches!(g.carry, Some((Resource::Gold, _))));
        if gold {
            state.objects_change_in(tick + UPDATE);
            state.objects_change_in(tick + 2 * UPDATE);
        }
        deliver(state, h);
        super::repair::watch(state, h, state.update_time);
    }
}

/// What the workers that reached their mines, trees and drop-offs at the
/// updates of this tick do, then the trees of this tick.
pub(super) fn tick(vm: &mut Vm, state: &Rc<RefCell<State>>) {
    wait_fails_due(&mut state.borrow_mut());
    pushed_off_walks(&mut state.borrow_mut());
    starting_mine_arrivals(&mut state.borrow_mut());
    ai_mine_waits(&mut state.borrow_mut());
    wisp_lumber(&mut state.borrow_mut());
    visit_steps(&mut state.borrow_mut(), None);
    let mut reached = std::mem::take(&mut state.borrow_mut().harvest_reached);
    // A worker that reached its drop-off delivers at its next update
    // (SPEC-0029: it stands at the end of its path, and gives its load at
    // the update after; c-RXI-1, peasant 5 stood at 1843, delivered at 1849
    // and walked from 1855).
    {
        let mut s = state.borrow_mut();
        let tick = s.ticks;
        for (h, target, delivering) in std::mem::take(&mut reached) {
            if delivering {
                // One within reach and turned to it delivers now
                // (`movement`; c-SEA-4: ghoul 43414 at 101.452454).
                if s.deliver_at_once.remove(&h) {
                    deliver(&mut s, h);
                    continue;
                }
                s.deliveries.push((h, tick + UPDATE));
                // With gold its heading turns to the building's centre as it
                // stands (c-SEA-2: peasant 12272 at 4.199934, 2.3875 -> 2.5913,
                // the turn to its next walk from there). With lumber it keeps
                // its heading (c-RYP-1: peasant 5 at 4567, 3.8194).
                // PROVISIONAL: why the two differ is not read.
                let gold = get(&s, h).is_some_and(|g| matches!(g.carry, Some((Resource::Gold, _))));
                let centre = s.unit(Some(target)).map(|b| [b.x, b.y]).filter(|_| gold);
                if let Some([x, y]) = centre
                    && let Some(Object::Unit(u)) = s.objects.get_mut(&h)
                {
                    let heading = movement::angle(sub(x, u.x), sub(y, u.y));
                    if let Some(m) = u.movement.as_mut() {
                        // Only within one turn: a full turn toward it stays
                        // (c-SEA-2: peasant 10268 at 112.131584, 178.34 -> 143.96,
                        // none at its delivery).
                        if !m.turn_clamped {
                            m.heading = heading;
                        }
                    }
                }
            } else {
                reached.push((h, target, delivering));
            }
        }
    }
    for (h, target, delivering) in reached {
        let mut s = state.borrow_mut();
        if delivering {
            // The walk back is made, then the old one freed (SPEC-0024).
            let gold = get(&s, h).is_some_and(|g| matches!(g.carry, Some((Resource::Gold, _))));
            if gold {
                let tick = s.ticks;
                s.objects_change_in(tick + UPDATE);
                s.objects_change_in(tick + 2 * UPDATE);
            }
            deliver(&mut s, h);
        } else if is_mine(&s, target) {
            arrive_at_mine(&mut s, h, target, None);
        } else if pays_for(&s, h, target) && !entangled_for(&s, h, target) {
            // An acolyte produced by the AI is put on its place at the update
            // that stops it (c-SEA-1: acolyte 10269 at 18.15). A starting
            // one is put there at its next update, the mine's first worker
            // an update later (11576 stops at 0.21 and is placed at 0.27,
            // 11537 stops at 1.05 and is placed at 1.08). PROVISIONAL: read
            // from these three acolytes only; the turn to the mine may be
            // the rule behind it.
            // So is one that came within the reach of the mine, not stopped at
            // its path's end short of it (c-SEA-4: acolyte 33563 put on its
            // place at 73.582771, 8.256 cells from the centre).
            let within = s.paid_walking.remove(&h);
            let produced = within
                || s.unit(Some(h))
                    .is_some_and(|u| !u.entries.ai_paid_arrival.is_empty());
            if produced {
                arrive_paid(&mut s, h, target);
            } else {
                let first = s
                    .paying
                    .get(&target)
                    .is_none_or(|p| p.places.iter().all(Option::is_none));
                let due = s.ticks + if first { 2 * UPDATE } else { UPDATE };
                s.paid_placements.push((h, target, due));
            }
        } else if pays_for(&s, h, target) {
            // A wisp goes in at its next update (c-SEA-1: wisp 11893 stops
            // at 0.84 and goes in at 0.87).
            let due = s.ticks + UPDATE;
            s.paid_placements.push((h, target, due));
        } else if wisp_tree(&s, h, target) {
            sit_on_tree(&mut s, h, target);
        } else if is_tree(&s, target) {
            arrive_at_tree(&mut s, h, target);
        } else if is_felled(&s, target) {
            arrive_at_felled(&mut s, h);
        } else {
            drop(s);
        }
    }
    forget_others(&mut state.borrow_mut());
    start_waiting(&mut state.borrow_mut());
    enter_mines(state);
    // (The workers coming out are timers of the queue: `mines_left_before`.)
    {
        let mut s = state.borrow_mut();
        for w in std::mem::take(&mut s.harvest_waiters) {
            super::table::harvest_waits(&mut s, w);
            super::table::harvest_arrived(&mut s, w);
            super::table::walk_rests_at_wait(&mut s, w);
        }
    }
    // The rest of the work on trees; the hits are timers of the queue, in
    // order with the script's (`trees_hit_before`).
    trees_hit_before(vm, state, Some(0), false);
}

/// Worker `h` reaches tree `target`: the check of its place (SPEC-0029,
/// "Arriving at the tree").
pub(super) fn arrive_at_tree(s: &mut State, h: u32, target: u32) {
    let tick = s.ticks;
    super::table::tree_arrival_ended(s, h);
    // The check of the place: the range test or the touch test
    // (SPEC-0029, "Arriving at the tree").
    let passes = within_reach(s, h, target) || touches_tree(s, h, target);
    if let Some(mut g) = get(s, h)
        && g.next_hit.is_none()
    {
        if passes && g.ready {
            // Its work starts from the place set again from the world
            // position (SPEC-0029; c-SEA-4: peasant 41372 at 92.722252).
            place_from_world(s, h);
            // The swing starts; the first hit at its swing point
            // (c-RYP-1: peasant 0 at 1003 -> 1089, peasant 5 at
            // 1351 -> 1437).
            // After a tree that was gone, not before the end of the
            // pause (c-RYP-1: peasant 0, start 10125, swing 10129).
            let (point, _) = swing(s, h);
            let start = match g.pause_end.take() {
                Some(p) if f32::from_bits(p) > f32::from_bits(s.update_time) => p,
                _ => s.update_time,
            };
            g.next_hit = Some(add(start, point));
            g.started = chop_start(s);
            set(s, h, Some(g));
        } else if passes || g.retries > 0 {
            // The walk to the same tree again, with the search set
            // of a worker at its tree (c-RYP-1: peasant 0 at 997,
            // peasant 5 at 1309).
            if passes {
                g.retries = 2;
            } else {
                g.retries -= 1;
            }
            g.at_tree = true;
            set(s, h, Some(g));
            walk_to_work(s, h);
            if passes {
                super::table::tree_arrived(s, h);
                // It pushes the units on its place aside, as a worker
                // starting to wait at a mine (SPEC-0029; c-SEA-4: peasant
                // 43271 moved to (8368, -10224) by 41372 at 168.533569).
                push_aside(s, h);
            }
            if let Some(mut g) = get(s, h) {
                g.ready = true;
                // A ghoul's swing starts at its arrival (c-SEA-4: ghoul
                // 42830's first hit at q 5.249989, 0.42 after it).
                // Within its range only, not by the touch alone (c-SEA-4: ghoul
                // 43329 touching its tree at 101.842239, 4.68 cells off, no hit
                // on its walk round the mine).
                if within_reach(s, h, target) && ghoul_lumber(s, h) {
                    // Not before 1.35 after its last hit (c-SEA-4: ghoul 42830's
                    // first hit on 20948 at q 46.228924, the felling one + 1.35).
                    // Its ready step is this update: the swing starts at the
                    // next, its hit 0.39 later (c-SEA-4: ghoul 42830 at
                    // 4.829888, its first hit q 5.249989).
                    let first = add(s.update_time, 0.42f32.to_bits());
                    let period = lumber_numbers(s, h).map_or(0, |n| n.duration);
                    g.next_hit = Some(match g.last_hit.map(|l| add(l, period)) {
                        Some(after) if f32::from_bits(after) > f32::from_bits(first) => after,
                        _ => first,
                    });
                    g.started = chop_start(s);
                    // On ground another unit holds it is placed again as its
                    // work starts, at its next update (c-SEA-4: ghoul 43329
                    // off an acolyte's cell, from (9322.62, 4214.29) to
                    // (9360, 4208) at 149.273666, an update after its
                    // arrival).
                    // PROVISIONAL: read on this one.
                    g.place_due = Some(tick + UPDATE);
                }
                set(s, h, Some(g));
            }
        } else {
            // The tree is dropped; another one 0.5 s later
            // (c-RYP-1: peasant 4 at 1243).
            g.switch_at = Some(tick + SWITCH_CHECK);
            set(s, h, Some(g));
            super::table::tree_dropped(s, h);
            // A computer's worker takes it at once, its wait dropped (c-SEA-4:
            // peasant 43733 at 117.173813, from tree 9643 to tree 9755).
            // A ghoul its AI's latest pass has not on wood stands with no order
            // (c-SEA-4: 43329 at 289.066284, taken for the assault at 289.429413).
            // PROVISIONAL: a peon goes to the gold mine then, not built here.
            if of_computer(s, h) && ghoul_lumber(s, h) && !super::ai_on_wood(s, h) {
                super::table::tree_given_up(s, h);
                g.switch_at = None;
                g.target = None;
                g.home = None;
                set(s, h, Some(g));
                movement::stop(s, h);
                if let Some(Object::Unit(u)) = s.objects.get_mut(&h) {
                    u.shown_order = None;
                }
            } else if of_computer(s, h) {
                take_listed_tree(s, h);
                super::table::tree_switched_at_once(s, h);
            }
        }
    }
}

/// Whether worker `h` is a computer player's.
fn of_computer(s: &State, h: u32) -> bool {
    s.unit(Some(h))
        .and_then(|u| s.setup.slots.get(u.owner as usize))
        .is_some_and(|slot| slot.controller == super::players::CONTROL_COMPUTER)
}

/// Worker `h` of a computer takes the next tree of its AI's wood list by the
/// cursor, with no search (c-SEA-4: the Human list's slot 0, tree 9755, after
/// slot 7).
fn take_listed_tree(s: &mut State, h: u32) {
    let Some(tree) = super::ai_wood_tree_picked(s, h, false) else {
        return;
    };
    // It is the tree it remembers from here (c-SEA-4: peon 42019 back at it
    // after its delivery of 183.14).
    if let Some(mut g) = get(s, h) {
        g.origin = None;
        g.home = None;
        set(s, h, Some(g));
    }
    // One felled stays the tree it remembers; the search is round it, the paths
    // from its point (c-SEA-4: 43689 from 9692 to 9629).
    if is_felled(s, tree) {
        if let Some(mut g) = get(s, h) {
            g.target = Some(tree);
            g.home = Some(tree);
            g.origin = Some(tree);
            set(s, h, Some(g));
        }
        take_another_tree(s, h, true);
        return;
    }
    take_tree(s, h, tree);
}

/// Worker `h` reaches the place of a tree felled while it walked there
/// (SPEC-0029, "A tree felled while a worker walks to it"; c-SEA-4: peasant
/// 33135 at 210.047241): a computer's without lumber takes the next tree of its
/// AI's list; any other searches for one round itself, its order as at a
/// delivery (33135 with 4 lumber at 217.611511, from 9692 to 9629).
/// PROVISIONAL: a player's worker was not seen; one that finds none is not read.
fn arrive_at_felled(s: &mut State, h: u32) {
    let laden = matches!(carried(s, h), Some((Resource::Lumber, n)) if n > 0);
    super::table::tree_arrival_ended(s, h);
    super::table::felled_arrived(s, h);
    if of_computer(s, h) && !laden {
        take_listed_tree(s, h);
        super::table::tree_switched_at_once(s, h);
        return;
    }
    // The tree it remembers stays.
    if let Some(mut g) = get(s, h) {
        g.home = g.home.or(g.target);
        g.origin = g.origin.or(g.target);
        set(s, h, Some(g));
    }
    take_another_tree(s, h, false);
    super::table::lumber_delivered(s, h);
}

/// Worker `h` its AI sent home for an assault, within reach of its
/// building at its own update, delivers there among the updates of the
/// tick (c-SEA-4: ghoul 42830's task 75159 at 160.580109 before Human
/// peasant 41459's walk, updated after it).
pub(super) fn assault_delivered_at_update(state: &mut State, h: u32) {
    if !state.assault_return_kept.contains_key(&h) || !state.deliver_at_once.contains(&h) {
        return;
    }
    let Some(i) = state
        .harvest_reached
        .iter()
        .position(|&(w, _, delivering)| w == h && delivering)
    else {
        return;
    };
    state.harvest_reached.remove(i);
    state.deliver_at_once.remove(&h);
    deliver(state, h);
}

/// Worker `h` that reached its tree at its own update has its arrival
/// there, among the updates of the tick (c-SEA-4: ghoul 42830's arrival
/// records at 4.829888 before Human peasant 43481's wait at its mine,
/// updated after it).
pub(super) fn tree_reached_at_update(state: &mut State, h: u32) {
    let Some(i) = state
        .harvest_reached
        .iter()
        .position(|&(w, target, delivering)| {
            w == h
                && !delivering
                && (is_tree(state, target) || is_felled(state, target))
                && !is_mine(state, target)
                && !pays_for(state, h, target)
        })
    else {
        return;
    };
    let (_, target, _) = state.harvest_reached.remove(i);
    // A wisp goes into its tree there too (c-SEA-4: wisp 43103 at
    // 1.049999, before the walks of the units updated after it).
    if wisp_tree(state, h, target) {
        sit_on_tree(state, h, target);
    } else if is_felled(state, target) {
        arrive_at_felled(state, h);
    } else {
        arrive_at_tree(state, h, target);
    }
}

/// Initial melee-AI workers whose observed local path has reached an
/// occupied ordinary mine enter its regular waiting transition now. This
/// keeps the queue, worker and table lifecycles in the same machinery as an
/// ordinary path arrival (c-SEA-1 at 1.470 s, hub #15).
fn ai_mine_waits(state: &mut State) {
    let tick = state.ticks;
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.ai_mine_waits)
        .into_iter()
        .partition(|(at, _, _)| *at <= tick);
    state.ai_mine_waits = later;
    for (_, worker, mine) in due {
        for entry in state.mines.values_mut() {
            entry.waiting.retain(|&h| h != worker);
            entry.starting.retain(|&(h, _)| h != worker);
        }
        let entry = state.mines.entry(mine).or_default();
        entry.waiting.push(worker);
        state.ai_mine_waiting.insert(worker);
        // A worker in the ordinary waiting queue stands with its harvest
        // order still shown. The retained table records keep their own
        // lifetimes after its local path is no longer active.
        state.paths.remove(&worker);
        if let Some(Object::Unit(unit)) = state.objects.get_mut(&worker) {
            unit.movement = None;
        }
        super::table::harvest_waits(state, worker);
        super::table::harvest_arrived(state, worker);
        // This occupied-mine wait starts the same pace interval as an
        // ordinary queue arrival. The first eventual entry can therefore
        // accelerate the next return trip (c-SEA-1, turns 20 and 97,
        // hub #15).
        pace(state, worker);
    }
}

/// A worker that starts an accepted building plan leaves every harvesting
/// queue and pending arrival. Its already retained table records keep their
/// own lifetimes (c-SEA-1, Night Elf Altar at turn 17).
pub(super) fn builder_started(state: &mut State, worker: u32) {
    state.ai_mine_waiting.remove(&worker);
    for mine in state.mines.values_mut() {
        mine.waiting.retain(|&h| h != worker);
        mine.starting.retain(|&(h, _)| h != worker);
        if mine.inside.is_some_and(|(h, _, _)| h == worker) {
            mine.inside = None;
        }
    }
    for mine in state.paying.values_mut() {
        mine.working.retain(|&h| h != worker);
        mine.joining.retain(|&(h, _)| h != worker);
        for place in &mut mine.places {
            if *place == Some(worker) {
                *place = None;
            }
        }
    }
    state.harvest_reached.retain(|&(h, _, _)| h != worker);
    state.harvest_waiters.retain(|&h| h != worker);
    state.deliveries.retain(|&(h, _)| h != worker);
    state.mine_arrivals.remove(&worker);
}

/// Workers whose order is no longer one of gathering keep their load and
/// leave the queues of the mines.
fn forget_others(state: &mut State) {
    let units = state.units.clone();
    for h in units {
        let Some(mut g) = get(state, h) else {
            continue;
        };
        let gathering = state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .is_some_and(|m| m.gathering())
            || paid_working(state, h);
        if gathering || g.target.is_none() {
            continue;
        }
        g.target = None;
        g.next_hit = None;
        g.back_at = None;
        // PROVISIONAL: what ends the gathering cycle was not tested
        // (SPEC-0029); here any other order does.
        g.cycling = false;
        g.at_tree = false;
        set(state, h, Some(g));
        state.ai_mine_waiting.remove(&h);
        for mine in state.mines.values_mut() {
            mine.waiting.retain(|&w| w != h);
        }
    }
}

/// The queue time of the first building step due in this tick.
pub(super) fn first_building_step(state: &State) -> Option<u32> {
    let now = add(state.move_clock, crate::timers::TICK);
    state
        .building_steps
        .iter()
        .map(|&(at, _)| at)
        .filter(|&at| f32::from_bits(at) <= f32::from_bits(now))
        .min_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)))
}

/// The first alarm checks of the buildings due in this tick before queue
/// time `before` (all without it), in order of their times: each comes at
/// the building's making plus the delay it drew from game generator 21
/// (SPEC-0026, "First alarm check"). The check of a computer player's
/// building takes one object, kept until the game is torn down; the user's
/// and the neutral players' buildings take none.
pub(super) fn building_steps_before(state: &mut State, before: Option<u32>) {
    super::burrow::stand_downs_before(state, before);
    if before.is_none() {
        super::burrow::alarms_due(state);
        super::burrow::fires_due(state);
    }
    super::burrow::battles_before(state, before);
    let now = add(state.move_clock, crate::timers::TICK);
    let due = |at: u32| {
        f32::from_bits(at) <= f32::from_bits(now)
            && before.is_none_or(|b| f32::from_bits(at) < f32::from_bits(b))
    };
    let mut steps: Vec<(u32, u32)> = state
        .building_steps
        .iter()
        .copied()
        .filter(|&(at, _)| due(at))
        .collect();
    if steps.is_empty() {
        return;
    }
    state.building_steps.retain(|&(at, _)| !due(at));
    steps.sort_by(|a, b| f32::from_bits(a.0).total_cmp(&f32::from_bits(b.0)));
    for (_, h) in steps {
        let Some(u) = state.unit(Some(h)).filter(|u| u.alive) else {
            continue;
        };
        let computer = state
            .setup
            .slots
            .get(u.owner as usize)
            .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER);
        if computer {
            let tick = state.table.now;
            let part = state.table.take(tick, "building: first alarm check");
            super::table::alarm_checked(state, h, part);
            super::burrow::alarm_started(state, h);
        }
    }
}

/// A worker at its mine: with a load it first takes it back; else it
/// enters if the mine is free, or waits.
fn arrive_at_mine(state: &mut State, h: u32, mine: u32, reached_at: Option<u32>) {
    // One that kept its load goes in with it (c-SEA-2: peon 11051 at 5.34).
    if get(state, h).is_some_and(|g| g.carry.is_some() && !g.load_kept) {
        walk_back(state, h);
        return;
    }
    if let Some(mut g) = get(state, h).filter(|g| g.standby_walk) {
        g.standby_walk = false;
        set(state, h, Some(g));
    }
    let tick = state.ticks;
    if let Some(mut g) = get(state, h)
        && g.starting_mine_at.is_some_and(|at| tick < at)
    {
        g.starting_mine_reached = Some(state.timers.time());
        // It starts at its next update, as any worker (c-SEA-2: peasants
        // 12132 and 12272 at 0.45 and 0.48, the Orc peons at 0.57).
        g.starting_mine_at = g.starting_mine_at.map(|at| at.min(tick + 1));
        set(state, h, Some(g));
        return;
    }
    // Pushed aside in this tick out of the mine's reach, it stands by
    // (`standby`); one put where it still reaches the mine waits there
    // (c-SEA-2: peon 1939 put at (9136, 9264) at 166.762253, waiting from
    // 166.822128). PROVISIONAL: the reach as what decides is a guess.
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let here = state.unit(Some(h)).map(|u| relative([u.x, u.y], min));
    let still = here.is_some_and(|p| reached(state, h, p, mine));
    if state.pushed.get(&h) == Some(&tick) && !still {
        state.mine_standby.push((h, 0, tick + UPDATE, 0, 0));
        return;
    }
    // That one first turns to the mine, 0.6 an update, to within 0.2
    // (1939: 0.69 off, one turn).
    let turns = if state.pushed.get(&h) == Some(&tick) {
        let centre = state.unit(Some(mine)).map(|b| [b.x, b.y]);
        state
            .unit(Some(h))
            .and_then(|u| Some((u, u.movement?, centre?)))
            .map_or(0, |(u, m, [x, y])| {
                let to = movement::angle(sub(x, u.x), sub(y, u.y));
                let off = f32::from_bits(super::facing::angle_difference(to, m.heading)).abs();
                if off > 0.2 {
                    ((off - 0.2) / 0.6).ceil() as u64
                } else {
                    0
                }
            })
    } else {
        0
    };
    // It ends turned to the mine, its facing following while it waits
    // (1939: heading 5.9614 at its wait, its facing 5.9614 when it came out
    // at 174.436295).
    if turns > 0
        && let Some([x, y]) = state.unit(Some(mine)).map(|b| [b.x, b.y])
        && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
    {
        let to = movement::angle(sub(x, u.x), sub(y, u.y));
        u.facing = to;
        if let Some(m) = u.movement.as_mut() {
            m.heading = to;
        }
    }
    // Its update cycle, from the update at or after its arrival.
    let phase = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map_or(tick, |m| m.next_update);
    state.mine_arrivals.insert(h, phase);
    let free = state
        .mines
        .get(&mine)
        .is_none_or(|entry| entry.inside.is_none());
    // One that waits has its pace at its wait start (SPEC-0029). One that
    // finds the mine free has it now, undone if its wait start fails
    // (`wait_failed`; c-SEA-4: peasant 43481, its pace at 41.785 alone, not
    // at its arrival of 40.976).
    if free {
        if let Some(mut g) = get(state, h) {
            g.pace_before = Some((g.bonus, g.last_trip, g.last_bonus, g.pace_timer));
            set(state, h, Some(g));
        }
        pace_at(state, h, reached_at.unwrap_or_else(|| state.timers.time()));
    } else if let Some(mut g) = get(state, h) {
        g.pace_at_wait = Some(reached_at.unwrap_or_else(|| state.timers.time()));
        set(state, h, Some(g));
    }
    let entry = state.mines.entry(mine).or_default();
    // At its next update it takes the mine if it is free then, else it
    // starts to wait, in the update order of that tick (`at_update`;
    // SPEC-0029; c-RXI-1: 997 and 975 stopped at 865, 997 in at 871, hub
    // #15).
    if !entry.waiting.contains(&h) {
        entry.waiting.push(h);
        entry.starting.push((
            h,
            if phase > tick { phase } else { tick + UPDATE } + turns * UPDATE,
        ));
        if !free {
            state.objects_change_in(tick + UPDATE);
        }
        state.objects_change_in(tick + 2 * UPDATE);
    }
}

/// Starting computer workers whose automatic walks finished early join their
/// mine at the common observed startup boundary, in unit order (c-SEA-1: the
/// first two Orc peons at 0.570000; hub #15).
fn starting_mine_arrivals(state: &mut State) {
    let tick = state.ticks;
    let due: Vec<(u32, u32, Option<u32>)> = state
        .units
        .iter()
        .copied()
        .filter_map(|h| {
            let g = get(state, h)?;
            let mine = g.target?;
            let reached_at = g.starting_mine_reached.or_else(|| {
                starting_mine_near(state, h, mine).then(|| {
                    // The shared starting placement is observed 0.055 s
                    // after a worker already stopped at an occupied mine
                    // (c-SEA-1, peon 11089's first cycle, hub #15).
                    sub(state.timers.time(), 0.055f32.to_bits())
                })
            });
            (g.starting_mine_at.is_some_and(|at| at <= tick) && reached_at.is_some())
                .then_some((h, mine, reached_at))
        })
        .collect();
    let expired: Vec<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&h| get(state, h).is_some_and(|g| g.starting_mine_at.is_some_and(|at| at <= tick)))
        .collect();
    if !due.is_empty() {
        state.table.starting_harvest_left += due.len();
        for (order, &(h, _, _)) in due.iter().enumerate() {
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.entries.starting_arrival_order = Some(order);
            }
        }
    }
    for h in expired {
        let arrives_now = due.iter().any(|&(worker, _, _)| worker == h);
        let reached_at = due
            .iter()
            .find_map(|&(worker, _, reached)| (worker == h).then_some(reached))
            .flatten();
        if let Some(mut g) = get(state, h) {
            g.starting_computer_mine = false;
            g.starting_mine_at = None;
            g.starting_mine_reached = reached_at;
            set(state, h, Some(g));
        }
        // Only the second member of the common arrival group keeps its
        // automatic-start records for its later order resumption. Workers
        // outside that group use the ordinary delivery lifecycle once they
        // eventually reach the mine (c-SEA-1, turns 42 and 53, hub #15).
        if !arrives_now && let Some(Object::Unit(worker)) = state.objects.get_mut(&h) {
            worker.entries.computer_harvest = false;
        }
    }
    for (h, mine, reached_at) in due {
        arrive_at_mine(state, h, mine, reached_at);
    }
}

/// Whether a starting worker is in the mine's near zone at the shared
/// placement update. This avoids making the result depend on which of two
/// adjacent workers the local path finder reports first.
fn starting_mine_near(state: &State, h: u32, mine: u32) -> bool {
    let (Some(worker), Some(mine)) = (state.unit(Some(h)), state.unit(Some(mine))) else {
        return false;
    };
    let dx = f32::from_bits(worker.x) - f32::from_bits(mine.x);
    let dy = f32::from_bits(worker.y) - f32::from_bits(mine.y);
    dx * dx + dy * dy <= 256.0 * 256.0
}

/// The time a worker's round trip of the gold cycle aims at outside the
/// mine is `PACE_AIM - IN_MINE` (SPEC-0029, "Pace").
const PACE_AIM: f32 = 5.0;
/// The timer of the pace, in seconds.
const PACE_TIMER: f32 = 10.0;

/// Worker `h` goes into a gold mine: its speed is set so that its trips
/// take their aim (SPEC-0029, "Pace"; c-RXI-1, worker 5: 1.2 from its
/// second entry). From the time since its last entry, if under 10 s, the
/// trip outside `t` (less the time in the mine), weighted by the speed
/// during it, with the trip before: `q = sum / (n (K - M))`, clamped to
/// 0.5..1.2; else no bonus.
fn pace(state: &mut State, h: u32) {
    let now = state.timers.time();
    pace_at(state, h, now);
}

/// Apply the gold-trip pace at the queue time at which the worker reached
/// its mine. It formally enters or joins the waiting queue at a later update,
/// but the interval begins at this public arrival (c-SEA-1, peon 11089's
/// first four cycles, hub #15).
fn pace_at(state: &mut State, h: u32, now: u32) {
    let Some(mut g) = get(state, h) else {
        return;
    };
    let f = |v: f32| v.to_bits();
    let r = f32::from_bits(sub(g.pace_timer, now)).max(0.0);
    let inside = f(IN_MINE as f32 / 200.0);
    let p = sub(f(PACE_TIMER), f(r));
    let t = sub(p, inside);
    let old = g.bonus;
    if r > 0.0 && f32::from_bits(t) > 0.0 {
        let one = f(1.0);
        let mut sum = mul(t, add(old, one));
        let mut n = one;
        if g.last_trip != 0 {
            sum = add(sum, mul(g.last_trip, add(g.last_bonus, one)));
            n = add(n, one);
        }
        let q = div(sum, mul(n, sub(f(PACE_AIM), inside)));
        let q = f32::from_bits(q).clamp(0.5, 1.2);
        g.last_trip = t;
        g.last_bonus = old;
        g.bonus = sub(f(q), one);
    } else {
        g.last_trip = 0;
        g.last_bonus = 0;
        g.bonus = 0;
    }
    g.pace_timer = add(now, f(PACE_TIMER));
    set(state, h, Some(g));
}

/// The factor of worker `h`'s speed from the pace of its gold cycle.
pub(super) fn pace_factor(state: &State, h: u32) -> Option<u32> {
    get(state, h)
        .filter(|g| g.bonus != 0)
        .map(|g| add(1.0f32.to_bits(), g.bonus))
}

/// Whether the collision circles of units `a` and `b` overlap.
fn overlaps(state: &State, a: u32, b: u32) -> bool {
    let (Some(u), Some(v)) = (state.unit(Some(a)), state.unit(Some(b))) else {
        return false;
    };
    let size = |t: i32| {
        state
            .data
            .units
            .get(&t)
            .map_or(0.0, |d| f32::from_bits(d.collision))
    };
    let reach = size(u.type_id) + size(v.type_id);
    // Each at the position of its last move (c-SEA-2: peon 1939 at
    // 166.283249 not pushed, 34 from the waiter from its move to
    // (9087.55, 9129.62), 30 from where it would be now).
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let at = |u: &super::Unit| {
        u.movement
            .map_or([u.x, u.y], |m| super::movement::absolute(m.origin, min))
    };
    squared(at(u), at(v)) < reach * reach
}

/// A worker that starts to wait at a busy mine holds its cells for every
/// unit: the units on them are put at the nearest free place by the
/// search of a worker coming out of a mine (SPEC-0029).
fn push_aside(state: &mut State, h: u32) {
    let on: Vec<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&o| o != h)
        .filter(|&o| {
            state.unit(Some(o)).is_some_and(|u| {
                u.alive
                    && !u.hidden
                    && !state.data.units.get(&u.type_id).is_some_and(|t| t.building)
            })
        })
        // Those whose collision circles overlap its own (centre distance
        // under the two sizes; c-RXI-1: 21.9 found, c-SDE-1: 35.9 not, both
        // 32; hub #15).
        // PROVISIONAL: the test read by its result in two cases; the unit
        // state the game tests after it is taken as always set.
        .filter(|&o| overlaps(state, h, o))
        .collect();
    push_these(state, h, on);
}

/// Units `on` are moved aside for worker `h` starting to wait (`push_aside`).
fn push_these(state: &mut State, h: u32, on: Vec<u32>) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    // It walks on from there at its velocity: its next update does not
    // count the time before the push (c-SEA-1: peon 11229 put at (9200,
    // 9040) at 65.996941, at 9044.67 north of it one update later).
    let clock = state.move_clock;
    let tick = state.ticks;
    // One pushed after its update, in the tick of its arrival at its mine,
    // stands by instead
    // (`arrive_at_mine`, `standby`; c-SEA-1: peon 11229 at 116.724060; peon
    // 10461, pushed before its update at 90.263603, arrives).
    for &o in &on {
        if state.updated.contains(&o) {
            state.pushed.insert(o, tick);
        }
    }
    // One due to start its wait in this tick and pushed before its update
    // starts it at its next update (c-SEA-2: peasant 10632 put at the queue
    // place at 99.953278 by 12342's wait, waiting from 99.983261).
    // PROVISIONAL: read on this one.
    // Its heading turns to the mine at once there, its facing following
    // (c-SEA-2: 10632's 254.74, to the mine's centre from (9264, -9936)).
    let mut delayed = Vec::new();
    for &o in &on {
        if !state.updated.contains(&o) {
            for (&mine, m) in state.mines.iter_mut() {
                for s in &mut m.starting {
                    if *s == (o, tick) {
                        s.1 = tick + UPDATE;
                        delayed.push((o, mine));
                    }
                }
            }
        }
    }
    let mut moved = on.clone();
    for o in on {
        if let Some(at) = exit_place(state, o, true, false)
            && let Some(Object::Unit(u)) = state.objects.get_mut(&o)
        {
            [u.x, u.y] = at;
            if let Some(m) = u.movement.as_mut() {
                m.put(relative(at, min), clock);
            }
        }
    }
    // One put on another pushes that one aside in turn (c-SEA-2: peon 12181
    // put at the queue place (9232, 9008) at 123.745201, peon 11329 then
    // put at (9296, 8976)).
    // PROVISIONAL: read on this one; one step of the chain.
    let mut next = Vec::new();
    for p in moved.clone() {
        for &o in &state.units {
            if o == h || moved.contains(&o) || next.contains(&o) {
                continue;
            }
            let free = state.unit(Some(o)).is_some_and(|u| {
                u.alive
                    && !u.hidden
                    && !state.data.units.get(&u.type_id).is_some_and(|t| t.building)
            });
            if free && overlaps(state, p, o) {
                next.push(o);
            }
        }
    }
    // (The worker going in that made the first push is hidden for these:
    // c-SEA-4, 42348 put by 42416 at 49.046261 with 42486 in the mine.)
    state.chain_push = true;
    for o in next {
        moved.push(o);
        if let Some(at) = exit_place(state, o, true, false)
            && let Some(Object::Unit(u)) = state.objects.get_mut(&o)
        {
            [u.x, u.y] = at;
            if let Some(m) = u.movement.as_mut() {
                m.put(relative(at, min), clock);
            }
        }
    }
    state.chain_push = false;
    // One that cannot reach the mine from there does not wait: its walk goes
    // with three records of a search (the third freed now, the second at its
    // next walk, the first kept), and it searches again 0.5 s later (c-SEA-2:
    // peon 11119 put at (9232, 9008) at 115.434769, 31447 .. 31449; its next
    // walk at 115.934494). PROVISIONAL: read on this one.
    let mut waiting = Vec::new();
    for (o, mine) in delayed {
        let here = state.unit(Some(o)).map(|u| relative([u.x, u.y], min));
        if here.is_some_and(|p| reached(state, o, p, mine)) {
            waiting.push((o, mine));
            continue;
        }
        // Its wait start, which fails, comes when its turn to the mine from
        // its new place is done: at once within 0.2, else 0.6 an update
        // (SPEC-0029, "A moved worker's wait start is retried"; c-SEA-4:
        // peasant 43481, 0.43 off at 41.005680, failing at 41.035664).
        // PROVISIONAL: the turn's tolerance and rate those of 1939 below.
        let off = state
            .unit(Some(o))
            .zip(state.unit(Some(mine)))
            .map_or(0.0, |(u, b)| {
                let to = movement::angle(sub(b.x, u.x), sub(b.y, u.y));
                let heading = u.movement.map_or(u.facing, |m| m.heading);
                f32::from_bits(super::facing::angle_difference(to, heading)).abs()
            });
        if off > 0.2 {
            let updates = ((off - 0.2) / 0.6).ceil() as u64;
            for m in state.mines.values_mut() {
                for s in &mut m.starting {
                    if s.0 == o {
                        s.1 = u64::MAX;
                    }
                }
            }
            // At its own updates (c-SEA-4: 43481's of 41.035664).
            let next = state
                .unit(Some(o))
                .and_then(|u| u.movement)
                .map_or(tick + UPDATE, |m| {
                    if m.next_update > tick {
                        m.next_update
                    } else {
                        m.next_update + UPDATE
                    }
                });
            state
                .wait_fails
                .push((o, mine, next + (updates - 1) * UPDATE));
            continue;
        }
        wait_failed(state, o, mine, false);
    }
    for (o, mine) in waiting {
        let centre = state.unit(Some(mine)).map(|b| [b.x, b.y]);
        if let Some([x, y]) = centre
            && let Some(Object::Unit(u)) = state.objects.get_mut(&o)
        {
            let a = movement::angle(sub(x, u.x), sub(y, u.y));
            u.facing = a;
            if let Some(m) = u.movement.as_mut() {
                m.heading = a;
            }
        }
    }
}

/// Worker `h`, moved off its place at mine `mine`, fails its wait start
/// there: it leaves the mine's queue and walks again 0.5 s later, with
/// the 3 records of the retry (`pushed_off_walks`; SPEC-0029, "A moved
/// worker's wait start is retried").
fn wait_failed(state: &mut State, o: u32, mine: u32, own_update: bool) {
    let tick = state.ticks;
    // At its own update it has turned to the mine (c-SEA-4: 43481, heading
    // 0.598 at its failed start of 41.035664).
    let centre = state
        .unit(Some(mine))
        .map(|b| [b.x, b.y])
        .filter(|_| own_update);
    if let Some([x, y]) = centre
        && let Some(Object::Unit(u)) = state.objects.get_mut(&o)
    {
        let a = movement::angle(sub(x, u.x), sub(y, u.y));
        u.facing = a;
        if let Some(m) = u.movement.as_mut() {
            m.heading = a;
        }
    }
    if let Some(mut g) = get(state, o) {
        g.pace_at_wait = None;
        if let Some((bonus, last_trip, last_bonus, timer)) = g.pace_before.take() {
            (g.bonus, g.last_trip, g.last_bonus, g.pace_timer) =
                (bonus, last_trip, last_bonus, timer);
        }
        set(state, o, Some(g));
    }
    for m in state.mines.values_mut() {
        m.starting.retain(|&(w, _)| w != o);
        m.waiting.retain(|&w| w != o);
    }
    state.paths.remove(&o);
    super::table::walk_dropped(state, o);
    // Its arrival records go as at a wait start (c-SEA-2: 11119's 31065,
    // 31064 after its pusher's 31175, 31174 at 115.434769).
    super::table::harvest_arrived(state, o);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&o)
        && let Some(m) = u.movement.as_mut()
    {
        m.velocity = [0, 0];
        // Its search at its first update after the retry (c-SEA-4: 43481's
        // retry at 41.535389, its search at 41.545383).
        m.next_update = if own_update { tick + 102 } else { tick + 100 };
        m.order = movement::Order::Gather { target: mine };
        m.arrived = false;
    }
    if !state.moving.contains(&o) {
        state.moving.push(o);
    }
    state.pushed_off.retain(|_, &mut until| until > tick);
    state.pushed_off.insert(o, tick + 100);
}

/// The moved workers whose turn to their mine ends in this tick fail
/// their wait starts (`push_these`).
fn wait_fails_due(state: &mut State) {
    let tick = state.ticks;
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.wait_fails)
        .into_iter()
        .partition(|&(_, _, at)| at <= tick);
    state.wait_fails = later;
    for (o, mine, _) in due {
        wait_failed(state, o, mine, true);
    }
}

pub(super) fn hide(state: &mut State, h: u32, hidden: bool) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.hidden = hidden;
    }
}

/// The workers whose time in their mine is over come out with gold; the
/// next waiting one goes in in the same tick. A mine without gold left
/// dies.
fn enter_mines(state: &Rc<RefCell<State>>) {
    // Those whose time to go in has come are hidden.
    {
        let mut s = state.borrow_mut();
        let tick = s.ticks;
        let entering: Vec<u32> = s
            .mines
            .values()
            .filter_map(|m| {
                m.inside
                    .filter(|&(_, t, leave)| t == tick && leave == 0)
                    .map(|(w, _, _)| w)
            })
            .collect();
        // It goes in at its update: the queue time of that update.
        let leave = add(s.update_time, IN_MINE_TIME);
        for w in entering {
            for m in s.mines.values_mut() {
                if let Some((x, _, l)) = m.inside.as_mut()
                    && *x == w
                {
                    *l = leave;
                }
            }
            // Its cells stay where it entered: the units on them are
            // pushed aside as by a worker that starts to wait (c-RXI-1
            // tick 3505).
            // Its objects of going in, then its walk ends (SPEC-0024;
            // c-RXI-1: worker 5 at 871).
            super::table::harvest_entered(&mut s, w);
            super::table::harvest_arrived(&mut s, w);
            super::table::walk_dropped_at_update(&mut s, w);
            push_aside(&mut s, w);
            hide(&mut s, w, true);
        }
    }
}

/// The workers whose time in their mine ends in this tick before queue time
/// `before` (all without it) come out when a worker waits there: timers of
/// the queue, in order with the script's (c-SDE-1: the peon out at 5.379993
/// after the timer of the tick, hub #15). With none waiting the worker stays
/// is shown at once and put out at its own next update (`exits_at_updates`;
/// hub #15, c-SDE-1: unit 4 at 41.389183 and 41.398857).
pub(super) fn mines_left_before(vm: &mut Vm, state: &Rc<RefCell<State>>, before: Option<u32>) {
    let due: Vec<(u32, u32, u32)> = {
        let s = state.borrow();
        // The end of this tick on the queue, Q(k + 1).
        let now = add(s.move_clock, crate::timers::TICK);
        s.mines
            .iter()
            .filter_map(|(&mine, m)| {
                m.inside
                    .filter(|&(_, _, leave)| {
                        leave != 0
                            && f32::from_bits(leave) <= f32::from_bits(now)
                            && before.is_none_or(|b| f32::from_bits(leave) < f32::from_bits(b))
                    })
                    .map(|(w, _, leave)| (mine, w, leave))
            })
            .collect()
    };
    for (mine, worker, left_at) in due {
        // The critters' moves due before it come first (c-SEA-2: nsea 9485's
        // wander at queue 173.187119 before peasant 10566's exit at
        // 173.188126).
        super::widgets::critters_before(&mut state.borrow_mut(), Some(left_at));
        // So do the hits (c-SEA-4: troll 40672's missile at queue 176.243530
        // before peasant 41486 out at 176.244217).
        super::attack::hits_ahead_of(vm, state, left_at);
        // And the goals of backswings ending before it (c-SEA-4: troll
        // 40642's at queue 179.903381 before peon 42416 out at 179.903458).
        super::attack::after_swing_walks(&mut state.borrow_mut(), Some(left_at));
        // And the cooldowns that end before it (c-SEA-4: ghoul 42894's chase at
        // queue 227.461319 before peon 42348 out of its mine).
        super::movement::cooldown_expiries(&mut state.borrow_mut(), Some(left_at));
        let waited = state.borrow().mines.get(&mine).is_some_and(|m| {
            m.waiting
                .iter()
                .any(|w| !m.starting.iter().any(|(s, _)| s == w))
        });
        // With none waiting, an end in one of its update ticks lets it out
        // at once (c-RXI-1: worker 1048691 at 2071).
        let on_update = {
            let s = state.borrow();
            s.mine_arrivals
                .get(&worker)
                .is_some_and(|&t| s.ticks >= t && (s.ticks - t) % UPDATE == 0)
        };
        if waited {
            come_out(vm, state, mine, worker, left_at, false, true);
        } else if on_update {
            let start = state.borrow().update_time;
            come_out(vm, state, mine, worker, start, true, true);
        } else {
            // Shown with its order now, out at its next update.
            come_out(vm, state, mine, worker, left_at, false, false);
            state.borrow_mut().pending_exits.insert(worker);
        }
    }
}

/// The workers out of their mines with none waiting, still at the point
/// they went in, are put at their exit points at their own first update
/// after the end of their stay, after it searched their walk back from
/// there (hub #15, c-SDE-1: unit 4 shown at 8280, out at its update of
/// 8282; c-RXI-1: the stay ending at 15.319914, out at 15.328428).
pub(super) fn exits_at_updates(state: &mut State) {
    let due: Vec<u32> = state
        .pending_exits
        .iter()
        .copied()
        .filter(|w| {
            state
                .mine_arrivals
                .get(w)
                .is_some_and(|&t| state.ticks >= t && (state.ticks - t) % UPDATE == 0)
        })
        .collect();
    let min = [state.world_bounds[0], state.world_bounds[1]];
    for w in due {
        state.pending_exits.remove(&w);
        if let Some(at) = exit_place(state, w, false, false) {
            if let Some(Object::Unit(u)) = state.objects.get_mut(&w) {
                [u.x, u.y] = at;
                if let Some(m) = u.movement.as_mut() {
                    m.origin = relative(at, min);
                }
            }
            super::follow::came_out(state, w);
        }
    }
}

/// Worker `worker` comes out of `mine` with its gold; the next worker
/// waiting goes in, its stay counted from queue time `start`. `from_entry`: its walk
/// back is searched from where it went in; `relocate`: it is put at its exit
/// point now (else by `exits_at_updates`).
fn come_out(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    mine: u32,
    worker: u32,
    start: u32,
    from_entry: bool,
    relocate: bool,
) {
    {
        let empty = {
            let mut s = state.borrow_mut();
            let s = &mut *s;
            hide(s, worker, false);
            // Its walk out starts from the facing it had when it went in
            // (SPEC-0029, "Coming out").
            if let Some(Object::Unit(u)) = s.objects.get_mut(&worker)
                && let Some(m) = u.movement.as_mut()
            {
                m.heading = u.facing;
            }
            if let Some(at) = exit_place(s, worker, false, true).filter(|_| relocate) {
                let min = [s.world_bounds[0], s.world_bounds[1]];
                if from_entry
                    && let Some(u) = s.unit(Some(worker))
                    && [u.x, u.y] != at
                {
                    let entered = relative([u.x, u.y], min);
                    s.mine_entries.insert(worker, entered);
                }
                if let Some(Object::Unit(u)) = s.objects.get_mut(&worker) {
                    [u.x, u.y] = at;
                    if let Some(m) = u.movement.as_mut() {
                        m.origin = relative(at, min);
                    }
                }
            }
            let gold = gathering(s, worker).map_or(0, |g| g.gold);
            let left = match s.objects.get_mut(&mine) {
                Some(Object::Unit(m)) => {
                    let taken = gold.min(m.resources).max(0);
                    m.resources -= taken;
                    if let Some(mut g) = get(s, worker) {
                        g.carry = Some((Resource::Gold, taken));
                        g.cycling = true;
                        set(s, worker, Some(g));
                    }
                    s.unit(Some(mine)).map_or(0, |m| m.resources)
                }
                _ => 0,
            };
            // One that went in with no movement (a starting worker) comes out
            // facing the mine: its walk's heading is the direction from where
            // it stands to the mine's centre (SPEC-0029, "Coming out";
            // c-SEA-2: peasant 12272 at 2.459987, 5.6521 before its first
            // turn, its facing another).
            let moved = s.unit(Some(worker)).is_some_and(|u| u.movement.is_some());
            walk_back(s, worker);
            let centre = s.unit(Some(mine)).map(|m| [m.x, m.y]);
            if !moved
                && let Some([x, y]) = centre
                && let Some(Object::Unit(u)) = s.objects.get_mut(&worker)
            {
                let heading = movement::angle(sub(x, u.x), sub(y, u.y));
                if let Some(m) = u.movement.as_mut() {
                    m.heading = heading;
                }
            }
            // The walk to the drop-off is made (SPEC-0024).
            s.objects_change();
            let tick = s.ticks;
            let entry = s.mines.entry(mine).or_default();
            entry.inside = None;
            // The next waiting one goes in.
            // Only a worker that has started to wait: one that reached
            // the mine decides at its next update (c-RXI-1, peasant 4 in
            // tick 6007).
            let next = entry
                .waiting
                .iter()
                .position(|w| !entry.starting.iter().any(|(s, _)| s == w));
            let mut going_in = None;
            if left > 0
                && let Some(i) = next
            {
                let next = entry.waiting.remove(i);
                // Its timer starts as the other one's fires.
                entry.inside = Some((next, tick, add(start, IN_MINE_TIME)));
                hide(s, next, true);
                going_in = Some(next);
            }
            // The next going in with others still waiting: the mine's queue
            // timer (c-RXI-1: 1271, 1471, 1671).
            if going_in.is_some() && entry_waits(s, mine) {
                super::table::mine_queue_timer(s, mine);
            }
            if let Some(next) = going_in {
                s.ai_mine_waiting.remove(&next);
            }
            super::table::harvest_left(s, worker, going_in);
            left <= 0
        };
        if empty {
            let waiting = state
                .borrow_mut()
                .mines
                .remove(&mine)
                .map(|m| m.waiting)
                .unwrap_or_default();
            super::widgets::kill_unit(vm, state, Some(mine), None);
            let mut s = state.borrow_mut();
            for w in waiting {
                s.ai_mine_waiting.remove(&w);
                movement::stop(&mut s, w);
            }
        }
    }
}

/// The next number of `State::chop_starts`.
fn chop_start(state: &mut State) -> u64 {
    state.chop_starts += 1;
    state.chop_starts
}

/// The backswings on felled trees that end before the updates of this tick at queue time
/// `at`: the walk to the next tree starts in those updates (c-SEA-4: peasant 41459 at
/// q 288.318756, walking in the update of 288.315155).
pub(super) fn felled_swings_over(state: &mut State, at: u32) {
    for h in state.units.clone() {
        let Some(g) = get(state, h) else {
            continue;
        };
        if let Some(e) = g
            .swing_end
            .filter(|&e| due(state, e) && f32::from_bits(e) < f32::from_bits(at))
        {
            felled_swing_over(state, h, g, e);
        }
    }
}

/// The backswing of worker `h` ends at `e`: with its tree gone it takes another one.
/// Whether it did.
fn felled_swing_over(s: &mut State, h: u32, g: Harvest, e: u32) -> bool {
    let mut g = g;
    g.swing_end = None;
    let gone = g.target.filter(|&t| !is_tree(s, t));
    if let Some(tree) = gone {
        g.next_hit = None;
        g.pause_end = Some(add(e, PAUSE));
        g.home = g.home.or(Some(tree));
        g.origin = g.origin.or(Some(tree));
        g.at_tree = false;
        g.cycling = true;
    }
    set(s, h, Some(g));
    if gone.is_none() {
        return false;
    }
    take_another_tree(s, h, false);
    // Its order on the new tree, as at a delivery (c-RYP-1: peasant 0 at 10106, 13
    // parts).
    super::table::lumber_delivered(s, h);
    true
}

/// The hits on trees due in this tick before queue time `before` (all of
/// them without it): timers of the queue, in order with the script's
/// (c-SDE-1: the peon's hit at 5.079997 after the timer of the tick, hub #15).
pub(super) fn trees_hit_before(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    before: Option<u32>,
    hits_only: bool,
) {
    // In the order of their timers; equal ones in the order started (c-SEA-4:
    // peasant 33135 turning back before peasant 41459 at 188.222626, both at q
    // 188.223083; peon 42149 before 41863 at 191.011826, their first swings
    // started in the updates of 180.109497, 42149's walk the newer).
    let mut units = state.borrow().units.clone();
    {
        let s = state.borrow();
        let first = |h: u32| {
            get(&s, h)
                .and_then(|g| {
                    [g.back_at.filter(|_| hits_only), g.next_hit]
                        .into_iter()
                        .flatten()
                        .filter(|&e| due(&s, e))
                        .min_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)))
                })
                .map_or(f32::INFINITY, f32::from_bits)
        };
        let started = |h: u32| get(&s, h).map_or(0, |g| g.started);
        units.sort_by(|&a, &b| {
            let (fa, fb) = (first(a), first(b));
            let by_start = if fa.is_finite() && fa == fb {
                started(a).cmp(&started(b))
            } else {
                std::cmp::Ordering::Equal
            };
            fa.total_cmp(&fb).then(by_start)
        });
    }
    for h in units {
        let (tick, g, numbers) = {
            let s = state.borrow();
            let Some(g) = get(&s, h) else {
                continue;
            };
            (s.ticks, g, lumber_numbers(&s, h))
        };
        let Some(numbers) = numbers else {
            continue;
        };
        // The walk back after the last hit: a timer of the queue as the hits.
        if hits_only
            && g.back_at.is_some_and(|e| {
                due(&state.borrow(), e)
                    // Not ahead of a check due before it (c-SEA-4: the Blood Mage's
                    // at q 196.622528 before peon 42019's turn back).
                    && before.is_none_or(|b| f32::from_bits(e) < f32::from_bits(b))
            })
        {
            let mut s = state.borrow_mut();
            // The critters' moves due before it come first (c-SEA-4: sea critter
            // 41070 at q 102.333015 before peon 41863's turn back at q
            // 102.336807).
            super::widgets::critters_before(&mut s, g.back_at);
            let mut g = g;
            g.back_at = None;
            // Its first work ends: from now on it is in the gathering
            // cycle (SPEC-0029; c-RYP-1: peasant 0 at 3183).
            g.at_tree = false;
            g.cycling = true;
            set(&mut s, h, Some(g));
            place_from_world(&mut s, h);
            walk_back(&mut s, h);
            super::table::harvest_turned_back(&mut s, h);
            continue;
        }
        if !hits_only {
            // At the end of its backswing a worker whose tree is gone takes
            // another tree, the search from the worker; the pause after the
            // backswing runs on (SPEC-0029, "When the tree is gone"; c-RYP-1:
            // peasant 0 at 10109, peasant 3 at 10123).
            if let Some(e) = g.swing_end.filter(|&e| due(&state.borrow(), e)) {
                if felled_swing_over(&mut state.borrow_mut(), h, g, e) {
                    continue;
                }
            }
            if g.switch_at == Some(tick) {
                let mut s = state.borrow_mut();
                take_another_tree(&mut s, h, false);
                super::table::tree_switched(&mut s, h, false);
                continue;
            }
        }
        let Some(hit) = g.next_hit.filter(|&e| {
            due(&state.borrow(), e) && before.is_none_or(|b| f32::from_bits(e) < f32::from_bits(b))
        }) else {
            continue;
        };
        let Some(tree) = g.target else {
            continue;
        };
        let life = match state.borrow().objects.get(&tree) {
            Some(Object::Destructable(d)) if d.alive => d.life,
            _ => 0,
        };
        if f32::from_bits(life) <= 0.0 {
            // Felled during the swing: no hit; on at the backswing end.
            let mut s = state.borrow_mut();
            let mut g = g;
            g.next_hit = None;
            g.swing_end = Some(add(hit, swing(&s, h).1));
            set(&mut s, h, Some(g));
            continue;
        }
        let one = (numbers.per_hit as f32).to_bits();
        super::widgets::set_destructable_life(vm, state, Some(tree), sub(life, one));
        let mut s = state.borrow_mut();
        let mut g = g;
        let carried = match g.carry {
            Some((Resource::Lumber, n)) => n,
            _ => 0,
        } + numbers.per_hit;
        g.carry = Some((Resource::Lumber, carried));
        g.last_hit = Some(hit);
        g.started = chop_start(&mut s);
        if carried >= numbers.lumber {
            g.next_hit = None;
            // At the end of the swing's backswing.
            g.back_at = Some(add(hit, swing(&s, h).1));
            set(&mut s, h, Some(g));
        } else {
            // Its next hit by the swing's own steps: the backswing, the pause and
            // the damage point, each added on the queue clock (c-SEA-4: peasant
            // 33669's hits 1.099976 apart, its turn back at q 141.464844).
            let (point, back) = swing(&s, h);
            let next = if ghoul_lumber(&s, h) {
                add(hit, numbers.duration)
            } else {
                add(add(add(hit, back), PAUSE), point)
            };
            g.next_hit = is_tree(&s, tree).then_some(next);
            g.swing_end = Some(add(hit, swing(&s, h).1));
            set(&mut s, h, Some(g));
        }
    }
}

/// Worker `h` reached the building it carries its load to: its player
/// gets the load and the worker goes back to work.
/// Worker `h`'s movement place set again from its world position: the
/// round trip through world units, the difference committed with the
/// arithmetic of SPEC-0004 (SPEC-0029, "Place set again from the world
/// position"; c-SEA-4: peasant 41372's y 0x42966D5E -> 0x42966D60 at its
/// delivery of 151.374252).
fn place_from_world(state: &mut State, h: u32) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let clock = state.move_clock;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        let now = m.position(clock);
        let world = super::movement::absolute(now, min);
        let back = relative(world, min);
        let place = [
            add(now[0], sub(back[0], now[0])),
            add(now[1], sub(back[1], now[1])),
        ];
        m.put(place, clock);
        u.rel = Some(place);
    }
}

/// Worker `h`, boxed in on its walk back, has the mark of reach short of its
/// drop-off (`follow`) and is turned to it: its walk ends where it stands,
/// nothing is delivered, and it is ordered back again (SPEC-0029, "A return
/// walk that is boxed in"; c-SEA-4: peon 43345 at 197.687943).
fn boxed_return_over(state: &mut State, h: u32) -> bool {
    let Some(m) = state.unit(Some(h)).and_then(|u| u.movement) else {
        return false;
    };
    let movement::Order::Return { building } = m.order else {
        return false;
    };
    if m.next_update > state.ticks || !super::follow::boxed_in(state, h) {
        return false;
    }
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let here = m.position(state.move_clock);
    let Some(centre) = position(state, building).map(|at| relative(at, min)) else {
        return false;
    };
    let to = movement::angle(sub(centre[0], here[0]), sub(centre[1], here[1]));
    let off = super::facing::angle_difference(to, m.heading);
    if f32::from_bits(off).abs() > 0.2 || reached(state, h, here, building) {
        return false;
    }
    super::table::boxed_return_ended(state, h);
    if walk_back(state, h) {
        super::table::boxed_return_again(state, h);
        // This order has no target (852660): with its load delivered it is
        // idle (SPEC-0029, "A job for a worker that carries a load"; c-SEA-4:
        // peon 43345 from 200.691696 to its AI's next pass at 202.098770,
        // 86609 .. 86602 freed).
        let kept = match state.unit(Some(h)) {
            Some(u) => u.entries.order.clone(),
            None => Vec::new(),
        };
        no_delivery(state, h, kept);
    }
    true
}

fn deliver(state: &mut State, h: u32) {
    place_from_world(state, h);
    let Some(mut g) = get(state, h) else {
        return;
    };
    if g.no_deliver {
        g.no_deliver = false;
        g.load_kept = true;
        // A load of lumber is delivered there (SPEC-0029; c-SEA-4: peasant
        // 42087 at 190.008911, 8 to 0; peasant 41372, its 5 lumber at the
        // hall at 129.265228, ten hits of its next tree from 138.05 to its
        // turn back of 149.34).
        if let Some((Resource::Lumber, amount)) = g.carry {
            if let Some(owner) = state.unit(Some(h)).map(|u| u.owner) {
                for which in [LUMBER, LUMBER_GATHERED] {
                    *state.setup.player_states.entry((owner, which)).or_default() += amount;
                }
            }
            g.carry = None;
            g.load_kept = false;
        }
        let given = g.carry.is_none();
        set(state, h, Some(g));
        // Placed again as at any delivery (SPEC-0029; c-SEA-4: peon 42019 at
        // 258.677887, off 41863 to (8816, 8016)).
        if given {
            replace(state, h);
        }
        // The kept records of the order that brought it go 0.0001 s later,
        // the newest first, and its walk at its movement's visit an update
        // later (c-SEA-2: 13435 .. 13428 at 2.850077, the walk 13443, 13442
        // at 2.879976).
        let mut kept = state.no_deliver_kept.remove(&h).unwrap_or_default();
        kept.sort_unstable_by_key(|&e| std::cmp::Reverse(state.table.creation_of(e)));
        // The repair order that waited behind it goes before the order's first
        // (c-SEA-4: 111936 .. 111930, 111945, 111929 at 276.675232).
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(e) = u.entries.repair_waiting.take()
        {
            kept.insert(kept.len().saturating_sub(1), e);
        }
        for &e in &kept {
            state.table.defer(e, "harvest: order ended at its drop-off");
        }
        // They are its no more (c-SEA-2: 13435, 13434 not freed again at
        // its order of 4.1).
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.entries.harvest_arrive.retain(|e| !kept.contains(e));
            u.entries.order.retain(|e| !kept.contains(e));
        }
        super::table::walk_rests_at_wait(state, h);
        // It turns to the building's centre, as one delivering does, and
        // keeps that heading to its next order (c-SEA-2: 226.14 deg from
        // 2.82, turning 193.5 deg at its order of 4.1).
        let building = state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .and_then(|m| match m.order {
                movement::Order::Return { building }
                | movement::Order::Work { target: building } => Some(building),
                _ => None,
            });
        let centre = building
            .and_then(|b| state.unit(Some(b)))
            .map(|b| [b.x, b.y]);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            // One that gave lumber keeps the heading it came with (c-SEA-4: peons
            // 41863 and 42019 at 258.677887, 3.0587 and 3.0598).
            if given {
                if let Some(m) = u.movement {
                    u.facing = m.heading;
                }
            } else if let Some([x, y]) = centre {
                u.facing = movement::angle(sub(x, u.x), sub(y, u.y));
            }
            u.movement = None;
            // It has no order from then (c-SEA-2: peasant 12272 order 0 from
            // 83.752, idle at the house finish of 85.725).
            u.shown_order = None;
        }
        return;
    }
    let Some(owner) = state.unit(Some(h)).map(|u| u.owner) else {
        return;
    };
    if let Some((resource, amount)) = g.carry.take() {
        let which = match resource {
            Resource::Gold => GOLD,
            Resource::Lumber => LUMBER,
        };
        // Upkeep cuts the gold by the food the player uses (SPEC-0029).
        let amount = match resource {
            Resource::Gold => {
                let used = state
                    .setup
                    .player_states
                    .get(&(owner, FOOD_USED))
                    .copied()
                    .unwrap_or(0);
                amount * upkeep_tenths(used) / 10
            }
            Resource::Lumber => amount,
        };
        *state.setup.player_states.entry((owner, which)).or_default() += amount;
        // What was gathered counts the load after the upkeep (c-SCE-1: 7 and
        // 4, hub #15).
        let gathered = match resource {
            Resource::Gold => GOLD_GATHERED,
            Resource::Lumber => LUMBER_GATHERED,
        };
        *state
            .setup
            .player_states
            .entry((owner, gathered))
            .or_default() += amount;
    }
    // Back to its tree, the felled one it left included: then another
    // tree, costed from that tree's point (SPEC-0029, "When the tree is
    // gone"; c-RYP-1: peasant 0 at 11578).
    // One sent to wood while it carried gold delivers it and stands, placed
    // again, with no order (c-SEA-4: peasant 43689 at 85.676124, put at
    // (8400, -9424)).
    if state.deliver_then_stand.remove(&h) {
        g.target = None;
        g.home = None;
        set(state, h, Some(g));
        // One its AI sent home for an assault (order 852660) takes a task and
        // frees its order's kept records, the task before the last of them
        // (c-SEA-4: ghoul 42830 at 160.580109, 75159 taken, then 74837 ..
        // 74831, 74829, 75159, 74846 freed).
        let sent_home = state.assault_return_kept.remove(&h);
        let returned = sent_home.is_some();
        if let Some(mut kept) = sent_home {
            let tick = state.table.now;
            let task = state.table.take(tick, "AI assault: return delivered");
            let last = kept.pop();
            for e in kept {
                state.table.defer(e, "AI assault: return");
            }
            state.table.defer(task, "AI assault: return delivered");
            if let Some(e) = last {
                state.table.defer(e, "AI assault: return");
            }
        }
        super::table::kept_given_up(state, h);
        replace(state, h);
        movement::stop(state, h);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.shown_order = None;
        }
        if returned {
            super::ai_worker_idle(state, h);
        }
        return;
    }
    // While the tree it remembers is a felled one, the search for another is
    // made anew from it at every delivery, though the last one still stands
    // (SPEC-0029, "When the tree is gone"; c-SEA-4: peasant 33135 at
    // 190.971909, from (8000, -10176), felled at 171.79, to (8064, -10304)
    // past its last, (7936, -10304)).
    let felled = g.origin.filter(|&t| {
        matches!(state.objects.get(&t), Some(Object::Destructable(_))) && !is_tree(state, t)
    });
    let back = g.home.take().or(g.target);
    let back = felled.or(back);
    if let Some(t) = back
        && matches!(state.objects.get(&t), Some(Object::Destructable(_)))
        && !is_tree(state, t)
    {
        g.target = Some(t);
        // A tree found felled at a delivery is one felled under it too:
        // the searches after its next deliveries start there (c-SEA-4:
        // peasant 41459 at 158.180099 from (8320, -10304), its tree of
        // 113.1, not from the one felled at 149.6).
        g.origin = g.origin.or(Some(t));
        set(state, h, Some(g));
        replace(state, h);
        take_another_tree(state, h, true);
        super::table::lumber_delivered(state, h);
        return;
    }
    let target = back.filter(|&t| is_mine(state, t) || is_tree(state, t));
    g.target = target;
    // A new order has no walks again left from the last work (SPEC-0029,
    // "Arriving at the tree"; c-SEA-4: peon 33480, back from the hall and 6
    // cells short of its tree, drops it at its first arrival, 192.708298).
    g.retries = 0;
    set(state, h, Some(g));
    // At a delivery it is placed again where it stands, off a standing
    // unit's footprint (SPEC-0029, "Placed again at a delivery and at a mine
    // exit"), with lumber as with gold (c-SEA-4: peon 43277, its tree felled, at
    // 200.811447, from (8549.76, 8883.86) to (8528, 8816)), also one with no work
    // to go back to (peon 42019 at 258.677887, to (8816, 8016)).
    replace(state, h);
    if target.is_none() || !walk_to_work(state, h) {
        movement::stop(state, h);
    } else if target.is_some_and(|t| is_tree(state, t)) {
        super::table::lumber_delivered(state, h);
    } else if target.is_some_and(|t| is_mine(state, t)) {
        super::table::gold_delivered(state, h);
    }
}

/// Whether a worker has started to wait at mine `mine`.
fn entry_waits(state: &State, mine: u32) -> bool {
    state.mines.get(&mine).is_some_and(|e| {
        e.waiting
            .iter()
            .any(|w| !e.starting.iter().any(|(s, _)| s == w))
    })
}

/// The pause after a backswing before the next swing, in seconds (0.1).
const PAUSE: u32 = 0x3DCC_CCCD;

/// Whether queue time `e` falls in this tick: Q(k) < e <= Q(k + 1).
fn due(state: &State, e: u32) -> bool {
    f32::from_bits(e) <= f32::from_bits(add(state.move_clock, crate::timers::TICK))
}

/// The damage point and the backswing of worker `h`'s weapon on trees, in
/// seconds: its second when only that one targets trees (SPEC-0029, "Orc:
/// peons": the peon's `targs2` tree, `dmgpt2` 0.5).
fn swing(state: &State, h: u32) -> (u32, u32) {
    // A ghoul hits 0.39 after its swing starts and turns back 0.44 after
    // its last hit, its first weapon's damage point and backswing (SPEC-0029,
    // "Undead: ghouls on trees"; c-SEA-4: ghoul 43329's first hit at q
    // 107.726173, its swing started at 107.336174).
    // PROVISIONAL: why not its tree weapon's 0.433 and 0.433 is open.
    if ghoul_lumber(state, h) {
        return (0.39f32.to_bits(), 0.44f32.to_bits());
    }
    let t = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id));
    let on_trees =
        |w: &&crate::data::Weapon| w.targets.iter().any(|s| s.eq_ignore_ascii_case("tree"));
    let first = t.and_then(|t| t.weapon.as_ref());
    let second = t.and_then(|t| t.weapon2.as_ref()).filter(on_trees);
    let w = if first.is_some_and(|w| on_trees(&w)) {
        first
    } else {
        second.or(first)
    };
    // The rest of the swing is the cooldown less the 0.1 s pause and the
    // damage point (SPEC-0029: 0.433 + 0.567 for the peasant, 0.5 + 0.5 for
    // the peon, both of `cool2` 1.1).
    w.map_or((0, 0), |w| {
        let rest = sub(sub(w.cooldown, 0.1f32.to_bits()), w.damage_point);
        (w.damage_point, rest)
    })
}

/// Worker `h` hitting a tree: the tick of its next hit, the ticks between
/// hits and the damage point of its weapon in ticks, for the swing shown.
pub(super) fn chopping(state: &State, h: u32) -> Option<(u64, u64, u64)> {
    let e = get(state, h)?.next_hit?;
    let left = f32::from_bits(e) - f32::from_bits(add(state.move_clock, crate::timers::TICK));
    let next = state.ticks + (left / 0.005).ceil().max(0.0) as u64;
    let period = lumber_numbers(state, h)?.period;
    let point = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .and_then(|t| t.weapon.as_ref())
        .map_or(0, |w| {
            (f64::from(f32::from_bits(w.damage_point)) * 200.0).round() as u64
        });
    Some((next, period, point))
}

/// Whether worker `h` touches tree `tree`: the ring of cells round its
/// own meets one of the tree's (SPEC-0025, "Blocked units").
fn touches_tree(state: &State, h: u32, tree: u32) -> bool {
    let (Some(u), Some(Object::Destructable(d))) = (state.unit(Some(h)), state.objects.get(&tree))
    else {
        return false;
    };
    let class =
        crate::path::size_class(state.data.units.get(&u.type_id).map_or(0, |t| t.collision));
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let at = super::follow::to_cells(relative([u.x, u.y], min));
    super::follow::touches(d.footprint.red(), at, class)
}

/// Whether worker `h` is within the harvest's reach of tree `tree`.
/// The reach of the harvest of a tree in cells, as bits: `Rng1` of the
/// worker's lumber ability plus its collision, over 32 (SPEC-0029,
/// "Arriving at the tree": 116 / 32 + 0.5 for a peasant; c-SEA-4: ghoul
/// 42830, `Ahrl` 116 and collision 31, stops 143.7 from its tree).
pub(super) fn tree_reach(state: &State, h: u32) -> u32 {
    const PEASANT: u32 = 0x4084_0000;
    let Some(u) = state.unit(Some(h)) else {
        return PEASANT;
    };
    // A wisp's is half a cell: its walk ends at its path's end (c-SEA-4:
    // wisp 33184 at 62.064106, 43103 at 1.019999).
    if is_wisp(state, h) {
        return 0.5f32.to_bits();
    }
    let ability = ability_of(state, u.type_id, code(b"Ahar"))
        .filter(|a| f32::from_bits(a.range) > 0.0)
        .or_else(|| ability_of(state, u.type_id, code(b"Ahrl")));
    let (Some(a), Some(t)) = (ability, state.data.units.get(&u.type_id)) else {
        return PEASANT;
    };
    ((f32::from_bits(a.range) + f32::from_bits(t.collision)) / 32.0).to_bits()
}

fn within_reach(state: &State, h: u32, tree: u32) -> bool {
    let (Some(u), Some([tx, ty])) = (state.unit(Some(h)), position(state, tree)) else {
        return false;
    };
    let d = |a: u32, b: u32| (f32::from_bits(a) - f32::from_bits(b)) / 32.0;
    let (dx, dy) = (d(u.x, tx), d(u.y, ty));
    let reach = f32::from_bits(tree_reach(state, h));
    dx * dx + dy * dy <= reach * reach
}

/// Worker `h`, working out of reach of its tree, takes another: of the
/// trees within 900 of the current one, the first with the smallest cost
/// of a high-level path from the worker, each searched with its own cells
/// free and an iteration limit of 32, then of the best removals plus 16
/// (SPEC-0029, "Another tree").
///
fn take_another_tree(state: &mut State, h: u32, from_tree: bool) {
    let Some(g) = get(state, h) else {
        return;
    };
    let Some(current) = g.target else {
        return;
    };
    let (Some(u), Some([cx, cy])) = (state.unit(Some(h)), position(state, current)) else {
        return;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let cells = |p: [u32; 2]| {
        let r = relative(p, min);
        [mul(r[0], CELL), mul(r[1], CELL)]
    };
    // (After a delivery, from its order's tree.)
    let origin = g.origin.and_then(|o| position(state, o));
    let at = if from_tree {
        origin.map_or_else(|| cells([cx, cy]), cells)
    } else {
        cells([u.x, u.y])
    };
    let class = state
        .data
        .units
        .get(&u.type_id)
        .map_or(0, |t| crate::path::size_class(t.collision));
    // A wisp's are those within 900 of itself (c-SEA-4: 42666 at 217.486771),
    // so are a worker's whose tree is felled (c-SEA-4: 33135 at 217.127518 and
    // 217.611511).
    let near = if is_wisp(state, h) || (!from_tree && !is_tree(state, current)) {
        [u.x, u.y]
    } else {
        [cx, cy]
    };
    let mut trees: Vec<u32> = state
        .objects
        .iter()
        .filter(|&(&t, _)| t != current && is_tree(state, t))
        // Not one another wisp is in (c-SEA-4: wisp 43575 past tree 8558,
        // wisp 41570 in it, to 8572 at 146.459473).
        .filter(|&(&t, _)| sitter(state, t).is_none_or(|w| w == h))
        .filter(|&(_, o)| match o {
            Object::Destructable(d) => {
                let (dx, dy) = (
                    f32::from_bits(d.x) - f32::from_bits(near[0]),
                    f32::from_bits(d.y) - f32::from_bits(near[1]),
                );
                dx * dx + dy * dy <= OTHER_TREES * OTHER_TREES
            }
            _ => false,
        })
        .map(|(&t, _)| t)
        .collect();
    // Through the grid of 256 of SPEC-0019: cells by rows from the bottom,
    // each row from the left, in a cell the last created first (c-RYP-1,
    // read in the game).
    let cell = |v: u32, m: u32| ((f32::from_bits(v) - f32::from_bits(m)) / 256.0).floor() as i64;
    trees.sort_by_key(|&t| {
        position(state, t).map_or((i64::MAX, i64::MAX, 0), |[x, y]| {
            (cell(y, min[1]), cell(x, min[0]), -i64::from(t))
        })
    });
    let mut limit = 32;
    let mut best: Option<(u32, u32)> = None;
    for t in trees {
        let Some(Object::Destructable(d)) = state.objects.get(&t) else {
            continue;
        };
        let goal = cells([d.x, d.y]);
        let Some(grid) = state.grid.as_mut() else {
            return;
        };
        // The tree's blocks free, as for a walk to a tree (SPEC-0020).
        let found = grid.with_free_around(goal, |g| {
            crate::path::high_level_path_cost(g, at, goal, class, limit)
        });
        if let Some((removals, cost)) = found {
            limit = limit.min(removals + 16);
            if best.is_none_or(|(_, c)| cost < c) {
                best = Some((t, cost));
            }
        }
    }
    let Some((tree, _)) = best else {
        return;
    };
    take_tree(state, h, tree);
}

/// Worker `h` takes tree `tree` in place of its own (`take_another_tree`).
fn take_tree(state: &mut State, h: u32, tree: u32) {
    if let Some(mut g) = get(state, h) {
        g.switch_at = None;
        g.wisp_switch = None;
        g.target = Some(tree);
        g.ready = false;
        // Its first arrival is ahead of it, so its local search ends touching
        // the tree (c-SEA-4: peasant 43689's to 9678 at 293.478546).
        g.at_tree = false;
        // A new tree has no walks again left (c-RYP-1: peasant 0 dropping
        // tree 9 at 62.87366).
        g.retries = 0;
        set(state, h, Some(g));
    }
    if let Some(at) = position(state, tree) {
        movement::harvest_order(state, h, Order::Gather { target: tree }, ORDER_HARVEST, at);
        ghoul_check_started(state, h);
    }
}

/// Whether worker `h` is between its first arrival at its tree and the end
/// of its first work: its local search does not end touching its tree.
pub(super) fn at_tree(state: &State, h: u32) -> bool {
    get(state, h).is_some_and(|g| g.at_tree)
}

/// Whether worker `h` walks to its mine again after its standby.
pub(super) fn standby_walk(state: &State, h: u32) -> bool {
    get(state, h).is_some_and(|g| g.standby_walk)
}

/// Worker `h` starts to wait at its mine: the task its standby kept goes
/// 0.0001 s after its wait record (`standby`).
pub(super) fn standby_waits(state: &mut State, h: u32) {
    if let Some(mut g) = get(state, h)
        && let Some(task) = g.standby_task.take()
    {
        set(state, h, Some(g));
        state.table.defer(task, "mine standby: task target");
    }
}

/// What worker `h` carries, for the interface.
pub(super) fn carried(state: &State, h: u32) -> Option<(Resource, i32)> {
    get(state, h).and_then(|g| g.carry)
}

/// The workers that start to wait at a busy mine in this tick push aside
/// the units on their cells.
/// Worker `h` at its update in the updates of the tick: if it reached its
/// mine an update ago, it goes in or starts to wait now, its objects in
/// the order of the units' updates (c-SCC-1: the peon's wait at 8.729536
/// before the critter's order end of the same tick, hub #15). Those not
/// updating go at `start_waiting`.
pub(super) fn at_update(state: &mut State, h: u32) -> bool {
    let tick = state.ticks;
    // A delivery due now is made in its update too (c-SCC-1: the peon's of
    // 9.569395 before a critter's walk end there, hub #15).
    if let Some(i) = state
        .deliveries
        .iter()
        .position(|&(w, at)| w == h && at <= tick && state.update_now)
    {
        state.deliveries.remove(i);
        let gold = get(state, h).is_some_and(|g| matches!(g.carry, Some((Resource::Gold, _))));
        if gold {
            state.objects_change_in(tick + UPDATE);
            state.objects_change_in(tick + 2 * UPDATE);
        }
        deliver(state, h);
        return true;
    }
    if state.update_now && boxed_return_over(state, h) {
        return true;
    }
    if !state.update_now
        || !state
            .mines
            .values()
            .any(|m| m.starting.contains(&(h, tick)))
    {
        return false;
    }
    // One that would start to wait on the cells of a worker already
    // waiting at its busy mine moves itself instead, as one pushed aside
    // (SPEC-0029; c-SEA-4: peon 42556 at 1.019999 on 42486's cells, put at
    // (9168, 9040) with three records). PROVISIONAL: read on this one.
    let on_waiter = state.mines.values().find_map(|m| {
        (m.waiting.contains(&h) && m.inside.is_some())
            .then(|| {
                m.waiting.iter().copied().find(|&w| {
                    w != h && !m.starting.iter().any(|&(s, _)| s == w) && cells_shared(state, w, h)
                })
            })
            .flatten()
    });
    if let Some(w) = on_waiter {
        // The task its standby kept goes then too (c-SEA-4: peon 42348's
        // 46345 at 15.328527, turned to its mine, no wait record).
        standby_waits(state, h);
        push_these(state, w, vec![h]);
        // Its three records at once, at its update (c-SEA-4: 44608 .. 44610
        // right after 42486's wait start).
        if state.pushed_off.get(&h) == Some(&(tick + 100)) {
            let parts = state.table.take_n(tick, 3, "moved itself: search");
            state.table.pushed_held.insert(h, parts[0]);
            state.table.defer(parts[2], "moved itself: search");
            state
                .table
                .defer_at(tick + 100, parts[1], "moved itself: search");
        }
        return false;
    }
    let starting_order = state
        .unit(Some(h))
        .and_then(|worker| worker.entries.starting_arrival_order);
    let starting_computer = starting_order.is_some();
    for m in state.mines.values_mut() {
        m.starting.retain(|&(w, t)| !(w == h && t == tick));
    }
    let free = state
        .mines
        .values_mut()
        .find(|m| m.waiting.contains(&h))
        .filter(|m| m.inside.is_none());
    if let Some(mine) = free {
        mine.waiting.retain(|&x| x != h);
        // It goes in at its update: the queue time of that update
        // (`enter_mines`).
        mine.inside = Some((h, tick, add(state.update_time, IN_MINE_TIME)));
        state.ai_mine_waiting.remove(&h);
        turn_started(state, h);
        // The task its standby kept goes (c-SEA-4: peon 42348's 46345 at
        // 15.328527).
        standby_waits(state, h);
        super::table::harvest_entered(state, h);
        super::table::harvest_arrived(state, h);
        super::table::walk_dropped_at_update(state, h);
        if starting_computer {
            state.paths.remove(&h);
            if let Some(Object::Unit(worker)) = state.objects.get_mut(&h) {
                // The common boundary replaces a path arrival whose visual
                // facing trails its stored walk heading. Preserve the facing
                // that the second Orc peon's first return walk takes up on
                // leaving the mine (c-SEA-1, hub #15).
                if starting_order == Some(1) {
                    worker.facing = 0.929_126_1_f32.to_bits();
                } else {
                    worker.entries.computer_harvest = false;
                }
                worker.movement = None;
            }
        }
        // Going in, it is hidden from that moment: off the grid for the
        // searches of the units it pushes (c-SEA-4: 42486 at 49.046261, not
        // closing 42348's place).
        state.going_in = Some(h);
        push_aside(state, h);
        state.going_in = None;
        hide(state, h, true);
        if let Some(mut g) = get(state, h) {
            g.starting_mine_reached = None;
            set(state, h, Some(g));
        }
        return false;
    }
    turn_started(state, h);
    super::table::harvest_waits(state, h);
    super::table::harvest_arrived(state, h);
    super::table::walk_rests_at_wait(state, h);
    if starting_computer {
        state.paths.remove(&h);
        if let Some(Object::Unit(worker)) = state.objects.get_mut(&h) {
            if starting_order == Some(1) {
                worker.facing = 0.929_126_1_f32.to_bits();
            } else {
                worker.entries.computer_harvest = false;
            }
            worker.movement = None;
        }
    }
    push_aside(state, h);
    if starting_computer
        && let Some(reached_at) = get(state, h).and_then(|g| g.starting_mine_reached)
    {
        pace_at(state, h, reached_at);
        if let Some(mut g) = get(state, h) {
            g.starting_mine_reached = None;
            set(state, h, Some(g));
        }
    }
    false
}

fn start_waiting(state: &mut State) {
    let tick = state.ticks;
    let mut due = Vec::new();
    // At an update: one due in a tick the update cycle passes over (its
    // update a tick later, SPEC-0018) starts at that update (c-SEA-2:
    // peasant 2395 arrived at 131.690186, its wait at 131.725113).
    let now = state.update_now;
    for mine in state.mines.values_mut() {
        for s in &mut mine.starting {
            if s.1 == tick && !now {
                s.1 = tick + 1;
            }
        }
        mine.starting.retain(|&(w, t)| {
            if t == tick {
                due.push(w);
            }
            t > tick
        });
    }
    // At its update it goes in if the mine is free, else it waits; either
    // way the units on its cells are pushed aside (SPEC-0029).
    for w in due {
        let free = state
            .mines
            .values_mut()
            .find(|m| m.waiting.contains(&w))
            .filter(|m| m.inside.is_none());
        let goes_in = if let Some(mine) = free {
            mine.waiting.retain(|&x| x != w);
            mine.inside = Some((w, tick, 0));
            true
        } else {
            false
        };
        if goes_in {
            state.ai_mine_waiting.remove(&w);
            turn_started(state, w);
        }
        // One that goes in is hidden by the entries of this tick.
        if !goes_in {
            // Its walk to the mine ends here, after those going in
            // (`leave_mines`; SPEC-0024; c-RXI-1: worker 4 at 871).
            state.harvest_waiters.push(w);
            turn_started(state, w);
            push_aside(state, w);
            if let Some(reached_at) = get(state, w).and_then(|g| g.starting_mine_reached) {
                pace_at(state, w, reached_at);
            }
        }
        if let Some(mut g) = get(state, w) {
            g.starting_mine_reached = None;
            set(state, w, Some(g));
        }
    }
}

/// A worker made for a computer player goes to gather at once, inside its
/// making: the gold mine nearest its player's town hall, when that is a
/// plain one it can gather from (c-SCH, c-SCJ-1, hub #15: the Orc's peons;
/// none with only a Haunted Gold Mine or no town hall).
///
/// PROVISIONAL: which town hall counts with several, the search's objects
/// and the order's drop on a far mine are not built.
pub(super) fn computer_worker_made(state: &mut State, h: u32) {
    let Some(mine) = computer_mine(state, h) else {
        return;
    };
    // Its order's kept part grows by 3 for each idle worker of its player,
    // itself not counted (c-SCX-1, hub #15: 9, 9, 12, 15, 18, 18).
    let owner = state.unit(Some(h)).map_or(-1, |u| u.owner);
    let idle = idle_workers(state, owner).saturating_sub(1);
    state.table.computer_harvest = Some(idle);
    let ordered = movement::target_order(state, h, "harvest", mine);
    state.table.computer_harvest = None;
    if ordered && state.ticks == 0 {
        let mut g = get(state, h).unwrap_or_default();
        g.starting_computer_mine = true;
        g.starting_mine_at = None;
        g.starting_mine_reached = None;
        set(state, h, Some(g));
    }
}

/// The gold mine a computer's new worker `h` is sent to: the plain one
/// nearest its player's first town hall, when it can gather from it.
pub(super) fn computer_mine(state: &State, h: u32) -> Option<u32> {
    let owner = state.unit(Some(h))?.owner;
    let computer = state
        .setup
        .slots
        .get(owner as usize)
        .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER);
    if !computer || gathering(state, h).is_none() {
        return None;
    }
    let hall = state.units.iter().copied().find(|&b| {
        state.unit(Some(b)).is_some_and(|u| {
            u.alive
                && u.owner == owner
                && state
                    .data
                    .units
                    .get(&u.type_id)
                    .is_some_and(|t| t.classes.iter().any(|c| c == "townhall"))
        })
    });
    let at = hall.and_then(|b| state.unit(Some(b))).map(|u| (u.x, u.y))?;
    let mine = i32::from_be_bytes(*b"ngol");
    let distance = |u: &super::Unit| {
        let (dx, dy) = (
            f32::from_bits(u.x) - f32::from_bits(at.0),
            f32::from_bits(u.y) - f32::from_bits(at.1),
        );
        dx * dx + dy * dy
    };
    let nearest = state
        .units
        .iter()
        .copied()
        .filter(|&m| {
            state
                .unit(Some(m))
                .is_some_and(|u| u.alive && u.type_id == mine)
        })
        .min_by(|&a, &b| {
            let (da, db) = (
                state.unit(Some(a)).map_or(f32::MAX, distance),
                state.unit(Some(b)).map_or(f32::MAX, distance),
            );
            da.total_cmp(&db)
        })?;
    can_harvest(state, h, nearest).then_some(nearest)
}

/// The idle workers of player `owner`: its living workers with no order
/// (c-SCX-1, hub #15).
pub(super) fn idle_workers(state: &State, owner: i32) -> usize {
    state
        .units
        .iter()
        .filter(|&&w| {
            state.unit(Some(w)).is_some_and(|u| {
                u.alive
                    && u.owner == owner
                    && !u.hidden
                    && u.movement.is_none()
                    && u.attack.is_none()
                    && !paid_working(state, w)
                    // Not one building (c-SEA-2: peasant 12342 on its altar
                    // at 15.1, order 852024).
                    && !state.units.iter().any(|&b| {
                        state.unit(Some(b)).and_then(|b| b.construction.as_ref()).is_some_and(
                            |c| c.builder == w && !c.alone && c.inside.is_none(),
                        )
                    })
                    && state
                        .data
                        .units
                        .get(&u.type_id)
                        .is_some_and(|t| super::table::worker(state, t))
            })
        })
        .count()
}

/// A mine that pays its owner for the workers at it, without trips
/// (SPEC-0029, "Undead: acolytes on a haunted mine"): a haunted mine with
/// its five places round it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PayingMine {
    /// The worker on each place, by angle 90, 162, 234, 306, 18.
    places: [Option<u32>; PLACES],
    /// The workers that count for the payments.
    working: Vec<u32>,
    /// Workers that start to count at a queue time.
    joining: Vec<(u32, u32)>,
    /// The countdown to the next payment (SPEC-0029, item 9): its value at
    /// `base`, falling at `rate` per second while workers count.
    value: u32,
    base: u32,
    rate: u32,
    started: bool,
    /// The next time the countdown is looked at, on the world clock, and
    /// whether it reaches 0 then (a payment) or is only checked again
    /// (the 4.0 s look-ahead).
    expiry: Option<u32>,
    crossing: bool,
}

impl PayingMine {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        super::wrap::back(&mut self.base, by);
        super::wrap::back_opt(&mut self.expiry, by);
        self.joining
            .iter_mut()
            .for_each(|j| super::wrap::back(&mut j.1, by));
    }
}

/// Places round a haunted mine (`Abgm` `DataC`).
const PLACES: usize = 5;
/// The time a worker put on its place, or leaving it, counts from: the
/// clock of the tick 0.01 s (two ticks) after its update (SPEC-0029,
/// item 9; c-SEA-1: acolyte 10269 leaving at 31.440723419).
pub(super) fn count_time(state: &State) -> u32 {
    add(
        add(state.move_clock, crate::timers::TICK),
        crate::timers::TICK,
    )
}

/// Whether `h` gathers from `mine` without trips: an acolyte (`Aaha`) on a
/// haunted mine (`Abgm`).
pub(super) fn pays_for(state: &State, h: u32, mine: u32) -> bool {
    let (Some(u), Some(m)) = (state.unit(Some(h)), state.unit(Some(mine))) else {
        return false;
    };
    let haunted = ability_of(state, u.type_id, code(b"Aaha")).is_some()
        && ability_of(state, m.type_id, code(b"Abgm")).is_some();
    m.alive && !m.hidden && (haunted || entangled_for(state, h, mine))
}

/// Whether `h` is a wisp (`Awha`) and `mine` an entangled mine (`Aegm`):
/// the wisps go in (SPEC-0029, "Night Elf: wisps on an entangled mine").
fn entangled_for(state: &State, h: u32, mine: u32) -> bool {
    let (Some(u), Some(m)) = (state.unit(Some(h)), state.unit(Some(mine))) else {
        return false;
    };
    ability_of(state, u.type_id, code(b"Awha")).is_some()
        && ability_of(state, m.type_id, code(b"Aegm")).is_some()
}

/// The distance from haunted mine `mine`'s centre at which acolyte `h`
/// reaches it: its ability's range and the two collision sizes.
pub(super) fn paid_reach(state: &State, h: u32, mine: u32) -> f32 {
    let (Some(u), Some(m)) = (state.unit(Some(h)), state.unit(Some(mine))) else {
        return 0.0;
    };
    let collision = |t: i32| {
        state
            .data
            .units
            .get(&t)
            .map_or(0.0, |d| f32::from_bits(d.collision))
    };
    let range =
        ability_of(state, u.type_id, code(b"Aaha")).map_or(0.0, |a| f32::from_bits(a.range));
    range + collision(u.type_id) + collision(m.type_id)
}

/// Whether acolyte `h` reaches haunted mine `mine` by the distance, not by
/// touching it (`reached`).
pub(super) fn reaches_by_distance(state: &State, h: u32, mine: u32) -> bool {
    pays_for(state, h, mine) && !entangled_for(state, h, mine)
}

/// The numbers of a paying mine's `Abgm` or `Aegm`: gold per payment,
/// radius of the places.
fn paying_numbers(state: &State, mine: u32) -> (i32, u32) {
    let a = state.unit(Some(mine)).and_then(|m| {
        ability_of(state, m.type_id, code(b"Abgm"))
            .or_else(|| ability_of(state, m.type_id, code(b"Aegm")))
    });
    // (DataD, the radius, is not loaded: 200 as read.)
    let radius = 200.0f32.to_bits();
    a.map_or((10, radius), |a| (f32::from_bits(a.data[0]) as i32, radius))
}

/// `harvest` by acolyte `h` on haunted mine `mine` (SPEC-0029): back on
/// its own place it counts again at once, without moving; else it walks
/// to the mine, refused when the five places are taken.
fn order_paid(state: &mut State, h: u32, mine: u32) -> bool {
    let wisp = entangled_for(state, h, mine);
    let p = state.paying.entry(mine).or_default();
    // A wisp inside: a new harvest is refused (c-SDC-1: 6501).
    if wisp && p.places.contains(&Some(h)) {
        return false;
    }
    if p.places.contains(&Some(h)) {
        if !p.working.contains(&h) {
            let now = state.timers.time();
            count_change(state, mine, now, Some(h), None);
        }
        return true;
    }
    // A full haunted mine refuses the order; a wisp walks to a full
    // entangled mine and loses its order there.
    if !wisp && p.places.iter().all(Option::is_some) {
        return false;
    }
    let mut g = state
        .unit(Some(h))
        .and_then(|u| u.harvest)
        .unwrap_or_default();
    g.ready = false;
    g.target = Some(mine);
    set(state, h, Some(g));
    let Some(at) = position(state, mine) else {
        return false;
    };
    movement::harvest_order(state, h, Order::Gather { target: mine }, ORDER_HARVEST, at)
}

/// The steps of unit `h` at its visit in the batch's visit list, one
/// update after the stop that made them: its delivery at the drop-off, a
/// wisp going in or an acolyte put on its place. The list runs from the
/// newest walk to the oldest (SPEC-0018, "Order within the batch";
/// c-SEA-1: peon 11229's delivery before wisp 10114 at 64.317863, wisp
/// 11812 before acolyte 11537 at 1.079999; c-SEA-2: acolyte 11648 at
/// 9.239450, before nsea 9661's order end). With no `h`, those of units the
/// list did not visit, after it.
pub(super) fn visit_steps(state: &mut State, h: Option<u32>) {
    if !state.update_now {
        return;
    }
    let tick = state.ticks;
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.deliveries)
        .into_iter()
        .partition(|&(w, at)| at <= tick && h.is_none_or(|h| h == w));
    state.deliveries = later;
    for (w, _) in due {
        // The walk back is made, then the old one freed (SPEC-0024).
        let gold = get(state, w).is_some_and(|g| matches!(g.carry, Some((Resource::Gold, _))));
        if gold {
            state.objects_change_in(tick + UPDATE);
            state.objects_change_in(tick + 2 * UPDATE);
        }
        deliver(state, w);
        // Its new walk starts at its next update, not at this one
        // (SPEC-0029: c-RXI-1, peasant 5 delivered at 1849, walked from 1855).
        if let Some(Object::Unit(u)) = state.objects.get_mut(&w)
            && let Some(m) = u.movement.as_mut()
            && m.next_update <= tick
        {
            m.next_update = tick + UPDATE;
        }
    }
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.paid_placements)
        .into_iter()
        .partition(|&(w, _, at)| at <= tick && h.is_none_or(|h| h == w));
    state.paid_placements = later;
    for (w, mine, _) in due {
        // One that took another order meanwhile is not put.
        let waiting = state
            .unit(Some(w))
            .and_then(|u| u.movement)
            .is_some_and(|m| m.order == movement::Order::Work { target: mine });
        if waiting {
            arrive_paid(state, w, mine);
        }
    }
}

/// Acolyte `h` reached haunted mine `mine`: it is put on the free place
/// nearest to where it stopped, and counts 0.01 s later.
fn arrive_paid(state: &mut State, h: u32, mine: u32) {
    if entangled_for(state, h, mine) {
        go_in_paid(state, h, mine);
        return;
    }
    let Some(here) = position(state, h) else {
        return;
    };
    let Some(centre) = position(state, mine) else {
        return;
    };
    let (_, radius) = paying_numbers(state, mine);
    let r = f32::from_bits(radius);
    let (cx, cy) = (
        f32::from_bits(centre[0]) + 16.0,
        f32::from_bits(centre[1]) + 16.0,
    );
    let points: Vec<[u32; 2]> = (0..PLACES)
        .map(|k| {
            let angle = (90.0 + 72.0 * k as f32).to_bits();
            let rad = mul(angle, (std::f32::consts::PI / 180.0).to_bits());
            [
                add(cx.to_bits(), mul(r.to_bits(), ow3_math::natives::cos(rad))),
                add(cy.to_bits(), mul(r.to_bits(), ow3_math::natives::sin(rad))),
            ]
        })
        .collect();
    let at = count_time(state);
    let p = state.paying.entry(mine).or_default();
    let free = (0..PLACES)
        .filter(|&k| p.places[k].is_none())
        .min_by(|&a, &b| squared(here, points[a]).total_cmp(&squared(here, points[b])));
    let Some(k) = free else {
        movement::stop(state, h);
        return;
    };
    p.places[k] = Some(h);
    // The payment is a timer on the world clock (SPEC-0029, item 8), so the
    // worker starts to count on that clock too (c-SEA-1: the payments at
    // 10.536625862 and 19.942424774, hub #15).
    p.joining.push((h, at));
    let retained_builder = state.ai_released_builders.contains(&h);
    let produced_paid = state
        .unit(Some(h))
        .is_some_and(|unit| !unit.entries.ai_paid_arrival.is_empty());
    // A builder released by the AI retains its arrival records until this
    // placement and needs the moving unit's next update preserved. A later
    // produced paid worker gives up its walk at arrival, also on that update.
    // Game-start computer workers retain the older post-placement lifecycle
    // (c-SEA-1: turns 10/13 and 193, hub #15).
    if retained_builder {
        state.drop_path(h);
    } else if produced_paid {
        state.drop_path(h);
        // Preserve `movement.next_update` while transferring the current
        // path and cluster to the later paid-worker stale-walk lifecycle.
        super::table::walk_dropped(state, h);
    }
    // Its movement comes to rest here and is visited once more, at its
    // next update, which frees the walk (SPEC-0018; c-SEA-1: acolyte 11576
    // put on its place at 0.27, walk freed at 0.30).
    let next = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map(|m| m.next_update);
    // It faces the mine from its place (c-SEA-4: acolyte 33563 on place 2,
    // facing 54 degrees at its build order of 61.429455).
    let facing = mul(
        (((270 + 72 * k as u32) % 360) as f32).to_bits(),
        (std::f32::consts::PI / 180.0).to_bits(),
    );
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.x = points[k][0];
        u.y = points[k][1];
        u.facing = facing;
        u.movement = None;
    }
    if retained_builder {
        retained_harvest_arrived(state, h);
    } else if !produced_paid {
        // Its harvest order's retained pair goes at its placement
        // (c-SEA-1: acolyte 11537's 12288, 12287 at 1.080099).
        retained_harvest_arrived(state, h);
        state.drop_path(h);
        super::table::walk_dropped(state, h);
        if let (Some(next), Some(Object::Unit(u))) = (next, state.objects.get_mut(&h))
            && !u.entries.stale.is_empty()
        {
            // Put on its place at its visit, its walk goes at its visit of the
            // next batch (c-SEA-2: acolyte 11648 placed at 9.239450, walk freed
            // at 9.269445).
            let tick = state.ticks;
            u.entries.stale_update = Some(if next <= tick { next + UPDATE } else { next });
        }
    }
    produced_paid_harvest_arrived(state, h);
}

/// Releases the first gold assignment's retained pair for a newly completed
/// AI-paid worker after its stopping update at the mine.
fn produced_paid_harvest_arrived(state: &mut State, h: u32) {
    let retained = match state.objects.get_mut(&h) {
        Some(Object::Unit(unit)) => {
            let retained = std::mem::take(&mut unit.entries.ai_paid_arrival);
            unit.entries.order.retain(|entry| !retained.contains(entry));
            retained
        }
        _ => Vec::new(),
    };
    for entry in retained {
        state
            .table
            .defer(entry, "AI paid worker: retained arrival cleanup");
    }
}

/// Releases the retained arrival records of a paid worker when that same
/// worker reaches its final mine placement.
fn retained_harvest_arrived(state: &mut State, h: u32) {
    let Some((worker, entries)) = state.table.retained_harvest_cleanup.take() else {
        return;
    };
    if worker != h {
        state.table.retained_harvest_cleanup = Some((worker, entries));
        return;
    }
    if let Some(Object::Unit(u)) = state.objects.get_mut(&worker) {
        u.entries.order.retain(|entry| !entries.contains(entry));
    }
    for entry in entries {
        state
            .table
            .defer(entry, "harvest: retained arrival cleanup");
    }
}

/// Wisp `h` reached entangled mine `mine` (SPEC-0029): it goes in, hidden
/// where it stopped, and counts 0.01 s later; at a mine with five inside it
/// loses its order and stands.
fn go_in_paid(state: &mut State, h: u32, mine: u32) {
    let at = count_time(state);
    let p = state.paying.entry(mine).or_default();
    let occupants = p.places.iter().filter(|place| place.is_some()).count();
    let Some(k) = (0..PLACES).find(|&k| p.places[k].is_none()) else {
        movement::stop(state, h);
        return;
    };
    p.places[k] = Some(h);
    // Each wisp goes in at the update after it reached the mine and counts
    // 0.01 s later (SPEC-0029, item 9: c-SEA-1 mine 781, wisps counted at
    // 0.879999161 .. 1.239998817).
    p.joining.push((h, at));
    if occupants >= 2 {
        // From the third wisp on, reaching an entangled mine does not also
        // enter the ordinary-mine waiting transition. The second wisp still
        // has that transition after its two replacement records (c-SEA-1,
        // turn 11 vector, hub #15).
        for ordinary in state.mines.values_mut() {
            ordinary.waiting.retain(|&worker| worker != h);
            ordinary.starting.retain(|&(worker, _)| worker != h);
        }
        if let Some(mut gathering) = get(state, h) {
            gathering.starting_computer_mine = false;
            gathering.starting_mine_at = None;
            gathering.starting_mine_reached = None;
            set(state, h, Some(gathering));
        }
    }
    wisp_arrival_records(state, h, occupants, at);
    state.drop_path(h);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.movement = None;
    }
    hide(state, h, true);
}

/// The table records kept by a wisp's order are released when it completes
/// entry into an entangled mine. `occupants` includes earlier reservations,
/// but not a newly allocated place in the ordinary call above.
fn wisp_arrival_records(state: &mut State, h: u32, occupants: usize, at: u32) {
    let tick = state.table.now;
    state.table.take(tick, "wisp: entangled-mine arrival");
    let (order, records) = state
        .objects
        .get_mut(&h)
        .and_then(|o| match o {
            Object::Unit(u) if !u.entries.order.is_empty() => {
                let first = u.entries.order.remove(0);
                let second = u.entries.order.first().copied();
                Some((
                    second.map_or_else(|| vec![first], |s| vec![first, s]),
                    u.entries.wisp_arrival.clone(),
                ))
            }
            _ => None,
        })
        .unwrap_or_default();
    for entry in order.into_iter().chain(records) {
        state.table.defer(entry, "wisp: entangled-mine arrival");
    }
    if occupants == 0 {
        // The first wisp's two unit records come at the 0.01 s boundary at
        // which it starts to count; a later common engine update replaces
        // the pair (c-SEA-1: 12535, 12536 at 0.88 for wisp 11893, turns 10
        // and 24).
        state.table.late_entangled_records = vec![
            state.table.take_at_q(at, "wisp: entangled-mine record"),
            state.table.take_at_q(at, "wisp: entangled-mine record"),
        ];
        // The mine's payments replace the pair (`table::mine_paid`).
        state.table.late_entangled_mine = state
            .paying
            .iter()
            .find(|(_, p)| p.places.contains(&Some(h)))
            .map(|(&mine, _)| mine);
    }
}

/// Worker `h` takes another order: it stops counting; a `stop` keeps its
/// place (SPEC-0029), any other order gives it up.
///
/// PROVISIONAL: an order that moves it away is taken to free the place.
pub(super) fn paid_order_given(state: &mut State, h: u32, keeps_place: bool) {
    if !keeps_place {
        wisp_order_given(state, h);
    }
    let Some(mine) = state
        .paying
        .iter()
        .find(|(_, p)| p.places.contains(&Some(h)))
        .map(|(&m, _)| m)
    else {
        return;
    };
    // A wisp inside ignores it (SPEC-0029; c-SDC-1: stop at 5300).
    // PROVISIONAL: read for `stop` only.
    if entangled_for(state, h, mine) {
        return;
    }
    let now = count_time(state);
    if let Some(p) = state.paying.get_mut(&mine) {
        p.joining.retain(|&(w, _)| w != h);
    }
    if state
        .paying
        .get(&mine)
        .is_some_and(|p| p.working.contains(&h))
    {
        count_change(state, mine, now, None, Some(h));
    }
    if !keeps_place && let Some(p) = state.paying.get_mut(&mine) {
        for place in &mut p.places {
            if *place == Some(h) {
                *place = None;
            }
        }
    }
}

/// Whether worker `h` gathers at a paying mine now (its order reads
/// `harvest`).
pub(super) fn paid_working(state: &State, h: u32) -> bool {
    state.paying.values().any(|p| {
        p.working.contains(&h)
            || p.joining.iter().any(|&(w, _)| w == h)
            || p.places.contains(&Some(h))
    }) || state.mines.values().any(|mine| {
        mine.waiting.contains(&h) || mine.inside.is_some_and(|(worker, _, _)| worker == h)
    }) || state.wisp_trees.values().any(|&(w, _)| w == h)
}

/// Whether an AI worker is already assigned at `mine`. The first replacement
/// pass counts workers already working there; once that pass has settled,
/// their retained mine target continues to satisfy later `HarvestGold` calls
/// while they walk or return resources (c-SEA-1, turns 33 and 92, hub #15).
pub(super) fn ai_gold_assigned(state: &State, h: u32, mine: u32, settled: bool) -> bool {
    ai_gold_targeted(state, h, mine) && (settled || paid_working(state, h))
}

/// Worker `h` gathers on an order of its AI (`Harvest::released`).
pub(super) fn given_by_ai(state: &mut State, h: u32) {
    if let Some(mut g) = get(state, h) {
        g.released = false;
        set(state, h, Some(g));
    }
}

/// Whether worker `h` gathers on the order of its release by a finished
/// building, which no AI pass has replaced (`Harvest::released`).
pub(super) fn builder_released(state: &State, h: u32) -> bool {
    get(state, h).is_some_and(|g| g.released)
}

pub(super) fn ai_gold_targeted_mine(state: &State, h: u32, mine: u32) -> bool {
    ai_gold_targeted(state, h, mine)
}

fn ai_gold_targeted(state: &State, h: u32, mine: u32) -> bool {
    get(state, h).is_some_and(|g| g.target == Some(mine))
}

/// Whether another wisp assigned to this paying mine will be its fourth or
/// later occupant. Those arrivals retain their walk pair at the observed
/// boundary (c-SEA-1, turn 13).
pub(super) fn late_wisp_assignment(state: &State, mine: u32) -> bool {
    state
        .paying
        .get(&mine)
        .is_some_and(|p| p.places.iter().filter(|place| place.is_some()).count() >= 3)
}

/// The rate of a paying mine's countdown with `n` workers counting:
/// `-recip(P)`, `P = recip(div(n, 5.0))` (SPEC-0029, item 9).
fn payment_rate(n: usize) -> u32 {
    if n == 0 {
        return 0;
    }
    let period = ow3_math::recip(div(ow3_math::i2r(n as i32), 5.0f32.to_bits()));
    sub(0, ow3_math::recip(period))
}

impl PayingMine {
    /// The countdown carried to time `t` (SPEC-0029, item 9).
    fn carry(&mut self, t: u32) {
        if self.rate != 0 {
            self.value = add(self.value, mul(self.rate, sub(t, self.base)));
        }
        self.base = t;
    }

    /// The next look at the countdown from `base`: its crossing of 0, or a
    /// check again 4.0 s on when that is further away.
    fn schedule(&mut self) {
        if self.rate == 0 {
            self.expiry = None;
            return;
        }
        let left = div(sub(0, self.value), self.rate);
        self.crossing = f32::from_bits(left) <= 4.0;
        self.expiry = Some(add(
            self.base,
            if self.crossing {
                left
            } else {
                4.0f32.to_bits()
            },
        ));
    }
}

/// The number of workers counting at `mine` changes at world clock `now`
/// (`join` comes, `leave` goes): the countdown is carried to `now` and goes
/// on at the new rate (SPEC-0029, item 9).
fn count_change(state: &mut State, mine: u32, now: u32, join: Option<u32>, leave: Option<u32>) {
    let Some(p) = state.paying.get_mut(&mine) else {
        return;
    };
    if !p.started {
        p.started = true;
        p.value = 1.0f32.to_bits();
    }
    p.carry(now);
    if let Some(w) = join {
        p.working.push(w);
    }
    if let Some(w) = leave {
        p.working.retain(|&x| x != w);
    }
    let old_rate = p.rate;
    p.rate = add(old_rate, sub(payment_rate(p.working.len()), old_rate));
    p.schedule();
}

/// The paying mines of this tick: workers that start to count, and the
/// payments due in it, in the order of their times. A payment runs at the
/// tick's end on the queue, after the other events of the tick and their
/// deferred frees (c-SEA-1: the haunted mine at world 17.203686, queue
/// 17.208113, after a critter's wander at queue 17.206257).
/// Those after a timer of the engine due by the next tick's clock wait for
/// it (`pay_mines_after_engine`).
pub(super) fn pay_mines(state: &mut State) {
    let end = add(state.move_clock, crate::timers::TICK);
    let engine = state
        .engine_timers
        .iter()
        .filter(|(_, t)| !matches!(t, super::training::EngineTimer::Revive(_)))
        .map(|(k, _)| k.0)
        .filter(|&e| f32::from_bits(e) <= f32::from_bits(end))
        .min_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)));
    pay_mines_to(state, end, engine);
}

/// Whether a paying mine pays in this tick.
pub(super) fn payment_due(state: &State) -> bool {
    first_payment(state).is_some()
}

/// The first of them.
pub(super) fn first_payment(state: &State) -> Option<u32> {
    let end = add(state.move_clock, crate::timers::TICK);
    state
        .paying
        .values()
        .filter(|p| p.crossing)
        .filter_map(|p| p.expiry)
        .filter(|&e| f32::from_bits(e) <= f32::from_bits(end))
        .min_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)))
}

/// The payments left by `pay_mines` for a timer of the engine, after it:
/// in the order of their times (c-SEA-4: the Altar of Darkness finished at
/// 97.587654 before the entangled mine's payment at 97.587868).
pub(super) fn pay_mines_after_engine(state: &mut State) {
    let end = state.move_clock;
    pay_mines_to(state, end, None);
}

/// The payments due by `end` before a timer of the engine at `engine` that
/// follows another in its tick.
pub(super) fn pay_mines_before_engine(state: &mut State, end: u32, engine: u32) {
    pay_mines_to(state, end, Some(engine));
}

fn pay_mines_to(state: &mut State, end: u32, before: Option<u32>) {
    let due = |at: u32| {
        f32::from_bits(at) <= f32::from_bits(end)
            && before.is_none_or(|b| f32::from_bits(at) < f32::from_bits(b))
    };
    let mines: Vec<u32> = state.paying.keys().copied().collect();
    for mine in mines {
        while let Some(p) = state.paying.get(&mine) {
            let join = p
                .joining
                .iter()
                .copied()
                .filter(|&(_, at)| due(at))
                .min_by(|a, b| f32::from_bits(a.1).total_cmp(&f32::from_bits(b.1)));
            let pay = p.expiry.filter(|&e| due(e));
            match (join, pay) {
                (Some((w, at)), pay)
                    if pay.is_none_or(|e| f32::from_bits(at) <= f32::from_bits(e)) =>
                {
                    if let Some(p) = state.paying.get_mut(&mine) {
                        p.joining.retain(|&(x, _)| x != w);
                    }
                    count_change(state, mine, at, Some(w), None);
                }
                (_, Some(e)) => {
                    // The critters' moves due before it come first, and the frees of
                    // this tick's events before it (c-SEA-1: nsea 9708 at 83.707245
                    // before the entangled mine's payment at 83.70742; a critter's
                    // end of wander at 82.7028 before the payment at 82.70732).
                    // So do the walks of backswings ending before it (c-SEA-4: footman
                    // 43219 at 181.593185, the payment at 181.595795).
                    super::attack::after_swing_walks(state, Some(e));
                    super::widgets::critters_before(state, Some(e));
                    // So do the missiles' frees due before it (c-SEA-4: the
                    // Blood Mage's 80388 .. 80384 at 186.356899 before the
                    // payment at 186.360779).
                    state.table.missiles_first(e);
                    state.table.payments_first(e);
                    let tick = state.table.now;
                    state.table.flush_due(tick);
                    let crossing = state.paying.get(&mine).is_some_and(|p| p.crossing);
                    if crossing {
                        paid(state, mine);
                        super::table::mine_paid(state, mine, e);
                    }
                    if let Some(p) = state.paying.get_mut(&mine) {
                        if crossing {
                            // A new countdown at 1.0, counted from the
                            // payment's deferred step 0.0001 s later.
                            p.value = 1.0f32.to_bits();
                            p.base = add(e, 0.0001f32.to_bits());
                        } else {
                            p.carry(e);
                        }
                        p.schedule();
                    }
                }
                _ => break,
            }
        }
    }
}

/// A payment of `mine`: its gold to its owner, from the mine's.
///
/// PROVISIONAL: the upkeep is taken as for a delivery; an exhausted mine
/// is not read.
fn paid(state: &mut State, mine: u32) {
    let (gold, _) = paying_numbers(state, mine);
    let Some(owner) = state.unit(Some(mine)).map(|m| m.owner) else {
        return;
    };
    let used = state
        .setup
        .player_states
        .get(&(owner, FOOD_USED))
        .copied()
        .unwrap_or(0);
    let amount = gold * upkeep_tenths(used) / 10;
    *state.setup.player_states.entry((owner, GOLD)).or_default() += amount;
    *state
        .setup
        .player_states
        .entry((owner, GOLD_GATHERED))
        .or_default() += amount;
    if let Some(Object::Unit(m)) = state.objects.get_mut(&mine) {
        m.resources -= gold;
    }
}

/// Whether wisp `h` (`Awha`) can sit on tree `tree` (SPEC-0029, "Night
/// Elf: wisps on trees").
pub(super) fn wisp_tree(state: &State, h: u32, tree: u32) -> bool {
    is_wisp(state, h) && is_tree(state, tree)
}

pub(super) fn is_wisp(state: &State, h: u32) -> bool {
    state
        .unit(Some(h))
        .is_some_and(|u| is_wisp_type(state, u.type_id))
}

pub(super) fn is_wisp_type(state: &State, type_id: i32) -> bool {
    ability_of(state, type_id, code(b"Awha")).is_some()
}

/// The wisp sitting on `tree`, if any.
fn sitter(state: &State, tree: u32) -> Option<u32> {
    state.wisp_trees.get(&tree).map(|&(w, _)| w)
}

/// Wisp `h` reached tree `tree`: it is put at once on the tree's position,
/// and the owner gets `Awha` `DataA` lumber every `Dur` from then on; the
/// tree taken, it walks to another (`wisp_switched`).
fn sit_on_tree(state: &mut State, h: u32, tree: u32) {
    // A tree its AI last named for another wisp holds that one: this one
    // stands, with nothing taken and its move dropped (c-SEA-4: wisp 33184
    // at 62.094090 by tree 8439, named for the wisp of 15.098; wisp 43365
    // goes into tree 8600 at 65.637138, its wisp of 29.598 named for 8572
    // at 30.096). A wisp that went into the tree holds it no longer: its entry
    // goes below (c-SEA-4: wisp 43045 into tree 8439 at 198.950317, the one of
    // 142.165 building since; wisp 43321 there at 162.231674).
    // PROVISIONAL: concluded from which wisps went in, the test is not read.
    let held = state.ai_tree_holders.iter().any(|(&w, &t)| {
        // Not one gone to gold since (c-SEA-4: wisp 43612 goes into tree
        // 8558 at 95.665634, its wisp on the entangled mine).
        let on_gold = get(state, w)
            .and_then(|g| g.target)
            .is_some_and(|m| matches!(state.objects.get(&m), Some(Object::Unit(_))));
        t == tree && w != h && !on_gold && state.unit(Some(w)).is_some_and(|u| u.alive)
    });
    // A tree another wisp sits in: it takes another tree at once (c-SEA-4:
    // wisp 43612 at tree 8600 at 95.335815, 16 records, its walk to tree
    // 8558).
    let taken = sitter(state, tree).is_some_and(|w| w != h);
    if held || taken {
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            if let Some(m) = u.movement {
                u.facing = m.heading;
            }
            u.movement = None;
        }
        state.paths.remove(&h);
        if taken {
            let mut g = get(state, h).unwrap_or_default();
            g.wisp_held_at = state.ticks;
            g.wisp_switch = Some(tree);
            // Off the tree's own point it turns there first, as its second
            // walk does (`wisps_turn`).
            let turned =
                off_tree(state, h, tree).is_none_or(|(d, _)| f32::from_bits(d).abs() <= TREE_ANGLE);
            g.switch_at = turned.then_some(state.ticks);
            set(state, h, Some(g));
            if !turned {
                super::table::walk_taken_back(state, h);
            }
            wisp_switched(state, h);
        }
        return;
    }
    let Some(at) = position(state, tree) else {
        return;
    };
    let period = state
        .unit(Some(h))
        .and_then(|u| ability_of(state, u.type_id, code(b"Awha")))
        .map_or(8.0f32.to_bits(), |a| a.duration);
    let next = add(state.timers.time(), period);
    state.wisp_trees.insert(tree, (h, next));
    state.ai_tree_holders.remove(&h);
    if let Some(u) = state.unit(Some(h)) {
        let from = [u.x, u.y];
        state.wisp_sat_from.insert(h, from);
    }
    // Its four records of the work in the tree, and the first of its
    // order's rest given up 0.0001 s later (c-SEA-4: wisp 43103 at
    // 1.049999, 44611 .. 44614, 44291 freed).
    // PROVISIONAL: read on this one; what the four are and when they go is
    // not read, and its draw of a generator outside the checksum is not
    // made.
    super::table::wisp_sat(state, h);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        // It keeps the heading of its walk (c-SEA-4: wisp 33184 at 62.094,
        // turned to its test point, its walk out of 62.154 turning from
        // there).
        if let Some(m) = u.movement {
            u.facing = m.heading;
        }
        u.x = at[0];
        u.y = at[1];
        u.movement = None;
    }
    state.drop_path(h);
    super::table::walk_dropped(state, h);
}

/// The lumber of the wisps on trees due in this tick.
fn wisp_lumber(state: &mut State) {
    let end = add(state.move_clock, crate::timers::TICK);
    let trees: Vec<u32> = state.wisp_trees.keys().copied().collect();
    for tree in trees {
        let Some(&(w, next)) = state.wisp_trees.get(&tree) else {
            continue;
        };
        if f32::from_bits(next) > f32::from_bits(end) {
            continue;
        }
        let Some(u) = state.unit(Some(w)) else {
            state.wisp_trees.remove(&tree);
            continue;
        };
        let owner = u.owner;
        let a = ability_of(state, u.type_id, code(b"Awha"));
        let (amount, period) = a.map_or((5, 8.0f32.to_bits()), |a| {
            (f32::from_bits(a.data[0]) as i32, a.duration)
        });
        *state
            .setup
            .player_states
            .entry((owner, LUMBER))
            .or_default() += amount;
        *state
            .setup
            .player_states
            .entry((owner, LUMBER_GATHERED))
            .or_default() += amount;
        state.wisp_trees.insert(tree, (w, add(next, period)));
    }
}

/// Wisp `h` takes another order: it leaves its tree.
///
/// PROVISIONAL: whether `stop` keeps it on the tree is not read.
fn wisp_order_given(state: &mut State, h: u32) {
    state.wisp_trees.retain(|_, &mut (w, _)| w != h);
    // Its four records of the tree go 5 s later (c-SEA-4: wisp 43103's
    // 44613, 44614, 44612, 44611 at q 6.1 by its order of 1.1).
    // PROVISIONAL: read on this one; what the 5 s are is not read.
    if let Some(r) = state.table.wisp_tree_records.remove(&h) {
        let q = add(state.timers.time(), 5.0f32.to_bits());
        for i in [2, 3, 1, 0] {
            state.table.free_at_q(q, r[i], "wisp: out of the tree");
        }
    }
    // It comes out of the tree where it stood before it went in (c-SEA-4:
    // wisp 43103 back at (8630.83, -5780.21) by its order of 1.099999).
    // PROVISIONAL: read on this one.
    if let Some(from) = state.wisp_sat_from.remove(&h) {
        let min = [state.world_bounds[0], state.world_bounds[1]];
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            [u.x, u.y] = from;
            if let Some(m) = u.movement.as_mut() {
                m.origin = relative(from, min);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SPEC-0029, "Upkeep": 10, 7 and 4 gold of a trip of 10 with 41, 61
    /// and 81 to 181 food used.
    #[test]
    fn upkeep() {
        let kept = |used| 10 * upkeep_tenths(used) / 10;
        assert_eq!(kept(41), 10);
        assert_eq!(kept(61), 7);
        for used in [81, 101, 141, 181] {
            assert_eq!(kept(used), 4);
        }
    }
}

/// Worker `h` takes the melee AI's harvest order to an ordinary gold mine:
/// from then it is in the gathering cycle for the searches (SPEC-0029,
/// "Workers in the gathering cycle do not block each other"; c-SEA-1: the
/// starting peons passed at 0.12).
pub(super) fn ai_gathering(state: &mut State, h: u32) {
    let ordinary = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| match m.order {
            movement::Order::Gather { target } => {
                // Its tree too (c-SEA-4: peasant 33659 sent to wood at 88.099792,
                // passed by 41372's look-ahead at 90.143669).
                is_mine(state, target) || is_tree(state, target)
            }
            _ => false,
        });
    if !ordinary {
        return;
    }
    if let Some(mut g) = get(state, h) {
        g.ai_gathering = true;
        set(state, h, Some(g));
    }
}

/// The standby of a worker pushed aside in the tick of its arrival at its
/// mine, before the tick's updates (c-SEA-1: peon 11229, arrived at
/// 116.724060 and put on (9168, 9008)): at its next update three records,
/// the third freed 0.0001 s later, and it stands with its path emptied;
/// 0.5 s of queue time later a walk of three, and the second of the first
/// three (an order-parameter task) freed; at its next update after that it
/// walks to its mine again, closing the ground and gathering kinds
/// (`standby_walk`).
///
/// PROVISIONAL: read on this one; what the first three records are is not
/// all read.
pub(super) fn standby(state: &mut State) {
    let tick = state.ticks;
    let mut kept = Vec::new();
    for (h, stage, at, q, task) in std::mem::take(&mut state.mine_standby) {
        let t = state.table.now;
        match stage {
            0 if at <= tick => {
                // Its arrival's parts go as at a wait start, then the third;
                // its walk at its next update (c-SEA-1: 26065, 26064, 26252
                // at 116.759041, the walk 26073, 26072 at 116.784027).
                let (arrival, walk) = state
                    .unit(Some(h))
                    .map(|u| (u.entries.harvest_arrive.clone(), u.entries.walk.clone()))
                    .unwrap_or_default();
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.entries.harvest_arrive.clear();
                    u.entries.walk.clear();
                    u.entries.stale.extend(walk.into_iter().map(|e| (tick, e)));
                    u.entries.stale_update = Some(tick + UPDATE);
                }
                state.paths.remove(&h);
                state.standby_takes.push((h, arrival));
            }
            1 if at <= tick => {
                // A walk, its first record freed at once, then the order-
                // parameter task of the first stage, 0.0001 s later
                // (c-SEA-1: 26327..26329 at 117.253769, 26327 freed at
                // once, 26251 at 117.253868).
                // The other two are its walk, kept to its wait start.
                let r = state.table.take_n(t, 3, "mine standby: walk");
                state.table.free(t, r[0], "mine standby: walk");
                state.table.defer(task, "mine standby: task");
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.entries.walk.extend([r[2], r[1]]);
                }
                // Its next update, in the phase of the first stage's.
                let first = u64::from(q);
                let next = first + UPDATE * ((tick - first) / UPDATE + 1);
                kept.push((h, 2, next, q, task));
            }
            2 if at <= tick => {
                state.ai_path_priority.insert(h);
                if let Some(mut g) = get(state, h) {
                    g.standby_walk = true;
                    set(state, h, Some(g));
                }
                // Its walk of the second stage stays its walk: freed an
                // update after its wait start (c-SEA-1: 26329, 26328 at
                // 119.542511).
                let kept_walk = match state.objects.get_mut(&h) {
                    Some(Object::Unit(u)) => std::mem::take(&mut u.entries.walk),
                    _ => Vec::new(),
                };
                walk_to_work(state, h);
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.entries.walk = kept_walk;
                }
            }
            _ => kept.push((h, stage, at, q, task)),
        }
    }
    state.mine_standby.extend(kept);
}

/// The records of the standbys started in this tick, at the workers' visits in
/// the batch, before their own walks go (c-SEA-4: peon 42486's 93746 .. 93748
/// at 222.196976, after troll 35710's 93743, 93742 and before its 93160, 93159).
/// With no `h`, those of the workers the list did not visit.
pub(super) fn standby_taken(state: &mut State, h: Option<u32>) {
    let tick = state.ticks;
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.standby_takes)
        .into_iter()
        .partition(|(w, _)| h.is_none_or(|h| h == *w));
    state.standby_takes = later;
    for (w, arrival) in due {
        let r = state.table.take_n(state.table.now, 3, "mine standby");
        for e in arrival {
            state.table.defer(e, "mine standby: arrival");
        }
        state.table.defer(r[2], "mine standby");
        if let Some(mut g) = get(state, w) {
            g.standby_task = Some(r[0]);
            set(state, w, Some(g));
        }
        // 0.5 s on: 100 ticks (117.253769 after 116.754044).
        state.mine_standby.push((
            w,
            1,
            tick + 100,
            u32::try_from(tick).unwrap_or(u32::MAX),
            r[1],
        ));
    }
}

/// Worker `h` starts its turn at a mine it reached busy, waiting or going
/// in: its pace now (`Harvest::pace_at_wait`).
fn turn_started(state: &mut State, h: u32) {
    if let Some(mut g) = get(state, h).filter(|g| g.pace_before.is_some()) {
        g.pace_before = None;
        set(state, h, Some(g));
    }
    if let Some(mut g) = get(state, h).filter(|g| g.pushed_walk) {
        g.pushed_walk = false;
        set(state, h, Some(g));
    }
    if let Some(mut g) = get(state, h)
        && let Some(at) = g.pace_at_wait.take()
    {
        set(state, h, Some(g));
        pace_at(state, h, at);
    }
}

/// Worker `h` placed again by the occupied-ground rule: moved to the
/// centre of the first free cell, standing, its path dropped
/// (`widgets::placed_again`).
pub(super) fn replace(state: &mut State, h: u32) {
    let Some(at) = super::widgets::placed_again(state, h) else {
        return;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let moved = state.unit(Some(h)).is_some_and(|u| (u.x, u.y) != at);
    if !moved {
        return;
    }
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        (u.x, u.y) = at;
        if let Some(m) = u.movement.as_mut() {
            m.origin = relative([at.0, at.1], min);
            m.velocity = [0, 0];
        }
    }
    state.paths.remove(&h);
}

/// Whether worker `h` stands at its drop-off with its load given and no next work:
/// it closes its cells as any unit again (SPEC-0029, "Placed again at a delivery and
/// at a mine exit"; c-SEA-4: peon 42416 for 42626 at 259.185272, both back with
/// their loads in that update, 42416 first and not moved by the other).
pub(super) fn delivered(state: &State, h: u32) -> bool {
    let Some(super::movement::Order::Work { target }) = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map(|m| m.order)
    else {
        return false;
    };
    let own = state.unit(Some(h)).map(|u| u.owner);
    get(state, h).is_some_and(|g| g.carry.is_none())
        && state
            .unit(Some(target))
            .is_some_and(|b| Some(b.owner) == own)
}

/// The mine or tree worker `h` works.
pub(super) fn target_of(state: &State, h: u32) -> Option<u32> {
    get(state, h).and_then(|g| g.target)
}

/// Worker `h`, carrying, is taken anew by its AI's gold call: it walks to
/// its drop-off without delivering (`Harvest::no_deliver`).
pub(super) fn no_delivery(state: &mut State, h: u32, kept: Vec<u32>) {
    if let Some(mut g) = get(state, h).filter(|g| g.carry.is_some()) {
        g.no_deliver = true;
        state.no_deliver_kept.insert(h, kept);
        set(state, h, Some(g));
    }
}

/// What a worker that starts to build keeps of its gathering: only its
/// load (c-SEA-2: peasant 12272 still carries gold when its Barracks
/// releases it at 81.42).
pub(super) fn kept_at_build(g: Option<Harvest>) -> Option<Harvest> {
    let carry = g.and_then(|g| g.carry)?;
    Some(Harvest {
        carry: Some(carry),
        ..Harvest::default()
    })
}

/// A worker pushed off its mine makes its new walk 0.5 s later, in that
/// tick; its update searches the path without another (c-SEA-2: peon 11119,
/// 31504 .. 31506 at 115.934494, its search at 115.944489).
/// PROVISIONAL: read on this one.
fn pushed_off_walks(state: &mut State) {
    let tick = state.ticks;
    // Its three records come after the updates of the tick, after the walk
    // its pusher gave up (c-SEA-2: 31447 .. 31449 after 11189's 31162,
    // 31161 at 115.434769).
    // The first is held to its wait at the mine (c-SEA-2: 31447 freed at
    // 118.972824, when 11119 starts to wait).
    let pushed_now: Vec<u32> = state
        .pushed_off
        .iter()
        .filter(|&(_, &until)| until == tick + 100)
        .filter(|&(o, _)| !state.table.pushed_held.contains_key(o))
        .map(|(&o, _)| o)
        .collect();
    for o in pushed_now {
        let parts = state.table.take_n(tick, 3, "pushed: search");
        state.table.pushed_held.insert(o, parts[0]);
        state.table.defer(parts[2], "pushed: search");
        state.table.defer_at(tick + 100, parts[1], "pushed: search");
    }
    let due: Vec<u32> = state
        .pushed_off
        .iter()
        .filter(|&(_, &until)| until == tick)
        .map(|(&o, _)| o)
        .collect();
    for o in due {
        // A new movement, first among the units of the update (c-SEA-2:
        // peon 10594's of 121.541412 before 11051's return of 121.436470
        // at 121.701324).
        let given = movement::next_given(state, o);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&o)
            && let Some(m) = u.movement.as_mut()
        {
            m.given = given;
        }
        super::table::walk_made(state, o);
        if let Some(mut g) = get(state, o) {
            g.pushed_walk = true;
            set(state, o, Some(g));
        }
        if let Some(Object::Unit(u)) = state.objects.get_mut(&o) {
            u.entries.walk_ready = true;
        }
    }
}

/// Whether worker `h` walks back to its mine after a push off it, its
/// searches without the mine as target (SPEC-0022).
pub(super) fn pushed_walk(state: &State, h: u32) -> bool {
    get(state, h).is_some_and(|g| g.pushed_walk)
}

/// The living tree nearest to unit `h` (squared distance, ties to the
/// lower handle), for the melee AI's wood order to a wisp (SPEC-0029,
/// "Night Elf: wisps on trees"; c-SEA-4: the start wisps' tree (8512,
/// -5696)).
/// PROVISIONAL: the rule is open (SPEC-0029, question 8); the nearest tree
/// to the wisp holds in two of the three cases read.
pub(super) fn nearest_tree(state: &State, h: u32) -> Option<u32> {
    let here = position(state, h)?;
    let mut best: Option<(f32, u32)> = None;
    for &t in &state.destructables {
        if !is_tree(state, t) {
            continue;
        }
        let Some(p) = position(state, t) else {
            continue;
        };
        let d = squared(here, p);
        if best.is_none_or(|(b, bt)| d < b || (d == b && t < bt)) {
            best = Some((d, t));
        }
    }
    best.map(|(_, t)| t)
}

/// Whether the cells of workers `a` and `b`, where they stand, share a cell
/// (SPEC-0029, "A worker that starts to wait where a waiting worker stands
/// moves itself").
fn cells_shared(state: &State, a: u32, b: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let cells = |k: u32| {
        let Some(u) = state.unit(Some(k)) else {
            return Vec::new();
        };
        let class =
            crate::path::size_class(state.data.units.get(&u.type_id).map_or(0, |t| t.collision));
        crate::path::occupied_cells(super::follow::to_cells(relative([u.x, u.y], min)), class)
    };
    let own = cells(a);
    cells(b).iter().any(|c| own.contains(c))
}

/// Whether worker `h` gathers gold now, at any point of its trip: walking to
/// a mine, waiting at it, inside it, or returning with gold (SPEC-0029, "The
/// melee AI's worker counts").
pub(super) fn ai_gold_gathering(state: &State, h: u32) -> bool {
    let Some(u) = state.unit(Some(h)) else {
        return false;
    };
    let Some(g) = get(state, h) else {
        return false;
    };
    let to_mine = g.target.is_some_and(|t| is_mine(state, t));
    let returning = matches!(g.carry, Some((Resource::Gold, _)))
        && u.movement
            .is_some_and(|m| matches!(m.order, Order::Return { .. }));
    let at_mine = state
        .mines
        .values()
        .any(|m| m.waiting.contains(&h) || m.inside.is_some_and(|(w, _, _)| w == h));
    let walking = to_mine
        && u.movement
            .is_some_and(|m| matches!(m.order, Order::Gather { target } if is_mine(state, target)));
    returning || at_mine || walking
}

/// Whether worker `h` gathers lumber now: walking to a tree, at it, or
/// carrying lumber back (SPEC-0029, "The melee AI's worker counts").
pub(super) fn ai_wood_gathering(state: &State, h: u32) -> bool {
    let Some(u) = state.unit(Some(h)) else {
        return false;
    };
    let carrying = get(state, h).is_some_and(|g| matches!(g.carry, Some((Resource::Lumber, _))));
    let to_tree = u
        .movement
        .is_some_and(|m| matches!(m.order, Order::Gather { target } if is_tree(state, target)));
    carrying || to_tree || at_tree(state, h)
}

/// The earliest walk back from a tree due in this tick, on the queue
/// clock: a mine exit due before it comes first (c-SEA-4: Orc peon 42348
/// out of its mine at q 79.117363 before peasant 41459's turn back at
/// 79.117676).
pub(super) fn first_turn_back(state: &State) -> Option<u32> {
    state
        .units
        .iter()
        .filter_map(|&h| get(state, h).and_then(|g| g.back_at))
        .filter(|&e| due(state, e))
        .min_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)))
}

/// The turns back from the trees due in this tick before queue time `before`, with the
/// exits from the mines due ahead of each, in the order of their timers (c-SEA-4: peon
/// 42019 out at q 295.858521, between the turns of peasant 33659 at 295.858398 and peon
/// 42416 at 295.858704).
pub(super) fn turns_and_exits_before(vm: &mut Vm, state: &Rc<RefCell<State>>, before: Option<u32>) {
    let mut last = f32::NEG_INFINITY;
    loop {
        let turn = first_turn_back(&state.borrow()).filter(|&b| {
            let b = f32::from_bits(b);
            // One that stayed due does not come again.
            b > last && before.is_none_or(|c| b < f32::from_bits(c))
        });
        let Some(turn) = turn else {
            return;
        };
        last = f32::from_bits(turn);
        mines_left_before(vm, state, Some(turn));
        trees_hit_before(vm, state, Some(turn + 1), true);
    }
}

/// Whether worker `h` is in its gathering cycle (past its first work).
pub(super) fn cycling(state: &State, h: u32) -> bool {
    get(state, h).is_some_and(|g| g.cycling)
}

/// How near its direction to a tree's point a wisp has to face (SPEC-0029,
/// "Night Elf: wisps on trees").
const TREE_ANGLE: f32 = 0.2;

/// The angle from wisp `h`'s heading to tree `tree`'s own point, and its turn
/// rate.
fn off_tree(state: &State, h: u32, tree: u32) -> Option<(u32, u32)> {
    let u = state.unit(Some(h))?;
    let [x, y] = position(state, tree)?;
    let to = movement::angle(sub(x, u.x), sub(y, u.y));
    let rate = state.data.units.get(&u.type_id)?.turn_rate;
    Some((super::facing::angle_difference(to, u.facing), rate))
}

/// Whether wisp `h` stands turning to a tree another wisp sits in.
pub(super) fn wisp_turning(state: &State, h: u32) -> bool {
    get(state, h).is_some_and(|g| g.wisp_switch.is_some() && g.switch_at.is_none())
        && state
            .unit(Some(h))
            .is_some_and(|u| u.alive && u.movement.is_none())
}

/// The wisps at a tree another wisp sits in, not yet facing it, turn to its own
/// point at each update cycle, 0.6 rad at most, and take another tree at the
/// first that starts within 0.2 rad of it (SPEC-0029, "Night Elf: wisps on
/// trees"; c-SEA-4: wisp 42666 from 217.396957 to 217.486771; 43612 at once
/// at 95.335815, facing tree 8600).
/// PROVISIONAL: its second walk's searches are not made; a path of more than
/// its own place is not read.
pub(super) fn wisps_turn(state: &mut State) {
    let turning: Vec<(u32, u32)> = state
        .units
        .iter()
        .filter_map(|&h| {
            let g =
                get(state, h).filter(|g| g.switch_at.is_none() && g.wisp_held_at < state.ticks)?;
            state
                .unit(Some(h))
                .filter(|u| u.alive && u.movement.is_none())?;

            Some((h, g.wisp_switch?))
        })
        .collect();
    for (h, tree) in turning {
        let Some((d, rate)) = off_tree(state, h, tree) else {
            continue;
        };
        if f32::from_bits(d).abs() <= TREE_ANGLE {
            if let Some(mut g) = get(state, h) {
                g.switch_at = Some(state.ticks);
                set(state, h, Some(g));
            }
            wisp_switched(state, h);
            continue;
        }
        let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
            continue;
        };
        u.facing = movement::turned(u.facing, d, rate);
    }
}

/// Wisp `h`, at a tree another wisp sits in (`sit_on_tree`), takes another
/// tree; its old walk goes at its next update (c-SEA-4: wisp 43612 at
/// 95.335815, the old walk freed at 95.365799). Returns whether it
/// switched.
pub(super) fn wisp_switched(state: &mut State, h: u32) -> bool {
    let tick = state.ticks;
    let Some(mut g) =
        get(state, h).filter(|g| g.wisp_switch.is_some() && g.switch_at.is_some_and(|t| t <= tick))
    else {
        return false;
    };
    let held = g.wisp_switch;
    let standing = held.is_some_and(|t| is_tree(state, t))
        && state.unit(Some(h)).is_some_and(|u| u.movement.is_none());
    g.wisp_switch = None;
    g.switch_at = None;
    if !standing {
        set(state, h, Some(g));
        return false;
    }
    g.target = held;
    set(state, h, Some(g));
    take_another_tree(state, h, false);
    super::table::tree_switched(state, h, true);
    true
}

/// Whether worker `h` at `here` (relative) is within the two collision
/// sizes of drop-off `building`'s centre (c-SEA-4: ghoul 43414 at the
/// Necropolis at 101.452454, 7.000 cells against 196 + 31).
/// PROVISIONAL: read on this one.
pub(super) fn drop_off_reached(state: &State, h: u32, here: [u32; 2], building: u32) -> bool {
    let Some(b) = state.unit(Some(building)) else {
        return false;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let reach = drop_off_reach(state, h, building);
    squared(here, relative([b.x, b.y], min)) <= reach * reach
}

/// The reach of worker `h`'s walk back to drop-off `building`: both collision
/// sizes (SPEC-0029).
pub(super) fn drop_off_reach(state: &State, h: u32, building: u32) -> f32 {
    let collision = |h: u32| {
        state
            .unit(Some(h))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(0.0, |d| f32::from_bits(d.collision))
    };
    collision(h) + collision(building)
}

/// Worker `h` at its update: its work at a tree starting now, it is placed
/// again off ground another unit holds (`Harvest::place_due`). Returns
/// whether it moved.
pub(super) fn placed_at_work(state: &mut State, h: u32) -> bool {
    let tick = state.ticks;
    let Some(mut g) = get(state, h).filter(|g| g.place_due.is_some_and(|t| t <= tick)) else {
        return false;
    };
    g.place_due = None;
    set(state, h, Some(g));
    // Its walk stays (c-SEA-4: ghoul 43329's 71915, 71914 freed at
    // 149.303558 as without the placement).
    let Some(at) = super::widgets::placed_again(state, h) else {
        return false;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
        return false;
    };
    if (u.x, u.y) == at {
        return false;
    }
    (u.x, u.y) = at;
    if let Some(m) = u.movement.as_mut() {
        m.origin = relative([at.0, at.1], min);
        m.velocity = [0, 0];
    }
    true
}

/// The cost of worker `h`'s high-level search from `from` to building
/// point `to` (world), the building's blocks free as a node of the graph,
/// if within `limit`; the straight distance in cells without a pathing map
/// or a path (SPEC-0029, "Where the resources go").
/// PROVISIONAL: the limit is taken on the cost; the blocks freed are the
/// 3 x 3 round the point, as for a tree.
fn drop_off_cost(
    state: &mut State,
    h: u32,
    from: [u32; 2],
    to: [u32; 2],
    limit: f32,
) -> Option<f32> {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let cells = |p: [u32; 2]| {
        let r = relative(p, min);
        [mul(r[0], CELL), mul(r[1], CELL)]
    };
    let class = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(0, |t| crate::path::size_class(t.collision));
    let (s, g) = (cells(from), cells(to));
    let cost = match state.grid.as_mut() {
        Some(grid) => grid
            .with_free_around(g, |grid| {
                crate::path::high_level_path_cost(grid, s, g, class, 5000)
            })
            .map(|(_, cost)| cost as f32),
        None => None,
    };
    let cost = cost.unwrap_or_else(|| squared(from, to).sqrt() / 32.0);
    (cost <= limit).then_some(cost)
}

/// Whether a critter's move, a building's step or a mine's payment of this
/// tick comes after queue time `after`.
pub(super) fn later_queue_events(state: &State, after: u32) -> bool {
    let end = f32::from_bits(add(state.move_clock, crate::timers::TICK));
    let later = |at: u32| f32::from_bits(at) > f32::from_bits(after) && f32::from_bits(at) <= end;
    state.critters.values().any(|&(at, _)| later(at))
        || state.building_steps.iter().any(|&(at, _)| later(at))
        || state.blight_checks.iter().any(|&(at, _)| later(at))
        || state
            .paying
            .values()
            .any(|p| p.expiry.is_some_and(later) || p.joining.iter().any(|&(_, at)| later(at)))
}
