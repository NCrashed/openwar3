//! Orders of units and their movement on open ground (SPEC-0018, part 1,
//! and SPEC-0019).
//!
//! An ordered unit is updated every 6 ticks from the order on. At an
//! update it stops when it is within 0.49 cells of 32 (15.68) of the
//! target point; otherwise its heading turns towards the target by at most
//! `turnRate`, and once the heading of the update before was within
//! `propWin` of the target's direction it moves along the new heading at
//! `spd` until the next update. Its position advances every tick from the
//! position at the update by the time passed, relative to the world's
//! lower left corner, in the arithmetic of SPEC-0004. Its facing follows
//! the heading at the pace of its `orientInterp` (SPEC-0013), also after
//! it has stopped.
//!
//! Orders (SPEC-0019): `move`, `patrol` (between the target and where the
//! order was given), `attack` and `smart` to a point (like `move`), `attack`
//! on a target (stand for the reaction delay, then walk until the target
//! passes the range test, then turn until the heading is within 0.2
//! radians of the target and attack), `stop` and `holdposition` (end the
//! motion at once). Other new orders given to a unit that is moving take
//! effect at its next update, and its first motion comes a tick late.
//!
//! On a map with a pathing map, point orders and patrols go round its
//! obstacles and other units by the paths of SPEC-0020 and SPEC-0021
//! (`game::follow`). Positions, headings and velocities follow the
//! movement arithmetic of SPEC-0018, and all units share one update cycle.
//!
//! Attackers walk to their goal points by the same paths, a new one at
//! every new goal, searched to the target up to the attack range
//! (SPEC-0019).
//!
//! PROVISIONAL: the arrival test compares squared distances in cells
//! (SPEC-0018, open question 1).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

use ow3_jass::semantics::Value;
use ow3_jass::vm::{NativeFn, Vm};
use ow3_math::natives::{arc_cosine, cos, sin, sqrt};
use ow3_math::{add, div, floor, i2r, mul, sub};

use super::{Object, State, follow, handle, integer, real, string};
use crate::random::REACTION;

/// Order ids that `GetUnitCurrentOrder` gives (SPEC-0019).
pub const ORDER_SMART: i32 = 851_971;
pub const ORDER_ATTACK: i32 = 851_983;
pub const ORDER_MOVE: i32 = 851_986;
pub const ORDER_PATROL: i32 = 851_991;
/// Ticks between updates of a unit.
const UPDATE: u64 = 6;
/// The ticks of the update cycle, the same for all units, are those equal
/// to `PHASE` modulo `UPDATE` from `FIRST_UPDATE` on (SPEC-0018, "Phase
/// from the start of the game": 7, 13, 19, ...; tick 1 is the first tick
/// after `main`).
const PHASE: u64 = 1;
const FIRST_UPDATE: u64 = 7;
/// The tick of the melee AI's first pass, at 0.1.
const AI_FIRST_PASS: u64 = 21;

/// 0.0300000012 (one unit in the last place above the nearest float to
/// 0.03): the time of the first update of the cycle and its period
/// (SPEC-0018, "Order within an update tick").
pub(super) const UPDATE_STEP: u32 = 0x3CF5_C290;

/// At an update tick, the time `U` of the update cycle for it, else
/// `None`. `U` is 0.03 for the first update and 0.03 more for each next;
/// an update runs in the tick whose queue interval holds its `U`
/// (`clock(k) < U <= clock(k + 1)`), so as `U` moves ahead of the clock
/// the updates fall a tick later now and then (SPEC-0018).
pub(super) fn update_time(state: &mut State) -> Option<u32> {
    state.update_now = false;
    let next = next_update_time(state)?;
    state.update_time = next;
    state.update_now = true;
    state.last_update_tick = state.ticks;
    // The update cycles are numbered from 1 (SPEC-0018).
    state.update_cycle += 1;
    let cycle = state.update_cycle;
    state.budget.cycle(cycle);
    Some(next)
}

/// Whether this tick's update cycle is still to come, before [`update_time`].
pub(super) fn update_due(state: &State) -> bool {
    next_update_time(state).is_some()
}

/// `update_due` at an impact, which may come before the tick's step moves the
/// clock on (`step`).
fn impact_update_due(state: &State) -> bool {
    if state.stepped == state.ticks {
        update_due(state)
    } else {
        coming_update_time(state).is_some()
    }
}

fn next_update_time(state: &State) -> Option<u32> {
    if state.ticks < FIRST_UPDATE {
        return None;
    }
    let next = if state.update_time == 0 {
        UPDATE_STEP
    } else {
        add(state.update_time, UPDATE_STEP)
    };
    let end = add(state.move_clock, crate::timers::TICK);
    if real_of(next) > real_of(end) {
        return None;
    }
    Some(next)
}

/// The time `U` of the update cycle of the coming tick, if it has one, as
/// [`update_time`] will find it there (SPEC-0018).
pub(super) fn coming_update_time(state: &State) -> Option<u32> {
    let ticks = state.ticks + 1;
    if ticks < FIRST_UPDATE {
        return None;
    }
    let next = if state.update_time == 0 {
        UPDATE_STEP
    } else {
        add(state.update_time, UPDATE_STEP)
    };
    let clock = if ticks > 1 {
        add(state.move_clock, crate::timers::TICK)
    } else {
        state.move_clock
    };
    let end = add(clock, crate::timers::TICK);
    (real_of(next) <= real_of(end)).then_some(next)
}

/// The tick of the next update cycle after this tick: the first whose
/// queue interval holds the next `U` (SPEC-0018).
pub(super) fn next_update_tick(state: &State) -> u64 {
    let next = add(state.update_time, UPDATE_STEP);
    let mut tick = state.ticks + 1;
    let mut end = add(
        add(
            add(state.move_clock, crate::timers::TICK),
            crate::timers::TICK,
        ),
        crate::timers::TICK,
    );
    while real_of(next) > real_of(end) && tick < state.ticks + 12 {
        tick += 1;
        end = add(end, crate::timers::TICK);
    }
    tick
}

/// The first update after `tick`: updates come before the script's timers
/// in a tick, so an order given at an update tick waits for the next.
pub(super) fn next_update_after(tick: u64) -> u64 {
    let next = tick + UPDATE - (tick + UPDATE - PHASE) % UPDATE;
    next.max(FIRST_UPDATE)
}

/// Makes a newly accepted order eligible for the update whose queue boundary
/// has not run yet in this tick. Scheduled critter wanders can become due
/// immediately before that boundary (c-SEA-1: nsea 9596 at 9.509405).
pub(super) fn ordered_before_update(state: &mut State, h: u32) {
    // Not one given among the updates themselves (`order`).
    if state.among_updates {
        return;
    }
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(movement) = u.movement.as_mut()
    {
        movement.next_update = state.ticks;
    }
}

/// 1/32: distances of the movement are taken in cells of 32 (SPEC-0018).
pub(super) const CELL: u32 = 0x3D00_0000;
/// The arrival radius of a walk back to an acquisition's point in cells
/// (1.5625, 50 world units).
pub(super) const BACK_REACH: u32 = 0x3FC8_0000;
/// The arrival radius of a point move in cells (0.49, 15.68 world units).
const ARRIVAL: u32 = 0x3EFA_E148;
/// The reach of the group order on the captain unit (SPEC-0027), in
/// `State::captain_walkers`; the walk with it renews its goal 165 updates later
/// than the others.
pub(super) const GROUP_CAPTAIN_REACH: u32 = ARRIVAL;
/// The step at which a walk that makes no progress ends (hub #14: the
/// first about 0.02 s after it is made, then 11 more 0.03 s apart).
const WALK_GIVES_UP: u32 = 12;
/// The time from a holding unit's step after its dropped target to its fade
/// (0.5 s).
const HOLD_FADE_STEP: u32 = 0x3F00_0000;
/// A unit attacks once its heading is this close to its target (radians).
const ATTACK_ANGLE: f32 = 0.2;
/// AttackHalfAngle: a target further off the facing than this is faced
/// before the swing (SPEC-0019).
const ATTACK_HALF_ANGLE: f32 = 0.5;
const PI: u32 = 0x4049_0FDB;
const TWO_PI: u32 = 0x40C9_0FDB;
const ONE: u32 = 0x3F80_0000;
/// pi / 180.
const DEGREES: u32 = 0x3C8E_FA35;
const SIGN: u32 = 0x8000_0000;

fn real_of(bits: u32) -> f32 {
    f32::from_bits(bits)
}

/// `angle` moved into 0..2 pi.
fn normal(angle: u32) -> u32 {
    let mut a = angle;
    while real_of(a) < 0.0 {
        a = add(a, TWO_PI);
    }
    while real_of(a) >= real_of(TWO_PI) {
        a = sub(a, TWO_PI);
    }
    a
}

/// The stored heading of an update, wrapped into `0..2 pi` when outside
/// it by the `fmod` of SPEC-0004 (`c-RXI-1`: peasant 0 at 1069, 6.684936 -> 3ecdb265).
fn wrapped(angle: u32) -> u32 {
    if (0.0..real_of(TWO_PI)).contains(&real_of(angle)) {
        return angle;
    }
    if real_of(angle) < 0.0 {
        return add(angle, TWO_PI);
    }
    ow3_math::fmod(angle, TWO_PI)
}

/// What a unit was told to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// `move`, `smart` and `attack` to a point.
    Point,
    /// Between the target point and `home`, where the order was given.
    Patrol { home: [u32; 2] },
    /// `attack` on a unit, destructable or item.
    Attack { target: u32 },
    /// Build a building of `type_id` at the target point (SPEC-0026).
    Build { type_id: i32 },
    /// Build the building just started: the worker stays.
    Repair { building: u32 },
    /// Walk to a building under construction and go on building it.
    Resume { building: u32 },
    /// Follow an allied unit (SPEC-0019): `from` is where the follower
    /// stood when ordered (relative to the world's lower left corner) and
    /// `start_gap` the gap between the two then, edge to edge.
    Follow {
        leader: u32,
        from: [u32; 2],
        start_gap: u32,
        /// It stands in the follow range (its order goes on).
        standing: bool,
    },
    /// Walk to a gold mine or tree to gather from it (SPEC-0029).
    Gather { target: u32 },
    /// Carry a load to a building that takes it.
    Return { building: u32 },
    /// Walk to an Orc Burrow and go in (SPEC-0055).
    Board { building: u32 },
    /// Stand at a mine or tree and gather (or wait at the mine).
    Work { target: u32 },
    /// Walk into the range of an ability on `target` to cast it
    /// (SPEC-0035).
    Cast { target: u32 },
    /// Walk into the range of an ability on the order point to cast it
    /// (SPEC-0043).
    CastAt,
    /// Turn to an item on the ground, walking into its reach first, and
    /// pick it up (c-SBQ-1).
    PickUp { item: u32 },
    /// Walk within DropItemRange of the order point and drop the carried
    /// `item` there (c-SBR-1).
    Drop { item: u32 },
}

/// The order id of a worker building (`repair`, SPEC-0026).
pub const ORDER_REPAIR: i32 = 852_024;
/// A worker starts its building within this squared distance of the
/// building's position, in world units (100, SPEC-0026).
const BUILD_REACH_SQUARED: f32 = 10_000.0;
/// A worker starts its building facing it within this angle (0.2).
const FACING_SITE: u32 = 0x3E4C_CCCD;

/// A unit following an order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moving {
    pub(super) order: Order,
    /// The id `GetUnitCurrentOrder` gives.
    pub(super) order_id: i32,
    /// The point walked to (for an attack, where the target stood at the
    /// last update).
    target: [u32; 2],
    /// The direction of motion, in radians.
    pub(super) heading: u32,
    /// The tick of the next update.
    pub(super) next_update: u64,
    /// A newly produced melee-AI worker whose first reassignment commits
    /// on the preceding movement tick.
    pub(super) ai_worker_produced: bool,
    /// Moving since the heading came within the propulsion window.
    walking: bool,
    /// The committed position, relative to the world's lower left corner,
    /// the velocity in world units per second and the movement clock at
    /// the commit (SPEC-0018, "Movement arithmetic").
    pub(super) origin: [u32; 2],
    pub(super) velocity: [u32; 2],
    since: u32,
    /// The step of the facing (SPEC-0013), which grows to its maximum.
    pub(super) facing_step: u32,
    /// Done: only the facing still turns towards the heading.
    pub(super) arrived: bool,
    /// It arrived by giving up, with the mark of reach (SPEC-0025,
    /// "Blocked units").
    gave_up: bool,
    /// A new order came while the unit was moving: it starts again from
    /// standing at the next update.
    restart: bool,
    /// The first tick of motion after a restart is lost.
    skip: bool,
    /// A standing initial melee-AI reassignment tests propulsion after its
    /// turn at the next update.
    ai_standing: bool,
    /// Its order replaced a movement the unit had (`order`).
    replaced: bool,
    /// A moving initial melee-AI reassignment, or a builder the AI released
    /// from its finished building, stands for the whole next
    /// update, not merely the lost movement tick of an ordinary restart.
    pub(super) ai_restart: bool,
    /// That restart walks on by the turn window (`ai_reassigned`).
    pub(super) ai_restart_walks: bool,
    /// Its last update's turn was cut to its turn rate.
    pub(super) turn_clamped: bool,
    /// A reserved Undead AI builder keeps its outward order but stands at
    /// its assignment pose until the corresponding construction boundary.
    ai_held: bool,
    /// A point order of a player stopped it: it stops after the motion
    /// of the next tick (SPEC-0019).
    stop_after_step: bool,
    /// The call of a missile's impact stopped it: it stands from the next
    /// tick, where it is then (SPEC-0019; c-RZJ-1: gnoll 13 at 1019).
    halt_next: bool,
    /// The tick the reaction delay counts from, the delay in seconds and
    /// the earliest tick of the update that may act: the unit acts on the
    /// order from its first update after both.
    reaction: Option<(u64, u32, u64)>,
    /// The end of the reaction delay of an attack taken at an acquisition
    /// or a call for help, on the timer queue (SPEC-0019): the unit takes
    /// its goal in the tick that holds it.
    reaction_end: Option<u32>,
    /// The goal was taken at the end of the reaction delay: the first
    /// update keeps it and starts the countdown of its renewal from there.
    goal_taken: bool,
    /// The goal is the place a backswing-end check faced the target at:
    /// the first update keeps it (SPEC-0019).
    faced: bool,
    /// A chase goal taken at a backswing end: the cluster's first update
    /// compares it with the target by 2 x 2 squares (SPEC-0019).
    follow_check: bool,
    /// The new goal after a swing comes at the first update from this tick
    /// on (SPEC-0019).
    renew_at: Option<u64>,
    /// That renewal is the expiry of a cooldown from before this attack.
    renew_cooldown: bool,
    /// An attack ordered by a script: the update at which the unit acts
    /// cannot start its swing yet (SPEC-0019, "When it starts").
    swing_waits: bool,
    /// Updates until an attacker renews its goal point; `None` before
    /// the first goal of a chase.
    chase: Option<u32>,
    /// The earliest tick of the first swing of an attack ordered by a
    /// script: the update after the one at which the unit acted.
    swing_gate: Option<u64>,
    /// The next goal of a resumed chase comes with an update standing.
    renew_stands: bool,
    /// The point the last update steered to, for the trace.
    pub(super) aim: [u32; 2],
    /// An attack taken by a check with its target in reach: no reach
    /// limit, it only turns to the target and arrives (SPEC-0019; c-SAK-1:
    /// the Mountain King on gnoll 16 at 3616).
    unlimited: bool,
    /// A move to a point that takes up an attack on this target when it
    /// is done (SPEC-0040, the end of a Wind Walk's fade).
    then_attack: Option<u32>,
    /// A creep's move to where its target died arrived: it stands and
    /// turns to this point (relative), then the order ends (SPEC-0030).
    face_point: Option<[u32; 2]>,
    /// A helper in reach of the building it turns to, its help to start
    /// when it faces it (hub #13).
    help: Option<u32>,
    /// Its walk was made again (an Earthquake's slow): at the end of its next
    /// update its path is searched to the target's place then (hub #10).
    remade: bool,
    /// Whether that remade walk searches its path anew; a slow renewed at a
    /// later action keeps its path (c-SBW-1: kobold 5 at 4.80, hub #10).
    remade_search: bool,
    /// A drop order stood within DropItemRange at its last update: it
    /// drops at this one (c-SBR-1: stopped at 9.599, dropped at 9.629385).
    /// The walk it is on (its `given`), where it stood when it was made
    /// and its updates on it so far (hub #14: a walk that never moves ends
    /// at its 12th step).
    walk_steps: Option<(u64, [u32; 2], u32)>,
    drop_ready: bool,
    /// The number of the order, counted over the game: units are handled
    /// newest order first (SPEC-0021).
    pub(super) given: u64,
}

impl Moving {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        // (Its place keeps its time: `passed_step`.)
        super::wrap::back_opt(&mut self.reaction_end, by);
    }
}

impl Moving {
    /// It walks back to its guard point (`attack_moves`): as idle for
    /// acquisitions and calls for help.
    fn going_back(&self) -> bool {
        self.order == Order::Point && self.order_id == 0
    }

    /// Whether the order is still on.
    pub fn ordered(&self) -> bool {
        !self.arrived
    }

    /// Whether the unit gathers (SPEC-0029): walks to its mine or tree,
    /// works there or carries a load back.
    pub(super) fn gathering(&self) -> bool {
        !self.arrived
            && matches!(
                self.order,
                Order::Gather { .. } | Order::Return { .. } | Order::Work { .. }
            )
    }

    /// Whether the unit moves now, for its animation.
    pub fn walking(&self) -> bool {
        !self.arrived && self.walking
    }

    /// The point walked to.
    pub fn target_point(&self) -> [u32; 2] {
        self.target
    }

    /// The id of the order while it is on.
    /// Whether it follows a unit standing in the follow range (SPEC-0019).
    pub fn follower_stands(&self) -> bool {
        !self.arrived && matches!(self.order, Order::Follow { standing: true, .. })
    }

    /// The id of its order, also once it ended.
    pub(super) fn last_order_id(&self) -> i32 {
        self.order_id
    }

    pub fn order_id(&self) -> i32 {
        if self.arrived { 0 } else { self.order_id }
    }

    /// The target of the attack order while it is on.
    pub fn target(&self) -> Option<u32> {
        match self.order {
            Order::Attack { target } if !self.arrived => Some(target),
            _ => None,
        }
    }
}

/// The position `p` relative to the world's lower left corner `min`.
pub(super) fn relative(p: [u32; 2], min: [u32; 2]) -> [u32; 2] {
    [add(p[0], min[0] ^ SIGN), add(p[1], min[1] ^ SIGN)]
}

pub(super) fn absolute(r: [u32; 2], min: [u32; 2]) -> [u32; 2] {
    [sub(r[0], min[0] ^ SIGN), sub(r[1], min[1] ^ SIGN)]
}

/// 0.0001: shorter clock differences count as none.
const NO_TIME: u32 = 0x38D1_B717;
/// Vectors and angles this small count as 0 (0.00001).
const NO_LENGTH: u32 = 0x3727_C5AC;
/// Below this speed the stored heading is kept (0.0000004).
const STILL: u32 = 0x34D6_BF95;
/// Turns this small count as none (0.0000002).
const NO_TURN: u32 = 0x3456_BF95;

/// The movement clock time from `since` to `clock`, 0 below 0.0001.
fn elapsed(clock: u32, since: u32) -> u32 {
    let e = super::wrap::passed_step(clock, since);
    if real_of(e).abs() < real_of(NO_TIME) {
        0
    } else {
        e
    }
}

impl Moving {
    /// The position at movement clock `clock`: the committed one moved on
    /// by the velocity.
    pub(super) fn position(&self, clock: u32) -> [u32; 2] {
        let e = elapsed(clock, self.since);
        [
            add(self.origin[0], mul(self.velocity[0], e)),
            add(self.origin[1], mul(self.velocity[1], e)),
        ]
    }

    /// Commits the position at `clock`.
    pub(super) fn commit(&mut self, clock: u32) {
        self.origin = self.position(clock);
        self.since = clock;
    }

    /// An order without the loss of its first tick of motion.
    pub(super) fn first_step_kept(&mut self) {
        self.skip = false;
        self.restart = false;
    }

    /// Puts the unit at `at` (relative) from movement clock `clock` on, its
    /// velocity kept (a worker pushed aside, SPEC-0029).
    pub(super) fn put(&mut self, at: [u32; 2], clock: u32) {
        self.origin = at;
        self.since = clock;
    }
}

/// The angle of vector (`x`, `y`) in `0..2 pi`, through `acos` and `sqrt`
/// of the engine (SPEC-0018).
pub(super) fn angle(x: u32, y: u32) -> u32 {
    let len = sqrt(add(mul(x, x), mul(y, y)));
    if real_of(len).abs() <= real_of(NO_LENGTH) {
        return 0;
    }
    let a = arc_cosine(div(x, len));
    if real_of(a).abs() <= real_of(NO_LENGTH) {
        0
    } else if real_of(y) < 0.0 {
        sub(TWO_PI, a)
    } else {
        a
    }
}

/// The heading of a unit at an update, and the turn `d` towards `target`
/// (SPEC-0018, steps 1 and 2).
fn heading_and_turn(m: &Moving, target: [u32; 2]) -> (u32, u32) {
    heading_and_turn_from(m.origin, m.velocity, m.heading, target)
}

/// The same of a place, a velocity and a stored heading.
fn heading_and_turn_from(
    origin: [u32; 2],
    velocity: [u32; 2],
    heading: u32,
    target: [u32; 2],
) -> (u32, u32) {
    let [vx, vy] = velocity;
    let speed = sqrt(add(mul(vx, vx), mul(vy, vy)));
    let h = if real_of(speed) < real_of(STILL) {
        heading
    } else {
        angle(vx, vy)
    };
    let a = angle(sub(target[0], origin[0]), sub(target[1], origin[1]));
    let mut d = super::facing::angle_difference(a, h);
    if real_of(d).abs() < real_of(NO_TURN) {
        d = 0;
    }
    (h, d)
}

/// An update of a captain's agent towards `target`, as a unit's (`motion`):
/// its new velocity and heading. The turn is added to the heading it had
/// (c-SEA-4: the Human agent standing at 171.891586 and 171.921524, headings
/// 4032a4ec and 4032a482).
pub(super) fn agent_motion(
    origin: [u32; 2],
    velocity: [u32; 2],
    heading: u32,
    target: [u32; 2],
    speed: u32,
    turn_rate: u32,
    window: u32,
) -> ([u32; 2], u32) {
    let (h, d) = heading_and_turn_from(origin, velocity, heading, target);
    let moves = real_of(d).abs() < real_of(window) && real_of(speed) > 0.0;
    let h = if real_of(d).abs() <= real_of(turn_rate) {
        add(h, d)
    } else if real_of(d) > 0.0 {
        add(h, turn_rate)
    } else {
        add(h, turn_rate ^ SIGN)
    };
    if !moves {
        return ([0, 0], wrapped(h));
    }
    let [vx, vy] = velocity;
    let w = [mul(speed, cos(h)), mul(speed, sin(h))];
    let [vx, vy] = [add(vx, sub(w[0], vx)), add(vy, sub(w[1], vy))];
    let len = sqrt(add(mul(vx, vx), mul(vy, vy)));
    let v = if real_of(len) > real_of(speed) {
        let k = mul(speed, div(ONE, len));
        [mul(vx, k), mul(vy, k)]
    } else {
        [vx, vy]
    };
    (v, angle(v[0], v[1]))
}

/// An update of a unit's motion towards `target` (SPEC-0018, steps 1 to
/// 5): the heading turns by at most `turn_rate`, and the unit moves at
/// `speed` when it may and the turn was within the propulsion window
/// `window`, its velocity limited to `limit`. Whether it moves.
fn motion(
    m: &mut Moving,
    target: [u32; 2],
    may_move: bool,
    speed: u32,
    limit: u32,
    turn_rate: u32,
    window: u32,
) -> bool {
    let (h, d) = heading_and_turn(m, target);
    m.aim = target;
    let moves = may_move && real_of(d).abs() < real_of(window) && real_of(speed) > 0.0;
    m.turn_clamped = real_of(d).abs() > real_of(turn_rate);
    let h = if real_of(d).abs() <= real_of(turn_rate) {
        add(h, d)
    } else if real_of(d) > 0.0 {
        add(h, turn_rate)
    } else {
        add(h, turn_rate ^ SIGN)
    };
    let wanted = m.velocity_before(h, speed);
    m.velocity = [0, 0];
    m.heading = wrapped(h);
    if moves {
        let [vx, vy] = wanted;
        let q = add(mul(vx, vx), mul(vy, vy));
        if real_of(q).abs() >= real_of(NO_TURN) {
            // Limited to the unit's own speed (SPEC-0018, step 5; a group's
            // speed does not change the limit, SPEC-0025): the approximate
            // cosine and sine make it a little longer.
            let len = sqrt(q);
            m.velocity = if real_of(len) > real_of(limit) {
                let k = mul(limit, div(ONE, len));
                [mul(vx, k), mul(vy, k)]
            } else {
                [vx, vy]
            };
            // The stored heading is the angle of the limited velocity,
            // with its own length (SPEC-0018, verification 5).
            m.heading = angle(m.velocity[0], m.velocity[1]);
        }
    }
    m.walking = moves;
    moves
}

impl Moving {
    /// The velocity wanted along heading `h` at `speed`, from the current
    /// one, before the limit.
    fn velocity_before(&self, h: u32, speed: u32) -> [u32; 2] {
        let [vx, vy] = self.velocity;
        let w = [mul(speed, cos(h)), mul(speed, sin(h))];
        [add(vx, sub(w[0], vx)), add(vy, sub(w[1], vy))]
    }
}

/// Where unit `h` is at the start of this tick: its last commit moved on by
/// its velocity to the movement clock (SPEC-0019, the goal of a chase).
fn tick_start_position(state: &State, h: u32) -> Option<[u32; 2]> {
    match state.objects.get(&h)? {
        Object::Unit(u) => {
            let min = [state.world_bounds[0], state.world_bounds[1]];
            Some(
                u.movement
                    .map_or([u.x, u.y], |m| absolute(m.position(state.move_clock), min)),
            )
        }
        _ => position_of(state, h),
    }
}

/// Where a widget stands.
pub(super) fn position_of(state: &State, widget: u32) -> Option<[u32; 2]> {
    match state.objects.get(&widget)? {
        Object::Unit(u) => Some([u.x, u.y]),
        Object::Destructable(d) => Some([d.x, d.y]),
        Object::Item(i) if i.carried_by.is_none() => Some([i.x, i.y]),
        Object::Item(_) => None,
        _ => None,
    }
}

/// The movement clock of a captain's order under way: the whole second of its
/// check, else this tick's clock, also before the tick's step (c-SEA-4: the
/// Undead members stopped at 220.575348, not at the clock before it).
pub(super) fn order_clock(state: &State) -> u32 {
    match state.captain_second {
        Some(second) => second,
        None => order_tick_end(state),
    }
}

/// This tick's clock, also before the tick's step: the queue time of a captain's order,
/// that of a whole second's check too.
pub(super) fn order_tick_end(state: &State) -> u32 {
    if state.stepped != state.ticks {
        add(state.move_clock, crate::timers::TICK)
    } else {
        state.move_clock
    }
}

/// The place of `widget` at the captain's order under way: at a whole
/// second's check a walking unit's at the second itself (c-SEA-4: murloc
/// 36720 at (2564.553, -8412.701) at 181.0).
pub(super) fn position_at_order(state: &State, widget: u32) -> Option<[u32; 2]> {
    if let (Some(second), Some(m)) = (
        state.captain_second,
        state.unit(Some(widget)).and_then(|u| u.movement),
    ) && m.velocity != [0, 0]
    {
        let min = [state.world_bounds[0], state.world_bounds[1]];
        return Some(absolute(m.position(second), min));
    }
    position_of(state, widget)
}

/// The key of the movement unit `h` stores now: the one its after-swing
/// movement took at the backswing's end, else the next.
pub(super) fn next_given(state: &mut State, h: u32) -> u64 {
    let reserved = match state.objects.get_mut(&h) {
        Some(Object::Unit(u)) => u.entries.reserved_given.take(),
        _ => None,
    };
    reserved.unwrap_or_else(|| {
        state.orders_given += 1;
        state.orders_given
    })
}

/// Gives unit `h` an order towards `target`; false for a unit that cannot
/// follow it. A unit that is moving takes the order at its next update.
fn order(state: &mut State, h: u32, order: Order, order_id: i32, target: [u32; 2]) -> bool {
    order_held(state, h, order, order_id, target, true)
}

/// The same; without `hold` a move leaves the cooldown of a ranged attack alone.
fn order_held(
    state: &mut State,
    h: u32,
    order: Order,
    order_id: i32,
    target: [u32; 2],
    hold: bool,
) -> bool {
    let taken = order_given(state, h, order, order_id, target);
    if taken && hold && order_id == ORDER_MOVE {
        let q = state.event_time.unwrap_or_else(|| state.timers.time());
        move_hold(state, h, q);
    }
    // A new order arms the hero's automatic Carrion Beetles check
    // (SPEC-0041); an acquisition is none.
    if taken && order_id != 0 && !state.beetles_quiet {
        super::cast::beetles_arm(state, h);
    }
    taken
}

fn order_given(state: &mut State, h: u32, order: Order, order_id: i32, target: [u32; 2]) -> bool {
    state.ensnared_wood.remove(&h);
    // Any new order ends a move to the captain object (`State::captain_walkers`).
    state.captain_walkers.remove(&h);
    let tick = state.ticks;
    let clock = state.move_clock;
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(Object::Unit(u)) = state.objects.get(&h) else {
        return false;
    };
    let speed = state.data.units.get(&u.type_id).map_or(0, |t| t.speed);
    let attack = matches!(order, Order::Attack { .. });
    if !u.alive || (real_of(speed) <= 0.0 && !attack && !state.data.units.is_empty()) {
        return false;
    }
    // Any other order ends a hold position; an attack the unit took on its
    // own does not (c-SBI-1: grunt 4 holding while it fought).
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && !(attack && order_id == 0)
    {
        u.holding = false;
    }
    let Some(Object::Unit(u)) = state.objects.get(&h) else {
        return false;
    };
    let busy = u.movement.filter(|m| m.ordered());
    state.quiet_paths.remove(&h);
    let given = u.entries.reserved_given.unwrap_or(state.orders_given + 1);
    // Among the updates themselves a new walk comes ahead of the turns left, so it waits
    // for the next ones (c-SEA-4: the Orc group sent home by the missile's hit of
    // 308.684458 searches at 308.714453).
    let from = if state.among_updates {
        state.ticks + 1
    } else {
        0
    };
    let moving = match busy {
        // Taken at the next update, which the unit keeps.
        Some(m) => Moving {
            order,
            order_id,
            target,
            restart: (m.walking && !state.regrouping) || m.restart,
            // A walk that ended at its waypoint is no movement to replace: the
            // unit turns first as one that stood (c-SEA-4: wisp 33184 turned to
            // its waypoint at 62.094090, its mine order's velocity set at
            // 62.154).
            replaced: !state.paths.get(&h).is_some_and(|p| p.at_waypoint()),
            reaction: None,
            reaction_end: None,
            goal_taken: false,
            faced: false,
            follow_check: false,
            renew_at: None,
            renew_cooldown: false,
            chase: None,
            renew_stands: false,
            given,
            swing_gate: None,
            swing_waits: false,
            unlimited: false,
            then_attack: None,
            face_point: None,
            help: None,
            remade: false,
            remade_search: false,
            walk_steps: None,
            drop_ready: false,
            ai_held: false,
            next_update: m.next_update.max(from),
            ..m
        },
        None => Moving {
            order,
            order_id,
            target,
            replaced: false,
            // The stored heading of a unit whose facing still turns to it
            // (c-RXR-1: troll 16 kept 2.535097 through its attacks).
            heading: u.movement.map_or(u.facing, |m| m.heading),
            // At the next update batch: the batches drift against a fixed
            // phase (c-RXD-1: creep 7, an order at 7081, its first update
            // at 7082).
            // Given before this tick's batch it takes part in it (c-SEA-4:
            // peasant 42087's tree order of its AI at 190.098724, its velocity
            // set in the update of that tick).
            next_update: if state.updates_started == tick {
                tick + 1
            } else {
                tick
            },
            ai_worker_produced: false,
            walking: false,
            // From the finer position its movement left, while it still holds
            // (c-SEA-2: critter 9741 from 98.947632 at 83.437).
            origin: u
                .rel
                .filter(|&r| absolute(r, min) == [u.x, u.y])
                .unwrap_or_else(|| relative([u.x, u.y], min)),
            velocity: [0, 0],
            since: clock,
            // The turn of its facing goes on through a new order (c-SEA-4: the
            // Blood Mage at 193.292084, its step 0.000088 going on to
            // 0.040088).
            facing_step: u.movement.map_or(0, |m| m.facing_step),
            arrived: false,
            gave_up: false,
            restart: false,
            skip: false,
            ai_standing: false,
            ai_restart: false,
            ai_restart_walks: false,
            turn_clamped: false,
            ai_held: false,
            stop_after_step: false,
            halt_next: false,
            reaction: None,
            reaction_end: None,
            goal_taken: false,
            faced: false,
            follow_check: false,
            renew_at: None,
            renew_cooldown: false,
            chase: None,
            renew_stands: false,
            given,
            swing_gate: None,
            swing_waits: false,
            aim: [0, 0],
            unlimited: false,
            then_attack: None,
            face_point: None,
            help: None,
            remade: false,
            remade_search: false,
            walk_steps: None,
            drop_ready: false,
        },
    };
    next_given(state, h);
    // The order that took this target, kept through re-orders on it
    // (c-RZH-1: footmen 1 and 3 took creep 7 at 1103, 1 first) and lost
    // with another order (the hero took creep 10 again at 5383).
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        match order {
            Order::Attack { target: t } => {
                if u.target_taken.is_none_or(|(old, _)| old != t) {
                    u.target_taken = Some((t, given));
                }
            }
            _ => u.target_taken = None,
        }
    }
    // A new order takes the unit out of its group.
    for cluster in &mut state.clusters {
        cluster.keep(|m| m != h);
    }
    // A new path is searched at the next update (SPEC-0020); in the new
    // layout of a queued group the members keep theirs until their places
    // are laid out (SPEC-0025, "When a member searches again").
    if !state.regrouping {
        // The AI's harvest order drops the path; the fresh search is a
        // reassigned one (c-SEA-1: peon 11089 passes the standing 11229 at
        // 0.12).
        if state.table.ai_harvest_reassigning && state.paths.contains_key(&h) {
            state.ai_reassigned_fresh.insert(h);
        }
        state.drop_path(h);
        state.member_places.remove(&h);
    }
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.movement = Some(moving);
        u.attack = None;
        u.turn = None;
        u.casting = None;
    }
    if !state.moving.contains(&h) {
        state.moving.push(h);
    }
    true
}

/// Units ordered to a point together (SPEC-0025, "Clusters"), walking in
/// formation along one path.
#[derive(Clone, Debug, PartialEq)]
pub struct Cluster {
    /// In the order of the units in the order.
    pub(super) members: Vec<u32>,
    /// The order point.
    goal: [u32; 2],
    /// The tick of the first update.
    first: u64,
    /// The members' positions at the order, in cells: the first update
    /// lays the cluster out from them (c-RTW-3 tick 5497).
    at_order: Vec<[u32; 2]>,
    /// The position, in cells, of the member nearest the goal as it was at
    /// the order: the formation angle starts there (SPEC-0025).
    lead: Option<[u32; 2]>,
    /// The waypoints in cells relative to the world corner, from the
    /// first update on, and the current one.
    waypoints: Vec<[u32; 2]>,
    current: usize,
    /// The formation angle and the members' offsets from the waypoint,
    /// in cells.
    angle: u32,
    offsets: Vec<[u32; 2]>,
    /// Updates since a member arrived while others were not near.
    stall: u32,
    /// The countdown that suspends the hold rule (SPEC-0025, "Members that
    /// wait for their rank to pass").
    countdown: u32,
    /// Updates of the cluster so far, and the members that have walked
    /// (SPEC-0025, "Members in each other's searches").
    updates: u32,
    walked: std::collections::BTreeSet<u32>,
    /// A member reached its place at the last waypoint of a walk to the captain's
    /// unit and left the list here: the others keep to their own speeds.
    first_in: bool,
}

impl Cluster {
    /// Whether waypoints are left after the one its members walk to.
    fn on_its_way(&self) -> bool {
        self.current + 1 < self.waypoints.len()
    }

    /// Keeps the members `keep` says, each with its offset (the offsets,
    /// once laid out, go by the members' places in the list).
    fn keep(&mut self, keep: impl Fn(u32) -> bool) {
        let kept: Vec<bool> = self.members.iter().map(|&m| keep(m)).collect();
        if self.offsets.len() == kept.len() {
            let mut flags = kept.iter();
            self.offsets.retain(|_| *flags.next().unwrap_or(&true));
        }
        let mut flags = kept.iter();
        self.members.retain(|_| *flags.next().unwrap_or(&true));
    }
}

/// What a cluster tells a member at an update: whether it waits, the
/// group's speed if there is one, whether its place is at the last
/// waypoint, and the number of members.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Control {
    held: bool,
    speed: Option<u32>,
    last: bool,
    size: usize,
}

/// Units whose distance in cells, taken to its integer part, is at most
/// this many are in one cluster.
const CLUSTER_DISTANCE: f32 = 40.0;

/// A point order to `units` together (SPEC-0025): each takes it as a point
/// order, and those that did are split into clusters that walk in
/// formation. Whether any took it.
///
/// PROVISIONAL: the distance of the clusters is the straight one (units
/// with hierarchical paths use a path distance, open question 4), each
/// member keeps its own speed (part 2 of the spec) and finds its own
/// path, and the members walk to the order point plus their offsets (the
/// cluster's waypoints are not followed).
pub(super) fn group_point_order(
    state: &mut State,
    units: &[u32],
    name: &str,
    target: [u32; 2],
) -> bool {
    for &h in units {
        super::queue::clear(state, h);
    }
    regroup(state, units, name, target, true)
}

/// The group order of [`group_point_order`] without touching the members'
/// queues: also the new layout of a queued group order each time one more
/// member starts it (SPEC-0031, "Groups"), where the members walking on
/// do not stop (`stop` false).
pub(super) fn regroup(
    state: &mut State,
    units: &[u32],
    name: &str,
    target: [u32; 2],
    stop: bool,
) -> bool {
    state.regrouping = !stop;
    let taken: Vec<u32> = units
        .iter()
        .copied()
        .filter(|&h| point_order_taken(state, h, name, target, stop).0)
        .collect();
    state.regrouping = false;
    let first = next_update_after(state.ticks);
    form_clusters(state, &taken, target, first);
    !taken.is_empty()
}

/// The clusters of the walk request of `units` (SPEC-0025, "Clusters"): joined
/// when the high-level path from one to the other costs at most `limits.0`, the
/// search ending below `limits.1` iterations; without a pathing map by the
/// straight distance in cells. The unit just added tests the remaining ones.
pub(super) fn walk_clusters(state: &State, units: &[u32], limits: (u32, u32)) -> Vec<Vec<u32>> {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let cells: BTreeMap<u32, [u32; 2]> = units
        .iter()
        .map(|&h| {
            let at = position_of(state, h).unwrap_or([0, 0]);
            (h, mul_both(relative(at, min), CELL))
        })
        .collect();
    let joined = |a: u32, b: u32| {
        let (s, g) = (cells[&a], cells[&b]);
        let Some(grid) = state.grid.as_ref() else {
            let (dx, dy) = (sub(s[0], g[0]), sub(s[1], g[1]));
            let d = real_of(floor(sqrt(add(mul(dx, dx), mul(dy, dy)))));
            return d <= limits.0 as f32;
        };
        // By the larger of the two (c-SEA-4: the footmen and the Blood Mage, class 2,
        // at 281.000000).
        let class = [a, b]
            .into_iter()
            .filter_map(|h| {
                state
                    .unit(Some(h))
                    .and_then(|u| state.data.units.get(&u.type_id))
            })
            .map(|t| crate::path::size_class(t.collision))
            .max()
            .unwrap_or(0);
        crate::path::high_level_path_cost(grid, s, g, class, limits.1)
            .is_some_and(|(_, cost)| cost <= limits.0)
    };
    fn adds(
        from: u32,
        left: &mut Vec<u32>,
        found: &mut Vec<u32>,
        joined: &dyn Fn(u32, u32) -> bool,
    ) {
        for h in left.clone() {
            if left.contains(&h) && joined(from, h) {
                left.retain(|&o| o != h);
                found.push(h);
                adds(h, left, found, joined);
            }
        }
    }
    let mut left = units.to_vec();
    let mut clusters = Vec::new();
    while !left.is_empty() {
        let first = left.remove(0);
        let mut found = vec![first];
        adds(first, &mut left, &mut found, &joined);
        // In the order of the request.
        clusters.push(
            units
                .iter()
                .copied()
                .filter(|h| found.contains(h))
                .collect(),
        );
    }
    clusters
}

/// The next cluster made counts as an order of its own, the newest.
pub(super) fn counts_as_newest(state: &mut State) {
    state.orders_given += 1;
}

/// The clusters of a group order to `taken` (SPEC-0025), first updating at
/// `first`, the group counted as one order, the newest.
pub(super) fn form_clusters(state: &mut State, taken: &[u32], target: [u32; 2], first: u64) {
    let positions: Vec<[u32; 2]> = taken
        .iter()
        .map(|&h| position_of(state, h).unwrap_or([0, 0]))
        .collect();
    // Connected by chains of near units.
    let mut cluster_of: Vec<usize> = (0..taken.len()).collect();
    for i in 0..taken.len() {
        for j in 0..i {
            let (dx, dy) = (
                mul(sub(positions[i][0], positions[j][0]), CELL),
                mul(sub(positions[i][1], positions[j][1]), CELL),
            );
            let d = real_of(floor(sqrt(add(mul(dx, dx), mul(dy, dy)))));
            if d <= CLUSTER_DISTANCE && cluster_of[i] != cluster_of[j] {
                let (from, to) = (cluster_of[i], cluster_of[j]);
                for c in cluster_of.iter_mut() {
                    if *c == from {
                        *c = to;
                    }
                }
            }
        }
    }
    let mut seen = Vec::new();
    let mut clusters = Vec::new();
    for &c in &cluster_of {
        if seen.contains(&c) {
            continue;
        }
        seen.push(c);
        clusters.push(
            (0..taken.len())
                .filter(|&i| cluster_of[i] == c)
                .map(|i| taken[i])
                .collect(),
        );
    }
    form_clusters_of(state, clusters, target, first, false);
}

/// The given clusters of a group order (`form_clusters`); with `apart`, those
/// of a captain's walk requests, each an order of its own, the later ones
/// newer, one member walking as a cluster too (c-SEA-4: 42830 at 217.516708).
pub(super) fn form_clusters_of(
    state: &mut State,
    clusters: Vec<Vec<u32>>,
    target: [u32; 2],
    first: u64,
    apart: bool,
) {
    for members in clusters {
        let taken = members.clone();
        if members.len() > 1 || apart {
            let at_order: Vec<[u32; 2]> = cluster_members(
                state,
                &members,
                [state.world_bounds[0], state.world_bounds[1]],
            )
            .0
            .iter()
            .map(|m| m.position)
            .collect();
            // The leader's place as at the order, against the goal of that
            // moment (c-SEA-4: the Crypt Lord at 162.431259, nearest the
            // captain agent's place before AttackMoveKill moved it).
            let lead_goal = state.cluster_lead_goal.unwrap_or(target);
            let lead_goal = mul_both(
                relative(lead_goal, [state.world_bounds[0], state.world_bounds[1]]),
                CELL,
            );
            let lead = {
                let squared = |p: [u32; 2]| {
                    let (dx, dy) = (sub(lead_goal[0], p[0]), sub(lead_goal[1], p[1]));
                    real_of(add(mul(dx, dx), mul(dy, dy)))
                };
                let mut best: Option<[u32; 2]> = None;
                for &p in &at_order {
                    if best.is_none_or(|b| squared(p) < squared(b)) {
                        best = Some(p);
                    }
                }
                best
            };
            state.clusters.push(Cluster {
                members,
                goal: target,
                first,
                lead,
                at_order,
                waypoints: Vec::new(),
                current: 0,
                angle: 0,
                offsets: Vec::new(),
                stall: 0,
                first_in: false,
                countdown: 0,
                updates: 0,
                walked: std::collections::BTreeSet::new(),
            });
        }
        // The group counts as one order, the newest (SPEC-0025).
        if apart {
            state.orders_given += 1;
            state.ai_group_orders.insert(state.orders_given);
        }
        let given = state.orders_given;
        state.group_orders.insert(given);
        for &h in &taken {
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                && let Some(m) = u.movement.as_mut()
            {
                // So do the checks of its own it keeps on that move (c-SEA-4: image 37960
                // of the order of 295.622498, ghoul 43414 found at 299.134399).
                if u.entries.move_checks == Some(m.given) {
                    u.entries.move_checks = Some(given);
                }
                m.given = given;
            }
        }
    }
}

/// How long a unit told of an enemy is alerted, and the time after a start in which
/// another event changes nothing.
const ALERTED: f32 = 3.0;
const ALERTED_AGAIN: f32 = 0.5;

/// Unit `h` is told of an enemy at queue time `at`, whether it takes it or not, or
/// starts a swing (SPEC-0025, "Alerted").
pub(super) fn alert(state: &mut State, h: u32, at: u32) {
    let start = state.alerted.entry(h).or_insert(at);
    if real_of(sub(at, *start)) >= ALERTED_AGAIN {
        *start = at;
    }
}

/// Whether unit `h` is alerted at this update.
fn alerted(state: &State, h: u32) -> bool {
    let now = real_of(state.move_clock);
    let lasts = |start: u32| real_of(start) <= now && now < real_of(start) + ALERTED;
    state
        .alerted
        .get(&h)
        .is_some_and(|&s| real_of(s) + ALERTED > now)
        || state
            .unit(Some(h))
            .and_then(|u| u.attack)
            .is_some_and(|a| lasts(a.swing_q))
}

/// The clusters updating at `tick` (SPEC-0025).
///
/// At the first update the leader is the member nearest to the goal, the
/// cluster's path is searched from it, and the formation angle points
/// from the leader to the first waypoint ("Formation angle and leader").
/// Each member walks to the current waypoint plus its offset ("Layout").
/// At every update the members at their places are marked arrived; the
/// cluster goes on to the next waypoint, turning the formation and
/// laying it out again, when one has arrived and the others are near or
/// have waited too long ("Following the cluster's path"); at the last
/// waypoint arrived members leave. Members that would walk ahead of a
/// front rank are held, and while none is held and none has arrived all
/// walk at the slowest member's speed ("Group speed").
///
/// PROVISIONAL: only a partial path suspends the hold rule, and one
/// arrived member is not enough to go on (the other member states of the
/// 66-update countdown are open question 2).
fn update_clusters(state: &mut State, tick: u64) -> BTreeMap<u32, Control> {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let mut control = BTreeMap::new();
    renew_captain_groups(state, tick);
    let mut clusters = std::mem::take(&mut state.clusters);
    let grouped: std::collections::BTreeSet<u32> = clusters
        .iter()
        .filter(|c| c.members.len() > 1)
        .flat_map(|c| c.members.iter().copied())
        .collect();
    // The groups step by their orders, the newest first, as their entries stand
    // in the list (SPEC-0018, "Order within the batch"; c-SEA-4 at 217.516708:
    // 43414 and the Crypt Lord, ordered after the four others, search first).
    let mut stepping: Vec<(u64, usize)> = clusters
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let given = c
                .members
                .iter()
                .filter_map(|&h| state.unit(Some(h)).and_then(|u| u.movement))
                .map(|m| m.given)
                .max();
            (given.map_or(0, u64::from), i)
        })
        .collect();
    stepping.sort_by_key(|&(given, i)| (std::cmp::Reverse(given), i));
    for (_, i) in stepping {
        let cluster = &mut clusters[i];
        if tick < cluster.first || !state.update_now {
            continue;
        }
        cluster.keep(|h| state.unit(Some(h)).is_some_and(|u| u.alive));
        let (members, ordered) = cluster_members(state, &cluster.members, min);
        // One left on the way goes on by the group's waypoints (c-SEA-4: headhunter 43593
        // from 281.445557, both grunts gone, past (7130.67, 7376) at 283.186584).
        if members.len() < 2 && !(members.len() == 1 && cluster.on_its_way()) {
            cluster.members.clear();
            continue;
        }
        if cluster.waypoints.is_empty() {
            let mut members = members.clone();
            if cluster.at_order.len() == members.len() {
                for (m, &p) in members.iter_mut().zip(&cluster.at_order) {
                    m.position = p;
                }
            }
            let goal = mul_both(relative(cluster.goal, min), CELL);
            let leader = nearest(&members, goal);
            // The search is of the cluster's largest member (c-SEA-4: the
            // attack group of 134.0 north of the town hall, as the Blood
            // Mage's class 2, not its footman leader's class 1).
            let class = cluster
                .members
                .iter()
                .filter_map(|&h| state.unit(Some(h)))
                .map(|u| {
                    crate::path::size_class(
                        state.data.units.get(&u.type_id).map_or(0, |t| t.collision),
                    )
                })
                .max()
                .unwrap_or(0);
            follow::charge_group_search(
                state,
                &cluster.members,
                members[leader].position,
                goal,
                class,
            );
            cluster.waypoints = cluster_path(state, members[leader].position, goal, class);
            let w = cluster.waypoints[0];
            let lead = cluster.lead.unwrap_or(members[leader].position);
            cluster.angle = angle(sub(w[0], lead[0]), sub(w[1], lead[1]));
            cluster.offsets = super::formation::offsets(&members, cluster.angle);
            send_to_places(state, cluster, min);
            if let Some(given) = captain_group_of(state, &cluster.members) {
                let left = captain_group_countdown(state, &cluster.members, cluster.goal);
                state.captain_group_renewals.insert(
                    given,
                    GroupRenewal {
                        members: cluster.members.clone(),
                        at: cluster.waypoints[cluster.waypoints.len() - 1],
                        left,
                    },
                );
            }
        }
        // Who is at its place: by where it stood at its last update, the
        // arrival of its own update seen at the cluster's next step
        // (c-SEA-4: footman 41519 at its place at 135.981262, the cluster's
        // advance at 136.011200).
        // Also one of those on their way to the captain's target that joined later
        // (c-SEA-4: ghoul 43414 at its place at 255.886917, all three searching at
        // 255.916855).
        // PROVISIONAL: so for an AI captain's group only; a player's group
        // counts by where it stands now (c-RTW-3).
        let ai_group = cluster
            .members
            .first()
            .and_then(|&h| state.unit(Some(h)))
            .and_then(|u| u.movement)
            .is_some_and(|m| state.ai_group_orders.contains(&m.given));
        let on_target = cluster.members.first().is_some_and(|&h| {
            super::table::captain_key(state, h).is_some_and(|k| {
                k >= super::table::ATTACK_CAPTAIN
                    && state.table.attack_targets.contains_key(&k)
                    && captain_group_of(state, &cluster.members).is_none()
            })
        });
        let at_update: Vec<[u32; 2]> = cluster
            .members
            .iter()
            .zip(&members)
            .map(|(&h, m)| {
                state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .filter(|_| ai_group || on_target)
                    .map_or(m.position, |mv| mul_both(mv.origin, CELL))
            })
            .collect();
        let w = cluster.waypoints[cluster.current];
        // So are the distances of the near test (c-SEA-4: footman 43219 at
        // 4.04 cells at 161.243729 by its place before the step, the
        // cluster going on at 161.273666).
        let distances: Vec<u32> = at_update
            .iter()
            .zip(&cluster.offsets)
            .map(|(p, o)| {
                let place = [add(w[0], o[0]), add(w[1], o[1])];
                let (dx, dy) = (sub(place[0], p[0]), sub(place[1], p[1]));
                add(mul(dx, dx), mul(dy, dy))
            })
            .collect();
        let mut arrived: Vec<bool> = at_update
            .iter()
            .zip(&cluster.offsets)
            .zip(&ordered)
            .map(|((p, o), &ordered)| {
                let place = [add(w[0], o[0]), add(w[1], o[1])];
                let (dx, dy) = (sub(place[0], p[0]), sub(place[1], p[1]));
                !ordered || real_of(add(mul(dx, dx), mul(dy, dy))) <= real_of(mul(ARRIVAL, ARRIVAL))
            })
            .collect();
        let last = cluster.current + 1 == cluster.waypoints.len();
        // A place replaced as the cluster goes on suspends the hold from the
        // next update only (c-SEA-4: 42667's at 161.273666, the Blood Mage
        // held there and walking at 161.303604).
        let mut went_on = false;
        if !last && arrived.iter().any(|&a| a) {
            // An AI captain's group walk counts members near within 4 cells
            // (SPEC-0025; c-SEA-4: the Human attack cluster going on at
            // 161.273666, not at 160.819626).
            // Toward an enemy its captain has as its target it is 16 (c-SEA-4: the
            // Undead ones on their way to burrow 41919, the Crypt Lord at 4.75
            // cells at 256.006653, ghoul 42830 at 8.2 at 255.886917).
            // PROVISIONAL: the flag taken for an attack captain's walk to
            // its target (AttackMoveKill); its other group walks keep 16.
            let ai_walk = cluster.members.iter().any(|&h| {
                super::table::captain_key(state, h).is_some_and(|k| {
                    k >= super::table::ATTACK_CAPTAIN
                        && state.ai_attack_points.contains_key(&k)
                        && !state
                            .table
                            .attack_targets
                            .get(&k)
                            .is_some_and(|&t| state.unit(Some(t)).is_some_and(|u| u.alive))
                }) && state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .is_some_and(|m| state.ai_group_orders.contains(&m.given))
            });
            let near_place = if ai_walk { 16.0 } else { NEAR_PLACE };
            // While the hold rule's countdown runs one arrived member is
            // enough (SPEC-0025; c-SEA-4: the Human attack cluster going on
            // at 164.272430 with 42667, its place replaced, far off).
            let near = cluster.countdown > 0
                || arrived
                    .iter()
                    .zip(&distances)
                    .all(|(&a, &d)| a || real_of(d) < near_place);
            cluster.stall += 1;
            if near || cluster.stall > STALL {
                let next = cluster.waypoints[cluster.current + 1];
                cluster.angle = angle(sub(next[0], w[0]), sub(next[1], w[1]));
                cluster.current += 1;
                cluster.stall = 0;
                cluster.offsets = super::formation::offsets(&members, cluster.angle);
                send_to_places(state, cluster, min);
                // An AI group's members search in their own paths: no new
                // walk (c-SEA-4: the Undead attack cluster going on at
                // 166.792191, none taken, ghoul 42460 the last).
                if ai_group {
                    for &h in &cluster.members {
                        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                            && u.entries.walk.is_empty()
                        {
                            u.entries.walk_ready = true;
                        }
                    }
                }
                arrived = ordered.iter().map(|&o| !o).collect();
                went_on = true;
            }
        }
        // The hold rule is suspended for 66 updates once a member is found
        // with a partial path at an update with the countdown at 0 (c-SEA-2:
        // the footman 11951's at 119.032791, the Blood Mage then walking), or
        // with a replaced place (`send_to_places`).
        // PROVISIONAL: the other states that exclude a member are not read.
        // The test is on what the earlier updates left (SPEC-0025; c-SEA-4: the
        // Blood Mage's place of 134.000381 replaced, the countdown set at
        // 134.030319 and over at 136.011200, where the new waypoint has cleared
        // the mark and the mage is held).
        cluster.countdown = cluster.countdown.saturating_sub(1);
        let suspended = if cluster.countdown > 0 {
            true
        } else if cluster.members.iter().any(|&h| {
            // An alerted member counts from the first update on (c-SEA-4: headhunter
            // 43593 not held at 268.517181, all three told of beetle 39552 at 268.5).
            alerted(state, h)
                || cluster.updates > 0
                    && (follow::partial_path(state, h)
                        || (!went_on && state.members_replaced.contains(&h)))
        }) {
            cluster.countdown = 66;
            true
        } else {
            false
        };
        let held = if suspended {
            vec![false; members.len()]
        } else {
            super::formation::holds(&members, &arrived, cluster.angle)
        };
        if cluster.updates == 0 {
            lone_searches(state, &cluster.members, &grouped, tick);
        }
        // Members neither held nor walking yet are marked for the steps of
        // this update: local searches pass them by (SPEC-0025, "Members in
        // each other's searches").
        cluster.updates += 1;
        for &h in &cluster.members {
            let v = state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .map_or([0, 0], |m| m.velocity);
            if real_of(follow::squared_speed(v)) > WALKED_SQUARED {
                cluster.walked.insert(h);
            }
        }
        let all_walk = cluster.current > 0 || cluster.updates > ALL_WALK_AFTER;
        for (i, &h) in cluster.members.iter().enumerate() {
            let marked = !held[i] && !all_walk && !cluster.walked.contains(&h);
            state.marked.insert(h, (cluster.members[0], marked));
        }
        // The new places of a cluster gone on, and the first ones, are searched
        // in its member steps, in member order, the held ones not, with the
        // marks of this update (`member_step_search`; c-SEA-4: the Orc
        // Blademaster at 175.010101).
        if went_on || cluster.updates == 1 {
            let size = cluster.members.len();
            for (i, h) in cluster.members.clone().into_iter().enumerate() {
                // One that stands in reach of its place at the first step of a cluster on
                // its last leg has no walk to search (`short` below).
                let there = !went_on
                    && cluster.current + 1 == cluster.waypoints.len()
                    && state
                        .unit(Some(h))
                        .and_then(|u| u.movement)
                        .is_some_and(|m| {
                            m.velocity == [0, 0]
                                && within_reach(
                                    m.position(state.move_clock),
                                    member_goal(state, h, m.target),
                                    ARRIVAL,
                                )
                        });
                if !there && !held.get(i).copied().unwrap_or(false) {
                    member_step_search(state, h, size, tick);
                }
            }
        }
        // A member arriving at this update, tested on its place after this
        // update's step, lifts the group speed at once for all (SPEC-0025,
        // "Group speed"; c-SEA-4: footman 41519 at 119.332626, the Blood Mage
        // at its own speed from that update).
        let w_now = cluster.waypoints[cluster.current];
        let on_captain = captain_group_of(state, &cluster.members).is_some();
        let arriving = !went_on
            && cluster.members.iter().zip(&cluster.offsets).any(|(&h, o)| {
                state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .is_some_and(|mv| {
                        if mv.next_update > tick || mv.arrived {
                            return false;
                        }
                        let p = mul_both(mv.position(state.move_clock), CELL);
                        let place = [add(w_now[0], o[0]), add(w_now[1], o[1])];
                        // So does one that stands at the captain's agent with the mark,
                        // turned to its place (c-SEA-4: grunt 38455 at 246.616196, the
                        // Blademaster at its own 300 in that update alone).
                        if on_captain
                            && follow::touching(state, h)
                            && follow::turned_to(p, place, mv.heading)
                        {
                            return true;
                        }
                        let (dx, dy) = (sub(place[0], p[0]), sub(place[1], p[1]));
                        real_of(add(mul(dx, dx), mul(dy, dy))) <= real_of(mul(ARRIVAL, ARRIVAL))
                    })
            });
        // Members arrived at the last waypoint leave at this step and count no
        // more; a cluster left with one member has no group speed (c-SEA-4:
        // the Human cluster at 137.872330 back to 270 after footman 41519 left;
        // the Blood Mage alone at its own 300 after 119.332626).
        let at_last = cluster.current + 1 == cluster.waypoints.len();
        let staying = arrived.iter().filter(|&&a| !(at_last && a)).count();
        let arrived_counted = !at_last && arrived.iter().any(|&a| a);
        // On the walk to the captain's unit the arrived one still counts (c-SEA-4:
        // grunt 43590 at its place at 257.265167, the Blademaster at its own 300 to the
        // end of its walk at 257.598450, two still under way with it).
        // An alerted member lifts it as well (c-SEA-4: the Orc group of 295.622498, the
        // Blademaster and its image at their own 300).
        let told = cluster.members.iter().any(|&h| alerted(state, h));
        let own_speeds = arriving || arrived_counted || cluster.first_in || told;
        let speed = (!held.iter().any(|&h| h) && !own_speeds && staying >= 2).then(|| {
            let speeds: Vec<u32> = cluster
                .members
                .iter()
                .filter_map(|&h| state.unit(Some(h)))
                .map(|u| state.data.units.get(&u.type_id).map_or(0, |t| t.speed))
                .collect();
            speeds[1..].iter().fold(
                speeds[0],
                |a, &s| {
                    if real_of(s) < real_of(a) { s } else { a }
                },
            )
        });
        let last = cluster.current + 1 == cluster.waypoints.len();
        let size = cluster.members.len();
        for (i, &h) in cluster.members.iter().enumerate() {
            control.insert(
                h,
                Control {
                    held: held[i],
                    speed,
                    last,
                    size,
                },
            );
        }
        // At the last waypoint the arrived members leave.
        if last {
            let leaving: std::collections::BTreeSet<u32> = cluster
                .members
                .iter()
                .zip(&arrived)
                .filter(|(_, a)| **a)
                .map(|(&m, _)| m)
                .collect();
            cluster.first_in |= on_captain && !leaving.is_empty();
            cluster.keep(|m| !leaving.contains(&m));
        }
    }
    clusters.retain(|c| c.members.len() > 1 || c.members.len() == 1 && c.on_its_way());
    state.clusters.extend(clusters);
    control
}

/// A formation walking to its captain's unit, from its first update on
/// (`State::captain_group_renewals`).
pub(super) struct GroupRenewal {
    /// All its members in the cluster's order, those arrived too.
    members: Vec<u32>,
    /// The last waypoint, in cells.
    at: [u32; 2],
    /// The updates left to the next renewal of the goals.
    left: u32,
}

/// Whether unit `h` walks to its captain's unit in a formation of several, those
/// arrived too.
pub(super) fn in_captain_formation(state: &State, h: u32) -> bool {
    state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .and_then(|m| state.captain_group_renewals.get(&m.given))
        .is_some_and(|group| group.members.contains(&h))
}

/// The order of the formation of `members`, when it walks to its captain's
/// unit.
fn captain_group_of(state: &State, members: &[u32]) -> Option<u64> {
    let first = members.first()?;
    let given = state.unit(Some(*first))?.movement?.given;
    state.captain_group_walks.contains(&given).then_some(given)
}

/// The updates to the renewal of a formation's goals, 182 near the captain.
///
/// PROVISIONAL: measured from the first member; the one case has all three
/// near.
fn captain_group_countdown(state: &State, members: &[u32], goal: [u32; 2]) -> u32 {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    members
        .first()
        .and_then(|&h| state.unit(Some(h)))
        .and_then(|u| u.movement)
        .map_or(16, |m| countdown(m.origin, relative(goal, min)))
        + 165
}

/// Renews the goals of the formations on their way to their captains' units:
/// after 182 updates the waypoint is the place of the captain's agent, the
/// formation's line turns with the way there from the old one, and all the
/// members on the order walk again, those arrived too (SPEC-0027, "The group
/// order on the captain unit"; c-SEA-4: the Orc group at 240.738419).
fn renew_captain_groups(state: &mut State, tick: u64) {
    if !state.update_now {
        return;
    }
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let mut renewals = std::mem::take(&mut state.captain_group_renewals);
    renewals.retain(|&given, group| {
        group.members.retain(|&h| {
            state
                .unit(Some(h))
                .is_some_and(|u| u.alive && u.movement.is_some_and(|m| m.given == given))
        });
        !group.members.is_empty()
    });
    for group in renewals.values_mut() {
        if group.left > 0 {
            group.left -= 1;
            continue;
        }
        let Some(now) = super::table::captain_key(state, group.members[0])
            .and_then(|key| state.captain_agents.get(&key))
            .map(|agent| agent.place_at(state.move_clock))
        else {
            continue;
        };
        group.left = captain_group_countdown(state, &group.members, absolute(now, min));
        if grid64(now) == grid64(mul_both(group.at, CELLS_TO_WORLD)) {
            continue;
        }
        let goal = mul_both(now, CELL);
        let (members, _) = cluster_members(state, &group.members, min);
        let class = group
            .members
            .iter()
            .filter_map(|&h| state.unit(Some(h)))
            .map(|u| {
                crate::path::size_class(state.data.units.get(&u.type_id).map_or(0, |t| t.collision))
            })
            .max()
            .unwrap_or(0);
        let mut waypoints = cluster_path(state, group.at, goal, class);
        waypoints.insert(0, group.at);
        let turned = angle(
            sub(waypoints[1][0], group.at[0]),
            sub(waypoints[1][1], group.at[1]),
        );
        for &h in &group.members {
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                if let Some(m) = u.movement.as_mut() {
                    m.arrived = false;
                }
            }
        }
        let cluster = Cluster {
            members: group.members.clone(),
            goal: absolute(now, min),
            first: tick,
            at_order: Vec::new(),
            lead: None,
            current: 1,
            angle: turned,
            offsets: super::formation::offsets(&members, turned),
            waypoints,
            stall: 0,
            first_in: false,
            countdown: 0,
            updates: ALL_WALK_AFTER,
            walked: group.members.iter().copied().collect(),
        };
        group.at = goal;
        send_to_places(state, &cluster, min);
        for h in &cluster.members {
            if let Some(Object::Unit(u)) = state.objects.get_mut(h) {
                u.entries.walk_ready = true;
            }
        }
        for old in &mut state.clusters {
            old.keep(|m| !cluster.members.contains(&m));
        }
        state.clusters.retain(|c| !c.members.is_empty());
        state.clusters.push(cluster);
    }
    state.captain_group_renewals = renewals;
}

/// A member has walked once its speed was above 0.01 cells per second
/// (squared, in cells per second), and all have after this many
/// updates on the first path (SPEC-0025).
const WALKED_SQUARED: f32 = 0.0001;
const ALL_WALK_AFTER: u32 = 65;

/// Whether unit `h` is a member of a cluster or follows a group order.
pub(super) fn grouped(state: &State, h: u32) -> bool {
    let group_order = matches!(state.objects.get(&h), Some(Object::Unit(u))
        if u.movement.is_some_and(|m| state.group_orders.contains(&m.given)));
    group_order || state.clusters.iter().any(|c| c.members.contains(&h))
}

/// Squared distances in cells below this are near a place (16 cells).
const NEAR_PLACE: f32 = 256.0;
/// Updates a cluster waits for its members before it goes on anyway.
const STALL: u32 = 99;

/// The members of a cluster as the layout takes them, in cells, and
/// whether each still follows its order.
fn cluster_members(
    state: &State,
    handles: &[u32],
    min: [u32; 2],
) -> (Vec<super::formation::Member>, Vec<bool>) {
    handles
        .iter()
        .filter_map(|&h| state.unit(Some(h)))
        .map(|u| {
            let data = state.data.units.get(&u.type_id);
            (
                super::formation::Member {
                    position: mul_both(relative([u.x, u.y], min), CELL),
                    radius: mul(data.map_or(0, |t| t.collision), CELL),
                    rank: data.map_or(0, |t| t.formation),
                },
                u.movement.is_some_and(|m| m.ordered()),
            )
        })
        .unzip()
}

/// The member nearest to `goal` (squared distance, the first of equals).
fn nearest(members: &[super::formation::Member], goal: [u32; 2]) -> usize {
    let squared = |p: [u32; 2]| {
        let (dx, dy) = (sub(goal[0], p[0]), sub(goal[1], p[1]));
        add(mul(dx, dx), mul(dy, dy))
    };
    let mut best = 0;
    for i in 1..members.len() {
        if real_of(squared(members[i].position)) < real_of(squared(members[best].position)) {
            best = i;
        }
    }
    best
}

/// The waypoints of a cluster from `from` to `goal`, in cells: those of
/// the segment goals of its path, as for a single unit (SPEC-0025).
fn cluster_path(state: &State, from: [u32; 2], goal: [u32; 2], class: u8) -> Vec<[u32; 2]> {
    match state.grid.as_ref() {
        Some(grid) => follow::segment_goals(grid, from, goal, class),
        None => vec![goal],
    }
}

/// The first searches of an AI captain's units ordered after the group of
/// `members` and walking alone: their entries are newer than the group's, so
/// they are visited, and take the search budget, before it (SPEC-0018, "Order
/// within the batch"; c-SEA-4 at 217.516708: ghoul 42830 first, the cluster of
/// four last, its beetle using the budget up).
fn lone_searches(
    state: &mut State,
    members: &[u32],
    grouped: &std::collections::BTreeSet<u32>,
    tick: u64,
) {
    let walk = |state: &State, h: u32| state.unit(Some(h)).and_then(|u| u.movement);
    let Some(given) = members
        .first()
        .and_then(|&h| walk(state, h))
        .map(|m| m.given)
    else {
        return;
    };
    if !state.ai_group_orders.contains(&given) {
        return;
    }
    let key = super::table::captain_key(state, members[0]);
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let lone: Vec<u32> = state
        .moving
        .iter()
        .copied()
        .filter(|h| {
            !grouped.contains(h)
                && walk(state, *h).is_some_and(|m| m.given >= given && m.next_update <= tick)
                && super::table::captain_key(state, *h) == key
                && key.is_some()
        })
        .collect();
    for h in lone {
        let Some(m) = walk(state, h) else {
            continue;
        };
        // One within its reach of the captain makes no search.
        let near = state.captain_walkers.get(&h).is_some_and(|&reach| {
            within_reach(m.position(state.move_clock), relative(m.target, min), reach)
        });
        if !near && !state.ai_heroes_held.contains(&h) {
            member_step_search(state, h, 1, tick);
        }
    }
}

/// The search of member `h`'s new place in its cluster's member step, before
/// the units' own updates (SPEC-0025, "Order of these searches"; c-SEA-4:
/// the Undead attack cluster at 169.341888, 42830, 43414, 43329 searching,
/// the others finding the budget used up).
fn member_step_search(state: &mut State, h: u32, size: usize, tick: u64) {
    if state.paths.contains_key(&h) || state.grid.is_none() {
        return;
    }
    let Some(u) = state.unit(Some(h)) else {
        return;
    };
    let Some(m) = u.movement else {
        return;
    };
    if m.order != Order::Point || m.arrived {
        return;
    }
    let class =
        crate::path::size_class(state.data.units.get(&u.type_id).map_or(0, |t| t.collision));
    let walker = follow::Walker {
        flee: false,
        handle: h,
        here: m.position(state.move_clock),
        order: member_goal(state, h, m.target),
        class,
        squared_speed: follow::squared_speed(m.velocity),
        cluster: size,
        chase: None,
        building: None,
        mine: false,
        heading: m.heading,
        tree: None,
        wisp: false,
        cast: false,
        arrive: None,
        place: (size > 1)
            .then(|| state.member_now.get(&h).copied())
            .flatten(),
    };
    follow::search(state, &walker, tick);
}
/// For each group walk of an AI captain, its members due in this update that
/// stand within reach of their places at the last waypoint, in the cluster's
/// order; only groups with more than one such member.
fn members_ending(state: &State, tick: u64) -> Vec<Vec<u32>> {
    if !state.update_now {
        return Vec::new();
    }
    let min = [state.world_bounds[0], state.world_bounds[1]];
    state
        .clusters
        .iter()
        .filter(|c| c.members.len() > 1 && c.current + 1 == c.waypoints.len())
        .map(|c| {
            c.members
                .iter()
                .copied()
                .filter(|&h| {
                    state
                        .unit(Some(h))
                        .and_then(|u| u.movement)
                        .is_some_and(|m| {
                            m.next_update <= tick
                                && !m.arrived
                                && state.ai_group_orders.contains(&m.given)
                                && within_reach(
                                    m.position(state.move_clock),
                                    relative(m.target, min),
                                    ARRIVAL,
                                )
                        })
                })
                .collect::<Vec<u32>>()
        })
        .filter(|g| g.len() > 1)
        .collect()
}

/// The place (cells) member `h` gets for waypoint `w` plus offset `o` when that one
/// cannot be reached.
fn replaced_place(state: &State, h: u32, w: [u32; 2], o: [u32; 2]) -> Option<[u32; 2]> {
    let place = [add(w[0], o[0]), add(w[1], o[1])];
    // A place on a building's cells is the waypoint itself (c-SEA-4: the
    // Blood Mage's slot (8692.03, -9503.66) on the town hall at 134.0,
    // walking to the waypoint (8656, -9392)).
    // PROVISIONAL: the test (the place's cell alone) is a guess.
    let cell = (
        real_of(place[0]).floor() as i32,
        real_of(place[1]).floor() as i32,
    );
    // The place is checked by a high-level search of limit 30 from the
    // waypoint: kept when reached at a cost of 20 or less, the waypoint
    // when reached at more, and the best node reached when not reached
    // (SPEC-0025; c-SEA-4: the Crypt Lord's place of 160.0 on the
    // Necropolis moved to (657, 541) cells; the Blood Mage's of 134.0 on
    // the town hall to the waypoint, no node nearer).
    let class = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(0, |t| crate::path::size_class(t.collision));
    match state.grid.as_ref() {
        _ if o[0] == 0 && o[1] == 0 => None,
        Some(g) => match crate::path::high_level_path_cost(g, w, place, class, 30) {
            Some((_, cost)) if cost <= 20 => None,
            Some(_) => Some(w),
            None => Some(crate::path::high_level_best(g, w, place, class, 30).unwrap_or(w)),
        },
        None => state.building_cells.contains_key(&cell).then_some(w),
    }
}

/// Sends each member of `cluster` to its place: the current waypoint plus
/// its offset.
fn send_to_places(state: &mut State, cluster: &Cluster, min: [u32; 2]) {
    let w = cluster.waypoints[cluster.current];
    // The square of 2 x 2 cells of a place.
    let square = |p: [u32; 2]| p.map(|c| (real_of(c) as i32) >> 1);
    for (&h, o) in cluster.members.iter().zip(&cluster.offsets) {
        let place = [add(w[0], o[0]), add(w[1], o[1])];
        let moved = replaced_place(state, h, w, *o);
        // Its place now is the replaced one: it arrives there (c-SEA-4: archer
        // 42659 at (8556.88, -6551.44) by (8544, -6560), 218.779083).
        state.member_now.insert(h, moved.unwrap_or(place));
        // A replaced place suspends the hold rule from the next update on
        // (SPEC-0025; c-SEA-4: footman 42667's of 161.273666, the Blood Mage
        // walking from 161.303604).
        if moved.is_some() {
            state.members_replaced.insert(h);
        } else {
            state.members_replaced.remove(&h);
        }
        let place = moved.unwrap_or(place);
        // A member whose new place lies in the square of the place of its
        // last search keeps its path and that place (SPEC-0025, "When a
        // member searches again"; c-RTW-3 tick 5539).
        if state
            .member_places
            .get(&h)
            .is_some_and(|&old| square(old) == square(place))
        {
            continue;
        }
        state.member_places.insert(h, place);
        let to = absolute(mul_both(place, CELLS_TO_WORLD), min);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(m) = u.movement.as_mut()
        {
            m.target = to;
        }
        follow::renew_keeping_hold(state, h);
    }
}

/// 32: cells to world units.
const CELLS_TO_WORLD: u32 = 0x4200_0000;

fn mul_both(p: [u32; 2], k: u32) -> [u32; 2] {
    [mul(p[0], k), mul(p[1], k)]
}

/// The player states of gold and lumber (`PLAYER_STATE_RESOURCE_GOLD`,
/// `PLAYER_STATE_RESOURCE_LUMBER`).
const GOLD: i32 = 1;
const LUMBER: i32 = 2;

/// An order to worker `h` to build a building of `type_id` at `target`
/// (SPEC-0026): the costs are paid at once and the worker walks to the
/// site. Whether it took the order.
///
/// PROVISIONAL: the checks that reject a build order are not specified
/// (open question 3); an order the player cannot pay for, to a type that
/// is not a building or to a unit that is not a worker is not taken.
pub(super) fn build_order(state: &mut State, h: u32, type_id: i32, target: [u32; 2]) -> bool {
    super::queue::clear(state, h);
    let Some(owner) = state.unit(Some(h)).filter(|u| u.alive).map(|u| u.owner) else {
        return false;
    };
    let worker = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .is_some_and(|t| t.worker);
    let Some(building) = state.data.units.get(&type_id).filter(|t| t.building) else {
        return false;
    };
    let (gold, lumber) = (building.gold_cost, building.lumber_cost);
    let states = &state.setup.player_states;
    let has = |s: i32| states.get(&(owner, s)).copied().unwrap_or(0);
    if !worker || has(GOLD) < gold || has(LUMBER) < lumber {
        return false;
    }
    if !place_allowed(state, owner, type_id, target) {
        return false;
    }
    // The worker walks to the site snapped to the building's grid (c-SBZ-1:
    // the farm ordered at (0, -400), walked to as (0, -384), hub #13).
    let facing = super::facing::from_degrees(270f32.to_bits());
    let (sx, sy) = super::obstacles::site(state, type_id, target[0], target[1], facing);
    let target = [sx, sy];
    if !order(state, h, Order::Build { type_id }, type_id, target) {
        return false;
    }
    super::table::build_ordered(state, h);
    set_attack_move(state, h, None);
    let states = &mut state.setup.player_states;
    *states.entry((owner, GOLD)).or_default() -= gold;
    *states.entry((owner, LUMBER)).or_default() -= lumber;
    true
}

/// Records the observed engine order behind an accepted melee-AI building
/// plan. The first specified plan is the Undead Crypt next to its first town;
/// other layouts remain pending further behavioural vectors (c-SEA-1, hub
/// #15).
pub(super) fn ai_build_order(
    state: &mut State,
    owner: i32,
    hall: u32,
    type_id: i32,
    mut build_order: u32,
    mut followup: Vec<u32>,
    mut release: Vec<u32>,
) -> Vec<u32> {
    let hall_unit = hall;
    let Some(hall) = state.unit(Some(hall)) else {
        return Vec::new();
    };
    let usep = i32::from_be_bytes(*b"usep");
    let oalt = i32::from_be_bytes(*b"oalt");
    let eate = i32::from_be_bytes(*b"eate");
    let emow = i32::from_be_bytes(*b"emow");
    let otrb = i32::from_be_bytes(*b"otrb");
    let uaod = i32::from_be_bytes(*b"uaod");
    let eaom = i32::from_be_bytes(*b"eaom");
    let eden = i32::from_be_bytes(*b"eden");
    let uzig = i32::from_be_bytes(*b"uzig");
    let obar = i32::from_be_bytes(*b"obar");
    let ofor = i32::from_be_bytes(*b"ofor");
    let ugrv = i32::from_be_bytes(*b"ugrv");
    let edob = i32::from_be_bytes(*b"edob");
    let (delay, site) = if type_id == usep {
        (
            u64::MAX / 2,
            [
                add(hall.x, (-192.0f32).to_bits()),
                add(hall.y, (-576.0f32).to_bits()),
            ],
        )
    } else if matches!(&type_id.to_be_bytes(), b"hhou" | b"hbar" | b"hbla") {
        // The Human farm and barracks: by the distance rule at the builder's
        // visit (c-SEA-2: farm 10068 ordered at 15.763355, site (-64, -576)
        // from the hall, started at 16.858171; barracks ordered at 17.763020,
        // site (-384, -576)).
        // PROVISIONAL: the sites of these two only, not a placement rule; the
        // Blacksmith's (c-SEA-4: ordered at 197.762787, site (9600, -9600)) is
        // the search's.
        let dx = if type_id == i32::from_be_bytes(*b"hhou") {
            -64.0f32
        } else {
            -384.0
        };
        (
            u64::MAX / 2,
            [
                add(hall.x, dx.to_bits()),
                add(hall.y, (-576.0f32).to_bits()),
            ],
        )
    } else if type_id == oalt || type_id == i32::from_be_bytes(*b"halt") {
        (
            // The Human altar starts by the distance rule at its builder's visit
            // (`start_ai_build_at_visit`).
            u64::MAX / 2,
            [
                add(hall.x, 544.0f32.to_bits()),
                add(hall.y, 32.0f32.to_bits()),
            ],
        )
    } else if type_id == eate {
        (
            u64::MAX / 2,
            [
                add(hall.x, 480.0f32.to_bits()),
                add(hall.y, (-96.0f32).to_bits()),
            ],
        )
    } else if type_id == emow {
        (
            u64::MAX / 2,
            [
                add(hall.x, (-224.0f32).to_bits()),
                add(hall.y, 480.0f32.to_bits()),
            ],
        )
    } else if type_id == otrb {
        // The first two of c-SEA-1: accepted at 15.263439 and started at
        // 19.197779, accepted at 31.265753 and started at 36.298267.
        // PROVISIONAL: the game's placement rule is not specified, and the
        // start is its builder's first update within 100 of the site
        // (SPEC-0026), which needs the builders' walks reproduced.
        let built = state
            .units
            .iter()
            .filter_map(|&h| state.unit(Some(h)))
            .filter(|u| u.owner == owner && u.alive && u.type_id == otrb)
            .count();
        let (delay, dx, dy) = if built == 0 {
            (u64::MAX / 2, -32.0f32, 544.0f32)
        } else {
            (u64::MAX / 2, -352.0, 928.0)
        };
        (
            delay,
            [add(hall.x, dx.to_bits()), add(hall.y, dy.to_bits())],
        )
    } else if type_id == eden {
        (
            // The Ancient of Wonders (c-SEA-4: ordered at 105.595177, site
            // (9024, -6784) from the Tree of Life at (8640, -6208), started at
            // 110.242622, its wisp 94.1 from the site).
            // PROVISIONAL: the site of this one only; the search gives it.
            u64::MAX / 2,
            [
                add(hall.x, 384.0f32.to_bits()),
                add(hall.y, (-576.0f32).to_bits()),
            ],
        )
    } else if type_id == eaom {
        (
            // By the distance rule at its builder's visit (c-SEA-1: accepted
            // at 31.595697, started at 33.115017; c-SEA-4: started at
            // 33.744671, its wisp 95.97 from the site).
            u64::MAX / 2,
            [
                add(hall.x, (-512.0f32).to_bits()),
                add(hall.y, 64.0f32.to_bits()),
            ],
        )
    } else if type_id == uaod {
        (
            // By the distance rule at its builder's visit (SPEC-0026; c-SEA-1:
            // accepted at 31.430725, started at 37.527592; c-SEA-4: started at
            // 37.587559, its acolyte 97 from the site).
            u64::MAX / 2,
            [
                add(hall.x, 544.0f32.to_bits()),
                add(hall.y, 352.0f32.to_bits()),
            ],
        )
    } else if type_id == obar {
        (
            // The Orc barracks (c-SEA-4: ordered at 81.263550, site (8192,
            // 8512) from the Great Hall at (8768, 8640)).
            // PROVISIONAL: the fallback site; the search gives it.
            u64::MAX / 2,
            [
                add(hall.x, (-576.0f32).to_bits()),
                add(hall.y, (-128.0f32).to_bits()),
            ],
        )
    } else if type_id == ofor {
        (
            // The Orc War Mill (c-SEA-4: ordered at 99.263657, site (8672,
            // 8096) from the Great Hall at (8768, 8640)).
            // PROVISIONAL: the site of this one only; the search gives it.
            u64::MAX / 2,
            [
                add(hall.x, (-96.0f32).to_bits()),
                add(hall.y, (-544.0f32).to_bits()),
            ],
        )
    } else if type_id == uzig {
        (
            // A second Ziggurat by the distance rule (c-SEA-4: accepted at
            // 61.429455, started at 66.776512 at (8224, 4704)).
            // PROVISIONAL: the fallback site; the search gives it.
            u64::MAX / 2,
            [
                add(hall.x, (-544.0f32).to_bits()),
                add(hall.y, (-96.0f32).to_bits()),
            ],
        )
    } else if type_id == edob {
        // The Hunter's Hall (c-SEA-4: ordered at 155.595474, site (8512,
        // -7104) from the Tree of Life at (8640, -6208)).
        // PROVISIONAL: the fallback site; the search gives it.
        (
            u64::MAX / 2,
            [
                add(hall.x, (-128.0f32).to_bits()),
                add(hall.y, (-896.0f32).to_bits()),
            ],
        )
    } else if type_id == ugrv {
        // The Graveyard (c-SEA-4: accepted at 135.432404, site (8064, 4096)
        // from the Necropolis at (8768, 4800), started at 140.032837).
        // PROVISIONAL: the fallback site; the search gives it.
        (
            u64::MAX / 2,
            [
                add(hall.x, (-704.0f32).to_bits()),
                add(hall.y, (-704.0f32).to_bits()),
            ],
        )
    } else {
        // Any other building at the site of the search alone (c-SEA-4: the
        // Voodoo Lounge of 215.266388).
        match ai_site(state, owner, type_id, hall_unit) {
            Some(site) => (u64::MAX / 2, site),
            None => return Vec::new(),
        }
    };
    // The site by the AI's search (SPEC-0026, "Buildings ordered by a
    // computer player").
    // PROVISIONAL: the blight an Undead building needs is not tested; it
    // refused no site of c-SEA-4.
    // The Hunter's Hall keeps its site as read too: ours searches (9408,
    // -6784) where the game took (8512, -7104).
    // PROVISIONAL: why the search differs is not read.
    let site = if type_id == edob {
        site
    } else {
        ai_site(state, owner, type_id, hall_unit).unwrap_or(site)
    };
    let human = matches!(&type_id.to_be_bytes(), b"hhou" | b"hbar" | b"hbla");
    let candidates = || {
        state.units.iter().filter_map(|&h| {
            let u = state.unit(Some(h))?;
            let worker = state.data.units.get(&u.type_id).is_some_and(|t| t.worker);
            if !u.alive || u.owner != owner || !worker {
                return None;
            }
            let (dx, dy) = (sub(u.x, site[0]), sub(u.y, site[1]));
            Some((f32::from_bits(add(mul(dx, dx), mul(dy, dy))), h))
        })
    };
    let worker = if type_id == usep {
        candidates()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, h)| h)
    } else {
        // The newest worker not building (c-SEA-2: peasant 12272 for the
        // barracks of 17.763, 10566 on its farm and 12342 on its altar;
        // c-SEA-4: peon 43046 for the Voodoo Lounge of 215.266388, 42457
        // in a building of its own).
        candidates()
            .filter(|&(_, h)| {
                !state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .is_some_and(|m| matches!(m.order, Order::Build { .. }))
                    && !state.units.iter().any(|&b| {
                        state
                            .unit(Some(b))
                            .and_then(|b| b.construction.as_ref())
                            .is_some_and(|c| c.builder == h && !c.alone)
                    })
            })
            .last()
            .map(|(_, h)| h)
    };
    let Some(worker) = worker else {
        return Vec::new();
    };
    let Some(mut start) = state.unit(Some(worker)).map(|u| [u.x, u.y, u.facing]) else {
        return Vec::new();
    };
    let hhou = human;
    let orc = state
        .data
        .units
        .get(&type_id)
        .is_some_and(|t| t.race == "orc");
    // A Graveyard's acolyte (c-SEA-4: acolyte 33563's of 135.432404).
    // PROVISIONAL: read on this one; its walk and kept records go as an altar's.
    // A Ziggurat's too when no other order is kept (c-SEA-4: 33563's 70895 ..
    // 70890 at 199.429321; not the one of 61.43).
    // So does that of any later building but the first Crypt and Altar (c-SEA-4:
    // 33563's 89883 .. 89878 at 267.432861).
    let undead = state
        .data
        .units
        .get(&type_id)
        .is_some_and(|t| t.race == "undead");
    let acolyte = undead
        && type_id != usep
        && type_id != uaod
        && state.unit(Some(worker)).is_some_and(|u| {
            u.type_id == i32::from_be_bytes(*b"uaco")
                && (type_id != uzig || u.entries.order.is_empty())
        });
    // And the kept records of its paid cycle still its own, the newest
    // first (c-SEA-4: 33563's 55629 .. 55624 at its Graveyard of 135.432404).
    let acolyte_cycle: Vec<u32> = state
        .unit(Some(worker))
        .filter(|_| acolyte)
        .map(|u| {
            let before = u.entries.ai_harvest_cycle_before;
            u.entries
                .ai_harvest_cycle
                .iter()
                .copied()
                .filter(|&o| state.table.creation_of(o) < before)
                .collect()
        })
        .unwrap_or_default();
    let (worker_cleanup, worker_walk) = if type_id == otrb
        || orc && type_id != oalt
        || type_id == emow
        || type_id == edob
        || type_id == eaom
        || type_id == eden
        || type_id == uaod
        || type_id == uzig
        || acolyte
        || hhou
    {
        match state.objects.get_mut(&worker) {
            Some(Object::Unit(unit)) => {
                let mut cleanup = Vec::new();
                if type_id == uaod || type_id == uzig {
                    // The kept records of its harvest order go with it, the
                    // last made first (SPEC-0024).
                    cleanup = std::mem::take(&mut unit.entries.order);
                }
                if acolyte {
                    unit.entries.ai_harvest_cycle.clear();
                    cleanup.extend(acolyte_cycle);
                } else if orc || hhou {
                    cleanup = std::mem::take(&mut unit.entries.harvest_arrive);
                    cleanup.extend(std::mem::take(&mut unit.entries.order));
                } else if type_id == emow || type_id == edob || type_id == eaom || type_id == eden {
                    // A wisp's wood order goes too, the newest first (c-SEA-4:
                    // 41816's 46560 .. 46553 at the Moon Well of 15.598; 40570's
                    // 70024 .. 70018 at the Hunter's Hall of 155.595474).
                    cleanup = std::mem::take(&mut unit.entries.order);
                }
                if hhou || orc && type_id != otrb {
                    // Its whole harvest order goes, the newest first (c-SEA-2:
                    // peasant 10566's 15301 .. 15291 at 15.768354).
                    let table = &state.table;
                    cleanup.sort_unstable_by_key(|&e| std::cmp::Reverse(table.creation_of(e)));
                }
                (cleanup, std::mem::take(&mut unit.entries.walk))
            }
            _ => (Vec::new(), Vec::new()),
        }
    } else {
        (Vec::new(), Vec::new())
    };
    // The other kept records of a repeated assignment of this worker go
    // with its old order (c-SEA-1 at 31.266666: 16052 .. 16042).
    let mut worker_cleanup = worker_cleanup;
    // A Human builder's old order also takes the records the AI's pass kept
    // of it for its plan cleanup, all the newest first (c-SEA-2: 2395's of
    // 47.1 at the farm order of 47.762).
    if hhou && state.table.ai_harvest_cleanup_worker == Some(worker) {
        state.table.ai_harvest_cleanup_worker = None;
        worker_cleanup.append(&mut state.table.ai_harvest_cleanup);
        let table = &state.table;
        worker_cleanup.sort_unstable_by_key(|&e| std::cmp::Reverse(table.creation_of(e)));
    }
    if type_id == otrb && state.table.ai_harvest_cleanup_owner == Some(worker) {
        state.table.ai_harvest_cleanup_owner = None;
        worker_cleanup.append(&mut state.table.ai_harvest_cleanup);
    }
    let tick = state.ticks;
    if let Some(Object::Unit(unit)) = state.objects.get_mut(&worker) {
        unit.entries
            .stale
            .extend(worker_walk.into_iter().map(|entry| (tick, entry)));
        if type_id == emow {
            // The accepted order reuses the produced wisp's walk state for
            // its first search; the old pair itself is released by that
            // update (c-SEA-1, turn 157).
            unit.entries.walk_ready = true;
        }
    }
    // The Orc barracks and the Human buildings take their records as the AI's
    // supply plans do: the builder's two, those of the units moved off its
    // site, then the rest; the builder's old order goes before the moved
    // units' (SPEC-0026, "Units on the site are moved away"; c-SEA-4: peon
    // 42019 and peon 42149 at 81.263550, peasants 43271 and 41372 at
    // 217.766190).
    // PROVISIONAL: the other buildings of this function move no unit; no case
    // seen.
    if type_id == obar || hhou {
        // The records another worker's pass kept wait for their own order.
        let others = std::mem::take(&mut state.table.ai_harvest_cleanup);
        let armed = state.table.ai_harvest_cleanup_armed;
        clear_site(state, worker, type_id, site);
        state.table.ai_harvest_cleanup = std::mem::take(&mut worker_cleanup);
        state.table.ai_produce_keeps_cleanup = false;
        state.table.ai_produce_builder_first = true;
        let now = state.table.now;
        state.table.ai_produce_now(now);
        let r = std::mem::take(&mut state.table.ai_supply_records);
        if r.len() == 10 {
            build_order = r[0];
            followup = vec![r[1], r[2]];
            release = r[3..].to_vec();
        }
        if hhou {
            state.table.ai_harvest_cleanup = others;
            state.table.ai_harvest_cleanup_armed = armed;
        }
        super::table::site_moves_taken(state);
    }
    // A builder within reach of the site does not walk; the building starts
    // by checks of the site, the first 0.120567 after the order, then every
    // 0.5 s (c-SEA-4: peon 42019 at 81.263550, checks at q 81.387230 and
    // 81.887230).
    // PROVISIONAL: read on this one; what the 0.120567 is is not read.
    let within = state.unit(Some(worker)).is_some_and(|u| {
        let (dx, dy) = (sub(u.x, site[0]), sub(u.y, site[1]));
        real_of(add(mul(dx, dx), mul(dy, dy))) <= 100.0 * 100.0
    });
    let checked = type_id == obar && within;
    if checked {
        let first = add(state.timers.time(), 0.120_567_f32.to_bits());
        state.ai_build_checks.push((first, worker));
    }
    let cleanup: Vec<u32> = Vec::new();
    // Orc and Night Elf builders walk to their accepted plan with the build
    // order replacing the harvest order at its next movement update (c-SEA-1,
    // Orc peon vector, hub #15). An Undead builder takes a plain build order
    // below.
    if orc
        || matches!(
            &type_id.to_be_bytes(),
            b"eate" | b"emow" | b"edob" | b"halt" | b"hhou" | b"hbar" | b"hbla"
        )
    {
        // A builder taken from its place at a haunted mine stops counting
        // there (SPEC-0029; c-SEA-1: acolyte 10269 at 31.430725).
        super::harvest::paid_order_given(state, worker, false);
        // A Human builder stops where it is at the order and searches at its
        // next update from there (c-SEA-2: peasant 2395 at 47.761967, its
        // search of 47.786953 from (8517.018, -9963.449)).
        if hhou {
            let clock = state.move_clock;
            if let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
                && let Some(m) = u.movement.as_mut()
            {
                m.commit(clock);
                m.velocity = [0, 0];
            }
        }
        // A wisp at work when ordered searches in the cluster's first update
        // (c-SEA-4: wisp 43321, ordered at 173.598038, searching at
        // 173.603027).
        let was_working = state
            .unit(Some(worker))
            .is_some_and(|u| u.harvest.is_some());
        order(state, worker, Order::Build { type_id }, type_id, site);
        ai_reassigned(state, worker, false);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
            && let Some(m) = u.movement.as_mut()
        {
            m.restart = false;
            m.ai_restart = false;
            if type_id == emow && !was_working {
                // The accepted Moon Well order is public immediately, but
                // its produced wisp's first path/update batch is six ticks
                // after the assignment boundary (c-SEA-1, turn 157).
                m.next_update = state.ticks + 6;
                // Unlike a reassigned starting worker, the produced wisp
                // does not widen its propulsion window on that first path
                // update: it turns in place before beginning the north leg.
                m.ai_standing = false;
            }
        }
        // Its path has the priority of a new AI path. The town markers
        // shape its first steps (SPEC-0021; c-SEA-1: peon 11299 at 0.12 to
        // the first point of its path, the burrow builder of 15.27 straight
        // north past the back marker).
        state.ai_path_priority.insert(worker);
        set_attack_move(state, worker, None);
    } else if undead || type_id == eaom || type_id == eden {
        // An Undead builder that walks to its site takes a plain build
        // order: its path sees the standing workers (SPEC-0020; c-SEA-1:
        // acolyte 10269 from 31.435724). Any Undead building does (c-SEA-4: 33563's
        // Tomb of Relics at 267.432861, the mine paying slower from then on).
        super::harvest::paid_order_given(state, worker, false);
        // A walking wisp stops where it is at the order (c-SEA-4: wisp 41930
        // at 31.595697, its build search of 31.615694 from where the order
        // cut its step).
        if type_id == eaom || type_id == eden {
            let clock = state.move_clock;
            if let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
                && let Some(m) = u.movement.as_mut()
            {
                m.commit(clock);
                m.velocity = [0, 0];
            }
        }
        order(state, worker, Order::Build { type_id }, type_id, site);
        // Its walk is the order's (`SetProduce`), not a new one.
        state.ai_path_priority.insert(worker);
        set_attack_move(state, worker, None);
    }
    if checked {
        // It stands and turns to the site by its turn rate at its updates
        // until the angle left is within the arrival's 0.2, and goes in
        // with that heading (c-SEA-4: peon 42019 from 3.064258 by four
        // turns of 0.6 to 5.464258, 0.1943 left at 81.383484).
        // PROVISIONAL: only the heading is kept; the updates of the turn
        // are not played.
        let rate = state
            .unit(Some(worker))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(PI, |t| t.turn_rate);
        if let Some(u) = state.unit(Some(worker))
            && let Some(m) = u.movement
        {
            let a = angle(sub(site[0], u.x), sub(site[1], u.y));
            let mut h = m.heading;
            loop {
                let d = super::facing::angle_difference(a, h);
                if real_of(d).abs() < ATTACK_ANGLE {
                    break;
                }
                h = turned(h, d, rate);
            }
            start[2] = h;
        }
        state.paths.remove(&worker);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&worker) {
            u.movement = None;
        }
    }
    if let Some(Object::Unit(u)) = state.objects.get_mut(&worker) {
        u.shown_order = Some((type_id, u64::MAX));
        u.entries.ai_build_release = release;
    }
    if type_id == emow {
        super::table::reserve_ai_build_assignment_cleanup(state, worker, state.ticks + delay);
    }
    state.ai_builds.push((
        state.ticks + delay,
        worker,
        type_id,
        site,
        start,
        build_order,
        followup,
        cleanup,
    ));
    worker_cleanup
}

/// A town hall may not stand this near a gold mine, centre to centre
/// (SPEC-0026 rule 4: the limit lies above 749 and at most 768).
/// PROVISIONAL: 768.
const MINE_DISTANCE: f32 = 768.0;

/// Whether player `owner` may place a building of `type_id` at `target`
/// (SPEC-0026, "Where a building may be placed"): the cells of its
/// pathing texture there, snapped to its grid, are all buildable, meet no
/// texture of another building or destructable and no footprint of a
/// unit of another player, and a town hall keeps away from gold mines.
pub(super) fn place_allowed(state: &State, owner: i32, type_id: i32, target: [u32; 2]) -> bool {
    let facing = super::facing::from_degrees(270f32.to_bits());
    let (x, y) = super::obstacles::site(state, type_id, target[0], target[1], facing);
    let Some(rect) = super::obstacles::texture_rect(state, type_id, x, y, facing) else {
        return true;
    };
    let (x0, x1, y0, y1) = rect;
    // 1. Buildable ground.
    if let Some(grid) = state.grid.as_ref()
        && !(y0..=y1).all(|cy| (x0..=x1).all(|cx| grid.buildable(cx, cy)))
    {
        return false;
    }
    // 2. Other buildings and destructables.
    if super::obstacles::overlaps_objects(state, rect) {
        return false;
    }
    // 3. Units of other players.
    let min = [state.world_bounds[0], state.world_bounds[1]];
    for h in &state.units {
        let Some(Object::Unit(u)) = state.objects.get(h) else {
            continue;
        };
        let Some(t) = state.data.units.get(&u.type_id) else {
            continue;
        };
        if !u.alive || u.owner == owner || t.building {
            continue;
        }
        let at = mul_both(relative([u.x, u.y], min), CELL);
        let class = crate::path::size_class(t.collision);
        let on = crate::path::occupied_cells(at, class)
            .iter()
            .any(|&(cx, cy)| (x0..=x1).contains(&cx) && (y0..=y1).contains(&cy));
        if on {
            return false;
        }
    }
    // 4. Town halls away from gold mines.
    if type_id == i32::from_be_bytes(*b"htow") {
        let mine = i32::from_be_bytes(*b"ngol");
        let limit = mul(MINE_DISTANCE.to_bits(), MINE_DISTANCE.to_bits());
        for h in &state.units {
            let Some(Object::Unit(u)) = state.objects.get(h) else {
                continue;
            };
            if !u.alive || u.type_id != mine {
                continue;
            }
            let (dx, dy) = (sub(u.x, x), sub(u.y, y));
            if real_of(add(mul(dx, dx), mul(dy, dy))) < real_of(limit) {
                return false;
            }
        }
    }
    true
}

/// The released Human AI builders whose timers come due before queue time `bound`,
/// that of the tick's updates, or in this tick's step (`finish_construction`).
pub(super) fn builders_sent_back(state: &mut State, bound: Option<u32>) {
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.ai_human_returns)
        .into_iter()
        .partition(|&(at, _, _)| match bound {
            Some(b) => f32::from_bits(at) < f32::from_bits(b),
            None => f32::from_bits(at) <= f32::from_bits(state.step_end),
        });
    state.ai_human_returns = later;
    for (at, h, owner) in due {
        // The critters' wanders due before it come first (c-SEA-4: nsea 40702
        // at q 127.730255 before peasant 41372's release at q 127.733009).
        super::widgets::critters_before(state, Some(at));
        if let Some(mine) = super::ai_town_mine(state, owner, 0) {
            let tick = state.table.now;
            let record = state
                .table
                .take(tick, "Human construction: builder released");
            // It goes before the builder's oldest kept record, its first
            // order's (c-SEA-2: peasant at 51.88, 20839 freed before 15437
            // at 52.0146).
            // PROVISIONAL: read on this one builder.
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                let at = u.entries.order.len().saturating_sub(1);
                u.entries.order.insert(at, record);
            }
            state.table.ai_builder_released = true;
            let first = state.table.next_creation();
            super::harvest::order_harvest(state, h, mine);
            state.table.ai_builder_released = false;
            // One with lumber gets the return order only: delivered, it is idle
            // (SPEC-0029, "A job for a worker that carries a load"; c-SEA-4:
            // peasant 42087, released at 187.554016, 83120 .. 83113 freed at
            // 190.009003).
            // PROVISIONAL: one with gold is not read.
            if matches!(
                super::harvest::carried(state, h),
                Some((super::harvest::Resource::Lumber, _))
            ) {
                let kept = state.table.entries_created(first, first + 8);
                super::harvest::no_delivery(state, h, kept);
            }
        }
        // Its first update is that of this tick (c-SEA-4: peasant 42660, released at
        // 273.79, turning and searching at 273.794983).
        if bound.is_some() {
            ordered_before_update(state, h);
        }
    }
}

/// The workers that came near their sites at the updates of this tick
/// start their buildings after the script's timers of the tick, as in
/// c-RSR-1 (SPEC-0026). The worker then stands with order `repair` until
/// the building is finished.
///
/// PROVISIONAL: in c-RTI-1 two buildings were started before the timers
/// of their tick; what decides is SPEC-0026 open question 6.
pub(super) fn start_buildings(state: &mut State) {
    builders_sent_back(state, None);
    super::table::human_work_steps_due(state, None);
    let (updates, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.ai_worker_updates)
        .into_iter()
        .partition(|&at| at <= state.ticks);
    state.ai_worker_updates = later;
    for _ in updates {
        state
            .table
            .take(state.table.now, "AI production: worker update");
    }

    let (followups, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.ai_build_followups)
        .into_iter()
        .partition(|(at, _)| *at <= state.ticks);
    state.ai_build_followups = later;
    for (_, entries) in followups {
        for entry in entries {
            state
                .table
                .free(state.table.now, entry, "AI build: retained plan");
        }
    }

    let (plans, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.ai_builds)
        .into_iter()
        .partition(|(at, _, _, _, _, _, _, _)| *at <= state.ticks && state.update_now);
    state.ai_builds = later;
    for plan in plans {
        start_ai_build(state, plan);
    }

    for (h, type_id, site) in std::mem::take(&mut state.starting) {
        let Some(Object::Unit(u)) = state.objects.get(&h) else {
            continue;
        };
        if u.movement
            .is_none_or(|m| m.order != (Order::Build { type_id }) || m.target != site)
        {
            continue;
        }
        let ai_supply = state.ai_supply_builders.remove(&h);
        let undead_supply = ai_supply
            && state
                .unit(Some(h))
                .and_then(|u| state.data.units.get(&u.type_id))
                .is_some_and(|unit_type| unit_type.race.eq_ignore_ascii_case("undead"));
        let supply_release = if ai_supply {
            super::table::ai_supply_construction_started(state, h)
        } else {
            Vec::new()
        };
        state.table.ai_constructing = ai_supply;
        state.table.ai_supply_constructing = ai_supply;
        let building = start_construction(state, h, type_id, site);
        state.table.ai_constructing = false;
        state.table.ai_supply_constructing = false;
        let Some(building) = building else {
            continue;
        };
        if undead_supply && let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.entries.ai_build_release = supply_release;
        }
        // The other races keep showing their build order (c-SDD-1).
        let other = state
            .unit(Some(building))
            .and_then(|b| b.construction.as_ref())
            .is_some_and(|c| c.alone || c.inside.is_some());
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(m) = u.movement.as_mut()
        {
            m.order = Order::Repair { building };
            if !other {
                m.order_id = ORDER_REPAIR;
            }
        }
        state.drop_path(h);
    }
}

/// Whether `h` is a worker and `building` a building of its player under
/// construction.
fn unfinished_of_own(state: &State, h: u32, building: u32) -> bool {
    let worker = state
        .unit(Some(h))
        .filter(|u| state.data.units.get(&u.type_id).is_some_and(|t| t.worker));
    match (worker, state.objects.get(&building)) {
        (Some(w), Some(Object::Unit(b))) => {
            b.alive && b.owner == w.owner && b.construction.is_some()
        }
        _ => false,
    }
}

/// Whether worker `h` sent to `building` has work there: to go on building it or
/// to repair it (SPEC-0056).
fn to_work_on(state: &State, h: u32, building: u32) -> bool {
    unfinished_of_own(state, h, building) || super::repair::hurt_of_own(state, h, building)
}

/// Whether `building` is not under construction.
pub(super) fn finished(state: &State, building: u32) -> bool {
    state
        .unit(Some(building))
        .is_some_and(|b| b.construction.is_none())
}

/// Worker `h` orders itself to repair `building` (SPEC-0056; c-SEA-4: peon 41863
/// at 258.697784).
pub(super) fn repair_order(state: &mut State, h: u32, building: u32) {
    let Some(at) = position_of(state, building) else {
        return;
    };
    if order(state, h, Order::Resume { building }, ORDER_REPAIR, at) {
        super::table::repair_ordered_itself(state, h, building);
    }
}

/// Whether `h` walks to a point, on a move or an attack-move without a target.
pub(super) fn walks_to_point(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        u.attack.is_none()
            && u.movement
                .is_some_and(|m| m.ordered() && matches!(m.order, Order::Point))
    })
}

/// Worker `h` is sent to repair `building` by its computer player: it leaves its
/// gathering, placed again off ground another unit holds (SPEC-0056; c-SEA-4: peon
/// 42556 at 263.995483).
pub(super) fn repair_order_by_ai(state: &mut State, h: u32, building: u32) {
    let Some(at) = position_of(state, building) else {
        return;
    };
    if super::harvest::gathers(state, h) || super::harvest::returning(state, h) {
        super::harvest::work_left_with_load(state, h);
        let clock = order_clock(state);
        halt_at(state, h, clock);
        super::harvest::replace(state, h);
    }
    if order(state, h, Order::Resume { building }, ORDER_REPAIR, at) {
        super::table::repair_ordered_by_ai(state, h, building);
    }
}

/// The finished building worker `h` repairs or is on its way to repair.
pub(super) fn repaired_by(state: &State, h: u32) -> Option<u32> {
    let m = state.unit(Some(h)).filter(|u| u.alive)?.movement?;
    match m.order {
        Order::Repair { building } | Order::Resume { building } => {
            finished(state, building).then_some(building)
        }
        _ => None,
    }
}

/// Whether `target` is a destructable (a tree to gather).
fn is_tree_target(state: &State, target: u32) -> bool {
    matches!(state.objects.get(&target), Some(Object::Destructable(_)))
}

/// Unit `m` turns to `target`: its heading points at its position, which
/// its facing follows.
fn face_target(state: &State, m: &mut Moving, target: u32, min: [u32; 2]) {
    if let Some(at) = position_of(state, target) {
        let at = relative(at, min);
        m.heading = angle(sub(at[0], m.origin[0]), sub(at[1], m.origin[1]));
    }
}

/// The buildings a living worker builds now (order `repair`, standing).
pub(super) fn worked(state: &State) -> std::collections::BTreeSet<u32> {
    state
        .units
        .iter()
        .filter_map(|h| match state.objects.get(h) {
            Some(Object::Unit(u)) if u.alive => match u.movement.map(|m| m.order) {
                Some(Order::Repair { building }) => Some(building),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// Ticks from the start of a building to the tick work begins, with the
/// worker moved off its footprint (SPEC-0026: usually two updates; 18
/// ticks were also seen and the rule is not known). Without the move work
/// begins in the tick of the start.
const WORK_DELAY_MOVED: u64 = 12;

/// Worker `h` starts a building of `type_id` at `site` (SPEC-0026): the
/// building appears there with a tenth of its life, its alarm draws game
/// generator 21 once, and a worker that stands on its footprint moves to
/// a free place next to it. The building.
///
/// PROVISIONAL: the worker's free place is the nearest cell centre whose
/// cells are all passable (open question 2).
fn start_construction(state: &mut State, h: u32, type_id: i32, site: [u32; 2]) -> Option<u32> {
    let owner = state.unit(Some(h)).map(|u| u.owner)?;
    let facing = 270f32.to_bits();
    let building = super::widgets::create_unit(state, owner, type_id, [site[0], site[1], facing])?;
    // Creation first counted it as made and alive. While it is under
    // construction it instead occupies `q2`; completion transfers it to
    // `q1` and `q4` (c-SEA-1: the first two Orc Burrows, hub #15).
    super::widgets::type_record(state, owner, type_id, |q| {
        q[1] -= 1;
        q[2] += 1;
        q[4] -= 1;
    });
    super::table::construction_begun(state, h, building);
    // It enters its regions where it stands (SPEC-0049).
    super::regions::test_unit(state, building);
    // Its food comes when it is finished.
    let food = state.data.units.get(&type_id).map_or(0, |t| t.food_made);
    *state.setup.player_states.entry((owner, 4)).or_default() -= food;
    // The other races (SPEC-0026, "Other races"): the acolyte is moved off
    // and the building grows alone; a wisp or a peon goes inside, hidden,
    // to the building's position. Their work starts at once from the
    // start's clock.
    let race = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(String::new(), |t| t.race.to_ascii_lowercase());
    let other = matches!(race.as_str(), "undead" | "nightelf" | "orc");
    let goes_in = matches!(race.as_str(), "nightelf" | "orc");
    // A wisp that starts an ancient gives up its food at once; it is
    // consumed at the finish (c-SEA-4: 41930's Ancient of War at 33.750, 8 ->
    // 7; 43612's Ancient of Wonders at 110.248, 17 -> 16). One building an
    // altar or a moon well comes back out and keeps it.
    if matches!(
        &type_id.to_be_bytes(),
        b"eaom" | b"eaoe" | b"eaow" | b"etrp" | b"eden"
    ) {
        let food = state
            .unit(Some(h))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(0, |t| t.food_used);
        *state.setup.player_states.entry((owner, 5)).or_default() -= food;
    }
    let moved = if goes_in {
        let at = state.unit(Some(building)).map(|b| (b.x, b.y));
        if let (Some((x, y)), Some(Object::Unit(u))) = (at, state.objects.get_mut(&h)) {
            u.x = x;
            u.y = y;
            u.hidden = true;
        }
        false
    } else {
        move_off_footprint(state, h)
    };
    let moved = moved && !other;
    // An Ancient uses its wisp up: the wisp counts as alive no more from
    // the start (SPEC-0026, "Other races"; c-SEA-1: wisp 10585 at
    // 33.115017).
    // PROVISIONAL: its removal at the completion is not made yet.
    if race == "nightelf"
        && state
            .data
            .units
            .get(&type_id)
            .is_some_and(|t| super::table::roots_type(state, t))
        && let Some((worker_owner, worker_type)) = state.unit(Some(h)).map(|u| (u.owner, u.type_id))
    {
        super::widgets::type_record(state, worker_owner, worker_type, |q| q[4] -= 1);
    }
    let data = state.data.units.get(&type_id);
    let (max, build_time) = data.map_or((0, 0), |t| (t.hp, t.build_time));
    let base = mul(max, TENTH);
    let rate = div(mul(max, NINE_TENTHS), build_time);
    // Work begins at once, or later with the worker moved; `Tb` is the
    // clock of that tick plus 0.0001 (`game::construction`).
    let delay = if moved {
        moved_delay(state, h, building)
    } else {
        0
    };
    let begin = state.ticks + delay;
    state.table.human_work_delay = delay;
    // A Human builder that must turn to the building first walks there; one
    // facing it from its new place works at once (c-SEA-2: peasant 12272 at
    // the barracks of 21.327421 and farm 10068 of 50.665371 turn, 12342 at the
    // altar of 1.949998 does not; c-SEA-4: 43271 at the farm of 219.228149,
    // 0.03 off, does not).
    state.table.human_moved_off = delay > 0 && race == "human";
    let mut construction = super::Construction::new(base, rate, max, build_time, begin);
    construction.builder = h;
    construction.turning = delay > 0;
    construction.alone = race == "undead";
    construction.inside = goes_in.then_some(h);
    if race == "undead" {
        // It keeps its build order 1 s, then stands idle (c-SDD-1: 201 ticks).
        let start = if state.update_now {
            state.update_time
        } else {
            order_time(state)
        };
        state.released.push((h, add(start, ONE)));
    }
    // The rest of its start after the start event's triggers, if its owner
    // has any (`widgets::constructions`; c-SCA-1, hub #14).
    let triggers = state.events.iter().any(|r| {
        matches!(*r, super::widgets::Registration::PlayerUnit { player, event, .. }
            if player == owner && event == super::widgets::EVENT_PLAYER_UNIT_CONSTRUCT_START)
    });
    if triggers {
        state.pending_starts.push((h, building, delay > 0));
    } else {
        super::table::construction_rest(state, h, building, delay > 0);
    }
    // The other races grow from the clock itself (`Tb = Ts`).
    let tb = if other {
        state.move_clock
    } else {
        add(state.move_clock, GROWTH_OFFSET)
    };
    let end = (delay == 0).then(|| construction.work(tb));
    if let Some(Object::Unit(b)) = state.objects.get_mut(&building) {
        b.life = super::Regenerating::full(max, 0);
        b.life.set(base);
        b.construction = Some(Box::new(construction));
    }
    state.object_timers.retain(|&(_, of)| of != building);
    if let Some(end) = end {
        super::training::start_timer(
            state,
            end,
            super::training::EngineTimer::Construction(building),
        );
    }
    state.constructions.push((false, building));
    Some(building)
}

/// The ticks from the start of a building to the update at which worker
/// `h`, moved off its footprint, starts working: as a helper starts
/// (hub #13), at the update that finds its heading within 0.2 of the
/// building's centre, turning by its turn rate at each update after the
/// first (c-SBZ-1: peasant 4 moved to (720, -528), 6 degrees off the
/// barracks' centre, at once; SPEC-0026: one 41 degrees away, 12 ticks).
///
/// PROVISIONAL: SPEC-0026's 18-tick cases are not checked against it.
fn moved_delay(state: &State, h: u32, building: u32) -> u64 {
    let (Some(u), Some(b)) = (state.unit(Some(h)), state.unit(Some(building))) else {
        return WORK_DELAY_MOVED;
    };
    let heading = u.movement.map_or(u.facing, |m| normal(m.heading));
    let to = angle(sub(b.x, u.x), sub(b.y, u.y));
    let rate = state.data.units.get(&u.type_id).map_or(PI, |t| t.turn_rate);
    let mut d = real_of(super::facing::angle_difference(to, heading)).abs();
    if d < ATTACK_ANGLE {
        return 0;
    }
    let mut ticks = 0;
    loop {
        ticks += 6;
        if d < ATTACK_ANGLE {
            return ticks;
        }
        d = if d <= real_of(rate) {
            0.0
        } else {
            real_of(sub(d.to_bits(), rate))
        };
    }
}

/// 0.1 and 0.9.
const TENTH: u32 = 0x3DCC_CCCD;
const NINE_TENTHS: u32 = 0x3F66_6666;
/// 0.0001 (SPEC-0026, `Tb`).
const GROWTH_OFFSET: u32 = 0x38D1_B717;

/// Moves worker `h` off a footprint it stands on; whether it was moved.
fn move_off_footprint(state: &mut State, h: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(u) = state.unit(Some(h)) else {
        return false;
    };
    let class =
        crate::path::size_class(state.data.units.get(&u.type_id).map_or(0, |t| t.collision));
    let here = mul_both(relative([u.x, u.y], min), CELL);
    let Some(grid) = state.grid.as_ref() else {
        return false;
    };
    let free = |p: [u32; 2]| {
        crate::path::occupied_cells(p, class)
            .iter()
            .all(|&(x, y)| grid.passable(x, y))
    };
    if free(here) {
        return false;
    }
    let (cx, cy) = crate::path::cell_of(here);
    // The ring search of a unit made on occupied ground (SPEC-0013): rings
    // round its cell, each from the bottom side's second cell, the first
    // free place (c-SBZ-1: peasant 4 to (720, -528) at the barracks, hub
    // #13).
    let mut found = None;
    'rings: for n in 1..=8 {
        let (l, r, b, t) = (cx - n, cx + n, cy - n, cy + n);
        let ring = ((l + 1)..=r)
            .map(|i| (i, b))
            .chain(((b + 1)..=t).map(|j| (r, j)))
            .chain((l..r).rev().map(|i| (i, t)))
            .chain((b..t).rev().map(|j| (l, j)));
        for (i, j) in ring {
            let p = [i, j].map(|c| add(i2r(c), 0x3F00_0000));
            if free(p) {
                found = Some(p);
                break 'rings;
            }
        }
    }
    let Some(p) = found else {
        return false;
    };
    let [x, y] = absolute(mul_both(p, CELLS_TO_WORLD), min);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.x = x;
        u.y = y;
        if let Some(m) = u.movement.as_mut() {
            m.origin = relative([x, y], min);
        }
    }
    true
}

/// A gathering order of `game::harvest` for worker `h`: walking to its
/// mine, tree or drop-off at `target`.
pub(super) fn harvest_order(
    state: &mut State,
    h: u32,
    gather: Order,
    order_id: i32,
    target: [u32; 2],
) -> bool {
    let done = order(state, h, gather, order_id, target);
    if done {
        set_attack_move(state, h, None);
    }
    done
}

/// Unit `h` joins a fight on `target` as an idle unit answering a call
/// for help (SPEC-0019): an attack with order id 0 after its reaction
/// delay from this tick, or from the time `from` on the timer queue.
pub(super) fn join_fight(state: &mut State, h: u32, target: u32, from: Option<u32>) -> bool {
    if holds_off(state, h, target) {
        return false;
    }
    let tick = state.ticks;
    let Some(at) = position_of(state, target) else {
        return false;
    };
    let taken = order(state, h, Order::Attack { target }, 0, at);
    if taken {
        let delay = mul(
            state.game_random[REACTION].fraction(),
            state.combat.reaction_delay,
        );
        match from {
            // From the expiry of the caller's check (SPEC-0019).
            Some(time) => react_until(state, h, add(time, delay)),
            None => react(state, h, tick, delay, tick),
        }
    }
    taken
}

/// The side of a cell of the grid a call for help walks (SPEC-0019).
pub(super) const CALL_CELL: f32 = 256.0;

/// `units` in the order a call for help visits them (SPEC-0019, "Order of
/// the responders"): by cells of 256 from the map's lower left corner,
/// the rows from the bottom up, in a row from left to right, in a cell
/// the unit created later first; a unit lies in the cell of its position
/// less its collision size.
pub(super) fn call_order(state: &State, mut units: Vec<u32>) -> Vec<u32> {
    let [x0, y0] = [state.world_bounds[0], state.world_bounds[1]].map(real_of);
    let created: BTreeMap<u32, usize> = state
        .units
        .iter()
        .enumerate()
        .map(|(i, &h)| (h, i))
        .collect();
    let key = |h: &u32| {
        let Some(u) = state.unit(Some(*h)) else {
            return (i64::MAX, i64::MAX, 0);
        };
        let c = state
            .data
            .units
            .get(&u.type_id)
            .map_or(0.0, |t| real_of(t.collision));
        // The first cell of its box in the scan, rows from the bottom and
        // each row from the left, and in it the unit that entered last
        // first (c-RXD-1: creeps 8 before 6 at 1557, 7 before 9 at 5919).
        match u.call_cells.iter().min_by_key(|((x, y), _)| (*y, *x)) {
            Some(&((x, y), seq)) => (y, x, -(seq as i64)),
            None => {
                let cell =
                    |v: u32, origin: f32| ((real_of(v) - c - origin) / CALL_CELL).floor() as i64;
                let index = created.get(h).copied().unwrap_or(0) as i64;
                (cell(u.y, y0), cell(u.x, x0), -index)
            }
        }
    };
    units.sort_by_key(key);
    units
}

/// Keeps the cells of the grid of calls for help up to date: each unit is
/// entered in every cell of 256 its box (its position, at its last commit
/// when it walks, plus or minus its collision size) covers, newest first
/// (SPEC-0019, "Order of the responders").
pub(super) fn refresh_call_cells(state: &mut State) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let units = state.units.clone();
    for h in units {
        let Some(Object::Unit(u)) = state.objects.get(&h) else {
            continue;
        };
        let c = state
            .data
            .units
            .get(&u.type_id)
            .map_or(0.0, |t| real_of(t.collision));
        let [x, y] = u.movement.map_or(
            [
                real_of(u.x) - real_of(min[0]),
                real_of(u.y) - real_of(min[1]),
            ],
            |m| [real_of(m.origin[0]), real_of(m.origin[1])],
        );
        let span = |p: f32| {
            (((p - c) / CALL_CELL).floor() as i64)..=(((p + c) / CALL_CELL).floor() as i64)
        };
        let cells: Vec<(i64, i64)> = span(y)
            .flat_map(|cy| span(x).map(move |cx| (cx, cy)))
            .collect();
        let old = u.call_cells.clone();
        if old.len() == cells.len() && old.iter().all(|(c, _)| cells.contains(c)) {
            continue;
        }
        let mut next = state.call_entries;
        let new: Vec<((i64, i64), u64)> = cells
            .into_iter()
            .map(|cell| match old.iter().find(|(c, _)| *c == cell) {
                Some(&kept) => kept,
                None => {
                    next += 1;
                    (cell, next)
                }
            })
            .collect();
        state.call_entries = next;
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.call_cells = new;
        }
    }
}

/// Creep `h` walks home to `home` with a `move` order (SPEC-0030).
pub(super) fn move_home(state: &mut State, h: u32, home: [u32; 2]) -> bool {
    let done = order(state, h, Order::Point, ORDER_MOVE, home);
    if done {
        set_attack_move(state, h, None);
        super::table::game_order(state, h);
    }
    done
}

/// Unit `h`'s cast ends (SPEC-0035): it is left with no order (an
/// attack-move before it is not taken up again), and its acquisition check
/// comes 0.01 s after its queue time `now` (c-RZH-1: the Mountain King's
/// Storm Bolt ending at 991, its check taking creep 7 at 993).
pub(super) fn end_cast_at(state: &mut State, h: u32, now: u32) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.attack_move = None;
        if u.acquire_phase != super::NO_PHASE {
            u.next_acquire = add(now, AFTER_DEATH);
        }
    }
    halt(state, h);
}

/// Whether unit `h` is on an attack: in a swing, or after a target.
pub(super) fn attacks_now(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        u.attack.is_some()
            || u.movement
                .is_some_and(|m| matches!(m.order, Order::Attack { .. }))
    })
}

/// Whether unit `h`'s own check for enemies would find one.
pub(super) fn finds_enemy(state: &State, h: u32) -> bool {
    Targets::new(state).nearest_enemy(state, h).is_some()
}

/// Unit `h`, stopped at queue time `now`, stands without an order and checks for enemies
/// 0.01 s later.
pub(super) fn idle_check_after(state: &mut State, h: u32, now: u32) {
    state.acquire_starts += 1;
    let seq = state.acquire_starts;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        if let Some(m) = u.movement.take() {
            u.facing = m.heading;
        }
        u.shown_order = None;
        if u.acquire_phase != super::NO_PHASE {
            u.next_acquire = add(now, AFTER_DEATH);
            u.acquire_seq = seq;
            u.entries.skip_check = false;
        }
    }
}

/// Unit `h` stops where it is, its order over.
pub(super) fn stop(state: &mut State, h: u32) {
    halt(state, h);
}

/// Whether unit `h`'s stored heading (its facing without a movement) is
/// within 0.2 of the direction to point `at` (SPEC-0035).
pub(super) fn turned_to(state: &State, h: u32, at: [u32; 2]) -> bool {
    let Some(u) = state.unit(Some(h)) else {
        return false;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let (here, there) = (relative([u.x, u.y], min), relative(at, min));
    let a = angle(sub(there[0], here[0]), sub(there[1], here[1]));
    let heading = u.movement.map_or(u.facing, |m| m.heading);
    real_of(super::facing::angle_difference(a, heading)).abs() < ATTACK_ANGLE
}

/// Unit `h` walks into the range of its cast on `target` (SPEC-0035).
pub(super) fn cast_order(state: &mut State, h: u32, target: u32, order_id: i32) -> bool {
    let Some(at) = position_of(state, target) else {
        return false;
    };
    cast_order_at(state, h, target, order_id, at)
}

/// [`cast_order`] with `at` as the target's place.
pub(super) fn cast_order_at(
    state: &mut State,
    h: u32,
    target: u32,
    order_id: i32,
    at: [u32; 2],
) -> bool {
    let taken = order(state, h, Order::Cast { target }, order_id, at);
    // The target's place is its first goal, renewed as a chase's (SPEC-0050).
    let min = [state.world_bounds[0], state.world_bounds[1]];
    if taken
        && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        let here = relative([u.x, u.y], min);
        m.chase = Some(countdown(here, relative(at, min)) + 1);
    }
    taken
}

/// Unit `h` walks into range of its cast on point `at` (SPEC-0043).
pub(super) fn cast_point_order(state: &mut State, h: u32, order_id: i32, at: [u32; 2]) -> bool {
    order(state, h, Order::CastAt, order_id, at)
}

/// A unit just trained walks to the rally point of its building, by the
/// rules of `move` with the order id 851970 (SPEC-0027).
pub(super) fn rally_order(state: &mut State, h: u32, target: [u32; 2]) -> bool {
    order(state, h, Order::Point, super::training::ORDER_RALLY, target)
}

/// Whether unit `h` is a building.
fn is_building(state: &State, h: u32) -> bool {
    state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .is_some_and(|t| t.building)
}

/// Takes unit `h` out of the stop of its target checks for an order
/// (SPEC-0045): whether they were stopped.
fn take_checks_off(state: &mut State, h: u32) -> bool {
    match state.objects.get_mut(&h) {
        Some(Object::Unit(u)) => std::mem::take(&mut u.checks_off),
        _ => false,
    }
}

/// After an order of unit `h` whose target checks were stopped (`off`):
/// a taken order restarts them with 0.01 s, unless it stopped them again;
/// one not taken leaves them stopped (SPEC-0045; c-RZJ-1: the Paladin's
/// attack-move at 4901).
fn resume_checks(state: &mut State, h: u32, off: bool, taken: bool) {
    let now = state.move_clock;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && off
    {
        if !taken {
            u.checks_off = true;
        } else if !u.checks_off && u.acquire_phase != super::NO_PHASE {
            u.next_acquire = add(now, AFTER_DEATH);
        }
    }
}

/// `IssuePointOrder(h, name, target)`: what the native returns.
pub(super) fn point_order(state: &mut State, h: u32, name: &str, target: [u32; 2]) -> bool {
    // An order without Shift empties the queue (SPEC-0031).
    super::queue::clear(state, h);
    super::harvest::paid_order_given(state, h, false);
    let off = take_checks_off(state, h);
    let (taken, done) = point_order_taken(state, h, name, target, true);
    resume_checks(state, h, off, taken);
    done
}

/// A point order: whether the unit took it, and what the native returns.
fn point_order_taken(
    state: &mut State,
    h: u32,
    name: &str,
    target: [u32; 2],
    stop: bool,
) -> (bool, bool) {
    // A building takes `setrally` and `smart` on the ground as its rally
    // point (SPEC-0027).
    if (name == "setrally" || name == "smart") && is_building(state, h) {
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.rally = Some(target);
        }
        return (true, true);
    }
    // A point spell (SPEC-0043).
    if let Some(taken) = super::cast::point_order(state, h, name, target) {
        // A new order ends an attack-move.
        if taken {
            set_attack_move(state, h, None);
        }
        return (taken, taken);
    }
    let here = state.unit(Some(h)).map(|u| [u.x, u.y]);
    if stop && matches!(name, "move" | "attack" | "patrol" | "smart") {
        freeze(state, h);
    }
    let (taken, done) = match (name, here) {
        ("move", _) => {
            let done = order(state, h, Order::Point, ORDER_MOVE, target);
            (done, done)
        }
        ("attack", _) => {
            let done = order(state, h, Order::Point, ORDER_ATTACK, target);
            // The order, its attack ability's entries and the path
            // objects are made, and some freed, in this tick (SPEC-0024;
            // c-RXR-1, tick 301).
            if done {
                state.objects_change();
            }
            (done, done)
        }
        ("patrol", Some(home)) => {
            let done = order(state, h, Order::Patrol { home }, ORDER_PATROL, target);
            (done, done)
        }
        // The unit obeys, but the native gives false (SPEC-0019).
        ("smart", _) => (order(state, h, Order::Point, ORDER_SMART, target), false),
        _ => (false, false),
    };
    if taken {
        // An attack to a point checks for enemies on the way, the first
        // time 0.01 s later, then every 0.5 s (SPEC-0019, "Attack-move
        // with enemies"; c-RZH-1: the checks of 303 and of 1003).
        let attack_move = (name == "attack").then(|| AttackMove {
            point: target,
            next_check: add(order_time(state), AFTER_DEATH),
            resume_at: None,
            resume_q: None,
            periodic: None,
        });
        set_attack_move(state, h, attack_move);
    }
    (taken, done)
}

/// `IssueTargetOrder(h, name, target)`: `attack` and `move`. A new order
/// ends an attack-move.
pub(super) fn target_order(state: &mut State, h: u32, name: &str, target: u32) -> bool {
    super::queue::clear(state, h);
    super::harvest::paid_order_given(state, h, matches!(name, "harvest" | "smart"));
    let off = take_checks_off(state, h);
    let done = target_order_taken(state, h, name, target);
    resume_checks(state, h, off, done);
    if done {
        set_attack_move(state, h, None);
    }
    done
}

/// `IssueImmediateOrder(h, name)`: `stop`, `holdposition` and `move`. A
/// new order ends an attack-move.
pub(super) fn immediate_order(state: &mut State, h: u32, name: &str) -> bool {
    super::queue::clear(state, h);
    super::harvest::paid_order_given(state, h, matches!(name, "stop" | "holdposition"));
    let off = take_checks_off(state, h);
    let done = immediate_order_taken(state, h, name);
    resume_checks(state, h, off, done);
    if done {
        set_attack_move(state, h, None);
    }
    done
}

/// The order id of `entangleinstant`.
const ORDER_ENTANGLE: i32 = 852_148;
/// A tree of life within this of a gold mine's centre entangles it (its
/// `Aent` range 500, its collision 144 and a margin, SPEC-0029: it stops
/// about 656 from the mine).
/// PROVISIONAL: the margin of 12 is fitted to c-SDB-1 and c-SDC-1.
const ENTANGLE_REACH: f32 = 656.0;

/// A tree of life on its way to entangle a gold mine (SPEC-0029, "Night
/// Elf: entangling a gold mine"): uprooting to a queue time, walking,
/// rooting at a tick, rooted to a queue time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entangling {
    Uprooting { tree: u32, mine: u32, until: u32 },
    Walking { tree: u32, mine: u32 },
    Rooting { tree: u32, mine: u32, at: u64 },
    Rooted { tree: u32, mine: u32, until: u32 },
}

impl Entangling {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        if let Entangling::Uprooting { until, .. } | Entangling::Rooted { until, .. } = self {
            super::wrap::back(until, by);
        }
    }
}

/// `entangleinstant`: tree of life `h` entangles gold mine `mine`. Near it,
/// at once (c-SCC-1: the Night Elf start, hub #15); farther, it uproots
/// (2.5 s), walks to it, roots on the building grid at its next update and
/// entangles it 2.5 s later (c-SDB-1, c-SDC-1).
fn entangle(state: &mut State, h: u32, mine: u32) -> bool {
    let entangles = state.unit(Some(h)).is_some_and(|u| {
        state
            .data
            .units
            .get(&u.type_id)
            .is_some_and(|t| t.abilities.contains(&i32::from_be_bytes(*b"Aent")))
    });
    let mine_at = state
        .unit(Some(mine))
        .filter(|m| m.alive && !m.hidden && m.type_id == i32::from_be_bytes(*b"ngol"))
        .map(|m| [m.x, m.y]);
    let (Some(at), Some(tree)) = (mine_at, state.unit(Some(h)).map(|u| [u.x, u.y])) else {
        return false;
    };
    if !entangles {
        return false;
    }
    let (dx, dy) = (sub(tree[0], at[0]), sub(tree[1], at[1]));
    if real_of(add(mul(dx, dx), mul(dy, dy))) <= ENTANGLE_REACH * ENTANGLE_REACH {
        return entangle_now(state, h, mine);
    }
    let until = add(state.timers.time(), ROOT_TIME.to_bits());
    state.entangling.push(Entangling::Uprooting {
        tree: h,
        mine,
        until,
    });
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.shown_order = Some((ORDER_ENTANGLE, u64::MAX));
    }
    true
}

/// The time to uproot and to root (`Aroo` `Dur`, 2.5 s).
const ROOT_TIME: f32 = 2.5;
/// The distance from the mine of the point a tree of life walks to and
/// roots at (SPEC-0029; c-SDB-1, hub #15).
const ROOT_DISTANCE: f32 = 640.0;

/// Tree of life `h` entangles gold mine `mine` now: the mine is hidden and
/// an entangled gold mine of the tree's player stands in its place with
/// its gold.
fn entangle_now(state: &mut State, h: u32, mine: u32) -> bool {
    let Some((x, y, gold)) = state
        .unit(Some(mine))
        .filter(|m| m.alive && !m.hidden)
        .map(|m| (m.x, m.y, m.resources))
    else {
        return false;
    };
    let owner = state.unit(Some(h)).map_or(-1, |u| u.owner);
    let Some(egol) =
        super::widgets::create_unit(state, owner, i32::from_be_bytes(*b"egol"), [x, y, 0])
    else {
        return false;
    };
    if let Some(Object::Unit(m)) = state.objects.get_mut(&mine) {
        m.hidden = true;
    }
    if let Some(Object::Unit(e)) = state.objects.get_mut(&egol) {
        e.resources = gold;
    }
    super::table::entangled(state, mine, egol);
    true
}

/// The trees of life on their way to entangle, at this tick.
///
/// PROVISIONAL: the walk is a plain move to the mine's position; the
/// objects of the walk and of the rooting are not read.
pub(super) fn entangling(state: &mut State) {
    let end = add(state.move_clock, crate::timers::TICK);
    let tick = state.ticks;
    let due = |q: u32| f32::from_bits(q) <= f32::from_bits(end);
    for e in std::mem::take(&mut state.entangling) {
        let next = match e {
            Entangling::Uprooting { tree, mine, until } if due(until) => {
                // Uprooted: its footprint goes and it walks.
                super::obstacles::died(state, tree);
                // Its goal is the building-grid point 640 from the mine on
                // the line to the tree, where it roots (c-SDB-1: (0, 256),
                // hub #15).
                let goal = match (state.unit(Some(mine)), state.unit(Some(tree))) {
                    (Some(m), Some(t)) => {
                        let (dx, dy) = (sub(t.x, m.x), sub(t.y, m.y));
                        let len = sqrt(add(mul(dx, dx), mul(dy, dy)));
                        let k = div(ROOT_DISTANCE.to_bits(), len);
                        let (x, y) = (add(m.x, mul(dx, k)), add(m.y, mul(dy, k)));
                        let (x, y) =
                            super::obstacles::site(state, t.type_id, x, y, 270f32.to_bits());
                        Some([x, y])
                    }
                    _ => None,
                };
                if let Some(at) = goal {
                    order(state, tree, Order::Point, ORDER_ENTANGLE, at);
                }
                Some(Entangling::Walking { tree, mine })
            }
            Entangling::Walking { tree, mine } => {
                let (t, m) = (state.unit(Some(tree)), state.unit(Some(mine)));
                let near = match (t, m) {
                    (Some(t), Some(m)) => {
                        let (dx, dy) = (sub(t.x, m.x), sub(t.y, m.y));
                        real_of(add(mul(dx, dx), mul(dy, dy))) <= ENTANGLE_REACH * ENTANGLE_REACH
                    }
                    _ => false,
                };
                if near {
                    if let Some(Object::Unit(u)) = state.objects.get_mut(&tree) {
                        u.movement = None;
                    }
                    state.drop_path(tree);
                    // It roots at its next update (c-SDB-1, c-SDC-1: 7 ticks).
                    Some(Entangling::Rooting {
                        tree,
                        mine,
                        at: tick + 7,
                    })
                } else {
                    Some(e)
                }
            }
            Entangling::Rooting { tree, mine, at } if at <= tick => {
                let place = state.unit(Some(tree)).map(|u| (u.type_id, u.x, u.y));
                if let Some((type_id, x, y)) = place {
                    let facing = 270f32.to_bits();
                    let ((x, y), footprint) =
                        super::obstacles::place_building(state, type_id, x, y, facing);
                    if let Some(Object::Unit(u)) = state.objects.get_mut(&tree) {
                        u.x = x;
                        u.y = y;
                        u.footprint = footprint.map(Box::new);
                    }
                }
                let until = add(state.timers.time(), ROOT_TIME.to_bits());
                Some(Entangling::Rooted { tree, mine, until })
            }
            Entangling::Rooted { tree, mine, until } if due(until) => {
                entangle_now(state, tree, mine);
                if let Some(Object::Unit(u)) = state.objects.get_mut(&tree) {
                    u.shown_order = None;
                }
                None
            }
            other => Some(other),
        };
        if let Some(n) = next {
            state.entangling.push(n);
        }
    }
}

fn target_order_taken(state: &mut State, h: u32, name: &str, target: u32) -> bool {
    if name == "entangleinstant" {
        return entangle(state, h, target);
    }
    // The order of an ability (SPEC-0035).
    if let Some(taken) = super::cast::order(state, h, name, target) {
        return taken;
    }
    if name == "move" {
        return follow_order(state, h, target, ORDER_MOVE);
    }
    // A second Orc worker cannot help on a building under construction
    // (SPEC-0026, "Other races"; c-SDD-1); nor can the other races' workers.
    // PROVISIONAL: read for a peon on a burrow.
    if matches!(name, "smart" | "repair")
        && unfinished_of_own(state, h, target)
        && state
            .unit(Some(h))
            .and_then(|u| state.data.units.get(&u.type_id))
            .is_some_and(|t| t.race.eq_ignore_ascii_case("orc"))
    {
        return false;
    }
    if matches!(name, "smart" | "repair") && unfinished_of_own(state, h, target) {
        // PROVISIONAL (not in SPEC-0026): a worker sent to its player's
        // building under construction goes on building it.
        let taken = match position_of(state, target) {
            Some(at) => order(
                state,
                h,
                Order::Resume { building: target },
                ORDER_REPAIR,
                at,
            ),
            None => false,
        };
        // Its objects (c-SBZ-1: peasant 1 at 7.499695, hub #13).
        if taken {
            super::table::repair_ordered(state, h);
        }
        return taken;
    }
    // A worker on a gold mine or tree gathers from it; with a load on a
    // building that takes it, it delivers there (SPEC-0029).
    if matches!(name, "smart" | "harvest") && super::harvest::can_harvest(state, h, target) {
        return super::harvest::order_harvest(state, h, target);
    }
    if name == "smart" && super::harvest::can_deliver(state, h, target) {
        return super::harvest::order_deliver(state, h, target);
    }
    // A hero on an item on the ground picks it up (c-SBQ-1).
    if name == "smart" && can_pick_up(state, h, target) {
        return pick_up_order(state, h, target);
    }
    if name == "smart" {
        // On an enemy an attack, on anything else following it.
        if hostile(state, h, target) {
            return target_order_taken(state, h, "attack", target);
        }
        return follow_order(state, h, target, ORDER_SMART);
    }
    if name != "attack" {
        return false;
    }
    let armed = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .is_some_and(|t| t.weapon.is_some());
    match position_of(state, target) {
        Some(at) if armed && target != h && super::attack::standing(state, target) => {
            // The reaction delay (SPEC-0019).
            let delay = mul(
                state.game_random[REACTION].fraction(),
                state.combat.reaction_delay,
            );
            // The order starts the reaction timer, on the timer queue from
            // the order, and is carried out at its end: a chase walk is made
            // there (c-SBL-1: the hero at 8.5, its walk at 8.675406). A
            // timer already running (an acquisition's) is started again
            // (c-SBL-1: the Mountain King at 2.0, its walk at 2.062619).
            let timer = state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .is_some_and(|m| m.reaction_end.is_some());
            // A script's order takes its target anew, after those that
            // acquired it since (c-SBM-1: at kobold 5's death the Far Seer,
            // which acquired it after the footman, is handled first).
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.target_taken = None;
            }
            let done = order(state, h, Order::Attack { target }, ORDER_ATTACK, at);
            if done {
                let now = state.event_time.unwrap_or_else(|| state.timers.time());
                // For a unit let go from its pause in this tick the order starts
                // 0.01 s later, and its delay with it (c-SBQ-1: the ogre at 2.0,
                // its reaction part freed at 2.254992; `table::unpause_starts`).
                let unpaused = state
                    .unit(Some(h))
                    .is_some_and(|u| u.unpaused_at == Some(state.ticks));
                let now = if unpaused { add(now, AFTER_DEATH) } else { now };
                react_until(state, h, add(now, delay));
                // Without a timer running before, it swings one update after
                // its first update past the end at the earliest (SPEC-0019,
                // "When it starts").
                if !timer
                    && !unpaused
                    && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                    && let Some(m) = u.movement.as_mut()
                {
                    m.swing_waits = true;
                }
            }
            done
        }
        _ => false,
    }
}

/// The unit `h` waits `delay` seconds counted from `from`, and acts no
/// earlier than tick `earliest`: a walking unit stops at once and stands
/// during the delay (SPEC-0019).
fn react(state: &mut State, h: u32, from: u64, delay: u32, earliest: u64) {
    // At an impact, which comes at the end of the tick, it stops at its
    // per-tick position of the impact's tick (SPEC-0018; c-SAK-1: ogre 18
    // at the bolt of 22.562214).
    let clock = match state.event_time {
        Some(at) if state.impact_now => at,
        _ => state.move_clock,
    };
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        if let Some(m) = u.movement.as_mut() {
            m.reaction = Some((from, delay, earliest));
            m.walking = false;
            m.restart = false;
            m.skip = false;
            m.commit(clock);
            m.velocity = [0, 0];
        }
    }
}

/// `react` for an attack taken at an acquisition or a call for help: the
/// delay ends at `end` on the timer queue (SPEC-0019).
fn react_until(state: &mut State, h: u32, end: u32) {
    let tick = state.ticks;
    react(state, h, tick, 0, tick);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.reaction = None;
        m.reaction_end = Some(end);
    }
}

fn immediate_order_taken(state: &mut State, h: u32, name: &str) -> bool {
    // An ability without a target (SPEC-0037).
    if let Some(taken) = super::cast::immediate_order(state, h, name) {
        return taken;
    }
    match name {
        "stop" | "holdposition" => {
            // (The building a builder leaves, for its objects.)
            state.building_left =
                state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .and_then(|m| match m.order {
                        Order::Repair { building } => Some(building),
                        _ => None,
                    });
            let attacking = state.unit(Some(h)).is_some_and(|u| {
                u.attack.is_some()
                    || u.movement
                        .is_some_and(|m| matches!(m.order, Order::Attack { .. }))
            });
            let done = halt(state, h);
            if done && let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.holding = name == "holdposition";
            }
            // A hold-position order starts its Shadowmeld's and its
            // acquisition's 0.01 s steps itself (c-SCA-1: the archer at
            // 9.359430, both at 9.369429, hub #14).
            // PROVISIONAL: read for a unit attacking at the order; stop not read.
            if done && attacking && name == "holdposition" {
                let q = add(
                    state.event_time.unwrap_or_else(|| state.timers.time()),
                    AFTER_DEATH,
                );
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                    && u.acquire_phase != super::NO_PHASE
                {
                    u.next_acquire = q;
                    state.hold_fades.push((q, h, false));
                }
            }
            // Its building's growth stops at the order (c-SBZ-1: the farm
            // at 422.45 from 19.4977 s, hub #13).
            let (now, clock) = (state.timers.time(), state.move_clock);
            if done
                && let Some(b) = state.building_left
                && let Some(Object::Unit(u)) = state.objects.get_mut(&b)
                && let Some(c) = u.construction.as_mut()
                && c.builder == h
                && c.gone.is_none()
                && !c.alone
            {
                c.gone = Some(now);
                c.base = c.grown(clock);
                c.tb = Some(clock);
                c.turns = 0;
                c.factor = 0;
                c.rate = 0;
                super::training::cancel_timer(state, super::training::EngineTimer::Construction(b));
            }
            // `stop` takes the same objects (c-RTW-3: a player's stop at
            // 5.024874).
            if done {
                super::table::hold_ordered(state, h);
            }
            done
        }
        // PROVISIONAL: the game takes it and the current order reads 0
        // after it (SPEC-0019); here it stops the unit like `stop`.
        "move" => halt(state, h),
        // A worker takes its load back (SPEC-0029, not studied).
        "returnresources" => super::harvest::order_back(state, h),
        _ => false,
    }
}

/// The ids of the order names (SPEC-0019, "Order ids").
const ORDER_IDS: [(&str, i32); 13] = [
    ("smart", 851_971),
    ("stop", 851_972),
    ("cancel", 851_976),
    ("setrally", 851_980),
    ("attack", 851_983),
    ("attackground", 851_984),
    ("move", 851_986),
    ("patrol", 851_990),
    ("holdposition", 851_993),
    ("resumeharvesting", 852_017),
    ("harvest", 852_018),
    ("returnresources", 852_020),
    ("holybolt", 852_092),
];

/// `OrderId`: the id of `name` in any case, 0 for an unknown name.
fn order_id(name: &str) -> i32 {
    ORDER_IDS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map_or(0, |&(_, id)| id)
}

/// The name of the orders as the game knows it, for an order given by
/// name.
pub(super) fn known_order(name: &str) -> Option<&'static str> {
    order_name(order_id(name))
}

/// `OrderId2String`: the name of `id`, none for 0 and unknown ids.
pub(super) fn order_name(id: i32) -> Option<&'static str> {
    ORDER_IDS.iter().find(|&&(_, i)| i == id).map(|&(n, _)| n)
}

/// Whether units of `a` and `b` are enemies of each other.
pub(super) fn hostile(state: &State, a: u32, b: u32) -> bool {
    match (state.unit(Some(a)), state.unit(Some(b))) {
        (Some(a), Some(b)) => enemies(state, a.owner, b.owner),
        _ => false,
    }
}

/// Unit `h` takes its attack anew inside a timer of the world clock's
/// queue that expires at `clock`: it stops where it is then, and searches
/// towards its target's position then at its update (SPEC-0040; c-SAK-1:
/// the Blademaster at 4621).
pub(super) fn regive_attack(state: &mut State, h: u32, clock: u32) {
    let Some((target, order_id)) =
        state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .and_then(|m| match m.order {
                Order::Attack { target } => Some((target, m.order_id)),
                _ => None,
            })
    else {
        return;
    };
    let (tick, min) = (state.ticks, [state.world_bounds[0], state.world_bounds[1]]);
    let Some(at) = (match state.unit(Some(target)).and_then(|u| u.movement) {
        Some(t) => Some(absolute(t.position(clock), min)),
        None => position_of(state, target),
    }) else {
        return;
    };
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
        && m.walking
    {
        m.commit(clock);
        m.velocity = [0, 0];
        m.walking = false;
        let p = absolute(m.origin, min);
        (u.x, u.y) = (p[0], p[1]);
        let record = (tick, h, m.origin, m.velocity, m.heading, [0, 0]);
        if let Some(trace) = state.agent_trace.as_mut() {
            trace.push(record);
        }
    }
    // Taken up as a move to that point, the attack following when it is
    // done (SPEC-0040; c-SAK-1: a plain search at 4621, no chase).
    let taken = state.unit(Some(h)).and_then(|u| u.target_taken);
    if order(state, h, Order::Point, order_id, at)
        && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
    {
        u.target_taken = taken;
        if let Some(m) = u.movement.as_mut() {
            m.then_attack = Some(target);
        }
    }
}

/// A new point order stops a walking unit at once; it starts again as
/// from standing at its next update (SPEC-0019, "Stop, hold position and
/// new orders while walking").
/// [`freeze`] for other modules.
pub(super) fn freeze_now(state: &mut State, h: u32) {
    freeze(state, h);
}

fn freeze(state: &mut State, h: u32) {
    let (clock, later) = (
        state.captain_second.unwrap_or(state.move_clock),
        state.player_orders,
    );
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
        && m.walking
    {
        // The call of an impact, which comes at the end of the tick: the
        // unit moves this tick and stands from the next.
        if state.impact_now {
            m.halt_next = true;
            return;
        }
        // A player's order, given between two ticks, comes after the
        // motion of the next one.
        if later {
            m.stop_after_step = true;
            return;
        }
        m.commit(clock);
        m.velocity = [0, 0];
        m.walking = false;
        let record = (state.ticks, h, m.origin, m.velocity, m.heading, [0, 0]);
        if let Some(trace) = state.agent_trace.as_mut() {
            trace.push(record);
        }
    }
}

/// Walking unit `h` stops where it is at queue time `at`.
pub(super) fn stop_at(state: &mut State, h: u32, at: u32) {
    let tick = state.ticks;
    let min = [state.world_bounds[0], state.world_bounds[1]];
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
        && m.walking
    {
        m.commit(at);
        m.velocity = [0, 0];
        m.walking = false;
        let at = absolute(m.origin, min);
        (u.x, u.y) = (at[0], at[1]);
        let record = (tick, h, m.origin, m.velocity, m.heading, [0, 0]);
        if let Some(trace) = state.agent_trace.as_mut() {
            trace.push(record);
        }
    }
}

/// Standing unit `h`, its footprint taken, goes to the first free cell of the rings
/// round its own (SPEC-0021, "A unit whose cells are taken is moved at the start of
/// its walk").
fn put_on_free_cells(state: &mut State, h: u32) {
    let Some(at) = super::harvest::walk_place(state, h) else {
        return;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        [u.x, u.y] = at;
        if let Some(m) = u.movement.as_mut() {
            m.origin = relative(at, min);
        }
    }
}

/// A melee-AI worker whose assignment is replaced at a script timer commits
/// its old motion at that timer. A worker that was only turning may propel
/// after its next turn; one that was walking keeps the ordinary restart
/// stand (c-SEA-1, starting Orc peons, hub #15).
pub(super) fn ai_reassigned(state: &mut State, h: u32, repeated: bool) {
    super::harvest::ai_gathering(state, h);
    // A repeated harvest order to the same target keeps the old path and
    // motion even though its table records are replaced (c-SEA-1 at
    // 3.099971, second starting Orc peon, hub #15). `order` keeps the path
    // only for that same-target case.
    if repeated && state.paths.contains_key(&h) {
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(m) = u.movement.as_mut()
        {
            m.restart = false;
        }
        follow::reassign_local(state, h);
        return;
    }
    let produced = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| m.ai_worker_produced);
    let at = if produced {
        add(state.last_move_clock, crate::timers::TICK)
    } else {
        // It stops where its motion is at the world time of the order, the
        // tick's step taken (c-SEA-4: ghoul 43414 on its captain's move, at
        // (8751.85, 4155.40) at 81.098640; peon 42019's wood order of queue
        // 143.1, cut at world 143.096466, 0.947 past its update).
        state.move_clock
    };
    stop_at(state, h, at);
    // Its cells taken, it starts from free ones (c-SEA-4: the four peons at
    // 271.098877, back from (9240.87, 8049.18) to (9264, 8048)).
    put_on_free_cells(state, h);
    // Only the AI's first reassignment of a worker still on its game-start
    // harvest stands a whole update (c-SEA-1: peon 11229 at 0.12; peon
    // 10461's order of 47.097332 steps at once, 47.127315).
    let initial = super::harvest::starting_computer_harvest(state, h);
    let mut repath = false;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.ai_worker_produced = false;
        m.ai_standing = !m.restart && m.replaced;
        m.ai_restart = m.restart && initial;
        // At the AI's first pass of 0.1 the walk from the map start goes on
        // by the turn window alone, losing no tick (c-SEA-2: peasants 12132
        // and 12272 walk from 0.12; c-SEA-1: peon 11229 turns to 0.15).
        // PROVISIONAL: why the later ones stand a whole update is not read.
        m.ai_restart_walks = m.ai_restart && state.ticks <= AI_FIRST_PASS;
        // A later one does not restart a walking worker: it steps on at
        // once, losing no tick.
        if !initial {
            m.restart = false;
        }
        repath = true;
    }
    if repath {
        follow::reassign_local(state, h);
    }
}

/// Keeps a reserved Undead AI builder at its assignment pose while retaining
/// the public order and target assigned by the current AI pass.
pub(super) fn hold_ai_order(state: &mut State, h: u32) {
    let facing = state.unit(Some(h)).map(|u| u.facing);
    if let (Some(facing), Some(Object::Unit(u))) = (facing, state.objects.get_mut(&h))
        && let Some(m) = u.movement.as_mut()
    {
        m.walking = false;
        m.velocity = [0, 0];
        m.heading = facing;
        m.facing_step = 0;
        m.ai_standing = false;
        m.ai_restart = false;
        m.ai_held = true;
    }
}

/// Turns a retained melee-AI supply plan into the released builder's world
/// order at its observed world-clock boundary. The first specified layout is
/// the Undead opening Ziggurat on IceCrown (hub #15).
pub(super) fn ai_supply_orders_due(state: &mut State, limit: u32) {
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.ai_supply_orders)
        .into_iter()
        .partition(|&(at, _, _)| f32::from_bits(at) <= f32::from_bits(limit));
    state.ai_supply_orders = later;
    for (at, owner, type_id) in due {
        let uzig = i32::from_be_bytes(*b"uzig");
        if type_id != uzig {
            continue;
        }
        let Some(hall) = super::ai_town_halls(state, owner)
            .into_iter()
            .next()
            .and_then(|h| state.unit(Some(h)).map(|u| [u.x, u.y]))
        else {
            continue;
        };
        let site = [
            add(hall[0], 544.0f32.to_bits()),
            add(hall[1], (-224.0f32).to_bits()),
        ];
        let Some(worker) = state.ai_released_builders.iter().copied().find(|&h| {
            state.unit(Some(h)).is_some_and(|u| {
                u.owner == owner
                    && u.alive
                    && state.data.units.get(&u.type_id).is_some_and(|t| t.worker)
            })
        }) else {
            continue;
        };
        // A builder standing idle, with no movement, walks from where it
        // stands (c-SEA-2: acolyte 11648 at (8752, 4176) since its Crypt
        // of 1.35).
        let moving = state
            .unit(Some(worker))
            .is_some_and(|u| u.movement.is_some());
        if !order(state, worker, Order::Build { type_id }, type_id, site) {
            continue;
        }
        let (gold, lumber) = state
            .data
            .units
            .get(&type_id)
            .map_or((0, 0), |unit| (unit.gold_cost, unit.lumber_cost));
        *state.setup.player_states.entry((owner, GOLD)).or_default() -= gold;
        *state
            .setup
            .player_states
            .entry((owner, LUMBER))
            .or_default() -= lumber;
        ai_reassigned(state, worker, false);
        set_attack_move(state, worker, None);
        clear_site(state, worker, type_id, site);

        // The retained harvest agent is committed at this boundary. Its
        // observed pose is offset from the Ziggurat site; the general layout
        // of later AI supply plans remains to be specified.
        let pose = [
            add(site[0], (-515.931_64_f32).to_bits()),
            add(site[1], (-415.431_64_f32).to_bits()),
        ];
        let facing = 5.510_496_6_f32.to_bits();
        let min = [state.world_bounds[0], state.world_bounds[1]];
        if let Some(Object::Unit(u)) = state.objects.get_mut(&worker) {
            u.entries.walk_ready = true;
        }
        if moving && let Some(Object::Unit(u)) = state.objects.get_mut(&worker) {
            (u.x, u.y, u.facing) = (pose[0], pose[1], facing);
            u.entries.walk_ready = true;
            if let Some(m) = u.movement.as_mut() {
                m.origin = relative(pose, min);
                m.velocity = [0, 0];
                m.walking = false;
                // The released builder's public facing trails its walking
                // heading by one facing-interpolation step at this boundary.
                m.heading = add(facing, 0.15f32.to_bits());
                m.facing_step = 0;
                m.since = at;
            }
        }
        state.ai_released_builders.remove(&worker);
        state.ai_supply_builders.insert(worker);
        state.ai_pending_supply.remove(&owner);
    }
}

/// Unit `h` stops where it is with a commit, walking or not (a creep
/// giving up its chase, SPEC-0030; c-RXD-1: creeps 6 and 7 at 7788).
pub(super) fn stop_commit(state: &mut State, h: u32) {
    let clock = state.move_clock;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.commit(clock);
        m.velocity = [0, 0];
        m.walking = false;
        let record = (state.ticks, h, m.origin, m.velocity, m.heading, [0, 0]);
        if let Some(trace) = state.agent_trace.as_mut() {
            trace.push(record);
        }
    }
}

/// Unit `h` stands where it is now, keeping its order (a stun,
/// SPEC-0037).
pub(super) fn stand_still(state: &mut State, h: u32, at: Option<u32>) {
    let clock = at.unwrap_or(state.move_clock);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.commit(clock);
        m.velocity = [0, 0];
        m.walking = false;
    }
}

/// Speed `limit` of unit `h` under a thunder clap's slow:
/// `max(limit x (1 - DataC), MinUnitSpeed)` (SPEC-0037).
fn slowed_speed(state: &State, h: u32, limit: u32) -> u32 {
    match state.unit(Some(h)).and_then(|u| u.move_slow) {
        Some(c) => {
            let cut = mul(limit, sub(0x3F80_0000, c));
            let least = state.combat.min_unit_speed;
            if real_of(cut) < real_of(least) {
                least
            } else {
                cut
            }
        }
        None => limit,
    }
}

/// The speed unit `h` walks at, by its type, its auras and its slow.
pub(super) fn unit_speed(state: &State, h: u32) -> u32 {
    let Some(u) = state.unit(Some(h)) else {
        return 0;
    };
    let base = state.data.units.get(&u.type_id).map_or(0, |t| t.speed);
    slowed_speed(state, h, mul(base, super::auras::speed_factor(state, u)))
}

/// Walking unit `h` was just slowed: its agent is committed at its
/// per-tick position and goes on at the slowed speed at once (SPEC-0037;
/// c-SBG-1: ogre 3 at 2.899976, 270 -> 150).
pub(super) fn slowed_now(state: &mut State, h: u32) {
    let clock = state.move_clock;
    let tick = state.ticks;
    let Some(u) = state.unit(Some(h)) else {
        return;
    };
    let base = state.data.units.get(&u.type_id).map_or(0, |t| t.speed);
    if real_of(base) <= 0.0 {
        return;
    }
    let k = div(slowed_speed(state, h, base), base);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
        && m.walking
    {
        m.commit(clock);
        m.velocity = [mul(m.velocity[0], k), mul(m.velocity[1], k)];
        let record = (tick, h, m.origin, m.velocity, m.heading, m.aim);
        if let Some(trace) = state.agent_trace.as_mut() {
            trace.push(record);
        }
    }
}

/// Whether chasing unit `h` sees `target` at this update: neither invisible nor in fog for
/// its player (SPEC-0019, "No new goal while the target is not seen"). The groups test
/// before the units step (c-SEA-4: the Crypt Lord's step into the fog at 282.435455,
/// missed from 282.465302 on).
/// PROVISIONAL: creeps see every target, as at their checks.
fn chase_sees(state: &State, h: u32, target: u32) -> bool {
    let Some(owner) = state.unit(Some(h)).map(|u| u.owner) else {
        return true;
    };
    let Some(t) = state.unit(Some(target)) else {
        return true;
    };
    if t.owner == owner {
        return true;
    }
    if t.wind_walk.is_some_and(|w| w.invisible(state.ticks)) {
        return false;
    }
    if owner >= super::creeps::CREEPS || state.fog.size() == (0, 0) {
        return true;
    }
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let [x, y] = state
        .start_origins
        .get(&target)
        .map_or([t.x, t.y], |&at| absolute(at, min));
    super::fog::point_visible(state, x, y, owner)
}

/// Chasing unit `h`'s walk was made again (an Earthquake's slow): its goal
/// follows its target by the 64 grid rule at once (c-SBW-1: the ogre's
/// taken as the Blademaster at 3.799953, in reach at its update of 3.81,
/// walk freed at 3.839952). At its next update it steers on, then searches
/// its path to the target's place then (kobold 5 at 3.809953, hub #10).
/// So too a unit standing in a wait (kobold 4).
pub(super) fn chase_renewed(state: &mut State, h: u32, search: bool) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(u) = state.unit(Some(h)) else {
        return;
    };
    let here = relative([u.x, u.y], min);
    let Some(Order::Attack { target }) = u.movement.map(|m| m.order) else {
        return;
    };
    let Some(at) = position_of(state, target) else {
        return;
    };
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        if search && grid64(relative(at, min)) != grid64(relative(m.target, min)) {
            m.target = at;
            m.chase = Some(countdown(here, relative(at, min)));
        }
        m.remade = true;
        m.remade_search = search;
        // A new goal, first among the units handled from the next tick
        // (SPEC-0021; c-SBW-1: kobold 5, remade last, searched before the
        // ogre and kobold 3 stopped, hub #10).
        m.given = state.orders_given + 1;
        state.orders_given += 1;
    }
}

/// The earliest timed reaction end in this tick, if any.
pub(super) fn next_reaction_end(state: &State) -> Option<u32> {
    let limit = add(state.move_clock, crate::timers::TICK);
    state
        .moving
        .iter()
        .filter_map(|&h| state.unit(Some(h)).and_then(|u| u.movement?.reaction_end))
        .filter(|&e| real_of(e) <= real_of(limit))
        .min_by(|a, b| real_of(*a).total_cmp(&real_of(*b)))
}

/// Whether unit `h` walks a move order now.
pub(super) fn on_move(state: &State, h: u32) -> bool {
    state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| m.ordered() && m.order == Order::Point)
}

/// Unit `target` became a target again (its script invulnerability ended):
/// the idle enemies that would take it take it at once, as at a check
/// (c-SBL-1: the Mountain King on hold position, the kobold 150 away in
/// his reach, at 2.0 s, before the script's attack order). The units that
/// acquired, for their events and objects (`widgets::acquired`).
///
/// PROVISIONAL: read for one unit on hold position.
pub(super) fn acquire_vulnerable(state: &mut State, target: u32) -> Vec<u32> {
    let Some(t) = state.unit(Some(target)) else {
        return Vec::new();
    };
    let (t_owner, at) = (t.owner, [t.x, t.y]);
    let t_collision = state
        .data
        .units
        .get(&t.type_id)
        .map_or(0.0, |d| real_of(d.collision));
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    let units: Vec<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&h| {
            h != target
                && state.unit(Some(h)).is_some_and(|u| {
                    let acquire = state
                        .data
                        .units
                        .get(&u.type_id)
                        .map_or(0.0, |d| real_of(d.acquire));
                    // A creep takes the notice as a call: within CreepCallForHelp
                    // (c-SBV-1: kobold 4, 570.6 from the Mountain King, at the
                    // end of his Avatar's first second, hub #9).
                    let acquire = if u.owner == super::creeps::CREEPS {
                        real_of(state.combat.creep_call_for_help)
                    } else {
                        acquire
                    };
                    // Its acquisition range and both collision sizes (c-SBO-1: the
                    // Warden, 650, took the ogre 716 away; c-SBL-1: the Mountain
                    // King, 500, did not).
                    let own = state
                        .data
                        .units
                        .get(&u.type_id)
                        .map_or(0.0, |d| real_of(d.collision));
                    let acquire = acquire + own + t_collision;
                    let (dx, dy) = (real_of(u.x) - real_of(at[0]), real_of(u.y) - real_of(at[1]));
                    u.alive
                        && !u.attack_removed
                        && !u.paused
                        && !u.checks_off
                        && u.attack.is_none()
                        && u.movement.is_none_or(|m| !m.ordered())
                        // Not one in its backswing (c-SBO-1: the Warden after
                        // his kill of 10.08, at 10.5).
                        && f32::from_bits(u.backswing_end) <= f32::from_bits(now)
                        && enemies(state, u.owner, t_owner)
                        && dx * dx + dy * dy <= acquire * acquire
                })
                && !super::cast::stunned(state, h)
                && !holds_off(state, h, target)
        })
        .collect();
    // In a call's order (SPEC-0019; c-SBM-1 at 6.5: the footman before
    // the Far Seer).
    let units = call_order(state, units);
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    let mut acquired = Vec::new();
    for h in units {
        // Not one a creep's call took already.
        if acquired.contains(&h) {
            continue;
        }
        freeze(state, h);
        if order(state, h, Order::Attack { target }, 0, at) {
            if reaches_at_commit(state, h, target)
                && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                && let Some(m) = u.movement.as_mut()
            {
                m.unlimited = true;
            }
            let delay = mul(
                state.game_random[REACTION].fraction(),
                state.combat.reaction_delay,
            );
            react_until(state, h, add(now, delay));
            acquired.push(h);
            // A creep calls its camp (c-SBV-1: kobold 4 at the end of the Mountain
            // King's first Avatar second, then the others, hub #9).
            if !acquired[..acquired.len() - 1].contains(&h) {
                acquired.extend(super::creeps::call_for_help(state, h, target, Some(now)));
            }
        }
    }
    acquired
}

/// Whether unit `h` holds its position with `target` out of its reach
/// (SPEC-0019): it takes no such target, at a check or at a call (c-SBG-1).
fn holds_off(state: &State, h: u32, target: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| u.holding) && !within_range(state, h, target)
}

/// `stop` and `holdposition`: the unit stands where it is now.
pub(super) fn halt(state: &mut State, h: u32) -> bool {
    state.drop_path(h);
    let clock = state.move_clock;
    let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
        return false;
    };
    if !u.alive {
        return false;
    }
    u.attack = None;
    u.casting = None;
    if let Some(m) = u.movement.as_mut() {
        m.arrived = true;
        m.walking = false;
        m.commit(clock);
        m.velocity = [0, 0];
    }
    true
}

pub(super) fn register(add: &mut impl FnMut(&str, NativeFn), state: &Rc<RefCell<State>>) {
    native!(
        add,
        state,
        "native IssuePointOrder takes unit whichUnit, string order, real x, real y returns boolean",
        |vm, state, args| {
            let (Some(h), Some(name)) = (handle(&args[0]), string(&args[1])) else {
                return Ok(Some(Value::Boolean(false)));
            };
            let target = [real(&args[2]), real(&args[3])];
            let mut s = state.borrow_mut();
            // A hero away in its Mirror Image takes the order and does
            // nothing with it (c-SAK-1: the Blademaster's attack-move of
            // 36.0 accepted, his order staying 0, no objects).
            // PROVISIONAL: read for an attack-move only.
            if s.unit(Some(h)).is_some_and(|u| u.hidden && u.alive) && name == "attack" {
                return Ok(Some(Value::Boolean(true)));
            }
            let done = point_order(&mut s, h, name, target);
            // Its objects of the engine's table (SPEC-0024).
            if done && name == "attack" {
                super::table::attack_point_ordered(&mut s, h);
            }
            if done && name == "move" {
                super::table::move_point_ordered(&mut s, h);
            }

            drop(s);
            Ok(Some(Value::Boolean(done)))
        }
    );
    // A worker builds (SPEC-0026).
    native!(
        add,
        state,
        "native IssueBuildOrderById takes unit whichPeon, integer unitId, real x, real y returns boolean",
        |vm, state, args| {
            let Some(h) = handle(&args[0]) else {
                return Ok(Some(Value::Boolean(false)));
            };
            let target = [real(&args[2]), real(&args[3])];
            let done = build_order(&mut state.borrow_mut(), h, integer(&args[1]), target);
            Ok(Some(Value::Boolean(done)))
        }
    );
    // The same order to the point of a location (`IssuePointOrderLocBJ`).
    native!(
        add,
        state,
        "native IssuePointOrderLoc takes unit whichUnit, string order, location whichLocation returns boolean",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            let at = super::enumerate::location(&state, handle(&args[2]));
            let (Some(h), Some(name), Some((x, y))) = (handle(&args[0]), string(&args[1]), at)
            else {
                return Ok(Some(Value::Boolean(false)));
            };
            let done = point_order(&mut state, h, name, [x, y]);
            Ok(Some(Value::Boolean(done)))
        }
    );
    native!(
        add,
        state,
        "native IssueTargetOrder takes unit whichUnit, string order, widget targetWidget returns boolean",
        |vm, state, args| {
            let (Some(h), Some(name), Some(target)) =
                (handle(&args[0]), string(&args[1]), handle(&args[2]))
            else {
                return Ok(Some(Value::Boolean(false)));
            };
            // (Whether it had an order before, for the order's record.)
            let idle = state.borrow().unit(Some(h)).is_some_and(|u| {
                !u.holding && u.movement.is_none() && u.casting.is_none() && u.attack.is_none()
            });
            let done = target_order(&mut state.borrow_mut(), h, name, target);
            if done && name == "attack" {
                super::table::attack_target_ordered(&mut state.borrow_mut(), h, idle);
            }
            Ok(Some(Value::Boolean(done)))
        }
    );
    // Order ids (SPEC-0019): the `...ById` natives act as the named ones,
    // and an id without a name is refused, the order staying as it was.
    native!(
        add,
        state,
        "native OrderId takes string orderIdString returns integer",
        |vm, state, args| Ok(Some(Value::Integer(string(&args[0]).map_or(0, order_id))))
    );
    native!(
        add,
        state,
        "native OrderId2String takes integer orderId returns string",
        |vm, state, args| {
            Ok(Some(match order_name(integer(&args[0])) {
                Some(name) => Value::string(name),
                None => Value::String(None),
            }))
        }
    );
    native!(
        add,
        state,
        "native IssuePointOrderById takes unit whichUnit, integer order, real x, real y returns boolean",
        |vm, state, args| {
            let (Some(h), Some(name)) = (handle(&args[0]), order_name(integer(&args[1]))) else {
                return Ok(Some(Value::Boolean(false)));
            };
            let target = [real(&args[2]), real(&args[3])];
            let done = point_order(&mut state.borrow_mut(), h, name, target);
            Ok(Some(Value::Boolean(done)))
        }
    );
    native!(
        add,
        state,
        "native IssueTargetOrderById takes unit whichUnit, integer order, widget targetWidget returns boolean",
        |vm, state, args| {
            let (Some(h), Some(name), Some(target)) = (
                handle(&args[0]),
                order_name(integer(&args[1])),
                handle(&args[2]),
            ) else {
                return Ok(Some(Value::Boolean(false)));
            };
            let done = target_order(&mut state.borrow_mut(), h, name, target);
            Ok(Some(Value::Boolean(done)))
        }
    );
    native!(
        add,
        state,
        "native IssueImmediateOrderById takes unit whichUnit, integer order returns boolean",
        |vm, state, args| {
            let Some(h) = handle(&args[0]) else {
                return Ok(Some(Value::Boolean(false)));
            };
            let id = integer(&args[1]);
            // Unit types train, `cancel` takes back the last (SPEC-0027).
            let done = match order_name(id) {
                Some("cancel") => super::training::cancel(vm, state, h),
                Some(name) => immediate_order(&mut state.borrow_mut(), h, name),
                None => super::training::train(vm, state, h, id),
            };
            Ok(Some(Value::Boolean(done)))
        }
    );
    native!(
        add,
        state,
        "native IssueImmediateOrder takes unit whichUnit, string order returns boolean",
        |vm, state, args| {
            let done = match (handle(&args[0]), string(&args[1])) {
                (Some(h), Some("cancel")) => super::training::cancel(vm, state, h),
                (Some(h), Some(name)) => immediate_order(&mut state.borrow_mut(), h, name),
                _ => false,
            };
            // An effect in the order's own tick runs at once, before the
            // order's 0.0001 s frees (c-SBK-1: Fan of Knives at 4.499912).
            if done && let Some(h) = handle(&args[0]) {
                super::cast::effect_at_order(vm, state, h);
            }
            Ok(Some(Value::Boolean(done)))
        }
    );
    native!(
        add,
        state,
        "native GetUnitCurrentOrder takes unit whichUnit returns integer",
        |vm, state, args| {
            let state = state.borrow();
            let order = match state.unit(handle(&args[0])) {
                // An attack-move reads `attack` all along (SPEC-0019).
                Some(u) if u.shown_order.is_some_and(|(_, until)| until >= state.ticks) => {
                    u.shown_order.map_or(0, |(id, _)| id)
                }
                Some(u) if u.attack_move.is_some() => ORDER_ATTACK,
                Some(u) if u.stunned_until.is_some_and(|t| state.ticks < t) => {
                    super::cast::ORDER_STUNNED
                }
                Some(u) if u.casting.is_some() => u.casting.map_or(0, |c| c.order_id),
                Some(u) if u.attack.is_some() => u.attack.map_or(0, |a| a.order_id),
                // An acolyte on its place gathering (SPEC-0029).
                Some(_)
                    if handle(&args[0])
                        .is_some_and(|h| super::harvest::paid_working(&state, h)) =>
                {
                    super::harvest::ORDER_HARVEST
                }
                Some(u) => u.movement.map_or(0, |m| m.order_id()),
                None => 0,
            };
            Ok(Some(Value::Integer(order)))
        }
    );
}

/// One tick of motion of every moving unit, before the timers: the
/// movement clock advances and each unit stands at its committed position
/// moved on by its velocity (SPEC-0018).
pub(super) fn step(state: &mut State) {
    state.stepped = state.ticks;
    // In tick k the clock is the sum of k - 1 ticks (SPEC-0018).
    if state.ticks > 1 {
        state.last_move_clock = state.move_clock;
        state.move_clock = add(state.move_clock, crate::timers::TICK);
    }
    let (min, clock) = (
        [state.world_bounds[0], state.world_bounds[1]],
        state.move_clock,
    );
    for h in &state.moving {
        let Some(Object::Unit(u)) = state.objects.get_mut(h) else {
            continue;
        };
        let Some(m) = u.movement.as_mut() else {
            continue;
        };
        if m.velocity == [0, 0] {
            // A stop due after an impact's call is spent all the same, its
            // commit made (c-SAK-1: ogre 18 at 4514, stopped by its order).
            if std::mem::take(&mut m.halt_next) {
                m.walking = false;
                let record = (state.ticks, *h, m.origin, m.velocity, m.heading, [0, 0]);
                if let Some(trace) = state.agent_trace.as_mut() {
                    trace.push(record);
                }
            }
            continue;
        }
        let rel = m.position(clock);
        let [x, y] = absolute(rel, min);
        u.x = x;
        u.y = y;
        u.rel = Some(rel);
        if std::mem::take(&mut m.stop_after_step) {
            m.commit(clock);
            m.velocity = [0, 0];
            m.walking = false;
            // It starts as from standing.
            m.restart = false;
        }
        if std::mem::take(&mut m.halt_next) {
            m.commit(clock);
            m.velocity = [0, 0];
            m.walking = false;
            m.restart = false;
            let record = (state.ticks, *h, m.origin, m.velocity, m.heading, [0, 0]);
            if let Some(trace) = state.agent_trace.as_mut() {
                trace.push(record);
            }
        }
    }
}

/// The count of orders of the newest group that steps in this update, the
/// captains' agents `led` stepping before theirs included.
fn groups_newest(state: &State, tick: u64, led: &[i32]) -> Option<u64> {
    if !state.update_now {
        return None;
    }
    let groups = state
        .clusters
        .iter()
        .filter(|c| c.members.len() > 1 && tick >= c.first)
        .filter_map(|c| {
            c.members
                .iter()
                .filter_map(|&h| state.unit(Some(h)).and_then(|u| u.movement))
                .map(|m| m.given)
                .max()
        });
    let agents = led
        .iter()
        .filter_map(|key| state.captain_agents.get(key))
        .map(|agent| agent.given);
    groups.chain(agents).max()
}

/// The steps of the groups and of the captains' agents `led` before them: the
/// members' controls and the agents on their way home.
fn groups_step(state: &mut State, tick: u64, led: &[i32]) -> (BTreeMap<u32, Control>, Vec<i32>) {
    let going = agents_going(state, led);
    if !led.is_empty() {
        let velocities = std::mem::take(&mut state.start_velocities);
        follow::agents_step(state, led);
        state.start_velocities = velocities;
    }
    (update_clusters(state, tick), going)
}

/// The updates due at this tick, after the timers.
pub(super) fn updates(vm: &mut Vm, shared: &std::rc::Rc<std::cell::RefCell<State>>) {
    let mut guard = shared.borrow_mut();
    let mut state: &mut State = &mut guard;
    // A Crypt starts in the tick's timers, before the updates: its builder
    // keeps the facing it has then (c-SEA-1: the acolyte at 1.349999).
    let usep = i32::from_be_bytes(*b"usep");
    let tick = state.ticks;
    let due: Vec<u32> = state
        .ai_builds
        .iter()
        .filter(|plan| plan.0 <= tick && plan.2 == usep)
        .map(|plan| plan.1)
        .collect();
    for worker in due {
        let facing = state.unit(Some(worker)).map(|u| u.facing);
        for plan in state.ai_builds.iter_mut().filter(|plan| plan.1 == worker) {
            if let Some(facing) = facing {
                plan.4[2] = facing;
            }
        }
    }
    refresh_call_cells(state);
    let tick = state.ticks;
    // The sweep of the group records with no walks left
    // (`table::group_sweeps`).
    if state.update_now {
        let sweeps = std::mem::take(&mut state.table.group_sweeps);
        for (e, left) in sweeps {
            if left <= 1 {
                state.table.free(tick, e, "AI captain: group record");
            } else {
                state.table.group_sweeps.push((e, left - 1));
            }
        }
    }
    let ending = members_ending(state, tick);
    // An agent sent after its group, on the order on the captain unit, steps
    // before the group's cluster: a member that stands closes its cells for it
    // (SPEC-0020, step 2; c-SEA-4: the Human agent at 223.788666, footman 42667
    // one cell to the west).
    let led = if state.update_now {
        follow::agents_before_groups(state)
    } else {
        Vec::new()
    };
    // The units ordered after every group are visited before the groups step, and
    // take the search budget first (SPEC-0021, "Searches of many units in the
    // same tick"; c-SEA-4: peasant 43549's 31 iterations of 223.788666 before the
    // Human agent's 21, which then waits ten cycles for its next search).
    // PROVISIONAL: all groups step together, at the place of the newest one.
    let mut groups_at = groups_newest(state, tick, &led);
    if let Some(at) = groups_at
        && !state.moving.iter().any(|&h| {
            state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .is_some_and(|m| m.given > at && m.next_update <= tick)
        })
    {
        groups_at = None;
    }
    let (mut control, led_going) = if groups_at.is_none() {
        groups_step(state, tick, &led)
    } else {
        Default::default()
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    // Units updating in the same tick go by their orders, the newest first,
    // and the members of a group in the order of its cluster (SPEC-0021,
    // "Searches of many units in the same tick"; SPEC-0025).
    state.renewed_now.clear();
    state.start_velocities = state
        .moving
        .iter()
        .filter_map(|&h| {
            state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .map(|m| (h, m.velocity))
        })
        .collect();
    state.start_origins = state
        .moving
        .iter()
        .filter_map(|&h| {
            state
                .unit(Some(h))
                .and_then(|u| u.movement)
                // Only the units due to update in this tick.
                .filter(|m| state.update_now && m.next_update <= tick)
                .map(|m| (h, m.origin))
        })
        .collect();
    attack_checks(state);
    state.updated.clear();
    if state.update_now {
        state.updates_started = state.ticks;
    }
    let mut moving = std::mem::take(&mut state.moving);
    let key = |h: &u32| {
        let given = match state.objects.get(h) {
            Some(Object::Unit(u)) => u.movement.map_or(0, |m| m.given),
            _ => 0,
        };
        // The members of a group decide in its cluster's order (SPEC-0025, "All members
        // decide first, then all move").
        let member = state
            .clusters
            .iter()
            .find_map(|c| c.members.iter().position(|m| m == h))
            .unwrap_or(0);
        (std::cmp::Reverse(given), member)
    };
    moving.sort_by_key(key);
    // One given a new movement at its visit is in the list twice.
    let mut seen = BTreeSet::new();
    moving.retain(|&h| seen.insert(h));
    // The members of a group whose moves end in this update end in the cluster's
    // order, as its step tests them (c-SEA-4: archer 39111 before the Keeper at
    // 218.898834, though the Keeper is ahead in the list).
    for group in &ending {
        let slots: Vec<usize> = (0..moving.len())
            .filter(|&i| group.contains(&moving[i]))
            .collect();
        if slots.len() == group.len() {
            for (&i, &h) in slots.iter().zip(group) {
                moving[i] = h;
            }
        }
    }
    // The given-up walks are visited at their own movements' places in
    // the list, newest first, before a current movement of the same key
    // (SPEC-0018, "Order within the batch").
    // A Human builder's work step after its walk off the ground is at the
    // visit of that walk, the newest of the list: first (c-SEA-2: 20739 ..
    // 20741 at 50.725338 before an older walk's frees).
    if state.update_now {
        super::table::human_work_steps_due(state, None);
    }
    super::table::resolve_walk_keys(state);
    let mut walks = if state.update_now {
        super::table::walk_visits(state)
    } else {
        Vec::new()
    };
    walks.sort_by_key(|&(key, _)| std::cmp::Reverse(key));
    let given_of = |h: u32| {
        state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .map_or(0, |m| m.given)
    };
    // Each with its place in the list: the movement it had as the pass began.
    let mut visits: VecDeque<(Option<u64>, u32, u64)> =
        VecDeque::with_capacity(moving.len() + walks.len());
    let mut w = walks.into_iter().peekable();
    for &h in &moving {
        while let Some(&(key, walker)) = w.peek() {
            if key < given_of(h) {
                break;
            }
            visits.push_back((Some(key), walker, key));
            w.next();
        }
        visits.push_back((None, h, given_of(h)));
    }
    visits.extend(w.map(|(key, walker)| (Some(key), walker, key)));
    let mut still = Vec::with_capacity(moving.len());
    let mut attacks_after = Vec::new();
    let mut faced_ends = Vec::new();
    let mut help_starts: Vec<(u32, u32)> = Vec::new();
    // Creeps whose guard check gives their chase up (`table::guard_given_up`).
    let mut given_up: Vec<u32> = Vec::new();
    // An attack-move that arrived ends at the end of its visit.
    let mut visited: Option<u32> = None;
    // The captains' agents that arrive in this update: their events come
    // in the cluster pass after the newer walks' (SPEC-0027, "Arrival near
    // the target"; c-SEA-4: the Undead agent at 179.480804 after the Crypt
    // Lord's walk 79803, 79802 of 179.435898).
    // PROVISIONAL: placed among the given-up walks' visits only.
    let mut arrivals = if state.update_now {
        // Those that step with the groups are tested there.
        let keys: Vec<i32> = state
            .captain_agents
            .keys()
            .copied()
            .filter(|key| groups_at.is_none() || !led.contains(key))
            .collect();
        follow::agent_arrivals_due(state, &keys)
    } else {
        Vec::new()
    };
    // The agents' walks given up go at their own places too (c-SEA-4: the
    // Human agent's 84369, 84368 of 190.248413 before a sea critter's 83802 at
    // 191.271286).
    let mut walks_gone = if state.update_now {
        follow::agent_walks_gone(state)
    } else {
        Vec::new()
    };
    // The captains' agents whose turn comes among the units, and those of them
    // on their way home before their step.
    let mut early = if state.update_now {
        follow::agents_among_units(state)
    } else {
        Vec::new()
    };
    early.retain(|(_, key)| !led.contains(key));
    let mut stepped: Vec<i32> = led.clone();
    let mut going: Vec<i32> = led_going;
    // A walk an agent gives up in this pass, after its step, waits for the next one
    // (c-SEA-4: the Orc agent's 123208, 123207 of 308.684458 at 308.714453).
    let waiting: BTreeSet<u32> = walks_gone.iter().map(|&(_, c)| c).collect();
    while let Some((walk, h, place)) = visits.pop_front() {
        let turn = walk.unwrap_or_else(|| {
            state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .map_or(0, |m| m.given)
        });
        let hit_at = missiles_step(state, Some(turn), &mut early, &mut stepped, &mut going);
        // A missile that walks hits at its own turn: who comes after it sees the
        // result (SPEC-0016, "A missile that walks").
        if !state.webs.hits.is_empty() {
            let before = super::table::walks_given_up_now(state);
            drop(guard);
            super::attack::walked_hits(vm, shared);
            guard = shared.borrow_mut();
            state = &mut guard;
            // The walks its orders end go at their own places in this pass, those
            // whose place is still to come (c-SEA-4: the grunts' 122907, 122906,
            // 122900 and 122899 of 307.739591 at 308.684458).
            let left = super::table::walks_left_by_hit(state, &before, hit_at.unwrap_or(0));
            if !left.is_empty() {
                visits.push_front((walk, h, place));
                for (key, walker) in left {
                    let at = visits
                        .iter()
                        .position(|&(_, _, p)| p <= key)
                        .unwrap_or(visits.len());
                    visits.insert(at, (Some(key), walker, key));
                }
                continue;
            }
        }
        if let Some(p) = visited.take() {
            attack_move_visited(state, p);
        }
        if let Some(at) = groups_at
            && walk.unwrap_or_else(|| {
                state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .map_or(0, |m| m.given)
            }) <= at
        {
            groups_at = None;
            // Tested before their turn of this update (SPEC-0027, "Arrival near the
            // target"; c-SEA-4: the Orc agent turned to 0.13 of its goal at
            // 268.218719, there at 268.248566).
            arrivals.extend(follow::agent_arrivals_due(state, &led));
            let (steps, led_going) = groups_step(state, tick, &led);
            control = steps;
            going.extend(led_going);
        }
        if walk.is_none()
            && let given = state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .map_or(0, |m| m.given)
            && early.iter().any(|&(g, _)| given <= g)
        {
            let (now, later): (Vec<_>, Vec<_>) = early.into_iter().partition(|&(g, _)| given <= g);
            early = later;
            let keys: Vec<i32> = now.into_iter().map(|(_, key)| key).collect();
            going.extend(agents_going(state, &keys));
            follow::agents_step(state, &keys);
            stepped.extend(keys);
        }
        // Peons at their burrow go in before the walks given up go (c-SEA-4: 106943,
        // 106944 at 260.896454 before 106563, 106562 of a captain's agent).
        for (peon, building, heading) in std::mem::take(&mut state.boarded) {
            super::burrow::entered(state, peon, building, heading);
        }
        // Before the units' own steps too (c-SEA-4: the Undead agent at
        // 170.928589 before peasant 43619's order of that update).
        if !arrivals.is_empty() || !walks_gone.is_empty() {
            let older = match walk {
                Some(key) => super::table::visited_walk_creation(state, h, key),
                // A unit's own update by its walk's creation, the clusters
                // being stepped newest first (c-SEA-4: ghoul 43414's walk
                // 81313 freed before the Undead agent's arrival (81259) at
                // 183.322815).
                // One with no walk of its own (a group's, a harvest's) by its
                // order's number against the agent's (c-SEA-4: troll 40034 at
                // 235.459396, before the walks 98254 .. 98014 and the arrival).
                None => Some(super::table::walk_creation(state, h)),
            };
            if let Some(c) = older {
                let given = state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .map_or(0, |m| m.given);
                let (now, later): (Vec<_>, Vec<_>) =
                    arrivals.into_iter().partition(|&(key, agent)| {
                        // An agent with no walk yet has its order's place (c-SEA-4: the Orc
                        // defense agent at 287.986847, after peasant 43689's walk).
                        if agent == u32::MAX {
                            state
                                .captain_agents
                                .get(&key)
                                .is_none_or(|a| walk.unwrap_or(given) <= a.given)
                        } else if c > 0 {
                            agent > c
                        } else {
                            state
                                .captain_agents
                                .get(&key)
                                .is_none_or(|a| given <= a.given)
                        }
                    });
                arrivals = later;
                for (k, _) in now {
                    // A defense captain with a target gives its group step there
                    // (c-SEA-4: Orc on beetle 39552 at 287.986847).
                    if k < super::table::ATTACK_CAPTAIN
                        && !super::table::defense_agent_arrived(state, k)
                    {
                        // One put at its home takes its first step there at the next
                        // update (c-SEA-4: the Orc defense captain at 252.558838).
                        if super::base::agent_arrived(state, k) {
                            stepped.push(k);
                        }
                        continue;
                    }
                    if k >= super::table::ATTACK_CAPTAIN {
                        super::table::captain_agent_arrived(state, k);
                    }
                }
                // A unit with no walk of its own marks no place (c-SEA-4: peon
                // 42626's delivery at 177.589737 before the Undead agent's
                // 77559).
                let (now, later): (Vec<_>, Vec<_>) = walks_gone
                    .into_iter()
                    .partition(|&(_, agent)| c > 0 && agent > c);
                walks_gone = later;
                for (k, creation) in now {
                    follow::agent_walk_goes(state, k, creation);
                }
            }
        }
        // A captain's hero that picked up an item in its step goes on at once.
        if !state.picked_up.is_empty() {
            super::widgets::captain_items_picked(state);
        }
        if !state.standby_takes.is_empty() {
            if let Some(c) = walk.and_then(|key| super::table::visited_walk_creation(state, h, key))
            {
                super::table::cluster_walks_flushed(state, Some(c));
            }
            super::harvest::standby_taken(state, Some(h));
        }
        if let Some(key) = walk {
            super::table::walk_visited(state, h, key);
            continue;
        }
        visited = Some(h);
        // The newer walks waiting for their places go before what the unit does
        // (c-SEA-4: peon 42149's 57765, 57764 before peasant 43481's 57793 at
        // 81.413467).
        if !state.table.cluster_due.is_empty() {
            let c = super::table::walk_creation(state, h);
            if c > 0 {
                super::table::cluster_walks_flushed(state, Some(c));
            }
        }
        super::table::guard_retained_due(state, h);
        super::harvest::visit_steps(state, Some(h));
        // A builder's accepted plan starts at its own visit, among the
        // batch's walks (c-SEA-1: the Orc Altar at 1.499999 before peon
        // 11259's walk; SPEC-0026).
        {
            let mut due = Vec::new();
            let mut later = Vec::new();
            for mut p in std::mem::take(&mut state.ai_builds) {
                // Only in a batch (c-SEA-2: the Moon Well due at 17.903 starts in
                // the batch of 17.908, after a critter's wander).
                if p.1 == h
                    && (p.0 <= state.ticks && state.update_now || builder_at_site(state, &mut p))
                {
                    due.push(p);
                } else {
                    later.push(p);
                }
            }
            state.ai_builds = later;
            for plan in due {
                if let Some(plan) = site_occupied(state, plan) {
                    start_ai_build(state, plan);
                }
            }
        }
        // A worker that delivered in its update takes its new order at its
        // next one (c-RXI-1: the frees of 2665).
        if super::harvest::at_update(state, h) {
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                && let Some(m) = u.movement.as_mut()
                && m.next_update <= tick
            {
                m.next_update = tick + UPDATE;
            }
            still.push(h);
            continue;
        }
        let (type_id, alive) = match state.objects.get(&h) {
            Some(Object::Unit(u)) => (u.type_id, u.alive),
            _ => continue,
        };
        let data = state.data.units.get(&type_id);
        // A member of a group may be held or slowed (SPEC-0025); its own
        // limit stays.
        let limit = data.map_or(0, |t| t.speed);
        // Wind Walk (SPEC-0040).
        let limit = super::cast::wind_walk_speed(state, h).map_or(limit, |k| mul(limit, k));
        // Endurance and unholy aura (SPEC-0038).
        let limit = match state.unit(Some(h)) {
            Some(u) if !u.buffs.is_empty() => mul(limit, super::auras::speed_factor(state, u)),
            _ => limit,
        };
        // The pace of the gold cycle (SPEC-0029), on its gathering orders
        // only (c-SEA-2: peasant 12272 at 190 to its barracks from 17.788).
        let gathering = state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .is_some_and(|m| {
                matches!(
                    m.order,
                    Order::Gather { .. } | Order::Return { .. } | Order::Work { .. }
                )
            });
        let limit = super::harvest::pace_factor(state, h)
            .filter(|_| gathering)
            .map_or(limit, |k| mul(limit, k));
        // A thunder clap's slow (SPEC-0037).
        let limit = slowed_speed(state, h, limit);
        let cluster = control.get(&h).map_or(1, |c| c.size);
        // A member at its place short of the last waypoint waits there.
        let place_on_way = control.get(&h).is_some_and(|c| !c.last);
        let held = control.get(&h).is_some_and(|c| c.held);
        let speed = match control.get(&h) {
            Some(c) if c.held => 0,
            Some(Control { speed: Some(g), .. }) if real_of(*g) < real_of(limit) => *g,
            _ => limit,
        };
        let turn_rate = data.map_or(PI, |t| t.turn_rate);
        let window = mul(data.map_or(0, |t| t.prop_window), DEGREES);
        let orient = data.map_or(0, |t| t.orient_interp);
        // Range and collision size in cells, with the weapon for the
        // target of an attack (SPEC-0016).
        let attack_target = match state.objects.get(&h) {
            Some(Object::Unit(u)) => u.movement.and_then(|m| match m.order {
                Order::Attack { target } => Some(target),
                _ => None,
            }),
            _ => None,
        };
        let range = super::attack::range_for(state, h, attack_target);
        let reach = data.map_or(0, |t| add(mul(range, CELL), mul(t.collision, CELL)));
        let Some(Object::Unit(u)) = state.objects.get(&h) else {
            continue;
        };
        let Some(mut m) = u.movement else {
            continue;
        };
        let before_step = [u.x, u.y];
        // The stored heading at the start of the update (SPEC-0024 below).
        let start_heading = m.heading;
        let class = crate::path::size_class(data.map_or(0, |t| t.collision));
        if !alive {
            // Its walk goes at the update it would have had next (c-SEA-4: murloc
            // 36788, dead at 195.602280 on its way, 85731, 85730 at 195.622238).
            super::table::walk_dropped(state, h);
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.movement = None;
            }
            continue;
        }
        // Units update at the update ticks, from the one they are due at
        // (a tick later when the updates moved, SPEC-0018).
        if !state.update_now || m.next_update > tick {
            still.push(h);
            continue;
        }
        m.next_update = tick + UPDATE;
        // The position is committed first (SPEC-0018).
        m.commit(state.move_clock);
        // A new order of this tick before this update: the update steps, and
        // the unit stands turned to its velocity; the order acts from its
        // next update (c-SEA-4: ghoul 43329 at 179.480804).
        if let Some(&(at_tick, old_aim)) = state.order_rests.get(&h)
            && at_tick == tick
        {
            state.order_rests.remove(&h);
            // Its old walk's step aims as before; the order's stop comes after.
            if old_aim != [0, 0] {
                motion(&mut m, old_aim, true, speed, limit, turn_rate, window);
            }
            m.velocity = [0, 0];
            m.walking = false;
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.movement = Some(m);
            }
            state.updated.insert(h);
            still.push(h);
            continue;
        }
        super::table::captain_walk_freed(state, h);
        let ai_standing = std::mem::take(&mut m.ai_standing);
        let ai_restart = std::mem::take(&mut m.ai_restart);
        let restart_walks = std::mem::take(&mut m.ai_restart_walks);
        // The regions are tested at the commit (SPEC-0049).
        super::regions::committed(state, h, m.origin);
        // The walk objects it gave up are freed at its update (SPEC-0024).
        super::table::unit_updated(state, h);
        super::table::follow_leg_ended(state, h);
        // A held worker sent to a tree has no path and reaches from where it
        // stands: once it faces the tree within 0.2 its order ends, else it
        // turns to it (SPEC-0029, "A held worker ordered to a tree"; c-SEA-4:
        // ghoul 43329 ending at 190.128662, 191.181473 and 193.162354).
        if state.ensnared_wood.contains(&h)
            && let Some(tree) =
                super::harvest::target_of(state, h).and_then(|t| position_of(state, t))
        {
            let goal = relative(tree, min);
            if real_of(heading_and_turn(&m, goal).1).abs() <= 0.2 {
                state.ensnared_wood.remove(&h);
                super::table::order_ended(state, h);
                super::harvest::held_walk_ended(state, h);
                super::table::walk_dropped(state, h);
                state.drop_path(h);
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.facing = m.heading;
                    u.movement = None;
                    u.shown_order = None;
                }
                continue;
            }
            motion(&mut m, goal, false, 0, limit, turn_rate, window);
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.facing = m.heading;
                u.movement = Some(m);
            }
            state.updated.insert(h);
            still.push(h);
            continue;
        }
        // A move on the captain follows the captain's own agent: its target
        // point is the agent's place at its first update and again at each
        // renewal of a chase, the countdown by its distance (SPEC-0019,
        // "Schedule"; c-SEA-4: ghoul 43329 at 162.441238 within reach of the
        // agent put at (9008, 4752), turning in place; ghoul 42830 measuring
        // to (9008, 4752) to 162.920242, its search of 162.950180 to the
        // agent walked on to (9111.53, 4769.92)).
        // Beetle 39552, sent from 65 cells off at 193.67, renews at 201.739517.
        let due = match state.captain_targets.get_mut(&h) {
            Some((given, left)) if *given == m.given && *left > 0 => {
                *left -= 1;
                false
            }
            _ => true,
        };
        if m.order == Order::Point
            && due
            && state.captain_walkers.contains_key(&h)
            && let Some(key) = super::table::captain_key(state, h)
            && let Some(agent) = state.captain_agents.get(&key)
        {
            let min = [state.world_bounds[0], state.world_bounds[1]];
            // The agent's place now, moved on from its last update, the agents
            // updating after the units (c-SEA-4: ghoul 43414 at 162.950180 to
            // (9111.527, 4769.916)).
            // In another square of the 64 grid it is the new goal, its high-level
            // path searched again; the walk stays (SPEC-0027, "The walk to the
            // captain unit"; c-SEA-4: ghoul 42894 at 162.950201, no record taken).
            let now = agent.place_at(state.move_clock);
            // The group order on the captain unit adds 165 (c-SEA-4: the Crypt
            // Lord's goal of 201.440140 renewed at 206.898788).
            let group = state.captain_walkers.get(&h) == Some(&GROUP_CAPTAIN_REACH);
            let left = countdown(m.origin, now) + if group { 165 } else { 0 };
            state.captain_targets.insert(h, (m.given, left));
            if grid64(now) != grid64(relative(m.target, min)) {
                m.target = absolute(now, min);
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.entries.walk_ready = true;
                }
            }
        }
        // A member of an attack group whose captain's agent walks, faster
        // than it and with its next place within its reach plus 4 cells of
        // its goal, walks at 0.95 of the agent's speed (SPEC-0027; c-SEA-4:
        // ghoul 42830 at 209.10 at 162.561, 5.00 cells from the agent).
        // Only one moving on its captain: a member sent to its place walks on
        // at its own speed (c-SEA-4: ghoul 33702 at 270 to 162.980118, 4.3
        // cells from its place).
        // By its goal of this update, renewed before (c-SEA-4: ghoul 43414 at 270
        // at 203.540771, its new goal 294 away).
        let speed = match super::table::captain_key(state, h)
            .filter(|&k| k >= super::table::ATTACK_CAPTAIN && state.agent_leads.contains(&k))
            .and_then(|k| state.captain_agents.get(&k))
        {
            Some(agent)
                if agent.on_its_way()
                    && real_of(speed) > real_of(agent.speed)
                    && matches!(m.order, Order::Point)
                    && (state.captain_walkers.contains_key(&h)
                        || state.captain_group_walks.contains(&m.given)) =>
            {
                let reach = state.captain_walkers.get(&h).copied().unwrap_or(ARRIVAL);
                // Its next place: where this update's step puts it, its place
                // now (c-SEA-4: ghoul 42894 uncapped at 162.560989, 8.90 cells
                // from the agent, capped at 162.590927, 8.68).
                let here = relative(before_step, min);
                // A group's goal is its cluster's waypoint, without the member's
                // offset (SPEC-0025, "Group speed"; c-SEA-4: footman 41519 slowed
                // from 223.878479, 141.2 from it).
                let goal = state
                    .captain_group_walks
                    .contains(&m.given)
                    .then(|| state.clusters.iter().find(|c| c.members.contains(&h)))
                    .flatten()
                    .and_then(|c| c.waypoints.get(c.current).copied())
                    // The last one on the way keeps the waypoint of the formation,
                    // its cluster gone (c-SEA-4: grunt 43590 at 270 to 247.190002,
                    // 23.6 from its place, the others arrived at 246.856).
                    .or_else(|| {
                        let group = state.captain_group_renewals.get(&m.given)?;
                        Some(group.at)
                    })
                    .map_or(relative(m.target, min), |w| mul_both(w, CELLS_TO_WORLD));
                let next = here;
                let (dx, dy) = (
                    mul(sub(goal[0], next[0]), CELL),
                    mul(sub(goal[1], next[1]), CELL),
                );
                let limit = add(reach, 4.0f32.to_bits());
                if real_of(add(mul(dx, dx), mul(dy, dy))) <= real_of(mul(limit, limit)) {
                    mul(0.95f32.to_bits(), agent.speed)
                } else {
                    speed
                }
            }
            _ => speed,
        };
        let Some(Object::Unit(u)) = state.objects.get(&h) else {
            continue;
        };
        // A stunned unit stands and does nothing (SPEC-0037).
        if super::cast::stunned(state, h) {
            m.velocity = [0, 0];
            m.walking = false;
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.movement = Some(m);
            }
            still.push(h);
            continue;
        }
        // A move to a point of a Wind Walk's fade, or a creep's move to
        // where its target died, ends within 181 of the point: the unit
        // stands, and the next entry of its queue comes (SPEC-0040,
        // SPEC-0030; c-SAK-1: the Blademaster at 4801, 182.8 away at
        // 4795, then his attack-move of 4601; ogre 18 at 5173, 178.9 away,
        // 183.6 at 5167).
        let queued_move = u.creep.queued_home && u.checks_off && m.going_back();
        if (m.then_attack.is_some() || queued_move) && m.order == Order::Point {
            let p = absolute(m.origin, [state.world_bounds[0], state.world_bounds[1]]);
            let (dx, dy) = (sub(p[0], m.target[0]), sub(p[1], m.target[1]));
            if real_of(add(mul(dx, dx), mul(dy, dy))) <= MOVE_TO_TARGET * MOVE_TO_TARGET {
                m.velocity = [0, 0];
                m.walking = false;
                let then = m.then_attack.take();
                if queued_move {
                    // The creep turns to the point first (c-SAK-1: ogre
                    // 18 at 5173 and 5179, the order ending at 5185).
                    m.face_point = Some(relative(
                        m.target,
                        [state.world_bounds[0], state.world_bounds[1]],
                    ));
                } else {
                    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                        u.movement = Some(m);
                    }
                    if let Some(trace) = state.agent_trace.as_mut() {
                        trace.push((tick, h, m.origin, m.velocity, m.heading, [0, 0]));
                    }
                    state.updated.insert(h);
                    still.push(h);
                    if let Some(target) = then {
                        attacks_after.push((h, target, m.order_id));
                    }
                    continue;
                }
            }
        }
        // A helper in reach turning to its building: its help starts at the
        // update that finds its heading within 0.2 of the building's centre,
        // else it turns on by its turn rate (c-SBZ-1: peasant 2 at
        // 14.758524, hub #13).
        if let Some(building) = m.help {
            m.walking = false;
            m.velocity = [0, 0];
            let min = [state.world_bounds[0], state.world_bounds[1]];
            if let Some(at) = position_of(state, building) {
                let (heading, d) = heading_and_turn(&m, relative(at, min));
                if real_of(d).abs() < ATTACK_ANGLE {
                    m.help = None;
                    m.order = Order::Repair { building };
                    // A repair at its own update (c-SEA-4: 106823 at 260.717377
                    // before peon 41863's walk 106268, 106267 goes).
                    if finished(state, building) {
                        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                            u.movement = Some(m);
                        }
                        super::table::chase_walk_ended(state, h);
                        super::repair_started(state, h, building);
                    } else {
                        help_starts.push((h, building));
                    }
                } else {
                    m.heading = wrapped(if real_of(d).abs() <= real_of(turn_rate) {
                        add(heading, d)
                    } else if real_of(d) > 0.0 {
                        add(heading, turn_rate)
                    } else {
                        add(heading, turn_rate ^ SIGN)
                    });
                }
            }
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.movement = Some(m);
            }
            state.updated.insert(h);
            still.push(h);
            continue;
        }
        // Turning to the point it arrived at, standing, its aim kept; the
        // order ends at the update that finds it facing the point, and its
        // checks start again 0.01 s later (SPEC-0030; c-SAK-1: ogre 18 at
        // 5185, its check of 5187).
        if let Some(p) = m.face_point {
            let (heading, d) = heading_and_turn(&m, p);
            if d == 0 {
                m.face_point = None;
                m.arrived = true;
                m.aim = [0, 0];
                faced_ends.push(h);
            } else {
                m.heading = wrapped(if real_of(d).abs() <= real_of(turn_rate) {
                    add(heading, d)
                } else if real_of(d) > 0.0 {
                    add(heading, turn_rate)
                } else {
                    add(heading, turn_rate ^ SIGN)
                });
            }
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.movement = Some(m);
            }
            if let Some(trace) = state.agent_trace.as_mut() {
                trace.push((tick, h, m.origin, m.velocity, m.heading, m.aim));
            }
            state.updated.insert(h);
            still.push(h);
            continue;
        }
        let here = m.origin;
        let mut begin_attack = None;
        if m.walk_steps.is_none_or(|(g, _, _)| g != m.given) {
            m.walk_steps = Some((m.given, here, 0));
        }
        if let Some(w) = m.walk_steps.as_mut() {
            w.2 += 1;
        }
        // Held by an Ensnare it does not move until its end, its walk kept
        // (c-SEA-4: ghoul 42460 given a walk at 183.108261, walking on from
        // 183.507431 after the Ensnare's end of 183.497452).
        let ensnared = state
            .unit(Some(h))
            .is_some_and(|u| u.entries.in_net(f32::from_bits(state.move_clock)));
        // Still in the reaction delay: the unit stands.
        let waiting = m.ai_held
            || m.reaction_end.is_some()
            || m.reaction.is_some_and(|(from, delay, earliest)| {
                let waited = mul(i2r(tick as i32 - from as i32), crate::timers::TICK);
                tick < earliest || real_of(waited) < real_of(delay)
            });
        // An acquisition that stopped its walk frees it at this update, path
        // first (c-SEA-4: ghoul 42460's 81297, 81296 at 183.622192).
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && std::mem::take(&mut u.entries.walk_stops)
        {
            let walk = std::mem::take(&mut u.entries.walk);
            let now = state.table.now;
            for &e in walk.iter().rev() {
                state.table.free(now, e, "walk");
            }
        }
        if !waiting {
            m.reaction = None;
            // An attack ordered by a script swings from the next update on.
            if std::mem::take(&mut m.swing_waits) {
                m.swing_gate = Some(tick + UPDATE);
            }
        }
        // A worker near the site of its building and facing it starts it
        // at the end of this tick's updates (SPEC-0026; `start_buildings`);
        // one near but facing away turns on the spot first.
        let mut turning_to_site = false;
        let ai_plan_pending = state
            .ai_builds
            .iter()
            .any(|(_, worker, _, _, _, _, _, _)| *worker == h);
        if let Order::Build { type_id } = m.order
            && !m.arrived
            && !waiting
        {
            let site = relative(m.target, min);
            let (dx, dy) = (sub(site[0], here[0]), sub(site[1], here[1]));
            if real_of(add(mul(dx, dx), mul(dy, dy))) <= BUILD_REACH_SQUARED {
                let off = super::facing::angle_difference(angle(dx, dy), normal(m.heading));
                let facing = real_of(off).abs() <= real_of(FACING_SITE);
                if !facing {
                    motion(&mut m, site, false, speed, limit, turn_rate, window);
                    turning_to_site = true;
                } else if !ai_plan_pending {
                    // (An AI plan starts at the visit: `builder_at_site`.)
                    state.starting.push((h, type_id, m.target));
                    m.walking = false;
                    m.velocity = [0, 0];
                    turning_to_site = true;
                }
            }
        }
        // A worker reaching its mine, tree or drop-off stands there; what it
        // does is up to `harvest::tick` after the updates.
        // A building is reached at the update after the one at which the
        // walk came to the end of its path, touching it (SPEC-0029); a
        // tree by the distance.
        let building_target = |target: u32| {
            state
                .unit(Some(target))
                .is_some_and(|b| b.footprint.is_some())
        };
        if let Order::Gather { target } | Order::Return { building: target } = m.order
            && !waiting
            // A worker reaches its tree by the arrival test of its walk
            // (SPEC-0019, SPEC-0029; c-RYP-1: peasant 5 turned at 1339 and
            // 1345 and arrived at 1351, peasant 0 turned at 991 and
            // arrived at 997).
            // An acolyte reaches a haunted mine by the distance (SPEC-0029).
            && if !super::harvest::reaches_by_distance(state, h, target)
                && (building_target(target) || is_tree_target(state, target))
            {
                // A drop-off also within the two collision sizes of its
                // centre (c-SEA-4: ghoul 43414 at the Necropolis at
                // 101.452454, 7.000 cells against 196 + 31).
                m.arrived
                    || matches!(m.order, Order::Return { .. })
                        && super::harvest::drop_off_reached(state, h, here, target)
            } else {
                // An acolyte stops within reach and stands while it turns:
                // `harvest::paid_placements` (c-SEA-1: acolyte 11576 stops
                // at 0.21).
                super::harvest::reached(state, h, here, target)
            }
        {
            // Turned to the mine's centre within 0.2 it is put on its place at
            // once; else it stops and turns first (c-SEA-4: acolyte 33563 at
            // 73.582771, 0.099 off; acolyte 42945 at 10.199289, 0.433 off,
            // placed at 10.229284).
            // PROVISIONAL: the limit lies in 0.099 .. 0.426; 0.2 is taken.
            if super::harvest::reaches_by_distance(state, h, target)
                && let Some(b) = state.unit(Some(target))
            {
                let min = [state.world_bounds[0], state.world_bounds[1]];
                let centre = relative([b.x, b.y], min);
                let to = angle(sub(centre[0], here[0]), sub(centre[1], here[1]));
                let off = super::facing::angle_difference(to, m.heading);
                if real_of(off).abs() <= 0.2 {
                    state.paid_walking.insert(h);
                }
            }
            let delivering = matches!(m.order, Order::Return { .. });
            let mut turns_on = false;
            // One that reached its drop-off by the distance, turned to it
            // within 0.2, delivers in this update (c-SEA-4: ghoul 43414 at
            // 101.452454, 0.0196 off).
            if delivering
                && !m.arrived
                && let Some(b) = state.unit(Some(target))
            {
                let min = [state.world_bounds[0], state.world_bounds[1]];
                let centre = relative([b.x, b.y], min);
                let to = angle(sub(centre[0], here[0]), sub(centre[1], here[1]));
                let off = super::facing::angle_difference(to, m.heading);
                // Turned to within 0.2 it keeps its heading (c-SEA-4: ghoul
                // 42894 at 161.752716, 0.0726 off, heading 1.5707 kept).
                if real_of(off).abs() <= 0.2 {
                    state.deliver_at_once.insert(h);
                } else {
                    // Else it turns to the centre this update, by its turn
                    // rate at most (c-SEA-4: ghoul 42830 at 106.224831, 0.288
                    // to the Necropolis); one its AI sent home for an assault too: 38997 at 257.086090,
                    // 0.305 off).
                    // Farther off it stands and turns on at its next updates
                    // (c-SEA-4: peon 43345, 1.77 from the War Mill at 276.585602,
                    // turned at 276.645294, its load given at 276.675140).
                    turns_on = real_of(off).abs() > real_of(turn_rate);
                    m.heading = if real_of(off).abs() <= real_of(turn_rate) {
                        to
                    } else if real_of(off) > 0.0 {
                        normal(add(m.heading, turn_rate))
                    } else {
                        normal(sub(m.heading, turn_rate))
                    };
                }
            }
            if turns_on {
                m.walking = false;
                m.velocity = [0, 0];
                turning_to_site = true;
            } else {
                state.harvest_reached.push((h, target, delivering));
                m.order = Order::Work { target };
                m.arrived = false;
            }
            // A worker whose work at a tree starts now is placed again off
            // ground another unit holds, its heading kept
            // (`harvest::placed_at_work`).
            if !turns_on
                && super::harvest::placed_at_work(state, h)
                && let Some(n) = state.unit(Some(h)).and_then(|u| u.movement)
            {
                m.origin = n.origin;
                m.velocity = [0, 0];
            }
        }
        if let Order::Work { .. } = m.order {
            m.walking = false;
            m.velocity = [0, 0];
        }
        // A worker sent back to a building under construction takes up the
        // work once it touches the building, and turns to it.
        //
        // PROVISIONAL: the reach of SPEC-0029 for a mine or a drop-off (the
        // footprint touching a red cell); SPEC-0026 does not give one.
        if let Order::Resume { building } = m.order
            && !waiting
        {
            if !to_work_on(state, h, building) {
                m.arrived = true;
            } else if repair_reach(state, h, here, building) {
                // In reach its help starts if its heading is within 0.2 of the
                // building's centre (c-SBZ-1: peasant 1 at 8.489576), else it
                // stops and turns first (`help`; peasant 2 from 14.698534, hub
                // #13).
                m.arrived = false;
                m.walking = false;
                m.velocity = [0, 0];
                let at = position_of(state, building).map(|p| relative(p, min));
                let (heading, d) = at.map_or((m.heading, 0), |p| heading_and_turn(&m, p));
                if real_of(d).abs() < ATTACK_ANGLE {
                    m.order = Order::Repair { building };
                    super::table::chase_walk_ended(state, h);
                    let others = workers_of(state, building).into_iter().any(|w| w != h);
                    if finished(state, building) {
                        // The payment looks at its order.
                        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                            u.movement = Some(m);
                        }
                        super::repair_started(state, h, building);
                    } else if others {
                        super::table::helper_started(state, h, building);
                    }
                    // Its heading stays at a repair (c-SEA-4: peon 41863's 0.1766 at
                    // 260.687531).
                    if !finished(state, building) {
                        face_target(state, &mut m, building, min);
                    }
                } else {
                    // Its update ends with the turn (c-SBZ-1: peasant 3 in
                    // reach at 2959, started at 2971).
                    m.help = Some(building);
                    m.heading = wrapped(if real_of(d) > 0.0 {
                        add(heading, turn_rate)
                    } else {
                        add(heading, turn_rate ^ SIGN)
                    });
                    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                        u.movement = Some(m);
                    }
                    state.updated.insert(h);
                    still.push(h);
                    continue;
                }
            }
        }
        // A caster walks to its target and starts its cast at the update at
        // which it is in range (SPEC-0035).
        // PROVISIONAL: the effect came 99 ticks after the last position
        // change, taken as a start one tick before this update.
        let mut cast_turn = false;
        if let Order::Cast { target } = m.order
            && !waiting
            && !m.arrived
        {
            // A walking target where it is in this tick (c-SEA-4: ghoul 42460 at
            // (10514.05, 5812.01) for troll 40642's renewal of 172.011337).
            let now = state.move_clock;
            let place = state
                .unit(Some(target))
                .and_then(|t| t.movement.map(|tm| absolute(tm.position(now), min)))
                .or_else(|| position_of(state, target));
            // A corpse for Cannibalize too (SPEC-0051; c-SEA-4: ghoul 42830
            // walking to 40672's from 187.224701).
            let eats = m.order_id == super::cast::CANNIBALIZE_ORDER;
            match place.filter(|_| eats || super::attack::standing(state, target)) {
                Some(at) => {
                    let reach = super::cast::reach(state, h, target).unwrap_or(0);
                    // The range is tested to the target's place taken at the
                    // walk's search, renewed as a chase's goal (SPEC-0050;
                    // c-SEA-4: troll 40642 at 171.502396, 172.011337, 172.520279).
                    match m.chase {
                        Some(left) if left > 0 => m.chase = Some(left - 1),
                        _ => {
                            if grid64(relative(at, min)) != grid64(relative(m.target, min)) {
                                m.target = at;
                            }
                            m.chase = Some(countdown(here, relative(m.target, min)));
                        }
                    }
                    let tested = state.cast_tests_from.get(&h).is_none_or(|&t| tick >= t);
                    // On a segment to a waypoint the test is against the waypoint:
                    // in reach it stands there for the update and takes its next
                    // segment (c-SEA-4: murloc 36758 at (2608, -7696), 188.122833).
                    // PROVISIONAL: read on this walk.
                    let segment = super::follow::segment_goal(state, h).filter(|_| tested);
                    let on_segment = segment.is_some();
                    if let Some(seg) = segment
                        && in_range(here, seg, reach)
                    {
                        // Turned to it within 0.2, as to a target; else it turns
                        // in place first (c-SEA-4: troll 39946 at 248.661942,
                        // 556.5 from (10320, -9392), 3.1845 -> 3.6845, its search
                        // two updates later).
                        if real_of(heading_and_turn(&m, seg).1).abs() < ATTACK_ANGLE {
                            super::follow::segment_reached(state, h);
                        } else {
                            motion(&mut m, seg, false, speed, limit, turn_rate, window);
                            m.aim = [0, 0];
                        }
                        m.walking = false;
                        m.velocity = [0, 0];
                        cast_turn = true;
                    }
                    let tested = tested && !on_segment;
                    // At the order's own update the walk turns it to the target's
                    // place, untested (c-SEA-4: troll 40672 at 182.000565).
                    if !tested && in_range(here, relative(m.target, min), reach) {
                        let place = relative(m.target, min);
                        motion(&mut m, place, false, speed, limit, turn_rate, window);
                        cast_turn = true;
                        m.aim = [0, 0];
                    }
                    if tested && in_range(here, relative(m.target, min), reach) {
                        // In range it turns to its place, the target where
                        // it was at the order, and the cast starts when it
                        // is turned within 0.2 (SPEC-0035; c-RZH-1: the
                        // Storm Bolt ordered at 801, turned at 805, started
                        // at 811).
                        let place = relative(m.target, min);
                        let walked = m.walking;
                        if real_of(heading_and_turn(&m, place).1).abs() < ATTACK_ANGLE {
                            m.arrived = true;
                            m.walking = false;
                            m.velocity = [0, 0];
                            let from = if walked { tick.saturating_sub(1) } else { tick };
                            super::cast::start(state, h, from);
                        } else {
                            motion(&mut m, place, false, speed, limit, turn_rate, window);
                            cast_turn = true;
                            // Turning in place it has no goal (c-RZJ-1: the
                            // Paladin's Holy Light from 7808).
                            m.aim = [0, 0];
                        }
                    }
                }
                None => m.arrived = true,
            }
        }
        // A pick-up: in reach of the item it turns to it, and picks it up at
        // the update that starts within 0.2 of it, as an arrival (c-SBQ-1:
        // the Archmage turning 0.5 an update, the claws picked up at
        // 3.119970 with 0.1476 left).
        if let Order::PickUp { item } = m.order
            && !waiting
            && !m.arrived
        {
            match position_of(state, item) {
                Some(at) => {
                    let own = state
                        .unit(Some(h))
                        .and_then(|u| state.data.units.get(&u.type_id))
                        .map_or(0.0, |t| real_of(t.collision));
                    let reach = ((PICKUP_RANGE + own) / 32.0).to_bits();
                    if in_range(here, relative(at, min), reach) {
                        let place = relative(m.target, min);
                        if real_of(heading_and_turn(&m, place).1).abs() < ATTACK_ANGLE {
                            m.arrived = true;
                            m.walking = false;
                            m.velocity = [0, 0];
                            state.picked_up.push((h, item));
                        } else {
                            motion(&mut m, place, false, speed, limit, turn_rate, window);
                            cast_turn = true;
                            m.aim = [0, 0];
                        }
                    } else {
                        m.target = at;
                    }
                }
                None => m.arrived = true,
            }
        }
        // A drop: within DropItemRange of its point the item is dropped there
        // (c-SBR-1: 91.2 away at 9.629385).
        // Strictly within it: the order's point exactly 100 away at the order
        // was not; the hero stops at the update that finds it within, and
        // drops at the next.
        if let Order::Drop { item } = m.order
            && !waiting
            && !m.arrived
        {
            let at = relative(m.target, min);
            let (dx, dy) = (
                mul(sub(at[0], here[0]), CELL),
                mul(sub(at[1], here[1]), CELL),
            );
            let r = DROP_RANGE / 32.0;
            if real_of(add(mul(dx, dx), mul(dy, dy))) < r * r {
                if std::mem::take(&mut m.drop_ready) {
                    m.arrived = true;
                    state.dropped.push((h, item, m.target));
                } else {
                    m.drop_ready = true;
                }
                // It goes on turning to the point (c-SBR-1: facing it, 2.3
                // degrees off, at the pick-up after).
                motion(&mut m, at, false, speed, limit, turn_rate, window);
                m.walking = false;
                m.velocity = [0, 0];
                cast_turn = true;
            }
        }
        // The same for a cast on a point: its place is the order point.
        if m.order == Order::CastAt && !waiting && !m.arrived {
            let place = relative(m.target, min);
            let reach = super::cast::point_reach(state, h);
            if in_range(here, place, reach) {
                let walked = m.walking;
                if real_of(heading_and_turn(&m, place).1).abs() < ATTACK_ANGLE {
                    m.arrived = true;
                    m.walking = false;
                    m.velocity = [0, 0];
                    let from = if walked { tick.saturating_sub(1) } else { tick };
                    super::cast::start(state, h, from);
                } else {
                    motion(&mut m, place, false, speed, limit, turn_rate, window);
                    cast_turn = true;
                }
            }
        }
        // A worker building stays until the building is finished.
        if let Order::Repair { building } = m.order {
            m.walking = false;
            m.velocity = [0, 0];
            let building_now = matches!(
                state.objects.get(&building),
                Some(Object::Unit(b)) if b.alive && b.construction.is_some()
            ) || super::repair::hurt_of_own(state, h, building);
            if !building_now {
                m.arrived = true;
            }
        }
        let repairing = matches!(m.order, Order::Repair { .. } | Order::Work { .. });
        if !m.arrived && !waiting && !repairing && !turning_to_site && !cast_turn {
            if std::mem::take(&mut m.restart) {
                m.walking = false;
                m.velocity = [0, 0];
                m.skip = !ai_restart;
            }
            // An attacker walks to its goal point, where the target stood
            // when the goal was last renewed, and is in reach when the
            // goal is.
            let mut in_reach = false;
            // A remade walk's new goal, searched at the end of this update.
            let mut remade_at = None;
            // The goal of R after a swing (SPEC-0019).
            let mut after_swing = false;
            // That renewal falls on this update: it comes after the step
            // (SPEC-0019; c-RXD-1: creep 6 at 2395).
            let mut renew_exact = false;
            // That renewal with the target in range: the update's own step
            // first, then the swing (c-RXD-1: creep 9 at 6589).
            let mut exact_swing = None;
            // The goal before a renewal after a swing (SPEC-0019).
            let old_goal = m.target;
            let mut full_reach = reach;
            if let Order::Attack { target } = m.order {
                // The target where it is at the start of this tick (SPEC-0019).
                match tick_start_position(state, target) {
                    Some(at) if super::attack::standing(state, target) => {
                        let renew_now = m.renew_at.is_some_and(|r| tick >= r);
                        renew_exact = m.renew_at == Some(tick);
                        // The goal follows the target into another 2 x 2 square
                        // at the cluster's first update (SPEC-0019, "The goal
                        // follows the target at cluster updates"; c-RXD-1:
                        // creep 6 at 6295).
                        if std::mem::take(&mut m.follow_check)
                            && let Some(now) = position_of(state, target)
                            && grid64(relative(now, min)) != grid64(relative(m.target, min))
                        {
                            m.target = now;
                        }
                        match m.chase {
                            // The new goal after a swing (SPEC-0019).
                            _ if renew_now
                                && renew_exact
                                // (a swing timed by the cooldown goes on by its
                                // timer: c-RSL-1, the footman at 2251)
                                && state.unit(Some(h)).is_some_and(|u| u.attack.is_none())
                                && in_range(
                                    here,
                                    relative(at, min),
                                    add(reach, mul(collision_of(state, target), CELL)),
                                ) =>
                            {
                                m.renew_at = None;
                                m.renew_stands = false;
                                exact_swing = Some(at);
                            }
                            // A goal taken anew by a switch just before: the
                            // update walks on, the renewal is the cooldown end's
                            // timer after the updates (`cooldown_expiries`;
                            // c-SBJ-1: ogre 4, switched at 12.918833, walking at
                            // 12.929917 before its cooldown end at 12.929940).
                            _ if renew_now && renew_exact && m.goal_taken => {
                                m.renew_at = None;
                                m.renew_stands = false;
                            }
                            _ if renew_now => {
                                m.renew_at = None;
                                after_swing = true;
                                follow::new_group(state, h);
                                // Its walk comes from the cooldown's handler at the
                                // expiry (`cooldown_expiries`; c-RXD-1: kobold
                                // 1048690 at 35.249161).
                                m.target = at;
                                // A goal of a timer: the countdown starts at
                                // the search, the next update, which does not
                                // count (SPEC-0019, "Schedule").
                                m.chase = Some(countdown(here, relative(at, min)) + 1);
                            }
                            // Swinging at its target the unit has left its
                            // cluster: no countdown and no renewal until the
                            // next backswing ends (c-RXR-1: rifleman 9 from
                            // 2695 to 5053).
                            Some(_)
                                if state.unit(Some(h)).is_some_and(|u| {
                                    u.attack.is_some_and(|a| a.target == target)
                                }) => {}
                            // Come within reach of its goal it stands to its cooldown's
                            // end, wherever the target goes (c-SBJ-1: ogre 4 at
                            // 12.480 .. 12.945, the Dreadlord off to 260).
                            Some(_)
                                if m.renew_stands
                                    && in_range(
                                        here,
                                        relative(m.target, min),
                                        add(reach, mul(collision_of(state, target), CELL)),
                                    ) => {}
                            Some(left) if left > 0 => m.chase = Some(left - 1),
                            // The first search after the reaction delay;
                            // the renewal counts from here.
                            _ if std::mem::take(&mut m.goal_taken) => {
                                // At the first update, a renewal: the 64 grid rule
                                // (c-RXR-1: grunt 11 renewed at 595, grunt 15 kept
                                // its goal at 625); a goal faced by the attack's
                                // check stays.
                                let faced = std::mem::take(&mut m.faced);
                                if !faced
                                    && grid64(relative(at, min)) != grid64(relative(m.target, min))
                                {
                                    m.target = at;
                                }
                                m.chase = Some(countdown(here, relative(m.target, min)));
                            }
                            // No new goal while the target is not seen (c-SEA-4:
                            // grunts 43590 and 38455 from 282.644379).
                            _ if !chase_sees(state, h, target) => {}
                            _ => {
                                // A new goal, if the target is in another cell of
                                // the 64 grid than the old goal; the paths follow
                                // it (`game::follow`). In the same cell the old
                                // goal stays (c-RXR-1: grunt 11 at 799; test
                                // c-RYV).
                                if grid64(relative(at, min)) != grid64(relative(m.target, min)) {
                                    m.target = at;
                                }
                                m.chase = Some(countdown(here, relative(m.target, min)));
                            }
                        }
                        let other = match state.objects.get(&target) {
                            Some(Object::Unit(t)) => {
                                state.data.units.get(&t.type_id).map_or(0, |d| d.collision)
                            }
                            _ => 0,
                        };
                        // The swing starts with the target or the goal in
                        // range (SPEC-0019).
                        full_reach = add(reach, mul(other, CELL));
                        in_reach = in_range(here, relative(m.target, min), full_reach);
                        // Or by the mark of touching its target at a block.
                        in_reach = in_reach || follow::touching(state, h);
                        in_reach = in_reach || m.unlimited;
                        // A remade walk: searched at the end of this update.
                        if std::mem::take(&mut m.remade) {
                            remade_at = Some((at, m.remade_search));
                            // Its countdown set here, to the target's place (c-SBW-1:
                            // 16 for all four at 3.809953, hub #10).
                            m.chase = Some(countdown(here, relative(at, min)));
                        }
                    }
                    _ => {
                        m.arrived = true;
                        m.velocity = [0, 0];
                    }
                }
            }
            // A follower takes the leader's position as its goal as a
            // chaser does, and stops at its first update at which it is in
            // the follow range, or, for a start within it, at which the gap
            // is no larger than what it walked (SPEC-0019, "Following an
            // allied unit").
            let mut follower_stands = false;
            if let Order::Follow {
                leader,
                from,
                start_gap,
                standing,
            } = m.order
            {
                match position_of(state, leader).filter(|_| super::attack::standing(state, leader))
                {
                    Some(at) => {
                        let lead = relative(at, min);
                        let mut renewed = false;
                        match m.chase {
                            Some(left) if left > 0 => m.chase = Some(left - 1),
                            // A renewal: the leader's position becomes the
                            // goal only in another square of the 64 grid, and
                            // the next renewal comes 17 updates later
                            // (c-RTW-3, follower 828).
                            Some(_) => {
                                if grid64(lead) != grid64(relative(m.target, min)) {
                                    m.target = at;
                                }
                                m.chase = Some(FOLLOWER_RENEWAL);
                                renewed = true;
                            }
                            None => {
                                m.target = at;
                                m.chase = Some(countdown(here, lead));
                                renewed = true;
                            }
                        }
                        let (own, other) = (collision_of(state, h), collision_of(state, leader));
                        let reach = mul(add(add(FOLLOW_RANGE, own), other), CELL);
                        // A standing follower keeps its order and walks
                        // again when, at the renewal of its goal, the
                        // leader is out of the follow range (SPEC-0019: 77
                        // ticks after the gap passed 300 in the one case
                        // seen). PROVISIONAL: the renewal of the chase.
                        let stands = if standing {
                            !(renewed && !in_range(here, relative(m.target, min), reach))
                        } else if real_of(start_gap) > real_of(FOLLOW_RANGE) {
                            // A walking follower tests its goal point, as a
                            // chase does (c-RTW-3: 828 stood at 5491, 294 from
                            // its goal, 342 from 918).
                            in_range(here, relative(m.target, min), reach)
                        } else {
                            let gap = sub(sub(distance(here, lead), own), other);
                            real_of(gap) <= real_of(distance(from, here))
                        };
                        if stands {
                            follower_stands = true;
                            m.walking = false;
                            m.velocity = [0, 0];
                            // The first stop of a follower that started far
                            // away ends its first order: the follow proper
                            // starts at the next update with a new cluster,
                            // whose renewals come every 17 updates (c-RTW-3:
                            // 828 stopped at 4279, cluster at 4291). Later
                            // stops at the end of a path keep the count
                            // (5491).
                            if !standing && start_gap != add(FOLLOW_RANGE, 0x3F80_0000) {
                                m.chase = Some(FOLLOWER_FIRST_RENEWAL);
                                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                                    u.entries.follow_leg_end = Some(tick + UPDATE);
                                }
                            }
                            // From now on by the follow range.
                            m.order = Order::Follow {
                                leader,
                                from,
                                start_gap: add(FOLLOW_RANGE, 0x3F80_0000),
                                standing: true,
                            };
                        } else if standing {
                            m.order = Order::Follow {
                                leader,
                                from,
                                start_gap,
                                standing: false,
                            };
                            m.walking = false;
                            m.velocity = [0, 0];
                        }
                        // A standing follower that walks again searches a new
                        // path at this update (c-RTW-3: 828 at 5413).
                        if standing && renewed && !stands {
                            state.drop_path(h);
                        }
                    }
                    None => {
                        m.arrived = true;
                        m.velocity = [0, 0];
                    }
                }
            }
            if !m.arrived && !follower_stands {
                let goal = member_goal(state, h, m.target);
                let (dx, dy) = (sub(goal[0], here[0]), sub(goal[1], here[1]));
                // The squared distance in cells.
                let (cx, cy) = (mul(dx, CELL), mul(dy, CELL));
                let distance = real_of(add(mul(cx, cx), mul(cy, cy)));
                if let Order::Attack { target } = m.order {
                    // At the expiry of a cooldown from a swing at another
                    // target the unit is tested again with its target's
                    // position then: in range and turned within 0.2 it
                    // swings at once, else the approach starts again (stand,
                    // search at the next update). (c-RXR-1: footman 1 in 2689,
                    // footman 2 in 2629, grunt 10 in 4927; c-RXD-1: creep 8
                    // at 10.7699.)
                    if in_reach && after_swing && m.renew_stands && !m.renew_cooldown {
                        // The goal after a swing comes after the updates
                        // of its tick: nothing more at this one (SPEC-0019).
                        m.renew_stands = false;
                        m.walking = false;
                        m.velocity = [0, 0];
                    } else if in_reach {
                        // In range: stand, turn to the target and strike
                        // once the turn left is below 0.2 radians and the
                        // cooldown lets the swing hit in time (SPEC-0019,
                        // "an attacker waiting for its cooldown").
                        let cooled = state.unit(Some(h)).is_none_or(|u| {
                            let point = super::attack::weapon_for(state, u.type_id, Some(target))
                                .map_or(0, |w| super::attack::ticks(w.damage_point));
                            // A swing already timed by the cooldown on this
                            // target goes on by its timer (`attack::hits`).
                            let timed = u.attack.is_some_and(|a| a.target == target);
                            // A new attack (not a switch, which keeps the
                            // renewal of the swing before) starts a swing that
                            // waits for the cooldown on the queue
                            // (`attack::begin`; c-RXR-1, grunt 15 in 2443);
                            // otherwise the swing waits until the cooldown has
                            // run out at an update (c-RXD-1, creeps 6 and 8
                            // after their switches of 2007 and 2031).
                            // PROVISIONAL: what tells the two apart.
                            let fresh = u.cooldown_target != target
                                && (m.renew_at.is_none() || m.renew_cooldown)
                                // Not in its backswing (c-SEA-4: the Crypt Lord in reach
                                // at 177.649612, its backswing to 177.948990).
                                && real_of(u.backswing_end) <= real_of(state.move_clock);
                            !timed && (fresh || tick + point >= u.weapon_ready)
                        });
                        let expired = state.unit(Some(h)).is_some_and(|u| {
                            real_of(u.cooldown_end)
                                <= real_of(add(state.move_clock, crate::timers::TICK))
                        });
                        let unit = h;
                        let (h, d) = heading_and_turn(&m, goal);
                        let gate_open = cooled
                            && m.swing_gate.is_none_or(|from| tick >= from)
                            && exact_swing.is_none();
                        if real_of(d).abs() < ATTACK_ANGLE {
                            // In reach and facing, the movement ends and the
                            // chase's walk with it (c-SAK-1: footman 2, walk
                            // freed at 41.815235; the image 20 at its update
                            // of 48.718559).
                            super::table::chase_walk_ended(state, unit);
                            m.heading = h;
                            m.walking = false;
                            m.velocity = [0, 0];
                            // The swing of an attack ordered by a script
                            // waits for the update after the one at which
                            // the unit acted (SPEC-0019, "When it
                            // starts").
                            // Its movement ended, the attack tests the angle to
                            // the target where it is now against AttackHalfAngle
                            // (0.5): further off, it is faced again there (c-RXD-1:
                            // creep 8 at 7046); else the swing starts.
                            let now = position_of(state, target).map(|p| relative(p, min));
                            let off = now.is_some_and(|p| {
                                real_of(heading_and_turn(&m, p).1).abs() > ATTACK_HALF_ANGLE
                            });
                            // That new facing waits for the cooldown's expiry
                            // itself (c-SAK-1: the image of the Blademaster
                            // stood from 9783 to its expiry at 9854).
                            if gate_open && off && !expired {
                            } else if gate_open && off {
                                m.target = now.map_or(m.target, |p| absolute(p, min));
                                // The face movement is a new goal, with a
                                // walk of its own (SPEC-0024; c-SAK-1:
                                // kobold 19 at 925), first among the units
                                // handled from the next tick (SPEC-0021).
                                super::table::walk_made_at_order(state, unit);
                                state.orders_given += 1;
                                m.given = state.orders_given;
                            } else if gate_open
                                && !reaches_with(state, unit, target, AFTER_MOVEMENT)
                                && let Some(at) = position_of(state, target)
                            {
                                // The arrival's range test (range + 100) fails:
                                // a new chase walk to the target at once
                                // (c-SBX-1: raised kobold 5 at 5.339851, hub #12).
                                m.target = at;
                                // Its goal is taken at the next update, its renewals
                                // counted from there (hub #12: 5.369849).
                                m.goal_taken = true;
                                m.chase = None;
                                super::table::walk_made_at_order(state, unit);
                                state.orders_given += 1;
                                m.given = state.orders_given;
                            } else if gate_open {
                                m.arrived = true;
                                m.swing_gate = None;
                                begin_attack = Some(target);
                            }
                        } else {
                            // Not while a swing runs: the agent stands, its goal
                            // direction kept (c-RZJ-1: footman 3 swinging from
                            // 20.549961 off his target, 0.6074 kept to 21.5697).
                            // Not the backswing of a swing at a target that died (c-SEA-4:
                            // ghoul 43414 turning at 183.262939 in its backswing on troll
                            // 40672, to 183.473130).
                            let clock = real_of(state.move_clock);
                            // One that ended before this update in its tick is over
                            // (c-SEA-4: the image 37960, backswing end at q 291.257111,
                            // turning at the update of q 291.258667).
                            let ended = clock.max(real_of(state.update_time));
                            let swinging = state.unit(Some(unit)).is_some_and(|u| {
                                u.attack.is_some_and(|a| {
                                    real_of(a.swing_q) <= clock
                                        && a.hit_at.is_some_and(|q| real_of(q) > clock)
                                }) || (u.attack.is_some() && real_of(u.backswing_end) > ended)
                                    && u.attack.is_some_and(|a| a.target == u.cooldown_target)
                            });
                            if !swinging {
                                motion(&mut m, goal, false, speed, limit, turn_rate, window);
                            }
                        }
                        // After the step, the renewal: turned within 0.2 to the
                        // target where it is, the swing starts; else it is
                        // faced there (c-RXD-1: creep 9 at 6589, creep 6 at
                        // 2107).
                        if let Some(at) = exact_swing
                            && begin_attack.is_none()
                            && m.swing_gate.is_none_or(|from| tick >= from)
                        {
                            if real_of(heading_and_turn(&m, relative(at, min)).1).abs()
                                < ATTACK_ANGLE
                            {
                                m.arrived = true;
                                m.walking = false;
                                m.velocity = [0, 0];
                                begin_attack = Some(target);
                            } else {
                                m.target = at;
                            }
                        }
                    } else if state.grid.is_some() {
                        // To the goal point by the paths of SPEC-0020 and
                        // SPEC-0021, as a point order.
                        let walker = follow::Walker {
                            flee: false,
                            handle: h,
                            here,
                            order: goal,
                            class,
                            squared_speed: follow::squared_speed(m.velocity),
                            cluster: 1,
                            // An unseen target leaves its waypoints the reach of a point (SPEC-0019,
                            // "The target count"; c-SEA-4: grunt 43590 walking by (7760, 7504) from
                            // 283.907867).
                            // PROVISIONAL: the last place, the goal, keeps the whole reach.
                            chase: Some(chase_of(
                                state,
                                target,
                                if chase_sees(state, h, target) {
                                    full_reach
                                } else {
                                    ARRIVAL
                                },
                            )),
                            building: None,
                            mine: false,
                            heading: m.heading,
                            tree: None,
                            wisp: false,
                            cast: false,
                            arrive: None,
                            place: None,
                        };
                        // The new goal after a swing comes with an update
                        // standing; a walking attacker first makes the
                        // look-ahead check of its old path. The new goal is
                        // searched at the next update (SPEC-0019, "After
                        // the swing").
                        // A standing attacker's stand does not turn its
                        // heading; a walking one turns as its look-ahead
                        // check of the old path says (SPEC-0019).
                        let cooldown = after_swing && std::mem::take(&mut m.renew_cooldown);
                        let renewing = after_swing && std::mem::take(&mut m.renew_stands);
                        if renewing {
                            state.renewed_now.insert(h);
                        }
                        let hold = renewing && m.velocity == [0, 0];
                        let mut walked = None;
                        let steer = if renewing {
                            let mut stand = goal;
                            if !hold {
                                let old = follow::Walker {
                                    order: relative(old_goal, min),
                                    ..walker
                                };
                                match follow::steer(state, &old, tick) {
                                    // A walking step of its own update, then
                                    // the renewal's stop: the heading of the
                                    // step stays.
                                    follow::Steer::Walk(to) if renew_exact => walked = Some(to),
                                    follow::Steer::Walk(to) | follow::Steer::Stand(to) => {
                                        stand = to
                                    }
                                    _ => {}
                                }
                            }
                            // A new goal, first among the units handled
                            // from the next tick (SPEC-0021).
                            state.orders_given += 1;
                            m.given = state.orders_given;
                            // At the expiry a target in range is struck at once,
                            // the swing waiting for the cooldown (c-RXR-1:
                            // footman 2 in 2629).
                            let swing = cooldown
                                && position_of(state, target).is_some_and(|at| {
                                    in_range(here, relative(at, min), full_reach)
                                });
                            if swing {
                                begin_attack = Some(target);
                            } else if cooldown {
                                // The approach starts again: a new search at the
                                // next update (c-RXR-1: footman 1 at 2695).
                                state.drop_path(h);
                            }
                            follow::Steer::Stand(stand)
                        } else {
                            follow::steer(state, &walker, tick)
                        };
                        // A unit holding its position takes no step after its
                        // target: at the update that would move it its walk
                        // ends and it stands (c-SCA-1: the archer at
                        // 53.393871, the turtle out of her reach).
                        // Its first walking update only starts the walk.
                        let steer = if matches!(steer, follow::Steer::Walk(_))
                            && state
                                .unit(Some(h))
                                .is_some_and(|u| u.holding && !u.entries.hold_walked)
                        {
                            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                                u.entries.hold_walked = true;
                            }
                            match steer {
                                follow::Steer::Walk(to) => follow::Steer::Stand(to),
                                other => other,
                            }
                        } else if matches!(steer, follow::Steer::Walk(_))
                            && state.unit(Some(h)).is_some_and(|u| u.holding)
                        {
                            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                                u.entries.hold_walked = false;
                            }
                            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                                u.entries.quiet_walk = false;
                            }
                            super::table::walk_dropped(state, h);
                            follow::Steer::Hold
                        } else {
                            steer
                        };
                        match steer {
                            follow::Steer::Walk(to) => {
                                motion(&mut m, to, true, speed, limit, turn_rate, window);
                            }
                            follow::Steer::Stand(_) if hold => {
                                m.velocity = [0, 0];
                                m.walking = false;
                            }
                            follow::Steer::Stand(_) if walked.is_some() => {
                                let to = walked.unwrap_or(goal);
                                motion(&mut m, to, true, speed, limit, turn_rate, window);
                                m.velocity = [0, 0];
                                m.walking = false;
                            }
                            follow::Steer::Hold | follow::Steer::Keep => {
                                m.velocity = [0, 0];
                                m.walking = false;
                            }
                            follow::Steer::Stand(to) => {
                                motion(&mut m, to, false, speed, limit, turn_rate, window);
                            }
                            // At the goal but not in range of the target:
                            // it waits for the next goal.
                            follow::Steer::Arrived => {
                                motion(&mut m, goal, false, speed, limit, turn_rate, window);
                                // An attack's chase that arrived swings when in
                                // range: the move-done event runs the range test
                                // (c-SAK-1: footman 2 at 925, hitting at 1025).
                                if let Order::Attack { target } = m.order
                                    && begin_attack.is_none()
                                    && !(state
                                        .unit(Some(h))
                                        .is_some_and(|u| u.owner == super::creeps::CREEPS)
                                        && follow::found_nothing_nearer(state, h))
                                    && reaches_with(state, h, target, AFTER_MOVEMENT)
                                {
                                    begin_attack = Some(target);
                                    m.arrived = true;
                                } else if let Order::Attack { .. } = m.order
                                    && begin_attack.is_none()
                                    && state
                                        .unit(Some(h))
                                        .is_some_and(|u| u.owner == super::creeps::CREEPS)
                                    && follow::found_nothing_nearer(state, h)
                                {
                                    // A creep at its chase's end out of reach: its guard
                                    // check gives the chase up (c-SCA-1: the turtle at
                                    // 10.649214, hub #14).
                                    // PROVISIONAL: read for a target it cannot reach.
                                    // A walk made where it stands never moves: it
                                    // faces the goal and ends at its 12th step
                                    // (c-SCA-1: the turtle at the cliff's foot,
                                    // 11.199121 to 11.549063, hub #14).
                                    let steps = m.walk_steps.map_or(0, |(_, _, n)| n);
                                    let still =
                                        m.walk_steps.is_some_and(|(_, from, _)| from == here);
                                    if !still || steps >= WALK_GIVES_UP {
                                        given_up.push(h);
                                    }
                                }
                            }
                        }
                        // A remade walk: its path searched anew after the steps of
                        // this update, to the target where it is now (c-SBW-1: kobold
                        // 5 at 3.809953, to the Blademaster's place then, hub #10).
                        if let Some((at, false)) = remade_at {
                            m.target = at;
                            follow::keep_path(state, h, relative(at, min));
                        } else if let Some((at, true)) = remade_at {
                            state.paths.remove(&h);
                            m.target = at;
                            let again = follow::Walker {
                                order: relative(at, min),
                                ..walker
                            };
                            let _ = follow::steer(state, &again, tick);
                        }
                    } else {
                        motion(&mut m, goal, true, speed, limit, turn_rate, window);
                    }
                } else {
                    let squared_speed = follow::squared_speed(m.velocity);
                    // A walk to a building ends touching it (SPEC-0029).
                    // So does a walk to help on a building (c-SBZ-1: peasant 5 at the
                    // barracks, the search ending at its first touch, hub #13).
                    let building = match m.order {
                        Order::Gather { target }
                        | Order::Return { building: target }
                        | Order::Resume { building: target }
                        | Order::Board { building: target } => state
                            .unit(Some(target))
                            .filter(|b| b.footprint.is_some())
                            .map(|_| target),
                        _ => None,
                    };
                    let tree = match m.order {
                        Order::Gather { target } if building.is_none() => Some(target),
                        _ => None,
                    };
                    // A follower's search ends touching its leader, as a
                    // chase's (c-RTW-3: 828 at 5413).
                    let chase = match m.order {
                        Order::Follow { leader, .. } => {
                            let (own, other) =
                                (collision_of(state, h), collision_of(state, leader));
                            let reach = mul(add(add(FOLLOW_RANGE, own), other), CELL);
                            Some(chase_of(state, leader, reach))
                        }
                        // A walk to cast at a unit ends touching it as a chase
                        // does (c-SAK-1: the Mountain King's Storm Bolt from 505).
                        Order::Cast { target } => super::cast::reach(state, h, target)
                            .map(|reach| chase_of(state, target, reach)),
                        _ => None,
                    };
                    // The reach of a gather order on a tree and the direction of the
                    // step (SPEC-0019, "Arrival at the member's place").
                    let arrive = match m.order {
                        Order::Gather { .. } if tree.is_some() => {
                            Some((super::harvest::tree_reach(state, h), m.heading, false))
                        }
                        // An acolyte's walk to its haunted mine ends within its
                        // reach of a waypoint too (c-SEA-4: 33563 standing at
                        // 209.957428, 263.7 from (8496, 4592)).
                        Order::Gather { target }
                            if super::harvest::reaches_by_distance(state, h, target) =>
                        {
                            let reach = super::harvest::paid_reach(state, h, target);
                            Some((mul(reach.to_bits(), CELL), m.heading, false))
                        }
                        // A mine counts with its reach once it is visible to
                        // the worker's player, before with 0.49; the place is
                        // the segment goal (SPEC-0019; c-RXD-1).
                        Order::Gather { target } => {
                            let visible = state
                                .unit(Some(h))
                                .is_some_and(|u| super::fog::unit_visible(state, target, u.owner));
                            Some((if visible { MINE_REACH } else { ARRIVAL }, m.heading, false))
                        }
                        // The walk back to a drop-off, reach both collision
                        // sizes (SPEC-0029): 6.0 cells to a town hall (c-RXD-1,
                        // SPEC-0019), 5.0 to a War Mill (c-SEA-4: peon 43345
                        // at 221.358719).
                        Order::Return { building }
                            if !state.assault_return_kept.contains_key(&h) =>
                        {
                            let reach = super::harvest::drop_off_reach(state, h, building);
                            Some((mul(reach.to_bits(), CELL), m.heading, false))
                        }
                        Order::Board { building } => Some((
                            super::burrow::board_reach(state, h, building),
                            m.heading,
                            false,
                        )),
                        // A walk to a point that gave up with the mark of reach
                        // arrives once turned to the point (SPEC-0025).
                        Order::Point if follow::touching(state, h) => {
                            Some((ARRIVAL, m.heading, true))
                        }
                        // A move to its captain object arrives at its cluster's
                        // place within its reach (`training`; c-SEA-4: archer 42659
                        // in reach of (8400, -6192) at 116.903961, 12.488 cells).
                        Order::Point if state.captain_walkers.contains_key(&h) => {
                            Some((state.captain_walkers[&h], m.heading, false))
                        }
                        // A player's unit walking back to where it acquired
                        // arrives within 50 (1.5625 cells; c-SBL-1: footman 2 at
                        // 12.449922, 48.55 from the point).
                        Order::Point
                            if m.going_back()
                                && state
                                    .unit(Some(h))
                                    .is_some_and(|u| u.owner != super::creeps::CREEPS) =>
                        {
                            Some((BACK_REACH, m.heading, false))
                        }
                        _ => None,
                    };
                    let place = (cluster > 1)
                        .then(|| state.member_now.get(&h).copied())
                        .flatten();
                    // An entangled mine too: a wisp turns to it before it goes in
                    // (c-SEA-1: wisp 11776, blocked at 1.11, in at 1.23).
                    let mine = building.is_some_and(|b| {
                        super::harvest::is_mine(state, b)
                            || (super::harvest::pays_for(state, h, b)
                                && super::harvest::is_wisp(state, h))
                    });
                    let flee = state
                        .unit(Some(h))
                        .is_some_and(|u| u.attack_removed && u.attack_move.is_some());
                    let wisp_walk = tree.is_some() && super::harvest::is_wisp(state, h);
                    let cast_walk = matches!(m.order, Order::Cast { .. });
                    let walker = |order| follow::Walker {
                        flee,
                        handle: h,
                        here,
                        order,
                        class,
                        squared_speed,
                        cluster,
                        chase,
                        building,
                        mine,
                        heading: m.heading,
                        tree,
                        wisp: wisp_walk,
                        cast: cast_walk,
                        arrive,
                        place,
                    };
                    // Round the obstacles of the pathing map (SPEC-0020), or
                    // straight without one.
                    // A held member does not follow its path; it turns
                    // towards its place (SPEC-0025).
                    // A computer player's new hero stands and turns to its
                    // captain until the re-order (`State::ai_heroes_held`).
                    // PROVISIONAL: why it does not search is not read.
                    // One sent to its captain already within its reach of the
                    // captain's point makes no search: it stands and turns to
                    // it (c-SEA-4: the Crypt Lord joining the Undead attack
                    // group at 159.432495).
                    // PROVISIONAL: when it counts as arrived is not read.
                    // So does one standing with a path of before, on its way to an
                    // attack captain's agent (c-SEA-4: ghoul 42460 from
                    // 201.500015, its goal moved to 29.3 away).
                    let standing_on_attack = m.velocity == [0, 0]
                        && super::table::captain_key(state, h)
                            .is_some_and(|k| k >= super::table::ATTACK_CAPTAIN);
                    let captain_near = (!state.paths.contains_key(&h) || standing_on_attack)
                        && state
                            .captain_walkers
                            .get(&h)
                            .is_some_and(|&r| distance <= real_of(mul(r, r)));
                    if captain_near {
                        follow::wait_dropped(state, h);
                    }
                    // Turned to within 0.2 its reach test passes and it turns
                    // no further (c-SEA-4: ghoul 43329 at heading 0.8567 from
                    // 162.531052, 0.071 off the agent).
                    let turned_near = captain_near && {
                        let to = angle(sub(goal[0], here[0]), sub(goal[1], here[1]));
                        real_of(super::facing::angle_difference(to, m.heading)).abs() <= 0.2
                    };
                    // A move that starts within its reach makes no search: it turns
                    // to its point and arrives at the update that finds it within
                    // 0.2 of it (SPEC-0019, "A start within the reach"; c-SEA-4: sea
                    // turtle 41166 from 251.835342 to 251.960083).
                    // So does a member that stands in reach of its place at its cluster's
                    // last waypoint (c-SEA-4: Priestess 42414 at 260.025940, in the
                    // first update of her group's order).
                    let short = m.order == Order::Point
                        && m.velocity == [0, 0]
                        && distance <= real_of(mul(ARRIVAL, ARRIVAL))
                        && !state.paths.contains_key(&h)
                        && state
                            .clusters
                            .iter()
                            .find(|c| c.members.contains(&h))
                            .is_none_or(|c| {
                                c.members.len() == 1 || c.current + 1 == c.waypoints.len()
                            });
                    let turned_short = short && {
                        let to = angle(sub(goal[0], here[0]), sub(goal[1], here[1]));
                        distance == 0.0
                            || real_of(super::facing::angle_difference(to, m.heading)).abs()
                                <= ATTACK_ANGLE
                    };
                    let mut steer = if turned_near {
                        follow::Steer::Hold
                    } else if turned_short {
                        follow::Steer::Arrived
                    } else if short {
                        follow::Steer::Stand(goal)
                    } else if held || state.ai_heroes_held.contains(&h) || captain_near {
                        follow::Steer::Stand(goal)
                    } else if state.grid.is_some() {
                        follow::steer(state, &walker(goal), tick)
                    } else if distance <= real_of(mul(ARRIVAL, ARRIVAL)) {
                        follow::Steer::Arrived
                    } else {
                        follow::Steer::Walk(goal)
                    };
                    if steer == follow::Steer::Arrived {
                        if let Order::Patrol { home } = m.order {
                            // Back the other way, turning on the spot.
                            m.order = Order::Patrol { home: m.target };
                            m.target = home;
                            m.walking = false;
                            m.velocity = [0, 0];
                            state.drop_path(h);
                            let goal = relative(home, min);
                            steer = if state.grid.is_some() {
                                follow::steer(state, &walker(goal), tick)
                            } else {
                                follow::Steer::Walk(goal)
                            };
                        } else if place_on_way {
                            m.walking = false;
                            m.velocity = [0, 0];
                        } else {
                            // Arrived by the test of its place, or given up with the mark
                            // (`table::ai_captain_arrived`; c-SEA-4: Priestess 42414 at
                            // 260.025940, standing in reach of her place, one record).
                            if !follow::touching(state, h) {
                                state.walking_arrivals.insert(h);
                            } else {
                                state.walking_arrivals.remove(&h);
                            }
                            m.arrived = true;
                            m.gave_up = follow::touching(state, h);
                            m.walking = false;
                            m.velocity = [0, 0];
                            // A worker at its gold mine keeps its walk to its going
                            // in (`harvest::start_waiting`; c-RXI-1: walks freed at 877).
                            // So does one moving on its attack captain, standing
                            // within its reach (c-SEA-4: ghoul 42830's 75700,
                            // 75701 from 162.680699 to its new order's search of
                            // 163.010056).
                            let on_captain = state.captain_walkers.contains_key(&h)
                                && super::table::captain_key(state, h)
                                    .is_some_and(|k| k >= super::table::ATTACK_CAPTAIN);
                            // It keeps its path too, walking on along it when the
                            // captain's agent has left (c-SEA-4: beetle 39552 at
                            // 201.739517, its search held to 201.769455).
                            if on_captain {
                            } else if matches!(m.order, Order::Gather { target } | Order::Work { target } | Order::Return { building: target } | Order::Resume { building: target } | Order::Board { building: target } if super::harvest::is_mine(state, target) || state.unit(Some(target)).is_some_and(|b| b.footprint.is_some()))
                            {
                                state.paths.remove(&h);
                            } else {
                                state.drop_path(h);
                            }
                        }
                    }
                    match steer {
                        follow::Steer::Walk(to) => {
                            let window = if ai_standing {
                                add(window, turn_rate)
                            } else {
                                window
                            };
                            // Held by an Ensnare it only turns: its heading is not
                            // that of a velocity (c-SEA-4: ghoul 43329 turning by 0.5
                            // at 186.261703).
                            motion(
                                &mut m,
                                to,
                                !ensnared && (!ai_restart || restart_walks),
                                speed,
                                limit,
                                turn_rate,
                                window,
                            );
                        }
                        // No motion, but the heading turns (SPEC-0020).
                        follow::Steer::Stand(to) => {
                            motion(&mut m, to, false, speed, limit, turn_rate, window);
                        }
                        follow::Steer::Hold | follow::Steer::Keep => {
                            m.velocity = [0, 0];
                            m.walking = false;
                        }
                        // At the end of its walk to a building a worker stands
                        // and turns towards it (SPEC-0029).
                        follow::Steer::Arrived if building.is_some() => {
                            motion(&mut m, goal, false, speed, limit, turn_rate, window);
                        }
                        follow::Steer::Arrived => {}
                    }
                    // A captain's re-order's arrival pair is its own agent's
                    // move: the agent searches at the first of these updates
                    // that finds its player's window budget open, turns, and
                    // the pair goes at the update after the turn
                    // (`table::ai_captain_reorders`).
                    let waits = state.member_pairs.contains_key(&h)
                        && follow::captain_search_waits(state, h);
                    if let Some((pair, searched, left)) = state.member_pairs.get_mut(&h) {
                        let done = if *searched {
                            *left -= 1;
                            *left == 0
                        } else {
                            *searched = !waits;
                            false
                        };
                        if done {
                            let pair = std::mem::take(pair);
                            state.member_pairs.remove(&h);
                            let now = state.table.now;
                            for e in pair {
                                state.table.free(now, e, "AI captain: arrival");
                            }
                        }
                    }
                    // One that arrives with it leaves it to the last of the others on
                    // their way, which updates last (c-SEA-4: the Night Elf agent's
                    // 106566, 106565 of 260.0 at 260.055786, after archer 42897's
                    // arrival; the Priestess, last in the group, there at the first
                    // update).
                    if m.arrived
                        && let Some((pair, searched, left)) = state.member_pairs.remove(&h)
                    {
                        let other = super::table::captain_key(state, h)
                            .and_then(|k| state.table.captain_members.get(&k))
                            .into_iter()
                            .flatten()
                            .copied()
                            .filter(|&o| {
                                o != h
                                    && state
                                        .unit(Some(o))
                                        .and_then(|u| u.movement)
                                        .is_some_and(|m| !m.arrived)
                            })
                            .last();
                        if let Some(o) = other {
                            // One already past its update here checks at the next.
                            let searched = searched && state.updated.contains(&o);
                            state.member_pairs.insert(o, (pair, searched, left));
                        } else {
                            let at = state.ticks + 6;
                            state
                                .table
                                .late_frees
                                .extend(pair.into_iter().map(|e| (at, e)));
                        }
                    }
                    // (Not at the first pass: the walk of its search goes on.)
                    if ai_restart && !restart_walks {
                        follow::reassign_local(state, h);
                    }
                }
            }
        }
        // After a new order the first tick of motion is lost (SPEC-0019):
        // the clock of the commit is one tick ahead.
        if m.skip && m.walking {
            m.skip = false;
            m.since = add(state.move_clock, crate::timers::TICK);
        }
        // A peon in reach of its burrow goes in when it faces it, else it stands
        // and turns first (c-SEA-4: 42019, 0.275 off, stands at 243.682297 and is
        // in at 243.707245; 41863, 0.02 off, is in at once at 244.640305).
        if let Order::Board { building } = m.order
            && (m.arrived || state.board_stands.contains(&h))
        {
            let at = position_of(state, building).map(|p| relative(p, min));
            // By the heading it came with.
            let came = state.unit(Some(h)).and_then(|u| u.movement).unwrap_or(m);
            let (heading, d) = at.map_or((m.heading, 0), |p| heading_and_turn(&came, p));
            if real_of(d).abs() < ATTACK_ANGLE {
                state.board_stands.remove(&h);
                // It keeps that heading inside and comes out with it (c-SEA-4: 42416,
                // 5.050563 at 246.436569 and at 256.538910).
                state.boarded.push((h, building, normal(heading)));
            } else {
                state.board_stands.insert(h);
                m.arrived = true;
                m.walking = false;
                m.velocity = [0, 0];
                if real_of(d).abs() <= real_of(turn_rate) {
                    face_target(state, &mut m, building, min);
                } else {
                    let turn = if real_of(d) > 0.0 {
                        turn_rate
                    } else {
                        turn_rate ^ SIGN
                    };
                    m.heading = wrapped(add(heading, turn));
                }
            }
        }
        // A worker whose walk to its mine, tree or drop-off ended without
        // touching it takes it as reached (PROVISIONAL: SPEC-0029 measured
        // only walks that touch).
        if m.arrived
            && let Order::Gather { target } | Order::Return { building: target } = m.order
        {
            let delivering = matches!(m.order, Order::Return { .. });
            state.harvest_reached.push((h, target, delivering));
            m.order = Order::Work { target };
            m.arrived = false;
            // A worker whose work at a tree starts now is placed again off
            // ground another unit holds, its heading kept
            // (`harvest::placed_at_work`).
            if super::harvest::placed_at_work(state, h)
                && let Some(n) = state.unit(Some(h)).and_then(|u| u.movement)
            {
                m.origin = n.origin;
                m.velocity = [0, 0];
            }
        }
        // So too a worker sent back to its building under construction.
        // Its help starts as in reach (above): facing the building, or after
        // turning to it (`help`).
        if m.arrived
            && let Order::Resume { building } = m.order
            && to_work_on(state, h, building)
        {
            m.arrived = false;
            m.walking = false;
            m.velocity = [0, 0];
            let at = position_of(state, building).map(|p| relative(p, min));
            let (heading, d) = at.map_or((m.heading, 0), |p| heading_and_turn(&m, p));
            if finished(state, building) {
                // Stopped short of the building it repairs it turns to it, and its
                // work starts at its next update (SPEC-0056; c-SEA-4: peon 42416
                // blocked at 260.687531, at work at 260.717377).
                m.help = Some(building);
                m.heading = wrapped(if real_of(d).abs() <= real_of(turn_rate) {
                    add(heading, d)
                } else if real_of(d) > 0.0 {
                    add(heading, turn_rate)
                } else {
                    add(heading, turn_rate ^ SIGN)
                });
            } else if real_of(d).abs() < ATTACK_ANGLE {
                m.order = Order::Repair { building };
                super::table::chase_walk_ended(state, h);
                state.helpers_started.push((h, building));
                face_target(state, &mut m, building, min);
            } else {
                m.help = Some(building);
                m.heading = wrapped(if real_of(d) > 0.0 {
                    add(heading, turn_rate)
                } else {
                    add(heading, turn_rate ^ SIGN)
                });
            }
        }
        // Held by an Ensnare it takes no step (c-SEA-4: ghoul 42460 given a
        // walk at 183.108261, walking from 183.507431 after the Ensnare's end
        // of 183.497452).
        if ensnared {
            m.velocity = [0, 0];
            m.walking = false;
        }
        // How far its heading is off the goal (for the quiet end below).
        let goal_off = real_of(heading_and_turn(&m, relative(m.target, min)).1).abs();
        // The facing follows the heading (SPEC-0018).
        let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
            continue;
        };
        // A unit in its reaction delay stands, its facing too (SPEC-0019).
        let heading = normal(m.heading);
        if !waiting {
            let (facing, step) = super::facing::follow(u.facing, heading, m.facing_step, orient);
            u.facing = facing;
            m.facing_step = step;
        }
        let facing_done = u.facing == heading;
        // A group member's move ends at its arrival too, turning on (c-RTW-3:
        // footman 933 at 27.809410, 0.67 rad off its heading).
        // A worker's move away when hit too (c-SEA-4: ghoul 43329 at
        // 182.629257, its facing 0.4 rad behind its heading).
        let plain_move = m.order == Order::Point
            && u.attack_move.is_none()
            && (u.entries.flee_order
                || !u.entries.game_order && u.harvest.is_none() && u.casting.is_none());
        // A goal taken in reach after a swing ends at the first update that
        // starts with the stored heading on the goal direction, and its walk
        // is given up (SPEC-0024; c-SAK-1: kobold 8 at 1087, gnoll 11 at
        // 1093, kobold 9 at 1123, gnoll 12 at 1129).
        // A goal taken early at the backswing's end, the unit facing its
        // target from the swing, ends at once (c-SAK-1: 3973).
        // Not at an update before the backswing's end that made the walk,
        // in the same tick on the queue (c-RXR-1: headhunter 1048702, update
        // 35.009117, end 35.009159; the walk goes two updates on).
        let later =
            u.entries.early_walk && real_of(u.entries.early_walk_q) > real_of(state.update_time);
        // Not one that had to turn more than 0.2 to face it: its test passes
        // at the update after the turn (c-SEA-4: troll 40642, 0.3216 at
        // 187.459213, reached at 187.489151).
        let small_turn =
            real_of(super::facing::angle_difference(m.heading, start_heading)).abs() <= 0.2;
        if u.entries.quiet_walk
            && !later
            && goal_off <= 0.2
            && (m.heading == start_heading || (u.entries.early_walk && small_turn))
        {
            u.entries.quiet_walk = false;
            u.entries.early_walk = false;
            super::table::walk_dropped(state, h);
        }
        // A worker taken off its work by its AI counts as one without a
        // harvest at its captain (c-SEA-4: ghoul 42460 at its group point at
        // 161.153915, 75308 taken, then 74999 .. 74995, 74993, 75308, 75008).
        let off_work = super::harvest::target_of(state, h).is_none();
        // A member of an assault group at its captain keeps its order and walk
        // to the group's re-order (c-SEA-4: the Keeper of the Grove in reach
        // at 141.6, its walk freed by the re-order of 142.0 at 142.013718).
        let assault_member =
            super::table::captain_key(state, h).is_some_and(|k| k >= super::table::ATTACK_CAPTAIN);
        let on_captain_walk = state.captain_walkers.contains_key(&h);
        // One of a defense captain too, while that one walks (c-SEA-4: footman
        // 38346 in reach from 260.836761, turning to its goals of 261.229736 and
        // 261.737122).
        // PROVISIONAL: with its captain standing the move ends.
        let assault_member = assault_member
            || super::table::captain_key(state, h)
                .and_then(|k| state.captain_agents.get(&k))
                .is_some_and(|a| a.on_its_way());
        let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
            continue;
        };
        if m.arrived && (facing_done || plain_move) && begin_attack.is_none() {
            // One moving on its attack captain stays on its move within the
            // agent's reach, testing it again at each update, and searches
            // again once the agent has walked out of it (c-SEA-4: ghoul 42830
            // standing from 162.680699, its search of 162.950201).
            if assault_member && on_captain_walk && m.order == Order::Point {
                let mut kept = m;
                kept.arrived = false;
                kept.gave_up = false;
                // Its next search keeps that walk (c-SEA-4: ghoul 42830's of
                // 162.950180, no record taken).
                u.entries.walk_ready = true;
                u.movement = Some(kept);
                follow::mark_spent(state, h);
                still.push(h);
                continue;
            }
            // A plain move that ended before its facing: the unit still
            // turns to its heading at its updates (c-RTW-3: footman (825,
            // 828), facing 5.754847 at 2227, 5.754558 at 2233).
            let turning = !facing_done;
            u.movement = turning.then_some(m);
            if turning {
                still.push(h);
            }
            // An attack-move that arrived at its place ends there; a group
            // member stays at its place in the formation (playtest item 9:
            // the group bunched on the point when its members walked on).
            if m.order == Order::Point {
                // The order ends with its walk (SPEC-0024; c-SAK-1: the
                // Blademaster at his point in 1573).
                // A move of its own, as a creep's return home, too (2616).
                let attack_move = u.attack_move.take().is_some();
                let ai_move = u.entries.ai_move == Some(m.given);
                let strays = attack_move && super::table::captain_member_strays(state, h);
                let defender = super::table::defender_strays(state, h);
                // The AI's own move (851988) holds nothing at its end (SPEC-0019, "A
                // move order holds a ranged attack for 0.5 s").
                if m.order_id == ORDER_MOVE && !ai_move {
                    let q = state.update_time;
                    move_hold(state, h, q);
                }
                let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
                    continue;
                };
                if u.entries.flee_order {
                    // Its walk goes before the orders its end gives (c-SEA-4:
                    // footman 41519's re-given attack walk of 187.519089 kept
                    // to 187.758591).
                    super::table::walk_dropped(state, h);
                    super::table::flee_arrived(state, h, m.gave_up);
                } else if !attack_move && u.entries.game_order {
                    // A creep's walk home, its end after the walks freed at
                    // the updates (c-SAK-1: 9786).
                    state.table.homes.push(h);
                    super::table::walk_dropped(state, h);
                } else if strays {
                    // A member far from its attack captain is sent to it here too
                    // (c-SEA-4: beetle 43808 at 250.428268, 103094 .. 103110).
                    super::table::captain_stray_ordered(state, h);
                } else if attack_move {
                    super::table::attack_move_arrived(state, h, None);
                    super::table::walk_dropped(state, h);
                } else if state.table.recycled_guard_unit == Some(h) && u.harvest.is_none() {
                    super::table::recycled_guard_ended(state, h);
                } else if defender && u.entries.home_move == Some(m.given) {
                    // One of a defense captain too (c-SEA-4: footman 38346 at the
                    // home point at 259.155426, 106355 .. 106371).
                    // The home order's own record goes after the new order's first.
                    let own = u.entries.home_record.take();
                    if own.is_some() && u.entries.order.first() == own.as_ref() {
                        let own = u.entries.order.remove(0);
                        u.entries.captain_cleanup.insert(0, own);
                    }
                    super::table::captain_stray_ordered(state, h);
                } else if !u.entries.captain_cleanup.is_empty()
                    && (u.harvest.is_none() || off_work)
                    && !(assault_member && on_captain_walk)
                {
                    // At its AI's captain after the re-order.
                    super::table::ai_captain_arrived(state, h);
                } else if assault_member && u.entries.home_move == Some(m.given) {
                    // At its captain's home its order ends (c-SEA-4: the Crypt
                    // Lord at 199.219757, 83605 .. 83600, 83598).
                    super::table::order_let_go(state, h, m.gave_up);
                } else if assault_member {
                    // (Its order and walk wait for the group's re-order.)
                } else if !u.entries.order.is_empty() && u.harvest.is_none() {
                    // (A worker at its mine: its order and walk go on to its
                    // going in, `harvest::start_waiting`.)
                    // Its check comes 0.01 s after the move's end (c-SBG-1:
                    // ogre 3, move ended at 8.819954, checked at 8.829953).
                    if u.acquire_phase != super::NO_PHASE {
                        u.next_acquire = add(state.update_time, AFTER_DEATH);
                    }
                    // A creep's return timer running starts again at the
                    // move's end (SPEC-0030; c-SBG-1: ogre 3, 10.084434 ->
                    // 13.82 at its move's end, 8.819954).
                    if u.owner == super::creeps::CREEPS && u.creep.return_time.is_some() {
                        u.creep.return_time =
                            Some(add(state.update_time, state.combat.guard_return_time));
                    }
                    // A wander move that ends by giving up, with the mark
                    // of reach, makes the three-object order; an arrival at
                    // the point makes none (SPEC-0025, "Blocked units";
                    // c-SEA-1: sea turtle 9516 at 9.209, 15.598 and
                    // 21.687, hub #15).
                    let flight = super::table::creep_flight_arriving(state, h);
                    let replaced = m.gave_up && state.critters.contains_key(&h);
                    if replaced {
                        super::table::critter_wander_replaced(state, h);
                    } else if state.critters.contains_key(&h) {
                        super::table::critter_wander_ended(state, h);
                    } else {
                        // At a defense captain's home too (c-SEA-4: footman
                        // 43219's 108147 before 107647 at 265.094910).
                        if state.unit(Some(h)).is_some_and(|u| {
                            u.entries.home_record.is_some()
                                && u.entries.home_record == u.entries.order.first().copied()
                        }) {
                            super::table::order_let_go(state, h, m.gave_up);
                        } else if m.gave_up {
                            super::table::home_walk_given_up(state, h);
                        }
                        super::table::order_ended(state, h);
                    }
                    // The critter draws its wait to the next wander in this
                    // update, among the other draws of the update batch
                    // (SPEC-0025, "Blocked units"; c-SEA-1: critter 9468 at
                    // 19.527723).
                    if state.critters.contains_key(&h) {
                        super::widgets::critter_arrived(state, h);
                    }
                    super::table::creep_flight_arrived(state, flight);
                    super::table::buff_end_carried_out(state, h);
                    super::table::walk_dropped(state, h);
                }
            }
        } else {
            u.movement = Some(m);
            still.push(h);
        }
        state.updated.insert(h);
        if let Some(trace) = state.agent_trace.as_mut() {
            trace.push((tick, h, m.origin, m.velocity, m.heading, m.aim));
        }
        if let Some(target) = begin_attack {
            super::attack::begin(state, h, target, tick, m.order_id);
            super::table::captain_walk_given_up(state, h);
        }
        // A worker moved off a site goes back to its gathering in the update
        // that ends its move (`clear_site`; c-SEA-4: peon 42149 at
        // 81.923187, before a waiting mark of the tick).
        if state.site_resume.contains_key(&h)
            && state.unit(Some(h)).is_some_and(|u| {
                u.movement
                    .is_none_or(|m| m.arrived || m.order != Order::Point)
            })
            && let Some(t) = state.site_resume.remove(&h)
        {
            state.table.site_resuming = true;
            super::harvest::order_harvest(state, h, t);
            state.table.site_resuming = false;
        }
        super::harvest::tree_reached_at_update(state, h);
        super::harvest::assault_delivered_at_update(state, h);
    }
    if let Some(p) = visited {
        attack_move_visited(state, p);
    }
    if groups_at.is_some() {
        going.extend(groups_step(state, tick, &led).1);
    }
    if !state.picked_up.is_empty() {
        super::widgets::captain_items_picked(state);
    }
    for (peon, building, heading) in std::mem::take(&mut state.boarded) {
        super::burrow::entered(state, peon, building, heading);
    }
    super::harvest::standby_taken(state, None);
    missiles_step(state, None, &mut early, &mut stepped, &mut going);
    if !state.webs.hits.is_empty() {
        drop(guard);
        super::attack::walked_hits(vm, shared);
        guard = shared.borrow_mut();
        state = &mut guard;
    }
    super::table::cluster_walks_flushed(state, None);
    for (k, _) in arrivals {
        if k >= super::table::ATTACK_CAPTAIN {
            super::table::captain_agent_arrived(state, k);
        } else if !super::table::defense_agent_arrived(state, k) {
            super::base::agent_arrived(state, k);
        }
    }

    state.marked.clear();
    refresh_call_cells(state);
    still.extend(std::mem::take(&mut state.moving));
    state.moving = still;
    // The other captains' own agents update after the units (SPEC-0027).
    if state.update_now {
        follow::agent_walks_freed(state, &stepped, Some(&waiting));
        let keys: Vec<i32> = state
            .captain_agents
            .keys()
            .copied()
            .filter(|k| !stepped.contains(k))
            .collect();
        going.extend(agents_going(state, &keys));
        follow::agents_update(state, &keys);
        // One that comes home in this update (SPEC-0027, "The retreat state";
        // c-SEA-4: the Undead captain at 193.282104, none of 3 inside).
        for k in going {
            if follow::agent_at_goal(state, k) {
                // Its walk goes at the next update (c-SEA-4: 83545, 83544 at
                // 193.312042).
                if let Some(walk) = state.table.agent_walks.remove(&k) {
                    state.table.agent_walks_gone.push((k, walk));
                }
                super::table::captain_retreats_end(state, Some(k), None);
            }
        }
    }
    // The walks given up at the updates are freed before (c-SCA-1: the
    // archer's face walk at 40.525944, before the turtle's give-up, hub #14).
    if !given_up.is_empty() {
        super::table::walks_freed(state);
    }
    for h in given_up {
        // The check tests the creep's current order: one with a target or a
        // point gets the walk (c-SCA-1: the wake's attack at 10.649214, the
        // flight's move at 40.525944; the stand order at 11.549063, hub #14).
        let moving_order = match state.objects.get_mut(&h) {
            Some(Object::Unit(u)) => std::mem::take(&mut u.entries.targeted_order),
            _ => false,
        };
        // The queue's timers up to its 0.0001 s frees free first (c-SCA-1:
        // a missile's 5.0 s objects at 17.038240, before the give-up's).
        state.table.queue_through(add(state.update_time, NO_TIME));
        super::table::guard_given_up(state, h, moving_order);
        // Its old order, the wake's attack-move, ends.
        set_attack_move(state, h, None);
        let at = add(state.update_time, AFTER_DEATH);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.entries.given_up_on =
                u.attack
                    .as_ref()
                    .map(|a| a.target)
                    .or(match u.movement.map(|m| m.order) {
                        Some(Order::Attack { target }) => Some(target),
                        _ => None,
                    });
            u.attack = None;
            u.movement = None;
            // Its acquisition's 0.01 s step starts here.
            u.next_acquire = at;
            u.entries.skip_check = true;
            // It is no longer engaged: its next acquisition is one from
            // idle, with its reaction delay (c-SCA-1: 11.159128, hub #14).
            u.entries.engaged = false;
            u.entries.walk_at_acquire = false;
            // Its queue goes with its order: no walk home follows (c-SCA-1:
            // the turtle stopped on its way home, given up at 40.525944,
            // takes its next target at a check, hub #14).
            u.creep.queued_home = false;
        }
        state.moving.retain(|&o| o != h);
    }
    // Helpers whose help starts: their walks end, and their objects (hub #13).
    for (h, building) in help_starts {
        super::table::chase_walk_ended(state, h);
        let others = workers_of(state, building).into_iter().any(|w| w != h);
        if others {
            super::table::helper_started(state, h, building);
        }
    }
    // A creep's move to its dead target's point ended: its checks start
    // again, and its walk home comes next.
    // PROVISIONAL: the walk home as a walk to its guard point, order id 0.
    for h in faced_ends {
        let at = add(state.update_time, AFTER_DEATH);
        let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
            continue;
        };
        u.checks_off = false;
        u.creep.queued_home = false;
        u.next_acquire = at;
        let home = u.home;
        if order(state, h, Order::Point, 0, home) {
            super::table::queue_taken_up(state, h);
        }
    }
    // The queue after a fade's move: an attack-move it had goes on, else
    // the attack is taken again.
    // PROVISIONAL: the attack without an attack-move was not seen.
    for (h, target, order_id) in attacks_after {
        let point = state
            .unit(Some(h))
            .and_then(|u| u.attack_move)
            .map(|a| a.point);
        if let Some(point) = point {
            if order(state, h, Order::Point, ORDER_ATTACK, point) {
                super::table::queue_taken_up(state, h);
            }
        } else if let Some(at) = position_of(state, target) {
            order(state, h, Order::Attack { target }, order_id, at);
        }
    }
}

/// The range test of SPEC-0019 between the points `a` and `b`, with
/// `reach` the range and both collision sizes in cells: the squared
/// distance in cells below `R * R` or within 0.001 of it, with `R` at
/// least 0.49.
pub(super) fn in_range(a: [u32; 2], b: [u32; 2], reach: u32) -> bool {
    let r = if real_of(reach) < real_of(ARRIVAL) {
        ARRIVAL
    } else {
        reach
    };
    let (dx, dy) = (mul(sub(b[0], a[0]), CELL), mul(sub(b[1], a[1]), CELL));
    let d2 = add(mul(dx, dx), mul(dy, dy));
    let r2 = mul(r, r);
    real_of(d2) < real_of(r2) || real_of(sub(d2, r2)).abs() < real_of(RANGE_SLACK)
}

/// The arrival test's reach of SPEC-0019, "Arrival at the member's place":
/// the squared distance in cells at most `R * R`, with `R` at least 0.49,
/// with no slack (c-SEA-4: peon 43261 4.125079 from its tree at
/// 182.509506, reach 4.125, not arrived).
pub(super) fn within_reach(a: [u32; 2], b: [u32; 2], reach: u32) -> bool {
    let r = if real_of(reach) < real_of(ARRIVAL) {
        ARRIVAL
    } else {
        reach
    };
    let (dx, dy) = (mul(sub(b[0], a[0]), CELL), mul(sub(b[1], a[1]), CELL));
    let d2 = add(mul(dx, dx), mul(dy, dy));
    real_of(d2) <= real_of(mul(r, r))
}

/// The cell of the 64 x 64 grid of the high-level search (SPEC-0020)
/// that holds point `p`, relative to the world corner.
pub(super) fn grid64(p: [u32; 2]) -> [i32; 2] {
    p.map(|v| (real_of(v) / 64.0).floor() as i32)
}

/// The updates until a chase renews its goal after taking the goal `b`
/// from `a` (SPEC-0019): `round(0.33 d)` with `d` in cells, clamped to
/// 16..132. The square root is the correctly rounded one of IEEE 754.
/// `smart` or `move` (`order_id`) of unit `h` on unit `target`: it
/// follows it (SPEC-0019, "Following an allied unit"). A target that is
/// not a unit is walked to.
///
/// PROVISIONAL: measured with units of the same player; allies and
/// buildings are followed the same way.
fn follow_order(state: &mut State, h: u32, target: u32, order_id: i32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(at) = position_of(state, target).filter(|_| target != h) else {
        return false;
    };
    let (Some(u), Some(Object::Unit(_))) = (state.unit(Some(h)), state.objects.get(&target)) else {
        return order(state, h, Order::Point, order_id, at);
    };
    let from = relative([u.x, u.y], min);
    let gap = sub(
        sub(distance(from, relative(at, min)), collision_of(state, h)),
        collision_of(state, target),
    );
    let follow = Order::Follow {
        leader: target,
        from,
        start_gap: gap,
        standing: false,
    };
    order(state, h, follow, order_id, at)
}

/// The follow range of `move` or `smart` on an allied unit (SPEC-0019).
const FOLLOW_RANGE: u32 = 0x4396_0000;
/// The countdown a follower gets when it stops in the follow range
/// (`chase` updates until its next renewal; SPEC-0019).
const FOLLOWER_FIRST_RENEWAL: u32 = 18;
/// Updates from a follower's renewal to the next one, less one.
const FOLLOWER_RENEWAL: u32 = 16;
/// The reach of a harvest order on a gold mine in cells: 66 / 32
/// (`c-RXD-1`, SPEC-0019).
const MINE_REACH: u32 = 0x4004_0000;

/// The collision size of unit `h`, 0 for none.
fn collision_of(state: &State, h: u32) -> u32 {
    state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(0, |t| t.collision)
}

/// The distance between two points.
fn distance(a: [u32; 2], b: [u32; 2]) -> u32 {
    let (dx, dy) = (sub(b[0], a[0]), sub(b[1], a[1]));
    sqrt(add(mul(dx, dx), mul(dy, dy)))
}

/// The steps of the missiles whose turn comes before a movement of count `given`, each
/// after the captains' agents on walks newer than it (SPEC-0016, "A missile that walks";
/// c-SEA-4: the Orc agent ordered at 301.394912 steps at 302.054910 before the missile
/// launched at 301.194912, whose hit orders it again).
/// The place of the first of them.
fn missiles_step(
    state: &mut State,
    given: Option<u64>,
    early: &mut Vec<(u64, i32)>,
    stepped: &mut Vec<i32>,
    going: &mut Vec<i32>,
) -> Option<u64> {
    let mut first = None;
    while let Some(turn) = super::walking::next(state, given) {
        first = first.or(Some(turn));
        let mut newer: Vec<(u64, i32)> = state
            .captain_agents
            .iter()
            .filter(|(key, agent)| agent.given > turn && !stepped.contains(key))
            .map(|(&key, agent)| (agent.given, key))
            .collect();
        newer.sort_by_key(|&(g, key)| (std::cmp::Reverse(g), key));
        let keys: Vec<i32> = newer.into_iter().map(|(_, key)| key).collect();
        early.retain(|(_, key)| !keys.contains(key));
        going.extend(agents_going(state, &keys));
        follow::agents_step(state, &keys);
        stepped.extend(keys);
        super::walking::step(state, Some(turn));
    }
    first
}

/// Those of captains `keys` on their way home whose agents are not there yet,
/// also when the retreat has ended on the way (c-SEA-4: the Human captain's of
/// 222.000000, there at 223.159973, its walk 93700, 93699 freed at 223.189911).
/// A defense captain's agent is put at its home and arrives by the turn there
/// (`base::agent_arrived`; c-SEA-4: the Human one at 255.437851).
fn agents_going(state: &State, keys: &[i32]) -> Vec<i32> {
    keys.iter()
        .copied()
        .filter(|&k| k >= super::table::ATTACK_CAPTAIN)
        .filter(|k| state.captains_retreating.contains(k) || follow::agent_homeward(state, *k))
        .filter(|&k| !follow::agent_at_goal(state, k))
        .collect()
}

fn countdown(a: [u32; 2], b: [u32; 2]) -> u32 {
    let (dx, dy) = (mul(sub(b[0], a[0]), CELL), mul(sub(b[1], a[1]), CELL));
    let d = real_of(add(mul(dx, dx), mul(dy, dy))).sqrt();
    let x = real_of(mul(ow3_math::s2r("0.33"), d.to_bits()));
    ((x + 0.5).floor() as u32).clamp(16, 132)
}

/// Whether unit `h` reaches `target` from where both stand now.
/// [`reaches`] with the target where its path agent last committed, as a
/// check sees it (SPEC-0019).
fn reaches_at_commit(state: &State, h: u32, target: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let collision = |u: &super::Unit| state.data.units.get(&u.type_id).map_or(0, |t| t.collision);
    let (Some(u), Some(t)) = (state.unit(Some(h)), state.unit(Some(target))) else {
        return false;
    };
    let at = t.movement.map_or([t.x, t.y], |m| absolute(m.origin, min));
    let range = super::attack::range_for(state, h, Some(target));
    let reach = add(
        add(mul(range, CELL), mul(collision(u), CELL)),
        mul(collision(t), CELL),
    );
    in_range(relative([u.x, u.y], min), relative(at, min), reach)
}

pub(super) fn reaches(state: &State, h: u32, target: u32) -> bool {
    reaches_with(state, h, target, 0)
}

/// The attack start that follows a movement's end tests the range plus 100
/// (SPEC-0019, "Range test"; c-SBI-1: the ogre 198.5 from grunt 4 at
/// 1.499999, range 100 tested as 200).
const AFTER_MOVEMENT: u32 = 0x42C8_0000;

/// [`reaches`] with both units where they are at movement clock `clock`:
/// a moving one at its last update moved on by its velocity (SPEC-0019,
/// "Range test"; c-SBJ-1: the fleeing Dreadlord at kobold 5's cooldown
/// end, 14.039919).
pub(super) fn reaches_at(state: &State, h: u32, target: u32, clock: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let at = |o: u32| {
        state.unit(Some(o)).map(|u| match u.movement {
            Some(m) => m.position(clock),
            None => relative([u.x, u.y], min),
        })
    };
    let collision = |o: u32| {
        state
            .unit(Some(o))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(0, |t| t.collision)
    };
    let (Some(a), Some(b)) = (at(h), at(target)) else {
        return false;
    };
    let range = super::attack::range_for(state, h, Some(target));
    let reach = add(
        add(mul(range, CELL), mul(collision(h), CELL)),
        mul(collision(target), CELL),
    );
    in_range(a, b, reach) || follow::contact(state, h, target)
}

/// [`reaches`] with `extra` added to the weapon's range. A target out
/// of it that the unit touches is in reach (SPEC-0019, "Touching counts as
/// in range"; c-SEA-4: beetle 39552 at 285.504639, 140.56 from the
/// Blademaster, limit 138).
pub(super) fn reaches_with(state: &State, h: u32, target: u32, extra: u32) -> bool {
    within(state, h, target, extra) || follow::contact(state, h, target)
}

/// The distance alone, as a unit held in its place takes a target (SPEC-0019; hub
/// vector of the Orc spells, turn 19: a target touched out of range is not taken).
pub(super) fn within_range(state: &State, h: u32, target: u32) -> bool {
    within(state, h, target, 0)
}

fn within(state: &State, h: u32, target: u32, extra: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let collision = |u: &super::Unit| state.data.units.get(&u.type_id).map(|t| (t, t.collision));
    let (Some(u), Some(at)) = (state.unit(Some(h)), position_of(state, target)) else {
        return false;
    };
    let Some((_, own)) = collision(u) else {
        return false;
    };
    let other = state
        .unit(Some(target))
        .and_then(collision)
        .map_or(0, |c| c.1);
    let range = super::attack::range_for(state, h, Some(target));
    let range = add(range, extra);
    let reach = add(add(mul(range, CELL), mul(own, CELL)), mul(other, CELL));
    in_range(relative([u.x, u.y], min), relative(at, min), reach)
}

/// The reaction delays that end in this tick, before its updates
/// (SPEC-0019, "Reaction delay"; SPEC-0021, "Searches of many units in the
/// same tick"): each such unit takes a new goal and comes first among the
/// units handled; delays ending in the same tick end in the order they
/// began. An attack taken at an acquisition or a call for help ends its
/// delay in the tick whose queue interval holds its end, and its goal is
/// where the target stands in that tick; its path to it is searched at
/// its next update. Called before the updates of the tick (`first`) with
/// their time `U` as `until` (the ends up to it, all of the tick without
/// updates), and after them with `None` (the
/// ends up to the clock of the next tick, SPEC-0018).
///
/// The ends are timers of the queue as the acquisition checks are: those
/// up to the end of the tick that come after its first check end after
/// the checks (`after_checks`; c-RZH-1: footman 4's check took creep 10
/// in 5261 before footman 5's delay ended, so 5 updated first in 5263).
pub(super) fn reaction_ends(state: &mut State, until: Option<u32>, first: bool) {
    let check = if until.is_none() {
        first_check(state)
    } else {
        None
    };
    ends_before(state, until, first, check);
}

/// The reaction delays of this tick that end after its first acquisition
/// check (`reaction_ends`).
pub(super) fn after_checks(state: &mut State, bound: Option<u32>) {
    ends_before(state, bound, false, None);
}

/// The reaction delays after the updates that end up to `bound` (all of
/// them without one), after the tick's first check as `reaction_ends`.
pub(super) fn reaction_ends_before(state: &mut State, bound: Option<u32>) {
    let check = first_check(state);
    ends_before(state, bound, false, check);
}

fn ends_before(state: &mut State, until: Option<u32>, first: bool, check: Option<u32>) {
    let (tick, clock) = (state.ticks, state.move_clock);
    let limit = until.unwrap_or_else(|| add(clock, crate::timers::TICK));
    // The ends of the timed delays in the order of their expiries (c-RXR-1:
    // trolls 18 and 19 in 5584), then by the orders.
    let mut ending: Vec<(f32, u64, u32)> = state
        .moving
        .iter()
        .filter_map(|&h| match state.objects.get(&h) {
            Some(Object::Unit(u)) => {
                let m = u.movement?;
                let ends = match (m.reaction_end, m.reaction) {
                    (Some(end), _) => {
                        real_of(end) <= real_of(limit)
                            && check.is_none_or(|c| real_of(end) < real_of(c))
                    }
                    (None, Some((from, delay, earliest))) if first => {
                        let waited = mul(i2r(tick as i32 - from as i32), crate::timers::TICK);
                        tick >= earliest && real_of(waited) >= real_of(delay)
                    }
                    _ => false,
                };
                let at = m.reaction_end.map_or(f32::NEG_INFINITY, real_of);
                ends.then_some((at, m.given, h))
            }
            _ => None,
        })
        .collect();
    ending.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (at, _, h) in ending {
        if at.is_finite() {
            super::builders_released(state, Some(at.to_bits()));
        }
        // After the updates, the cooldowns that expire before this end come
        // first (c-RZJ-1: footman 7's at 36.149391 before footman 4's
        // reaction end at 36.152317 in 7232).
        if !first && at.is_finite() {
            cooldown_expiries(state, Some(at.to_bits()));
        }
        // So do the goals of backswings ending before it (c-SAK-1: gnoll
        // 17's at 16.019894 before footman 6's reaction end in 3205).
        if at.is_finite() {
            super::attack::after_swing_walks(state, Some(at.to_bits()));
        }
        let given = next_given(state, h);
        super::table::reaction_ended(state, h);
        let (timed, target) = match state.objects.get_mut(&h) {
            Some(Object::Unit(u)) => match u.movement.as_mut() {
                Some(m) => {
                    let timed = m.reaction_end.take().is_some();
                    m.reaction = None;
                    m.given = given;
                    match m.order {
                        Order::Attack { target } => (timed, target),
                        _ => continue,
                    }
                }
                None => continue,
            },
            _ => continue,
        };
        // The goal is where the target is at the start of this tick (SPEC-0019).
        if timed
            && let Some(at) = tick_start_position(state, target)
            && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(m) = u.movement.as_mut()
        {
            m.target = at;
            m.chase = None;
            m.goal_taken = true;
        }
        // The chase's walk is made at the end of the delay (SPEC-0024), unless
        // its acquisition made it (hub #14).
        let made = match state.objects.get_mut(&h) {
            Some(Object::Unit(u)) => std::mem::take(&mut u.entries.walk_at_acquire),
            _ => false,
        };
        if timed && !made {
            super::table::walk_made_at_order(state, h);
            // It is the unit's own, no longer its group's (c-SEA-4: image 37960's
            // 119857, 119858 of 299.288605, freed at 300.884912).
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.entries.group_walk = false;
            }
        }
    }
}

/// What a chase of `target` needs for its search: the target's position
/// at its last update (where it stands, for a unit without a move) and its
/// size class (SPEC-0019), and `reach`.
fn chase_of(state: &State, target: u32, reach: u32) -> follow::Chase {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let (at, collision) = match state.unit(Some(target)) {
        Some(t) => (
            t.movement
                .map_or_else(|| relative([t.x, t.y], min), |m| m.origin),
            state.data.units.get(&t.type_id).map_or(0, |d| d.collision),
        ),
        None => (
            position_of(state, target).map_or([0, 0], |p| relative(p, min)),
            0,
        ),
    };
    follow::Chase {
        target: at,
        target_class: crate::path::size_class(collision),
        reach,
        corpse: state.unit(Some(target)).is_some_and(|t| !t.alive),
    }
}

/// Whether unit `h` already chases `target` with a goal taken at this
/// update.
pub(super) fn chasing(state: &State, h: u32, target: u32) -> bool {
    state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| {
            m.order == Order::Attack { target } && m.renew_at.is_none() && m.chase.is_some()
        })
        && state.update_now
}

/// Unit `h` takes up its attack on `target` again after its swing
/// (SPEC-0019): the goal is where the target is now, its path is searched
/// at once, the unit moves from its next update on, and at its 12th
/// update it takes a new goal with an update standing.
pub(super) fn chase(
    state: &mut State,
    h: u32,
    target: u32,
    order_id: i32,
    renew_at: Option<u64>,
    in_reach: bool,
) {
    // Standing when the goal comes: no update of this tick saw it.
    let stood = state.unit(Some(h)).is_some_and(|u| u.movement.is_none());
    // After the swing: where the target is by its position formula with
    // the movement clock of the tick that holds the backswing end
    // (c-RXR-1: rifleman 9, 5053; c-RXD-1: creep 6 at 6978, its backswing
    // end in this tick).
    let end = state.unit(Some(h)).map_or(0, |u| u.backswing_end);
    let clock = if real_of(end) > real_of(state.move_clock) {
        state.move_clock
    } else {
        state.last_move_clock
    };
    let at = match (renew_at, state.objects.get(&target)) {
        (Some(_), Some(Object::Unit(u))) => u.movement.map(|m| {
            let min = [state.world_bounds[0], state.world_bounds[1]];
            absolute(m.position(clock), min)
        }),
        _ => None,
    };
    let Some(at) = at.or_else(|| position_of(state, target)) else {
        return;
    };
    // A search of its old path still held stays held for the new one
    // (c-SEA-4: ghoul 42894's walk at its backswing end of 183.252960,
    // standing to its search at 183.412628).
    follow::keep_hold(state, h);
    state.beetles_quiet = true;
    let taken = order(state, h, Order::Attack { target }, order_id, at);
    state.beetles_quiet = false;
    if !taken {
        return;
    }
    let (tick, min) = (state.ticks, [state.world_bounds[0], state.world_bounds[1]]);
    let range = super::attack::range_for(state, h, Some(target));
    let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
        return;
    };
    let here = relative([u.x, u.y], min);
    if let Some(m) = u.movement.as_mut() {
        // In reach it only turns, whatever the distance (SPEC-0019: a target
        // it touches may stand out of its range).
        m.unlimited |= in_reach;
        match renew_at {
            // Right after the swing: a new goal with an update standing at
            // `renew_at`. Before it the goal is renewed as in any chase, 17 updates
            // after its first one (c-SEA-4: the Crypt Lord, walking from 278.958374,
            // at 279.465759, its cooldown ending at 279.627106).
            Some(r) => {
                m.chase = Some(countdown(here, relative(at, min)) + 1);
                m.renew_at = Some(r);
                m.renew_stands = true;
                m.follow_check = true;
            }
            // At the new goal itself: this goal, searched at the next
            // update.
            None => m.goal_taken = true,
        }
    }
    let data = state.data.units.get(&u.type_id);
    let own = data.map_or(0, |t| t.collision);
    let class = crate::path::size_class(own);
    let other = state
        .unit(Some(target))
        .and_then(|t| state.data.units.get(&t.type_id))
        .map_or(0, |t| t.collision);
    let reach = add(add(mul(range, CELL), mul(own, CELL)), mul(other, CELL));
    if state.grid.is_some() {
        let goal = relative(at, min);
        let walker = follow::Walker {
            flee: false,
            handle: h,
            here,
            order: goal,
            class,
            squared_speed: 0,
            cluster: 1,
            chase: Some(chase_of(state, target, reach)),
            building: None,
            mine: false,
            heading: state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .map_or(0, |m| m.heading),
            tree: None,
            wisp: false,
            cast: false,
            arrive: None,
            place: None,
        };
        // Right after a swing with the target in reach the new group is
        // not handled: no search (SPEC-0021; c-RZJ-1: footman 2 at 7210).
        if in_reach {
            follow::quiet(state, h);
            // Still a new goal with its walk (SPEC-0024; c-SAK-1: kobold
            // 8 at 1085, gnoll 11 at 1087).
            // (made at the backswing's end, `attack::after_swing_walks`).
            let early = state
                .objects
                .get_mut(&h)
                .and_then(|o| match o {
                    Object::Unit(u) => Some(std::mem::take(&mut u.entries.early_goal)),
                    _ => None,
                })
                .unwrap_or(false);
            if !early {
                super::table::walk_made_at_order(state, h);
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.entries.quiet_walk = true;
                }
            }
            // Its update in this tick came before (the goal is due at the
            // backswing's end, the tick before): that update ends it (c-SAK-1:
            // the Mountain King, goal 1572, update 1573).
            // So does an update of this tick that it missed, standing
            // there: the game took the goal at the backswing's end (c-RZJ-1:
            // the Archmage, goal 3444, update 3445, freed 3451).
            let missed = early && stood && state.update_now && state.updates_started == state.ticks;
            if (state.updated.contains(&h) || missed) && state.table.now < state.ticks {
                state.table.now = state.ticks;
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.entries.quiet_walk = false;
                }
                super::table::walk_dropped(state, h);
            }
        } else {
            // A goal taken at the backswing's end has its walk already; its
            // searches run at that walk's first update (SPEC-0019, "After the
            // swing"; c-SEA-4: ghoul 33702, backswing end 178.008865, both
            // searches at 178.038803).
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                && std::mem::take(&mut u.entries.early_goal)
            {
                u.entries.walk_ready = true;
                state.paths.remove(&h);
                return;
            }
            follow::search(state, &walker, tick);
        }
    }
}

/// 0.001, the slack of the range test.
const RANGE_SLACK: u32 = 0x3A83_126F;

/// The player that never fights (SPEC-0019: not an enemy of anyone).
pub(super) const NEUTRAL_PASSIVE: i32 = 15;

/// Whether units of `a` take units of `b` for enemies.
pub(super) fn enemies(state: &State, a: i32, b: i32) -> bool {
    a != b && a != NEUTRAL_PASSIVE && b != NEUTRAL_PASSIVE && !state.setup.is_ally(a, b)
}

const HALF: u32 = 0x3F00_0000;

/// An `attack` order to a point (SPEC-0019, "Attack-move with enemies"):
/// the point, the tick of the next check for enemies, and after a kill
/// the tick at which the unit walks on (the end of its backswing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttackMove {
    pub(super) point: [u32; 2],
    /// The expiry of its next check on the timer queue.
    next_check: u32,
    resume_at: Option<u64>,
    /// After a target's death in a backswing, the queue time of that
    /// backswing's end, when the move is taken up again.
    resume_q: Option<u32>,
    /// Its periodic check, kept through that backswing.
    periodic: Option<u32>,
}

impl AttackMove {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        super::wrap::back(&mut self.next_check, by);
        super::wrap::back_opt(&mut self.resume_q, by);
        super::wrap::back_opt(&mut self.periodic, by);
    }
}

fn set_attack_move(state: &mut State, h: u32, attack_move: Option<AttackMove>) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.attack_move = attack_move;
    }
}

/// Unit `h`'s attack and attack-move are over at an order of its captain.
pub(super) fn attack_dropped(state: &mut State, h: u32) {
    set_attack_move(state, h, None);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.attack = None;
    }
}

/// The next check of unit `h`'s attack-move.
pub(super) fn attack_check_due(state: &State, h: u32) -> Option<u32> {
    state
        .unit(Some(h))
        .and_then(|u| u.attack_move)
        .map(|a| a.next_check)
}

/// Unit `h`, off its attack-move, goes on with the checks due `at`.
pub(super) fn checks_at(state: &mut State, h: u32, at: Option<u32>) {
    if let Some(at) = at
        && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
    {
        u.next_acquire = at;
        u.entries.skip_check = false;
    }
}

/// Unit `h`'s attack-move checks 0.01 s after queue time `at` (an order
/// given at the end of a cast, `table::captain_attack_regiven`).
pub(super) fn attack_check_after(state: &mut State, h: u32, at: u32) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(a) = u.attack_move.as_mut()
    {
        a.next_check = add(at, AFTER_DEATH);
    }
}

/// Unit `h` on an attack-move killed its target with the hit of `tick`:
/// it walks on after its backswing, and checks again 102 ticks after the
/// kill (SPEC-0019).
pub(super) fn killed(state: &mut State, h: u32, tick: u64, backswing: u64) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        // The check 0.01 s after the end of its backswing (c-RZH-1, the
        // hero's kill of 2224: restart 2330, check 2332).
        let end = u.backswing_end;
        if let Some(a) = u.attack_move.as_mut() {
            a.resume_at = Some(tick + backswing);
            keep_periodic(a, add(end, AFTER_DEATH));
        }
    }
}

/// An attack-move's check restarts at `restart` (0.01 s after a backswing
/// that follows its target's death); a periodic check due before goes on
/// through the backswing (SPEC-0019, "During such a backswing").
fn keep_periodic(a: &mut AttackMove, restart: u32) {
    // (Kept when both the kill and the death restart it.)
    if real_of(a.next_check) < real_of(restart) {
        a.periodic = Some(a.next_check);
    }
    a.next_check = restart;
}

/// The value of a walk back to the guard point: within it plus its own
/// collision size a unit does not walk back, an equal distance counting as
/// there (SPEC-0019; c-RZJ-1: elemental 16, collision 32, 79.9 from its
/// point at 2625).
const GUARD_ACCEPT: f32 = 50.0;

/// Unit `h` walks back to its guard point `home` at the end of the
/// backswing in which its target died, unless it is there already
/// (SPEC-0030, "Losing the target in a backswing").
pub(super) fn guard_back(state: &mut State, h: u32, home: [u32; 2]) {
    let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
        return;
    };
    u.guard_return = None;
    let idle = u.attack.is_none() && u.movement.is_none_or(|m| !m.ordered());
    let (dx, dy) = (
        real_of(u.x) - real_of(home[0]),
        real_of(u.y) - real_of(home[1]),
    );
    let accept = GUARD_ACCEPT
        + state
            .data
            .units
            .get(&u.type_id)
            .map_or(0.0, |t| real_of(t.collision));
    if idle && dx * dx + dy * dy > accept * accept + 1e-3 && order(state, h, Order::Point, 0, home)
    {
        super::table::guard_walk_made(state, h);
    } else if idle {
        // It stays: what it kept from the attack goes, and its order ends
        // (c-SAK-1: the image 20 at 10950).
        super::table::backswing_ended_idle(state, h);
    }
}

/// Attack-moves whose walk ended at their point in this tick's updates
/// end there, before the walks given up in the updates are freed
/// (c-RZH-1: the Mountain King at 35.188877, his walk freed after the
/// ending's objects). The batch ends each at the end of its visit
/// (`attack_move_visited`); this ends the rest.
pub(super) fn attack_moves_arrived(state: &mut State) {
    let units: Vec<u32> = state.units.clone();
    for h in units {
        attack_move_visited(state, h);
    }
}

/// Unit `h`'s attack-move ends at the end of its visit when its walk
/// ended at its point (SPEC-0018, "Order within the batch": the arrival
/// and the order's end happen at the visit; c-RZH-1: the Mountain King's
/// at 35.188877 before the walk of a newer entry is freed).
fn attack_move_visited(state: &mut State, h: u32) {
    let arrives = state.unit(Some(h)).is_some_and(|u| {
        u.alive
            && u.attack.is_none()
            && u.attack_move.is_some_and(|a| a.resume_at.is_none())
            && u.movement
                .is_some_and(|m| !m.ordered() && m.order == Order::Point)
    });
    if !arrives {
        return;
    }
    let Some(a) = state.unit(Some(h)).and_then(|u| u.attack_move) else {
        return;
    };
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.next_acquire = a.next_check;
    }
    // Its walk ended short of the point, outside the arrival radius,
    // or reached it (c-SAK-1: footman 3 47.7 away at 57.388206;
    // c-RZJ-1: footman 6 14.3 away at 38.577015).
    let radius = mul(ARRIVAL, 32.0f32.to_bits());
    let short = state.unit(Some(h)).and_then(|u| {
        u.movement.map(|m| {
            let (dx, dy) = (sub(u.x, m.target[0]), sub(u.y, m.target[1]));
            real_of(add(mul(dx, dx), mul(dy, dy))) > real_of(mul(radius, radius))
        })
    });
    set_attack_move(state, h, None);
    // A member far from its attack captain is sent to it (SPEC-0027,
    // "A member without an order").
    if super::table::captain_member_strays(state, h) {
        super::table::captain_stray_ordered(state, h);
        return;
    }
    super::table::attack_move_arrived(state, h, short);
}

/// Attack-moves going on after a kill, and ending at their point; units
/// walking back to their guard points.
pub(super) fn attack_moves(state: &mut State) {
    let tick = state.ticks;
    cooldown_expiries(state, None);
    let back: Vec<(u32, [u32; 2])> = state
        .units
        .iter()
        .filter_map(|&h| {
            let u = state.unit(Some(h)).filter(|u| u.alive)?;
            // A creep's guard point is where its last walk home ended.
            let home = if u.owner == super::creeps::CREEPS {
                u.creep.guard.unwrap_or(u.home)
            } else {
                u.home
            };
            (u.guard_return == Some(tick)).then_some((h, home))
        })
        .collect();
    for (h, home) in back {
        guard_back(state, h, home);
    }
    let units: Vec<(u32, AttackMove)> = state
        .units
        .iter()
        .filter_map(|&h| match state.objects.get(&h) {
            Some(Object::Unit(u)) if u.alive => u.attack_move.map(|a| (h, a)),
            _ => None,
        })
        .collect();
    for (h, a) in units {
        if a.resume_at == Some(tick) {
            take_up(state, h, a);
            continue;
        }
        let Some(Object::Unit(u)) = state.objects.get(&h) else {
            continue;
        };
        if a.resume_at.is_some() || u.attack.is_some() {
            continue;
        }
        match u.movement {
            Some(m) if m.ordered() => {}
            // Arrived at the point: the order ends. Its check timer is the
            // unit's own and goes on (c-SAK-1: the Blademaster, at his
            // point, checked at 45.51 and 46.01 after the order of 45.0).
            Some(m) if m.order == Order::Point => {
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.next_acquire = a.next_check;
                }
                set_attack_move(state, h, None);
                // Its objects go with it (c-SAK-1: the Blademaster at
                // 5118).
                super::table::attack_move_arrived(state, h, None);
            }
            // PROVISIONAL: the target is gone without a hit of this unit
            // (not measured); it walks on.
            _ => {
                // One ensnared was given this order with its walk at the hit
                // (`table::ensnared`): its next search makes no other.
                let kept = state.unit(Some(h)).is_some_and(|u| {
                    u.entries.walk_ready && u.entries.in_net(f32::from_bits(state.move_clock))
                });
                order(state, h, Order::Point, ORDER_ATTACK, a.point);
                if kept && let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.entries.walk_ready = true;
                }
            }
        }
    }
}

/// Why a unit looks for enemies now.
#[derive(Clone, Copy)]
enum Check {
    /// An idle unit at its own schedule: when the check expired on the
    /// movement clock.
    Idle { expiry: u32 },
    /// A unit attacking `current`, which it took on its own.
    Attacking { current: u32 },
    /// A unit walking an attack-move.
    AttackMove { expiry: u32 },
    /// The periodic check of an attack-move in the backswing after a kill:
    /// it only records a target (SPEC-0019, "During such a backswing").
    Record,
}

/// Units with a weapon look for enemies (SPEC-0019): idle ones on their
/// own schedule, engine timers that expire `0.5 * x` s after their
/// creation and then every 0.5 s, with `x` drawn when they were created,
/// each running in the first tick whose movement clock is at or after its
/// expiry ("Acquisition by idle units"); units walking an attack-move
/// every 100 ticks from 102 ticks after the order ("Attack-move with
/// enemies"). Of the enemies whose centres are within `acquire` and both
/// collision sizes a unit takes the nearest unit, a structure only when
/// there is no unit, and on equal distances the one with the smaller y,
/// then x. An idle unit attacks it on its own (`GetUnitCurrentOrder` 0)
/// after the reaction delay counted from the expiry of its check; an
/// attack-move stops at once and attacks after the reaction delay counted
/// from the check's tick, its order staying `attack`. Gives the units that
/// acquired a target and those that answered their calls for help, in
/// that order.
/// The earliest expiry of the acquisition checks due in this tick.
pub(super) fn first_check(state: &State) -> Option<u32> {
    let next_clock = real_of(add(state.move_clock, crate::timers::TICK));
    state
        .units
        .iter()
        .filter_map(|&h| {
            state
                .unit(Some(h))
                .filter(|u| u.alive && !super::burrow::is_burrow(u.type_id))
        })
        .flat_map(|u| {
            let own = (u.acquire_phase != super::NO_PHASE).then_some(u.next_acquire);
            own.into_iter().chain(u.attack_move.map(|a| a.next_check))
        })
        .filter(|&e| real_of(e) <= next_clock)
        .min_by(|a, b| real_of(*a).total_cmp(&real_of(*b)))
}

/// The ends of stuns in this tick (SPEC-0037, "The order after a stun"):
/// a unit's own order is given again as new (c-RZH-1: footman 2's
/// attack-move at 2009); an attack it acquired is not, the unit is idle and
/// checks 0.01 s later (creep 8 at 1946, taking footman 4 at 1948), a creep
/// with its return timer and guard checks started.
fn stun_ends(state: &mut State) {
    let tick = state.ticks;
    let mut ended: Vec<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&h| {
            state
                .unit(Some(h))
                .is_some_and(|u| u.alive && u.stunned_until == Some(tick))
        })
        .collect();
    // In the order the stuns were made (c-SBI-1: kobold 6, the first
    // stunned by War Stomp, checks first at 7.989999).
    ended.sort_by_key(|&h| {
        state
            .unit(Some(h))
            .and_then(|u| u.entries.stun_order.last().copied())
            .map_or(u32::MAX, |o| state.table.creation_of(o))
    });
    let now = state.move_clock;
    for h in ended {
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        // The order comes back at the stun's own time (SPEC-0037).
        let now = u.stun_back.unwrap_or(now);
        // A zero hit from the stunner follows 0.01 s after the order came
        // back, after the unit's check of that time (c-SAK-1: kobold 10 at
        // 1745).
        // Only for a creep (c-RZH-1: no zero hit after footman 2's bash
        // stuns).
        if u.stunner.is_some() && u.owner == super::creeps::CREEPS {
            let hit = add(now, AFTER_DEATH);
            let (mut t, mut clock) = (tick, state.move_clock);
            while real_of(hit) > real_of(add(clock, crate::timers::TICK)) {
                clock = add(clock, crate::timers::TICK);
                t += 1;
            }
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.zero_hit = Some(t);
            }
        }
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        if let Some(a) = u.attack_move {
            point_order_taken(state, h, "attack", a.point, true);
            // Its first check 0.01 s after the order came back.
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                && let Some(a) = u.attack_move.as_mut()
            {
                a.next_check = add(now, AFTER_DEATH);
            }
            continue;
        }
        // Also one whose swing the stun dropped (c-RZH-1: creep 8, swinging
        // at the bolt of 4.715).
        let acquired = u.stun_dropped_acquired
            || u.attack.is_some_and(|a| a.order_id == 0)
            || u.movement.is_some_and(|m| {
                matches!(m.order, Order::Attack { .. }) && m.order_id == 0 && m.ordered()
            });
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.stun_dropped_acquired = false;
        }
        if acquired {
            halt(state, h);
            // Its order back is none: it is idle, and its check is an idle
            // unit's (c-SAK-1: kobold 10 took footman 7 at 1745).
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.movement = None;
            }
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                && u.acquire_phase != super::NO_PHASE
            {
                u.next_acquire = add(now, AFTER_DEATH);
                // A timer started now, after those of the units back before it.
                state.acquire_starts += 1;
                u.acquire_seq = state.acquire_starts;
            }
            super::creeps::after_stun(state, h, now);
        }
    }
}

/// The checks of this tick after the updates whose expiries lie below
/// `bound` (all of them without one), the ends of stuns first in the first
/// batch.
pub(super) fn acquisitions(state: &mut State, bound: Option<u32>, first: bool) -> Vec<u32> {
    if first {
        stun_ends(state);
    }
    checks(state, bound, false)
}

/// The checks of this tick whose expiries lie below `bound` (all of them
/// without one): the checks before the updates come first (SPEC-0019;
/// c-SAK-1: the Mountain King's check at 31.168348 took kobold 15 before
/// the update at 31.169281 in 6235, standing for his reaction delay).
pub(super) fn acquisitions_before(state: &mut State, bound: Option<u32>) -> Vec<u32> {
    checks(state, bound, true)
}

fn checks(state: &mut State, bound: Option<u32>, early: bool) -> Vec<u32> {
    let tick = state.ticks;
    // Below `bound`, as the bits of a positive float grow with it.
    let next_clock = bound.map_or(add(state.move_clock, crate::timers::TICK), |b| b - 1);
    // The fade of a holding unit 0.5 s after it dropped its target (c-SCA-1:
    // the archer's of 24.636866 at 25.136782, hub #14).
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.hold_target_drops)
        .into_iter()
        .partition(|&(q, _)| real_of(q) <= real_of(next_clock));
    state.hold_target_drops = later;
    for (q, h) in due {
        state.hold_fades.push((add(q, HOLD_FADE_STEP), h, true));
    }
    // The fades of holding units with Shadowmeld at night (SPEC-0017,
    // "Hiding at night"): let go at the next step 0.01 s on (c-SCA-1: 1236,
    // 1237 of the archer), or run out (1654, 1655 at 25.136782 .. 26.635380).
    // Any other unit's are `widgets::idle_fades_due`'s.
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.hold_fades)
        .into_iter()
        .partition(|&(q, _, _)| real_of(q) <= real_of(next_clock));
    state.hold_fades = later;
    for (q, h, runs) in due {
        if !state.night || !super::widgets::has_shadowmeld(state, h) {
            continue;
        }
        // A fade due with the unit's acquisition step, an enemy in its
        // reach, is not made: the acquisition comes first (c-SCA-1: the
        // archer at 39.386570).
        // PROVISIONAL: read for one holding unit.
        let acquires = runs
            && state
                .unit(Some(h))
                .is_some_and(|u| real_of(u.next_acquire) <= real_of(q))
            && state.units.iter().any(|&o| {
                state.unit(Some(o)).is_some_and(|t| t.alive)
                    && hostile(state, h, o)
                    && within_range(state, h, o)
            });
        if acquires {
            continue;
        }
        state.table_at(q);
        let now = state.table.now;
        let rate = state.table.take(now, "Shadowmeld: fade");
        let watch = state.table.take(now, "Shadowmeld: fade");
        let end = if runs {
            add(q, super::widgets::FADE_TIME)
        } else {
            add(add(q, AFTER_DEATH), crate::timers::MIN_TIMEOUT)
        };
        state.table.free_at_q(end, rate, "Shadowmeld: fade");
        state.table.free_at_q(end, watch, "Shadowmeld: fade");
        state.table.now = tick;
    }
    let alive: BTreeSet<u32> = state
        .units
        .iter()
        .copied()
        // A hero hidden by its Mirror Image is no target either (c-SEA-4: 43647, let go
        // by ghoul 42894, whose check of 274.665497 takes burrow 41919).
        .filter(|&h| {
            state.unit(Some(h)).is_some_and(|u| u.alive) && !super::cast::mirror_away(state, h)
        })
        .collect();
    let mut starts = state.acquire_starts;
    // (expiry, start number, unit, check).
    let mut due: Vec<(u32, u64, u32, Check)> = Vec::new();
    // The timers restarted here, by their old expiry and start, to number
    // their new starts in the order they fired.
    let mut restarted: Vec<(u32, u64, u32)> = Vec::new();
    for i in 0..state.units.len() {
        let h = state.units[i];
        let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
            continue;
        };
        if !u.alive {
            continue;
        }
        // No check and no timer until its next order (SPEC-0045), nor for an Orc
        // Burrow, whose attack has its own (SPEC-0055).
        if u.checks_off || super::burrow::is_burrow(u.type_id) {
            continue;
        }
        // One whose stun ends now checks after the stun's end.
        if early && bound.is_some() && u.stunned_until == Some(tick) {
            continue;
        }
        // The unit's own timer runs whatever it does: the check runs in the
        // tick whose queue interval, after the clock of this tick up to that
        // of the next, holds its expiry, and the next one comes 1.0 s later
        // with a target, 0.5 s without.
        let target = match (&u.attack, u.movement) {
            // In a swing the target is the swing's.
            (Some(a), _) => Some((a.target, a.order_id)),
            (None, Some(m)) => match m.order {
                Order::Attack { target } => Some((target, m.order_id)),
                _ => None,
            },
            (None, None) => None,
        };
        // A dead target is none.
        let target = target.filter(|&(t, _)| alive.contains(&t));
        let mut expired = None;
        let seq = u.acquire_seq;
        if u.acquire_phase != super::NO_PHASE && real_of(u.next_acquire) <= real_of(next_clock) {
            expired = Some(u.next_acquire);
            let period = if target.is_some() { ONE } else { HALF };
            u.next_acquire = add(u.next_acquire, period);
            restarted.push((u.next_acquire, seq, h));
        }
        // A peon inside a burrow finds none (c-SEA-4: 41863, 42626 and 42416 beside
        // beetle 43808 from 255.65).
        if u.hidden && state.data.units.get(&u.type_id).is_some_and(|t| t.worker) {
            continue;
        }
        // Nor one stunned (c-SAK-1: kobold 10, stunned from 740, made no
        // switch at its check of 978).
        if u.stunned_until.is_some_and(|t| tick < t) {
            continue;
        }
        // Nor one whose attack ability was removed (c-SBI-1: the heroes).
        if u.attack_removed {
            continue;
        }
        // Nor the first check after a guard check gave its chase up: it finds
        // none, the next comes 0.5 s on (c-SCA-1: the turtle's of 10.659,
        // the archer taken again at 11.159128, hub #14).
        // It closes the window in which a hit makes it run (`retaliate`).
        if expired.is_some() && std::mem::take(&mut u.entries.skip_check) {
            u.entries.given_up_on = None;
            continue;
        }
        // Nor one walking invisible (SPEC-0040; c-SAK-1: the Blademaster
        // took no target in his first Wind Walk, 400 to 4400).
        if u.wind_walk.is_some_and(|w| w.invisible(tick)) {
            continue;
        }
        if u.paused {
            continue;
        }
        // A creep walking home takes no target (SPEC-0030; c-RXD-1: creep
        // 7 at 4577).
        if u.creep.returning {
            continue;
        }
        // Its periodic check in the backswing after a kill only records a
        // target (SPEC-0019; c-SAK-1: footmen 2 and 3 at 16.009998).
        if let Some(a) = u.attack_move.as_mut()
            && let Some(p) = a.periodic
            && real_of(p) <= real_of(next_clock)
        {
            if a.resume_at.is_some() {
                a.periodic = Some(add(p, HALF));
                due.push((p, 0, h, Check::Record));
            } else {
                a.periodic = None;
            }
        }
        // So does an idle unit's (c-SAK-1: the image 20 at 54.553837),
        // re-armed 0.5 s while the backswing lasts.
        if let Some(p) = u.idle_periodic
            && real_of(p) <= real_of(next_clock)
        {
            let next = add(p, HALF);
            u.idle_periodic = (real_of(next) < real_of(u.backswing_end)).then_some(next);
            due.push((p, 0, h, Check::Record));
        }
        // A unit on attack-move whose target died acquires at the check
        // restarted by the death (c-RXR-1: footman 2 took grunt 13 in 2581).
        if u.attack_move.is_some()
            && let Some(expiry) = expired
            && std::mem::take(&mut u.after_death)
            && target.is_none()
        {
            // It is the attack-move's own timer: the next check 0.5 s on, as
            // without a target (c-RXR-1: rifleman 8, 2703 then 2803).
            if let Some(a) = u.attack_move.as_mut()
                && real_of(a.next_check) <= real_of(next_clock)
            {
                a.next_check = add(a.next_check, HALF);
            }
            u.entries.order_check_now = std::mem::take(&mut u.entries.order_check);
            due.push((expiry, seq, h, Check::AttackMove { expiry }));
            continue;
        }
        if let Some(a) = u.attack_move.as_mut() {
            if real_of(a.next_check) <= real_of(next_clock) {
                let expiry = a.next_check;
                // An order waiting for the end of a backswing has not started yet
                // (c-SEA-4: footman 42456's of 249.939285, its first check at
                // 250.388351 with no delay).
                let started = u.attack.is_none() && a.resume_at.is_none();
                u.entries.order_check_now = started && std::mem::take(&mut u.entries.order_check);
                let seq = std::mem::take(&mut u.entries.order_check_seq);
                // The period follows the state at the expiry: 0.5 s without
                // a target, 1.0 s with one (c-RZH-1: footman 4, 803 then 903
                // then 1.0 s).
                a.next_check = add(a.next_check, if target.is_some() { ONE } else { HALF });
                let walking = u.attack.is_none()
                    && a.resume_at.is_none()
                    && u.movement
                        .is_some_and(|m| m.ordered() && m.order == Order::Point);
                if walking {
                    due.push((expiry, seq, h, Check::AttackMove { expiry }));
                } else if let Some((current, _)) = target {
                    // With a target the same check looks for a better one
                    // (c-RZH-1: footman 4 switched to creep 8 at 903).
                    due.push((expiry, seq, h, Check::Attacking { current }));
                }
            }
            continue;
        }
        // An attack the unit took on its own (order id 0) checks for a
        // better target (SPEC-0019, "Checks while attacking").
        // Nor a creep whose move order home has not ended (SPEC-0030;
        // c-RXD-1: creep 6 kept unit 2 at 6359).
        // Also while that order waits behind an attack taken at a call
        // (c-SAK-1: ogre 18 kept the Mountain King at 7046).
        if u.creep.homebound || u.creep.queued_home {
            continue;
        }
        // So does a member on its captain's attack (c-SEA-4: the seven Undead
        // members at 176.008026, ghoul 43414 switching to troll 40672).
        // Not one casting, its attack put by (c-SEA-4: troll 35710 in the
        // backswing of its Ensnare at 220.871582).
        if let (Some(expiry), Some((current, id))) = (expired, target)
            && u.casting.is_none()
            && (id == 0 || u.entries.captain_attack)
        {
            due.push((expiry, seq, h, Check::Attacking { current }));
            continue;
        }
        // One on the AI's move to its captain's place that keeps its own checks
        // (`move_checks_start`).
        if let Some(expiry) = expired
            && u.attack.is_none()
            && u.casting.is_none()
            && u.entries.move_checks.is_some()
            && u.movement.map(|m| m.given) == u.entries.move_checks
        {
            due.push((expiry, seq, h, Check::AttackMove { expiry }));
            continue;
        }
        // Nor one that casts or is stunned (SPEC-0035, SPEC-0037).
        if u.attack.is_some()
            || u.movement.is_some_and(|m| m.ordered() && !m.going_back())
            || u.casting.is_some()
            || u.stunned_until.is_some_and(|t| tick < t)
        {
            continue;
        }
        // A sleeping creep does not acquire (SPEC-0030).
        if u.creep.sleeping {
            continue;
        }
        if let Some(expiry) = expired {
            due.push((expiry, seq, h, Check::Idle { expiry }));
        }
    }
    // (c-SBV-1: footmen 7 and 6, brought back in the order 8, 7, 6, check
    // in that order at 9.009489.)
    restarted.sort_by(|a, b| real_of(a.0).total_cmp(&real_of(b.0)).then(a.1.cmp(&b.1)));
    for (_, _, h) in restarted {
        starts += 1;
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.acquire_seq = starts;
        }
    }
    state.acquire_starts = starts;
    if due.is_empty() {
        return Vec::new();
    }
    // The checks are timers: in the order of their expiries, then of their
    // starts.
    due.sort_by(|a, b| real_of(a.0).total_cmp(&real_of(b.0)).then(a.1.cmp(&b.1)));
    let targets = Targets::new(state);
    let mut acquired = Vec::new();
    // Where each check's acquisitions start in `acquired`.
    let mut marks: Vec<(usize, u32)> = Vec::new();
    // The changes of target in these checks whose records are not made yet.
    let mut switched: Vec<(u32, u32)> = Vec::new();
    // A captain told by a check of this batch gave its members a target.
    let mut told = false;
    for (expiry, _, h, check) in due {
        marks.push((acquired.len(), expiry));
        // One offered a target since looks for a better one, its period that with a
        // target (SPEC-0027, "A member's own acquisition starts the step too";
        // c-SEA-4: ghoul 42460 at 271.884827).
        let offered = (told && matches!(check, Check::Idle { .. } | Check::AttackMove { .. }))
            .then(|| super::table::attack_target_of(state, h))
            .flatten();
        let check = offered.map_or(check, |current| Check::Attacking { current });
        if offered.is_some()
            && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        {
            let (half, one) = (add(expiry, HALF), add(expiry, ONE));
            if let Some(a) = u.attack_move.as_mut().filter(|a| a.next_check == half) {
                a.next_check = one;
            }
            if u.next_acquire == half {
                u.next_acquire = one;
            }
        }
        // An idle unit's check reads its next delay when it fires: one that a
        // call of an earlier check gave a target runs on 1.0 s (c-SBJ-1: ogre
        // 4, taken by kobold 8's call at 9.919998, its next check at
        // 10.919998).
        if matches!(check, Check::Idle { .. })
            && acquired.contains(&h)
            && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && u.next_acquire == add(expiry, HALF)
        {
            u.next_acquire = add(expiry, ONE);
        }
        // The goals of backswings ending before this check come first
        // (c-SAK-1: gnoll 17 at 12.929933 before the check at 12.932871).
        super::attack::after_swing_walks(state, Some(expiry));
        // An ensnared unit takes a target within its weapon's range only
        // (SPEC-0050, edge cases; c-SEA-4: footman 41519 on murloc 36720 at
        // 196.300827).
        // PROVISIONAL: that it looks for no better target while it has one.
        let held = super::attack::held(state, h);
        if held && matches!(check, Check::Attacking { .. }) {
            continue;
        }
        // A better target than the one attacked: taken at once, without a
        // reaction delay or a call for help (SPEC-0019).
        if let Check::Attacking { current, .. } = check {
            // It finds an enemy, a better one or that it has (SPEC-0025, "Alerted").
            alert(state, h, expiry);
            if let Some(better) = targets.better_than(state, h, current) {
                // Also in its backswing: the unit turns to the new target at
                // its updates while the backswing ends (c-RXD-1: creep 7
                // took its target in 4457 and turned in 4459 and 4465).
                if switch_target(state, h, better) {
                    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                        u.entries.called = false;
                    }
                    switched.push((h, expiry));
                    acquired.push(h);
                }
            }
            continue;
        }
        // An idle unit that a call of this chain already took has no check
        // of its own (SPEC-0030; c-SAK-1: kobold 10, taken by gnoll 12's
        // relay at 4767, made no relay).
        if acquired.contains(&h) {
            continue;
        }
        // With no enemy in range, the attacker of the last call for help
        // that reached the unit, within 2000 (c-RXR-1: troll 16 took
        // rifleman 9 at 718 in 6420). PROVISIONAL: a further test (likely
        // that it can be seen) is not known.
        let remembered = || {
            let u = state.unit(Some(h))?;
            // A worker takes none on its own (SPEC-0056, "Rule 1"; c-SEA-4: peon 43046,
            // idle after its delivery of 284.778381 with ghoul 42830 near and told of
            // it by a call, stands until 286.096588).
            if state.data.units.get(&u.type_id).is_some_and(|t| t.worker) {
                return None;
            }
            let r = u.remembered?;
            let o = state
                .unit(Some(r))
                .filter(|o| o.alive && enemies(state, u.owner, o.owner))?;
            // Only one its player sees (SPEC-0019, "Remembered enemy").
            // Nor an invulnerable one (c-SBQ-1: the Archmage, the ogre that hit
            // him made invulnerable at 9.329, no acquisition after).
            if super::cast::invulnerable(state, r) {
                return None;
            }
            if !super::fog::unit_visible(state, r, u.owner) {
                return None;
            }
            let (dx, dy) = (real_of(o.x) - real_of(u.x), real_of(o.y) - real_of(u.y));
            (dx * dx + dy * dy <= REMEMBERED_REACH * REMEMBERED_REACH).then_some(r)
        };
        let idle = matches!(check, Check::Idle { .. });
        let Some(target) = targets
            .nearest_enemy(state, h)
            // Also on an attack-move with no target (c-SAK-1: footman 4
            // took kobold 19, 1236 away, at 10005).
            // Also at a check that only records (c-RXR-1: headhunters 1048703
            // and 1048702 at 32.349987 and 32.379986).
            .or_else(|| {
                remembered()
                    .filter(|_| !held)
                    .filter(|_| idle || matches!(check, Check::AttackMove { .. } | Check::Record))
            })
        else {
            continue;
        };
        // A check that only records: the event, no draw and no attack.
        if matches!(check, Check::Record) {
            state.record_only.push(h);
            acquired.push(h);
            continue;
        }
        // A unit on hold position takes none out of its reach (c-SBG-1:
        // ogre 1 and the paladin, the Mountain King 233 away).
        if holds_off(state, h, target) {
            continue;
        }
        let Some(Object::Unit(o)) = state.objects.get(&target) else {
            continue;
        };
        let at = [o.x, o.y];
        let (order_id, expiry) = match check {
            Check::Idle { expiry } => (0, Some(expiry)),
            Check::AttackMove { expiry } => (ORDER_ATTACK, Some(expiry)),
            Check::Attacking { .. } => continue,
            Check::Record => continue,
        };
        // A walking unit stops for its reaction delay (c-RXR-1: footman 2
        // in 2581).
        // An idle unit with no walk back pending stores where it stands as
        // its guard point when its check acquires (SPEC-0019; c-RZJ-1:
        // elemental 16 at 2625 and 3825; c-RXR-1: grunt 14, walking back at
        // 4813, keeps its point).
        let standing = state.unit(Some(h)).is_some_and(|u| u.movement.is_none());
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.entries.called = false;
        }
        // On the AI's move it takes the target as on its captain's attack.
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && u.entries.move_checks.take().is_some()
            && !idle
        {
            u.entries.captain_attack = true;
            // It holds that order still (SPEC-0048, "An offer refused by the unit's
            // order"; c-SEA-4: image 37960 keeping 43414 at 302.054910).
            u.entries.on_ai_move = true;
            u.entries.captain_point = true;
        }
        freeze(state, h);
        state.beetles_quiet = true;
        let taken = order(state, h, Order::Attack { target }, order_id, at);
        state.beetles_quiet = false;
        if taken {
            // A target in reach takes an order with no reach limit
            // (SPEC-0019; c-SAK-1: the Mountain King on gnoll 16 at 3616).
            if reaches_at_commit(state, h, target)
                && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                && let Some(m) = u.movement.as_mut()
            {
                m.unlimited = true;
            }
            if idle
                && standing
                && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            {
                // A creep's is the point its walk back goes to (c-SAK-1:
                // kobold 10, which stayed at footman 5's death in 5442).
                if u.owner == super::creeps::CREEPS {
                    u.creep.guard = Some([u.x, u.y]);
                } else {
                    u.home = [u.x, u.y];
                }
            }
            // A player's unit already guarding starts its guard check again
            // (hub #9; c-SBV-1: footman 6 taking kobold 3 at 18.649929).
            if let Some(e) = expiry
                && state.unit(Some(h)).is_some_and(|u| {
                    u.owner != super::creeps::CREEPS && u.creep.checks_next.is_some()
                })
            {
                super::creeps::guard_start(state, h, e);
            }
            // An engaged unit draws no delay (c-SCA-1: the turtle at 7.009730;
            // the archer's draw at 7.304709 is the one ours made there, hub #14).
            // PROVISIONAL: with no delay at all.
            // So does a member on its captain's attack: it has an attack order
            // (c-SEA-4: the Crypt Lord at 178.048782, the Blood Mage at
            // 182.798904, no draw and no delay timer; the members on 40672 at
            // 177.569778).
            // Only at the check its order started (c-SEA-4: ghoul 42460 at its
            // check of 183.622192 waits 0.159668 s before it walks).
            let engaged = state.unit(Some(h)).is_some_and(|u| {
                u.entries.engaged
                    || (u.entries.captain_attack && u.entries.order_check_now)
                    // Nor one in its group's formation (c-SEA-4: beetle 39552 at
                    // 261.402100, the Crypt Lord at 261.902100).
                    || (u.entries.formation_attack && u.entries.captain_point)
            });
            let delay = if engaged {
                0
            } else {
                mul(
                    state.game_random[REACTION].fraction(),
                    state.combat.reaction_delay,
                )
            };
            // The delay counts from the expiry of the check, an idle
            // unit's or an attack-move's, on the timer queue (SPEC-0019).
            // PROVISIONAL: an attack-move's check is taken to expire at the
            // end of its tick.
            let from = expiry.unwrap_or(add(state.move_clock, crate::timers::TICK));
            alert(state, h, from);
            if !engaged {
                react_until(state, h, add(from, delay));
            }
            // A member of an attack captain's group tells its captain, after its own
            // records and before the next check.
            let key = super::table::captain_key(state, h).filter(|k| {
                *k >= super::table::ATTACK_CAPTAIN
                    && state
                        .table
                        .attack_members
                        .get(k)
                        .is_some_and(|m| m.contains(&h))
                    && state.table.attack_targets.get(k) != Some(&target)
            });
            if let Some(key) = key {
                // The members that changed their target earlier in these checks have
                // their records before it (c-SEA-4: the grunts and headhunters at
                // 308.994406, then the Blademaster and the captain's walk).
                for (unit, at) in std::mem::take(&mut switched) {
                    state.check_times = vec![(unit, at)];
                    state.table_at(at);
                    super::table::acquired(state, unit);
                    state.record_only.push(unit);
                }
                state.check_times = vec![(h, expiry.unwrap_or(from))];
                state.table_at(from);
                super::table::acquired(state, h);
                state.record_only.push(h);
                let time = state.event_time.replace(from);
                captain_call_step(state, key, target, from);
                state.event_time = time;
                state.table.now = tick;
                told = true;
            }
            acquired.push(h);
            // A creep calls its camp (SPEC-0030), in the order of
            // SPEC-0019.
            acquired.extend(super::creeps::call_for_help(state, h, target, expiry));
        }
    }
    state.check_times = acquired
        .iter()
        .enumerate()
        .map(|(k, &h)| {
            let at = marks.iter().rev().find(|m| m.0 <= k).map_or(0, |m| m.1);
            (h, at)
        })
        .collect();
    acquired
}

/// The units of `acquired` whose checks expired before the earliest
/// reaction end still to come in this tick, and the others.
pub(super) fn checked_before_reaction_end(state: &State, acquired: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let end = state
        .moving
        .iter()
        .filter_map(|&h| state.unit(Some(h)).and_then(|u| u.movement?.reaction_end))
        .min_by(|a, b| real_of(*a).total_cmp(&real_of(*b)));
    let Some(end) = end else {
        return (acquired.to_vec(), Vec::new());
    };
    acquired.iter().partition(|&&h| {
        state
            .check_times
            .iter()
            .find(|c| c.0 == h)
            .is_none_or(|c| real_of(c.1) < real_of(end))
    })
}

/// The checks at the end of a backswing of the attackers that switched
/// targets in it: a new target within range is faced where it was at the
/// start of this tick, as after the swing (`chase`), the place of the
/// attacker's next update (SPEC-0019, "Which direction it turns to";
/// c-RXD-1: creep 6 switched at 2031, backswing end 2033, turned at 2035;
/// creep 8 switched at 2007, backswing end 2081, turned at 2083).
fn attack_checks(state: &mut State) {
    let tick = state.ticks;
    // Those whose backswings end in this tick come too: out of reach their
    // chase starts again at the end itself (c-SAK-1: footman 6, backswing
    // end 9425); in reach they wait for the check of the next tick.
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.attack_checks)
        .into_iter()
        .partition(|&(t, _, _)| t <= tick + 1);
    state.attack_checks = later;
    let min = [state.world_bounds[0], state.world_bounds[1]];
    for (t, h, target) in due {
        let switched = state.switch_checks.remove(&h);
        // By the clock of the tick that holds the end (`chase`).
        let end = state.unit(Some(h)).map_or(0, |u| u.backswing_end);
        let clock = if real_of(end) > real_of(state.move_clock) {
            state.move_clock
        } else {
            state.last_move_clock
        };
        let at = match state.objects.get(&target) {
            Some(Object::Unit(u)) => u.movement.map(|m| absolute(m.position(clock), min)),
            _ => None,
        };
        let Some(at) = at.or_else(|| position_of(state, target)) else {
            continue;
        };
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        let range = super::attack::range_for(state, h, Some(target));
        let own = state.data.units.get(&u.type_id).map_or(0, |t| t.collision);
        let reach = add(
            mul(add(range, own), CELL),
            mul(collision_of(state, target), CELL),
        );
        let here = relative([u.x, u.y], min);
        let reached = in_range(here, relative(at, min), reach) || follow::contact(state, h, target);
        // Not one whose backswing ends later in this tick: that end makes the
        // walk (c-SEA-4:
        // murloc 36758 on footman 43219, backswing end at q 187.732956 after
        // the update of 187.728653).
        let end = real_of(u.backswing_end);
        let swinging = end > real_of(state.update_time).max(real_of(state.move_clock))
            && end <= real_of(add(state.move_clock, crate::timers::TICK));
        // In reach too (c-SEA-4: headhunter 38423, end at q 289.968933 after the update of
        // q 289.968719, turning at the next to ghoul 42460's place of 289.966644).
        if swinging && switched {
            state.swing_switches.push((h, target, u.backswing_end));
            continue;
        }
        if t > tick && reached {
            // One ending after the next tick's update stays a switch: it turns after that
            // update (c-SEA-4: headhunter 38423, turned by the update of 289.996490).
            if switched && coming_update_time(state).is_some_and(|n| end > real_of(n)) {
                state.switch_checks.insert(h);
            }
            state.attack_checks.push((t, h, target));
            continue;
        }
        if !reached {
            // Out of reach the attack starts its chase anew, although it
            // already chases that target: a stop, and a new search at the
            // next update (SPEC-0019; c-SAK-1: footman 2 at 9419, footman 6
            // at 9425).
            let order_id = u
                .movement
                .filter(|m| m.order == (Order::Attack { target }))
                .map(|m| m.order_id);
            if let (Some(id), Some(pos)) = (order_id, position_of(state, target)) {
                stop_commit(state, h);
                order(state, h, Order::Attack { target }, id, pos);
            }
            continue;
        }
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(m) = u.movement.as_mut()
            && m.order == (Order::Attack { target })
        {
            m.target = at;
            m.faced = true;
            // A face movement is no chase: no renewal before the one after
            // the swing (c-RXD-1: creep 8 kept its place from 2083 to 2155).
            m.chase = Some(u32::MAX);
        }
    }
}

/// Unit `h`, its backswing over, faces `target`, taken in it, where that one is now, when it
/// is in reach. Whether it is.
pub(super) fn faced_after_swing(state: &mut State, h: u32, target: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    if !reaches(state, h, target) {
        return false;
    }
    let clock = state.move_clock;
    let at = match state.objects.get(&target) {
        Some(Object::Unit(u)) => u.movement.map(|m| absolute(m.position(clock), min)),
        _ => None,
    };
    let Some(at) = at.or_else(|| position_of(state, target)) else {
        return false;
    };
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
        && m.order == (Order::Attack { target })
    {
        m.target = at;
        m.faced = true;
        m.chase = Some(u32::MAX);
    }
    true
}

/// The target of unit `h`'s attack order, if it has one.
pub(super) fn attack_target(state: &State, h: u32) -> Option<u32> {
    match state.unit(Some(h))?.movement?.order {
        Order::Attack { target } => Some(target),
        _ => None,
    }
}

/// Whether unit `h` has an attack order.
pub(super) fn attacking(state: &State, h: u32) -> bool {
    state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| m.ordered() && matches!(m.order, Order::Attack { .. }))
}

/// Unit `h` attacks `better` instead of its target at once: no reaction
/// delay and no call for help; a walking attacker stops at once, and a
/// new goal after a swing still waits for the cooldown (SPEC-0019).
/// Whether it took the order.
pub(super) fn switch_target(state: &mut State, h: u32, better: u32) -> bool {
    let tick = state.ticks;
    let resume = state
        .unit(Some(h))
        .and_then(|u| u.attack)
        .and_then(|a| a.resume)
        .filter(|&r| r > tick);
    // Only a renewal still to come (a switch in the backswing); one that
    // passed is stale (c-RZJ-1: the Ogre Lord, standing, switched at 2352
    // and turned at once).
    let renew = state
        .unit(Some(h))
        .and_then(|u| {
            u.attack
                .and_then(|a| a.renew_at)
                .or(u.movement.and_then(|m| m.renew_at))
        })
        .filter(|&r| r > tick);
    let Some(at) = position_of(state, better) else {
        return false;
    };
    // A unit standing when it switches starts a new movement, as at a new
    // order: a stop commit now, its first update at the next update batch
    // (SPEC-0018; c-RZJ-1: the Ogre Lord switched at 2352, turned at
    // 2353), this tick's when that is still to come (c-SEA-4: the Blood Mage
    // at 199.010193).
    let standing = state
        .unit(Some(h))
        .is_some_and(|u| u.movement.is_none_or(|m| !m.walking));
    if standing {
        stop_commit(state, h);
    }
    freeze(state, h);
    // An attack-move keeps its order id.
    let order_id = state
        .unit(Some(h))
        .and_then(|u| {
            u.movement
                .map(|m| m.order_id)
                .or(u.attack.map(|a| a.order_id))
        })
        .unwrap_or(0);
    if !order(state, h, Order::Attack { target: better }, order_id, at) {
        return false;
    }
    // It searches for its new target at once (SPEC-0020, "A walk to a new target
    // clears the stamp"; c-SEA-4: ghoul 42460 at 276.704987).
    follow::hold_cleared(state, h);
    // A switch in a backswing: the check at its end is on the new target.
    if let Some(r) = resume {
        state.attack_checks.push((r, h, better));
        state.switch_checks.insert(h);
    }
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.goal_taken = true;
        if let Some(r) = renew {
            m.renew_at = Some(r);
            m.renew_stands = true;
        }
    }
    true
}

/// Whether unit `h`, attacking `current` on its own, takes `other` that
/// calls for help instead, by the rating of [`rating`] and then the
/// strictly nearer (SPEC-0048; SPEC-0019, "Checks while attacking").
fn prefers(state: &State, h: u32, current: u32, other: u32) -> bool {
    prefers_by(state, h, current, other, threat)
}

/// Whether unit `h`, attacking `current`, takes `other` when told that
/// `other` attacks some unit (SPEC-0027, step 5): by its rating, and one that
/// an Ensnare holds only within its reach (SPEC-0027, "The members' attack
/// targets"; c-SEA-4: beetle 39552 keeping 35710 at 230.000000). One on the AI's
/// move takes nothing it is offered (SPEC-0048, "An offer refused by the unit's order").
/// PROVISIONAL: the other orders of that rule are not tested here.
pub(super) fn notice_takes(state: &State, h: u32, current: u32, other: u32) -> bool {
    !state.unit(Some(h)).is_some_and(|u| u.entries.on_ai_move)
        && (!super::attack::held(state, h) || within_range(state, h, other))
        && prefers(state, h, current, other)
}

/// How far a unit that can be attacked again announces itself.
const ANNOUNCED: f32 = 1100.0;

/// Unit `h`, which can be attacked again, announces itself at queue time `at`
/// (SPEC-0019, "A unit that can be attacked again"; c-SEA-4: Blademaster 43647 at
/// 273.277649, taken by ghoul 42894, not by the five others on burrow 41919).
/// PROVISIONAL: built for the arrival of a Town Portal and of Mirror
/// Image, and only the members of an attack captain with a target take it.
pub(super) fn announced(state: &mut State, h: u32, at: u32) {
    let Some((owner, x, y, type_id)) = state.unit(Some(h)).map(|u| (u.owner, u.x, u.y, u.type_id))
    else {
        return;
    };
    let size = |state: &State, t: i32| {
        state
            .data
            .units
            .get(&t)
            .map_or(0.0, |d| real_of(d.collision))
    };
    let own = size(state, type_id);
    // Those within reach in the order of a call for help (c-SEA-4: 39515, 33702, 43329 and
    // 43213 at 305.279769).
    let near = state
        .units
        .iter()
        .copied()
        .filter(|&r| {
            state.unit(Some(r)).is_some_and(|u| {
                let (dx, dy) = (real_of(u.x) - real_of(x), real_of(u.y) - real_of(y));
                dx * dx + dy * dy <= ANNOUNCED * ANNOUNCED
            })
        })
        .collect();
    for r in call_order(state, near) {
        let told = state.unit(Some(r)).is_some_and(|u| {
            let Some(d) = state.data.units.get(&u.type_id) else {
                return false;
            };
            let (dx, dy) = (real_of(u.x) - real_of(x), real_of(u.y) - real_of(y));
            let far = dx * dx + dy * dy;
            let reach = real_of(d.acquire) + own + real_of(d.collision);
            u.alive
                && !u.hidden
                && !d.worker
                && !u.attack_removed
                && enemies(state, u.owner, owner)
                && far <= reach * reach
                && attack_target(state, r) != Some(h)
                && super::attack::weapon_for(state, u.type_id, Some(h)).is_some()
        });
        if !told {
            continue;
        }
        alert(state, r, at);
        if super::table::captain_member_call_takes(state, r, h) {
            // Its attack-move lies below the new attack, with its check timer
            // (c-SEA-4: 42894's checks at 273.387085 and 274.386932 on the timer of
            // 271.884827, its walk on and its check once the hero is hidden).
            let below = state.unit(Some(r)).and_then(|u| u.attack_move);
            super::table::captain_member_call_answered(state, r, h);
            set_attack_move(state, r, below);
        }
    }
}

/// [`prefers`] with the threat rating `threat`.
fn prefers_by(
    state: &State,
    h: u32,
    current: u32,
    other: u32,
    threat: fn(&State, u32, u32) -> u8,
) -> bool {
    let (Some(mine), Some(theirs)) = (
        rating(state, h, current, Some(current), threat),
        rating(state, h, other, Some(current), threat),
    ) else {
        return false;
    };
    // The strictly better key, else the strictly nearer; a tie keeps the
    // current target.
    theirs.0 < mine.0 || (theirs.0 == mine.0 && theirs.1 < mine.1)
}

/// The parts of the rating of SPEC-0048 that our games use, in its
/// order, each larger where the candidate ranks lower (a flag 0 or 1, the
/// level part 15 less the level).
type Key = [u8; 35];

/// The rating of enemy `other` by unit `h` (SPEC-0048) with `current` its
/// target, and the squared distance between their centres; `threat`
/// tells whom `other` attacks (0 `h`, 1 an ally of `h`, 2 else).
///
/// PROVISIONAL: the unidentified state of part 37 is taken as equal, and so are the roots
/// of part 1 and the wards of part 2; part 9 repeats part 5 or is equal
/// for all, so it changes no choice and is left out; Serpent Wards are
/// not done. Parts 31 and 38 rest on a state not identified and are left
/// out.
fn rating(
    state: &State,
    h: u32,
    other: u32,
    current: Option<u32>,
    threat: fn(&State, u32, u32) -> u8,
) -> Option<(Key, f32)> {
    let u = state.unit(Some(h))?;
    let o = state.unit(Some(other))?;
    let ud = state.data.units.get(&u.type_id);
    let od = state.data.units.get(&o.type_id);
    let collision = |d: Option<&crate::data::UnitType>| d.map_or(0.0, |d| real_of(d.collision));
    let (dx, dy) = (real_of(o.x) - real_of(u.x), real_of(o.y) - real_of(u.y));
    let distance = dx * dx + dy * dy;
    let range = real_of(super::attack::range_for(state, h, Some(other)));
    let reach = range + collision(ud) + collision(od);
    // In range by the path agents, their last commits (SPEC-0048; c-SAK-1:
    // gnoll 16, walking, took footman 2 at 4925, footman 3 162.06 from its
    // commit).
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let agent = |w: &super::Unit| w.movement.map_or([w.x, w.y], |m| absolute(m.origin, min));
    let (o_at, u_at) = (agent(o), agent(u));
    let (ax, ay) = (
        real_of(o_at[0]) - real_of(u_at[0]),
        real_of(o_at[1]) - real_of(u_at[1]),
    );
    let in_range = ax * ax + ay * ay <= reach * reach;
    let creep = rates_as_creep(state, h);
    // List C: units of computer players, and creeps of level 7 or more
    // (SPEC-0048, "Who rates matters"; c-SEA-4: ghoul 43414 at 176.008026).
    let big = if u.owner == super::creeps::CREEPS {
        ud.is_some_and(|d| d.level >= 7)
    } else {
        creep
    };
    // An illusion is no hero here (c-SAK-1, SPEC-0040).
    let hero = crate::data::is_hero(o.type_id) && o.illusion.is_none();
    // A big creep and a hero within its range + 150 (part 2; c-RZJ-1: the Ogre
    // Lord, range 100, kept no hero at 262 from the Paladin at 1307); for a computer
    // player's unit both sizes are added (part 6; c-SEA-4: ghoul 42894 at 273.277649).
    // PROVISIONAL: the switch `SetTargetHeroes` is taken to be on for the players;
    // creeps, for which it may be off, keep the limit without the sizes.
    let near_hero = big && hero && {
        let r = if u.owner < super::creeps::CREEPS {
            reach
        } else {
            range
        } + 150.0;
        distance <= r * r
    };
    // Whom `other` attacks: its attack, else the target of its attack
    // order, while that target lives.
    let target = o
        .attack
        .map(|a| a.target)
        .or(match o.movement.map(|m| m.order) {
            Some(Order::Attack { target }) => Some(target),
            _ => None,
        })
        .and_then(|t| state.unit(Some(t)).filter(|t| t.alive));
    let attacks_enemy = target.is_some_and(|t| enemies(state, u.owner, t.owner));
    // An illusion is no hero here either (c-SEA-4: 43590, 38455 and 43593 keep 42830,
    // which hits the Blademaster, at the call of 286.215973 against 42894, which hits
    // its image and has less life).
    let attacks_allied_hero = target.is_some_and(|t| {
        crate::data::is_hero(t.type_id)
            && t.illusion.is_none()
            && (t.owner == u.owner || state.setup.is_ally(u.owner, t.owner))
    });
    // A unit whose attack ability was removed attacks nobody (c-SBI-1: the
    // heroes without Aatk, left for grunt 4 by every creep).
    // Nor does a worker (the `Peon` classification), whatever its weapons
    // (c-SBI-1: the peon, below the grunts for the ogre; c-RXD-1: the
    // peasants alike).
    // Nor does a burrow with nobody inside, its attack off (c-SEA-4: beetle 39552
    // leaves the empty burrow 41919 for a peon at 270.899902).
    let disarmed = o.attack_removed || super::burrow::is_unarmed(state, other);
    let hits_rater = !disarmed
        && !od.is_some_and(|d| d.worker)
        && super::attack::weapon_for(state, o.type_id, Some(h)).is_some();
    // A stunned unit still counts as one that can attack (c-RXD-1,
    // c-RZH-1).
    // Nor does a hero arriving by its Town Portal, its order not over yet.
    let can_attack =
        !disarmed && state.arriving != Some(other) && od.is_some_and(|d| d.weapon.is_some());
    // Part 17: an attacker that poisons prefers one without its poison
    // (SPEC-0048, "Poison attackers"; c-SEA-4: murloc 36720 taking footman
    // 43219 over 42667 at 191.979813).
    let clock = real_of(state.move_clock);
    let poisons = super::table::poison_of(state, h).is_some()
        && !state
            .poisoned
            .get(&other)
            .is_some_and(|&until| real_of(until) > clock);
    let ensnared = o.entries.in_net(clock);
    let life = real_of(o.life.value());
    let rank = threat(state, h, other);
    // Part 23: the level of a neutral candidate, for a creep's rating
    // (c-SEA-4: footman 42667 taking nmrr 36788, level 2, over nmrl
    // 36818, level 1, at 180.513657).
    let level = if creep && o.owner >= 12 {
        15 - od.map_or(0, |d| d.level).clamp(0, 15) as u8
    } else {
        0
    };
    // The damage multiplier of its attack, for a unit of a computer player that
    // runs the melee AI (SPEC-0048, "Who rates matters"; c-SEA-4: ghoul 42894
    // leaves the burrow for peon 42556 at 268.442566).
    // PROVISIONAL: every computer player is taken to run it.
    let multiplier = (creep && u.owner < super::creeps::CREEPS).then(|| {
        super::attack::weapon_for(state, u.type_id, Some(other)).map_or(0.0, |w| {
            real_of(
                state
                    .combat
                    .multiplier(w.attack_type, od.and_then(|d| d.armor_type)),
            )
        })
    });
    let moves = od.is_some_and(|d| real_of(d.speed) > 0.0);
    let melee = multiplier.is_some();
    // Part 1: a creep asleep; its roots are not tested.
    let asleep = creep && super::creeps::sleeping(state, other);
    // Part 4: a summoned unit, an illusion not counted.
    let summoned = melee
        && !hero
        && o.owner < super::creeps::CREEPS
        && o.illusion.is_none()
        && od.is_some_and(|d| !d.worker && !d.building)
        && super::cast::is_summon_type(state, o.type_id);
    // Part 10: a siege weapon on an ally of fortified armour.
    let besieges = melee
        && target.is_some_and(|t| {
            (t.owner == u.owner || state.setup.is_ally(u.owner, t.owner))
                && state.data.units.get(&t.type_id).and_then(|d| d.armor_type) == Some(FORTIFIED)
        })
        && od
            .and_then(|d| d.weapon.as_ref())
            .is_some_and(|w| w.attack_type == SIEGE);
    // Part 11: a worker busy repairing or building (c-SEA-4: peon 42556 at
    // 268.442566).
    // PROVISIONAL: one that casts is left out.
    let worker = od.is_some_and(|d| d.worker);
    let busy = creep
        && worker
        && (state.repairs.at_work(other)
            || o.movement
                .is_some_and(|m| !m.walking && matches!(m.order, Order::Repair { .. })));
    // Part 39: the building's number, the higher the better.
    let current_in_range = current == Some(other) && in_range;
    let priority = if melee {
        building_priority(o.type_id, current_in_range, o.mana.value())
    } else {
        0
    };
    let less = |limit: f32| multiplier.is_some_and(|m| m < limit);
    let flags = [
        asleep,                                              // 1
        !near_hero && !multiplier.is_some_and(|m| m >= 0.7), // 2
        creep && o.owner >= 12,                              // 3
        summoned,                                            // 4
        attacks_enemy,                                       // 5
        !near_hero,                                          // 6
        !can_attack,                                         // 8
        melee && !besieges,                                  // 10
        creep && !busy,                                      // 11
        less(2.0) || multiplier.is_some() && moves,          // 12
        less(1.5) || multiplier.is_some() && moves,          // 13
        creep && !attacks_allied_hero,                       // 14
        creep && !hits_rater,                                // 15
        big && !(in_range && !near_hero),                    // 16
        creep && !poisons,                                   // 17
        creep && ensnared,                                   // 18
        less(2.0) || multiplier.is_some() && !moves,         // 19
        less(1.5) || multiplier.is_some() && !moves,         // 20
        big && (worker || life >= 100.0),                    // 21
        less(1.0),                                           // 22
        false,                                               // 23
        multiplier.is_some_and(|m| m <= 0.6),                // 24
        big && (worker || life >= 200.0),                    // 25
        big && (worker || life >= 300.0),                    // 26
        multiplier.is_some_and(|m| m <= 0.4),                // 27
        multiplier.is_some_and(|m| m <= 0.2),                // 28
        od.is_some_and(|d| d.armor_type == Some(FORTIFIED)), // 29
        od.is_none_or(|d| real_of(d.speed) <= 0.0),          // 30
        !hits_rater,                                         // 32
        !in_range,                                           // 33
        not_slower(state, h, other),                         // 34
        !(current == Some(other) && in_range),               // 35
        rank != 0,                                           // 36
        rank > 1,                                            // 37
        false,                                               // 39
    ];
    let mut key: Key = flags.map(u8::from);
    key[20] = level;
    key[34] = 10 - priority;
    // Ties go to the nearer by the path agents too (c-SBJ-1: ogre 4 took
    // the fleeing Death Knight at 12.918833, 260.3 from it by his agent).
    // The rater itself is where it is now (c-SEA-4: murloc 36788 at 194.609344,
    // walking, 153.67522 squared cells from the Blood Mage, 153.74380 from
    // footman 43219).
    let (tx, ty) = (
        real_of(o_at[0]) - real_of(u.x),
        real_of(o_at[1]) - real_of(u.y),
    );
    let tie = tx * tx + ty * ty;
    Some((key, tie))
}

/// The index of the armor type `fort` (`combat`).
const FORTIFIED: usize = 3;
/// The attack type of a siege weapon (`combat`).
const SIEGE: i32 = 3;

/// The rank of building type `type_id` as a target, 0 to 10 for the numbers 0 to 512 of
/// SPEC-0048 ("Building priorities"); `current` for the current target in range.
/// PROVISIONAL: an altar at work on a revival is not told apart.
fn building_priority(type_id: i32, current: bool, mana: u32) -> u8 {
    let id = type_id.to_be_bytes();
    match &id {
        b"halt" | b"oalt" | b"eate" | b"uaod" if current => 9,
        b"eden" | b"utom" | b"ovin" | b"hvit" => 8,
        b"emow" if real_of(mana) > 50.0 => 7,
        b"hhou" | b"otrb" | b"uzig" | b"uzg1" | b"uzg2" | b"emow" => 6,
        b"egol" | b"ugol" => 5,
        b"htow" | b"hkee" | b"hcas" | b"ogre" | b"ostr" | b"ofrt" | b"etol" | b"etoa" | b"etoe"
        | b"unpl" | b"unp1" | b"unp2" => 4,
        b"halt" | b"oalt" | b"eate" | b"uaod" => 3,
        b"hlum" | b"hwtw" | b"ofor" | b"edob" | b"ugrv" => 2,
        _ => 0,
    }
}

/// Whether unit `h` rates targets with the creeps' extra parts: a unit of
/// the neutral hostile player (SPEC-0019, "Target rating").
fn rates_as_creep(state: &State, h: u32) -> bool {
    // So does a unit of a computer player (SPEC-0048, "Who rates matters").
    state.unit(Some(h)).is_some_and(|u| {
        u.owner == super::creeps::CREEPS
            || state
                .setup
                .slots
                .get(u.owner as usize)
                .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER)
    })
}

/// Whether enemy `other` moves at least as fast as unit `h`: a slower one
/// ranks higher for a creep (SPEC-0048, part 34; c-RZJ-1: the creeps
/// took the Water Elemental, speed 220, over the Paladin, 270, at 1019).
fn not_slower(state: &State, h: u32, other: u32) -> bool {
    // Only creeps rate by speed (SPEC-0019, "Target rating").
    if !rates_as_creep(state, h) {
        return false;
    }
    let speed = |x: u32| {
        state
            .unit(Some(x))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(0.0, |t| real_of(t.speed))
    };
    speed(other) >= speed(h)
}

/// The units that can be targets, by x: (x, y, collision, owner,
/// structure, handle), and the widest collision among them.
struct Targets {
    list: Vec<(f32, f32, u32, i32, bool, u32)>,
    widest: f32,
}

impl Targets {
    fn new(state: &State) -> Targets {
        let mut list: Vec<(f32, f32, u32, i32, bool, u32)> = state
            .units
            .iter()
            .filter_map(|&h| match state.objects.get(&h) {
                // An invulnerable unit is no target (SPEC-0045).
                Some(Object::Unit(o))
                    if o.alive
                        && !o.hidden
                        && !super::cast::invulnerable(state, h)
                        && !super::cast::wind_walking(state, h) =>
                {
                    let data = state.data.units.get(&o.type_id);
                    let collision = data.map_or(0, |d| d.collision);
                    let structure = data.is_some_and(|d| d.building);
                    // Where its path agent was at its last commit (SPEC-0019;
                    // c-SAK-1: kobold 10 did not see footman 7 at 678).
                    let at = match o.movement {
                        Some(m) => {
                            absolute(m.origin, [state.world_bounds[0], state.world_bounds[1]])
                        }
                        _ => [o.x, o.y],
                    };
                    Some((
                        real_of(at[0]),
                        real_of(at[1]),
                        collision,
                        o.owner,
                        structure,
                        h,
                    ))
                }
                _ => None,
            })
            .collect();
        list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let widest = list.iter().map(|t| real_of(t.2)).fold(0.0f32, f32::max);
        Targets { list, widest }
    }

    /// At a check while unit `h` attacks `current` (SPEC-0019, "Checks
    /// while attacking"): the enemy it should attack instead, if any. The
    /// enemies within half its `acquire` and both collision sizes are
    /// rated with its target by [`rating`], then the strictly nearer; a
    /// tie keeps the target (SPEC-0048).
    fn better_than(&self, state: &State, h: u32, current: u32) -> Option<u32> {
        let u = state.unit(Some(h))?;
        let (owner, x, y) = (u.owner, real_of(u.x), real_of(u.y));
        let data = state.data.units.get(&u.type_id)?;
        let own = real_of(data.collision);
        // Half the acquisition range, or the longest range of its weapons
        // if that is more (c-RXR-1: troll headhunters, acquire 500 and
        // range 450, looked 450 and both collisions round them).
        let range = |w: &Option<crate::data::Weapon>| w.as_ref().map_or(0.0, |w| real_of(w.range));
        let half = (real_of(u.acquire_range.unwrap_or(data.acquire)) / 2.0)
            .max(range(&data.weapon))
            .max(range(&data.weapon2));
        let mut best = (current, rating(state, h, current, Some(current), threat)?);
        for &(ox, oy, collision, other_owner, _, other) in &self.list {
            if other == current || !enemies(state, owner, other_owner) {
                continue;
            }
            let limit = half + own + real_of(collision);
            let (dx, dy) = (ox - x, oy - y);
            if dx.abs() > limit || dy.abs() > limit || dx * dx + dy * dy > limit * limit {
                continue;
            }
            let Some(rated) = rating(state, h, other, Some(current), threat) else {
                continue;
            };
            // The strictly better key, else the strictly nearer; a tie
            // keeps the one found first (c-SEA-4: beetle 39552 takes peon 42626,
            // the last of four put out at one place, at 270.899902).
            let tie = rated.0 == best.1.0 && rated.1 == best.1.1 && best.0 != current;
            if rated.0 < best.1.0
                || (rated.0 == best.1.0 && rated.1 < best.1.1)
                || tie
                    && super::table::found_before(state, [x, y], limit, other, best.0) == Some(true)
            {
                best = (other, rated);
            }
        }
        (best.0 != current).then_some(best.0)
    }

    /// The enemy unit `h` takes within its acquisition range: the best
    /// [`rating`], then the nearer, then by y, x and handle (SPEC-0048).
    fn nearest_enemy(&self, state: &State, h: u32) -> Option<u32> {
        let Some(Object::Unit(u)) = state.objects.get(&h) else {
            return None;
        };
        let (owner, x, y) = (u.owner, real_of(u.x), real_of(u.y));
        let data = state.data.units.get(&u.type_id)?;
        // A worker takes no target of its own (c-SBI-1: the peon on hold
        // position, never acquiring).
        // Its range set by a script counts (SPEC-0030; c-SEA-4: the camp
        // trolls at 200).
        let mut acquire = u.acquire_range.unwrap_or(data.acquire);
        // One that cannot move takes targets in its weapon's range only.
        if super::attack::held(state, h) {
            acquire = super::attack::range_for(state, h, None);
        }
        if data.weapon.is_none() || real_of(acquire) <= 0.0 || u.attack_removed || data.worker {
            return None;
        }
        let reach = add(acquire, data.collision);
        let widest = self.widest;
        let from = self
            .list
            .partition_point(|t| t.0 < x - real_of(reach) - widest - 1.0);
        // A member on its captain's attack passes a sleeping creep over (c-SEA-4:
        // beetle 39552 by the trolls at 218.010000 and 218.510000).
        // PROVISIONAL: read on these checks.
        let member = u.entries.captain_point && u.attack_move.is_some();
        let fogged = owner < super::creeps::CREEPS && state.fog.size() != (0, 0);
        let mut best: Option<(Key, f32, f32, f32, u32)> = None;
        for &(ox, oy, collision, other_owner, _, other) in &self.list[from..] {
            let limit = real_of(add(reach, collision));
            // Plain reals here: the comparison is the same, and scanning
            // every pair in the engine arithmetic is slow.
            let (dx, dy) = (ox - x, oy - y);
            if dx > real_of(reach) + widest + 1.0 {
                break;
            }
            if dx.abs() > limit || dy.abs() > limit || !enemies(state, owner, other_owner) {
                continue;
            }
            if dx * dx + dy * dy > limit * limit {
                continue;
            }
            if member && state.unit(Some(other)).is_some_and(|o| o.creep.sleeping) {
                continue;
            }
            // One its player does not see is dropped (SPEC-0019, "Choice of target";
            // c-SEA-4: War Mill 43266 at the Crypt Lord's check of 261.402100).
            // PROVISIONAL: not for creeps, which take targets beyond the cells they
            // reveal by SPEC-0032 (c-RXD-1: turn 64).
            if fogged && !super::fog::unit_visible(state, other, owner) {
                continue;
            }
            let Some((key, distance)) = rating(state, h, other, None, threat) else {
                continue;
            };
            // The better key, then the nearer, then by y, x and handle.
            let rated = (key, distance, oy, ox, other);
            // Where the squares are kept, the one found first takes a tie (SPEC-0048).
            let before = best
                .filter(|b| b.0 == key && b.1 == distance)
                .and_then(|b| super::table::found_before(state, [x, y], limit, other, b.4));
            if best.is_none_or(|b| {
                before.unwrap_or((rated.0, rated.1, rated.2, rated.3) < (b.0, b.1, b.2, b.3))
            }) {
                best = Some(rated);
            }
        }
        best.map(|b| b.4)
    }
}

/// The target a building that attacks takes at its check: the best in its
/// range, or a better one than its `current`; one its player sees (c-SEA-4: not
/// the Crypt Lord in the fog at 243.717224, taken at 244.216187).
pub(super) fn standing_target(state: &State, h: u32, current: Option<u32>) -> Option<u32> {
    let owner = state.unit(Some(h))?.owner;
    let mut targets = Targets::new(state);
    targets
        .list
        .retain(|t| super::fog::unit_visible(state, t.5, owner));
    match current {
        Some(current) => targets.better_than(state, h, current),
        None => targets.nearest_enemy(state, h),
    }
}

/// What enemy `other` does as unit `h` rates it (SPEC-0019, "Choice of
/// target"): 0 when it attacks `h`, 1 when it attacks another unit of
/// `h`'s player or an ally, 2 when it attacks nobody (an attack-move
/// without a target counts as nobody).
/// [`threat`] counting only an attack under way (a swing), not an order,
/// and not that of a stunned unit (c-RZH-1: creep 8, stunned by the Storm
/// Bolt of 943, no threat at 989).
fn swing_threat(state: &State, h: u32, other: u32) -> u8 {
    let tick = state.ticks;
    if state
        .unit(Some(other))
        .is_some_and(|o| o.attack.is_some() && o.stunned_until.is_none_or(|t| tick >= t))
    {
        threat(state, h, other)
    } else {
        2
    }
}

fn threat(state: &State, h: u32, other: u32) -> u8 {
    let Some(o) = state.unit(Some(other)) else {
        return 2;
    };
    // One casting attacks nobody (c-SEA-4: troll 35710, its Ensnare begun, at
    // the call of 220.575348).
    if o.casting.is_some() {
        return 2;
    }
    // A stunned unit's attack is disabled: no threat (c-RZH-1: creep 8,
    // stunned by the Storm Bolt, at the hero's check of 1003).
    if o.stunned_until.is_some_and(|t| state.ticks < t) {
        return 2;
    }
    let target = o
        .attack
        .map(|a| a.target)
        .or(match o.movement.map(|m| m.order) {
            Some(Order::Attack { target }) => Some(target),
            _ => None,
        })
        .or_else(|| super::burrow::target(state, other));
    // Only while that attack goes on: a target that died counts as none
    // (c-RXR-1: rifleman 7 after its kill of grunt 13, rated at 6420).
    let Some(target) = target.filter(|&t| state.unit(Some(t)).is_some_and(|t| t.alive)) else {
        return 2;
    };
    if target == h {
        return 0;
    }
    let mine = state.unit(Some(h)).map(|u| u.owner);
    let theirs = state.unit(Some(target)).map(|t| t.owner);
    match (mine, theirs) {
        (Some(a), Some(b)) if a == b || state.setup.is_ally(a, b) => 1,
        _ => 2,
    }
}

/// The target unit `h` took on its own and may leave for a better one that a
/// call offers it.
fn own_target(state: &State, h: u32) -> Option<u32> {
    let tick = state.ticks;
    let now = real_of(state.event_time.unwrap_or_else(|| state.timers.time()));
    let u = state.unit(Some(h))?;
    let target = match (u.attack, u.movement) {
        // Also a swing of an attack-move waiting for its cooldown: the
        // unit has that target (c-SAK-1: the Mountain King switched at
        // the call of 3689).
        (Some(a), _) if a.order_id == 0 || u.attack_move.is_some() => a.target,
        // Also one chasing on an attack-move (c-RZH-1: footmen 1 and 3
        // took creep 9 at footman 5's call in 989).
        (None, Some(m)) if m.order_id == 0 || u.attack_move.is_some() => match m.order {
            Order::Attack { target } => target,
            _ => return None,
        },
        _ => return None,
    };
    (u.alive
        && real_of(u.backswing_end) <= now
        && !u.paused
        && !u.creep.returning
        // Nor one whose return in progress is beyond its distance
        // (SPEC-0030; c-SAK-1: gnoll 17 kept footman 4 at gnoll 16's
        // call in 6131).
        && super::creeps::may_answer(state, u)
        && u.wind_walk.is_none_or(|w| !w.invisible(tick))
        && u.casting.is_none()
        && u.stunned_until.is_none_or(|t| tick >= t))
    .then_some(target)
}

/// Whether creep `h` leaves the target it took on its own for `enemy`, which
/// a camp mate's call offers it: by its rating (SPEC-0048; c-SEA-4: murloc
/// 36720 at 191.979813, 36818 and 36758 keeping theirs).
pub(super) fn call_takes(state: &State, h: u32, enemy: u32) -> bool {
    own_target(state, h).is_some_and(|c| c != enemy && prefers(state, h, c, enemy))
}

/// What a missile's impact adds to CallForHelp for its call (SPEC-0019).
pub(super) const IMPACT_REACH: f32 = 150.0;
/// Seconds after a call for help in which the caller makes no other.
const CALL_COOLDOWN: f32 = 3.0;
/// The radius of the call of a computer player's damaged unit (SPEC-0019).
const COMPUTER_CALL_RADIUS: f32 = 900.0;
/// A creep calls at most once in 0.5 s (SPEC-0030; c-RZJ-1: creep 9).
pub(super) const CREEP_CALL_COOLDOWN: f32 = 0.5;
/// How far a remembered attacker of a call for help is taken.
const REMEMBERED_REACH: f32 = 2000.0;

/// The hit of `attacker` on `victim` (SPEC-0019, "Retaliation and call
/// for help"): an idle victim acquires the attacker whatever the distance,
/// and so do the idle units within `CallForHelp` and a little of it that
/// answer its call, in the order of the grid of "Order of the
/// responders" and in a chain, each answering unit calling in turn; all of
/// them wait
/// their reaction delay from this tick, the victim drawing first.
///
/// PROVISIONAL: only units with a weapon answer, workers (`peon`) never;
/// the area is a circle round the victim's centre (its exact shape is
/// open); only hits of weapons call for help, not scripted damage.
pub(super) fn retaliate(
    state: &mut State,
    victim: u32,
    attacker: u32,
    impact: Option<([u32; 2], f32)>,
) {
    super::table::item_effect_hit(state, victim);
    if hostile(state, victim, attacker) {
        let at = state.event_time.unwrap_or_else(|| state.timers.time());
        super::burrow::told(state, victim, attacker, at, at);
        super::burrow::hit(state, victim, attacker, at);
        alert(state, victim, at);
        super::cast::hit_answered(state, victim, attacker, at);
    }
    retaliate_hit(state, victim, attacker, impact);
    // The creeps the hit wakes round its victim, each after the one before:
    // its watches, its attack on the attacker, the draw of its delay.
    for h in std::mem::take(&mut state.camp_woken) {
        super::creeps::woken(state, h);
        let Some(at) = position_of(state, attacker) else {
            continue;
        };
        if !order(state, h, Order::Attack { target: attacker }, 0, at) {
            continue;
        }
        state.call_acquired.push(h);
        super::table::call_answered(state, h);
        let delay = mul(
            state.game_random[REACTION].fraction(),
            state.combat.reaction_delay,
        );
        let now = state.event_time.unwrap_or_else(|| state.timers.time());
        react_until(state, h, add(now, delay));
        super::creeps::enter_fight(state, h, state.move_clock);
    }
}

/// The enemy step of attack captain `key` at the call of its member hit by
/// `attacker` (SPEC-0027, step 1a).
fn captain_call_step(state: &mut State, key: i32, attacker: u32, at: u32) {
    // After a switch the player's hero-spell check runs 0.001 s later:
    // a member hero with Flame Strike ready casts it on the attacker
    // (SPEC-0039, "Flame strike ordered by a computer player's hero
    // AI"; c-SEA-4: the Blood Mage on 36818 at 181.102432).
    // PROVISIONAL: what starts the check and its tests are not read.
    // Every call runs it, also with an enemy offered before (SPEC-0027;
    // c-SEA-4: 36758 at 191.241348, taken by 42667).
    if super::table::captain_flees(state, key, at) {
        return;
    }
    // On its way home and there already, with half its members inside, it takes the enemy.
    super::table::captain_retreats_end(state, Some(key), Some(at));
    state.table.attack_offered.remove(&(key, attacker));
    if super::table::captain_enemy_step(state, key, attacker, at)
        && let Some(point) = position_of(state, attacker)
    {
        let members = state
            .table
            .attack_members
            .get(&key)
            .cloned()
            .unwrap_or_default();
        for m in members {
            if !state
                .unit(Some(m))
                .is_some_and(|u| u.alive && crate::data::is_hero(u.type_id))
            {
                continue;
            }
            state.table.ai_spell_order = true;
            let cast = super::cast::point_order(state, m, "flamestrike", point) == Some(true);
            state.table.ai_spell_order = false;
            if cast {
                state.ai_spell_casters.insert(m);
                break;
            }
        }
    }
}

/// What a call for help still has to do: the units it reached in their order (`called`),
/// those of them that may take the attacker by their captain's rules, and whether the AI
/// knows of it already.
#[derive(Clone, Debug, Default)]
pub struct CallLeft {
    owner: i32,
    attacker: u32,
    called: Vec<u32>,
    /// The count of those that had their turn.
    done: usize,
    taking: Vec<u32>,
    reported: bool,
}

/// The first `count` units of the call answer; what is left of it.
fn call_answers(state: &mut State, mut call: CallLeft, count: usize) -> CallLeft {
    let end = call.called.len().min(call.done + count);
    for h in call.called[call.done..end].to_vec() {
        // The first building or worker reached tells the AI at its turn (SPEC-0027, "An
        // enemy at the base: which captain goes"; c-SEA-4: Blacksmith 41864 at
        // 247.060272; peon 43046 at 284.116791, after headhunter 38423's answer and
        // before that of 37960).
        if !call.reported && super::base::reports(state, call.owner, h) {
            call.reported = true;
            super::base::reported(state, call.owner, call.attacker, &call.called);
        }
        if call.taking.contains(&h)
            && super::table::captain_member_call_takes(state, h, call.attacker)
        {
            super::table::captain_member_call_answered(state, h, call.attacker);
        }
    }
    call.done = end;
    call
}

/// The step a weapon hit's call left for after the victim's flee order
/// (c-SEA-4: ghoul 42460 hit by troll 35710 at 231.717178, 96488 .. 96505
/// for its flee, then its captain's step onto the troll).
pub(super) fn call_step_left(state: &mut State) {
    if let Some(call) = state.table.call_left.take() {
        let all = call.called.len();
        call_answers(state, call, all);
    }
    if let Some((key, attacker, at)) = state.table.call_step.take() {
        captain_call_step(state, key, attacker, at);
    }
}

/// Member `victim` of an attack captain's group, hit by `attacker`, takes it ahead of
/// what its Spiked Carapace returns; its call comes after that (c-SEA-4: the Crypt Lord
/// hit by image 40483 at 307.739591, its records 122797 .. 122801 before the step of the
/// Orc captain, ghoul 43414 keeping its target).
pub(super) fn victim_takes(state: &mut State, victim: u32, attacker: u32) {
    if flees(state, victim) {
        return;
    }
    state.table.victim_first = true;
    retaliate_hit(state, victim, attacker, None);
    state.table.victim_first = false;
}

fn retaliate_hit(state: &mut State, victim: u32, attacker: u32, impact: Option<([u32; 2], f32)>) {
    let tick = state.ticks;
    let (Some(v), Some(a)) = (state.unit(Some(victim)), state.unit(Some(attacker))) else {
        return;
    };
    let (owner, x, y, at) = (v.owner, real_of(v.x), real_of(v.y), [a.x, a.y]);
    if !enemies(state, owner, a.owner) {
        return;
    }
    // An attacker that cannot be hurt is no target: no answer, no call
    // (c-SBX-1: the ogre hit by a raised kobold at 3.91995).
    // PROVISIONAL: read for a script invulnerability.
    if state
        .unit(Some(attacker))
        .is_some_and(|a| a.script_invulnerable)
    {
        return;
    }
    // A creep on its flight keeps its move: no answer, no call, no zone
    // check (c-SCA-1: the turtle hit at 24.511887, hub #14).
    if state
        .unit(Some(victim))
        .is_some_and(|u| u.entries.flight_part.is_some() && u.movement.is_some_and(|m| m.ordered()))
    {
        return;
    }
    // A sleeping creep wakes in this tick with the sleeping creeps near it,
    // and answers; one going home does not answer (SPEC-0030).
    super::creeps::wake_on_hit(state, victim);
    // A unit that cannot attack, with no order, runs from its attacker:
    // order 851983 to the point 300 straight away from it, ended on
    // arrival; hits on the way give no new order (c-SBJ-1: the Crypt Lord
    // at 10.489942, and again at log 2625).
    // PROVISIONAL: the condition is read for one unit, a hero of a player
    // without its attack ability and with no order.
    if flees(state, victim) {
        let dx = sub(x.to_bits(), at[0]);
        let dy = sub(y.to_bits(), at[1]);
        let len = sqrt(add(mul(dx, dx), mul(dy, dy)));
        if real_of(len) > 0.0 {
            let k = div(FLEE.to_bits(), len);
            let point = [add(x.to_bits(), mul(dx, k)), add(y.to_bits(), mul(dy, k))];
            if point_order(state, victim, "attack", point) {
                super::table::flee_ordered(state, victim);
            }
        }
        return;
    }
    // A creep standing with no target and no order of its own, hit by an
    // attacker its guard check gave up (one it cannot act against), runs:
    // a move to the point its attacker's weapon range + 100 straight away
    // from it (c-SCA-1: the turtle at 22.537218, 600 from the archer on the
    // high ground, hub #14).
    // PROVISIONAL: "cannot act against" is read as the give-up's target.
    // So does one hit by an attacker it fled from less than 10 s ago (c-SCA-1:
    // the turtle at 53.818638, its flight of 44.865 remembered, hub #14).
    let hit_at = state.event_time.unwrap_or_else(|| state.timers.time());
    if state.unit(Some(victim)).is_some_and(|u| {
        u.alive
            && u.owner == super::creeps::CREEPS
            && u.attack.is_none()
            && u.movement.is_none_or(|m| !m.ordered())
            && (u.entries.given_up_on == Some(attacker)
                || u.creep
                    .fled_from
                    .is_some_and(|(a, until)| a == attacker && real_of(hit_at) < real_of(until)))
    }) {
        let reach = state
            .unit(Some(attacker))
            .and_then(|a| state.data.units.get(&a.type_id))
            .and_then(|t| t.weapon.as_ref())
            .map_or(FLEE, |w| real_of(w.range) + 100.0);
        let dx = sub(x.to_bits(), at[0]);
        let dy = sub(y.to_bits(), at[1]);
        let len = sqrt(add(mul(dx, dx), mul(dy, dy)));
        if real_of(len) > 0.0 {
            let k = div(reach.to_bits(), len);
            let point = [add(x.to_bits(), mul(dx, k)), add(y.to_bits(), mul(dy, k))];
            if point_order(state, victim, "move", point) {
                super::table::creep_flight_ordered(state, victim);
            }
        }
        // It remembers the attacker it fled from for 10 s (c-SCA-1: the
        // archer from 22.537 to 32.530, hub #14).
        let hit = state.event_time.unwrap_or_else(|| state.timers.time());
        if let Some(Object::Unit(u)) = state.objects.get_mut(&victim) {
            u.creep.fled_from = Some((attacker, add(hit, FLED_MEMORY.to_bits())));
        }
        return;
    }
    // Hits of an attacker it fled from less than 10 s ago get no answer:
    // no acquisition, no chase, whatever its order (c-SCA-1: the turtle on
    // its way home, hit at 51.950 inside the memory of its flight of
    // 44.865, answered the hit of 38.690 after the first one ran out, hub
    // #14).
    let hit = state.event_time.unwrap_or_else(|| state.timers.time());
    if state.unit(Some(victim)).is_some_and(|u| {
        u.creep
            .fled_from
            .is_some_and(|(a, until)| a == attacker && real_of(hit) < real_of(until))
    }) {
        return;
    }
    // A hero in Bladestorm, its own checks off and with no order, is
    // given an attack-move to the point 300 straight away from its
    // attacker, as a fleeing unit's (c-SBW-1: the Blademaster hit by
    // kobold 4 at 4.729896, to (-7.668, 333.340), 11 parts and a walk, hub
    // #10).
    // PROVISIONAL: the condition read for one case.
    if state.bladestorms.iter().any(|b| b.hero() == victim)
        && state
            .unit(Some(victim))
            .is_some_and(|u| u.checks_off && u.movement.is_none() && u.attack.is_none())
    {
        let dx = sub(x.to_bits(), at[0]);
        let dy = sub(y.to_bits(), at[1]);
        let len = sqrt(add(mul(dx, dx), mul(dy, dy)));
        if real_of(len) > 0.0 {
            let k = div(FLEE.to_bits(), len);
            let point = [add(x.to_bits(), mul(dx, k)), add(y.to_bits(), mul(dy, k))];
            if point_order(state, victim, "attack", point) {
                super::table::attack_point_ordered(state, victim);
            }
        }
        return;
    }
    // A unit in its backswing takes the target only for show: no attack,
    // no draw; it acquires at its check after the backswing (c-RXR-1:
    // trolls 16 and 18 in 3689 and 3713).
    let now = real_of(state.event_time.unwrap_or_else(|| state.timers.time()));
    let swinging_back = |u: &super::Unit| real_of(u.backswing_end) > now;
    let answers = |h: u32| match state.objects.get(&h) {
        // A hero hidden by its Mirror Image hears no call (c-SEA-4: 43647, burrow 41919
        // hit beside it at 274.958984).
        _ if super::cast::mirror_away(state, h) => false,
        // An Orc Burrow has its own attack (SPEC-0055; c-SEA-4: 41919, hit by
        // beetle 43808 at 255.647415).
        Some(Object::Unit(u)) if super::burrow::is_burrow(u.type_id) => false,
        // One that took the attacker in its own response to the same pass
        // answers its call again (c-RZJ-1: footman 7 at 12.909923).
        Some(Object::Unit(u)) if state.reacquire.contains(&h) => u.alive,
        Some(Object::Unit(u)) => {
            u.alive
                // Not one walking invisible (SPEC-0040; c-SAK-1: the
                // Blademaster hit nothing).
                && u.wind_walk.is_none_or(|w| !w.invisible(tick))
                && !swinging_back(u)
                && !u.paused
                // Nor an ensnared one (SPEC-0050; c-SEA-4: ghoul 42460, no
                // target taken while ensnared from 173.498245).
                && !u.entries.in_net(f32::from_bits(state.move_clock))
                && !u.creep.sleeping
                // One on its way home answers within MaxGuardDistance of it
                // (SPEC-0030).
                && super::creeps::may_answer(state, u)
                && u.attack.is_none()
                // Idle, or walking an attack-move with no target (SPEC-0019,
                // "Spell damage"; c-RZJ-1: footmen 2, 5, 6 and 7 at 788).
                && (walking_attack_move(u)
                    || (u.attack_move.is_none()
                        && (u.movement.is_none_or(|m| !m.ordered() || m.going_back())
                            || u.creep.homebound)))
                // Nor one whose attack ability was removed (c-SBI-1: the heroes
                // at grunt 4's call of 1.799998).
                && !u.attack_removed
                && u.casting.is_none()
                && u.stunned_until.is_none_or(|t| state.ticks >= t)
                && state
                    .data
                    .units
                    .get(&u.type_id)
                    .is_some_and(|t| t.weapon.is_some() && !t.worker)
        }
        _ => false,
    };
    // A unit in its backswing after a kill answers by recording the
    // attacker only: its acquired-target event fires, its attack waits for
    // the check after the backswing (SPEC-0019, "During such a backswing";
    // c-SAK-1: gnoll 17 at 4766).
    let records = |h: u32| match state.objects.get(&h) {
        _ if super::cast::mirror_away(state, h) => false,
        Some(Object::Unit(u)) => {
            u.alive
                && swinging_back(u)
                && u.wind_walk.is_none_or(|w| !w.invisible(tick))
                && !u.paused
                && !u.creep.sleeping
                && super::creeps::may_answer(state, u)
                // Its attack over with its target's death (c-SAK-1: footmen
                // 2 and 4 at 6072, ogre 13 dead at 6052).
                && u.attack.is_none_or(|a| state.unit(Some(a.target)).is_none_or(|t| !t.alive))
                // Nor one going on to a live target (c-SAK-1: footmen 2 and
                // 6 on kobold 10 at 9397, swinging back from a hit on it).
                && u.movement.is_none_or(|m| match m.order {
                    Order::Attack { target } => {
                        state.unit(Some(target)).is_none_or(|t| !t.alive)
                    }
                    _ => true,
                })
                // Nor one whose attack ability was removed (c-SBI-1: the heroes
                // at grunt 4's call of 1.799998).
                && !u.attack_removed
                && u.casting.is_none()
                && u.stunned_until.is_none_or(|t| state.ticks >= t)
                && state
                    .data
                    .units
                    .get(&u.type_id)
                    .is_some_and(|t| t.weapon.is_some() && !t.worker)
        }
        _ => false,
    };
    // A unit attacking a target it took on its own answers by switching to
    // the attacker at once when its checks would rate the attacker better
    // (c-RXR-1: troll 16, chasing rifleman 7 far away, took footman 4 in
    // range at the call of grunt 14 in 827).
    let current = |h: u32| own_target(state, h).filter(|&t| t != attacker);
    // An attack-move's target counts as a threat only while its attack is
    // under way (c-RZH-1: creep 8, chasing a footman, rated below creep 9,
    // which hit footman 5).
    let switches = |h: u32| {
        current(h).is_some_and(|c| {
            if state.unit(Some(h)).is_some_and(|u| u.attack_move.is_some()) {
                prefers_by(state, h, c, attacker, swing_threat)
            } else {
                prefers(state, h, c, attacker)
            }
        })
    };
    // The victim calls whatever it is doing (in `c-RXR-1` the troll
    // headhunters answered grunt 12, which was attacking, in tick 688),
    // then each unit that answers calls in turn, in the order of the grid
    // (SPEC-0019, "Order of the responders").
    // A call starts a 3.0 s timer of the victim; while it runs, damage to
    // it makes no call (c-RXR-1: grunt 13 in 4823); a creep's runs 0.5 s.
    // A missile's impact calls instead, round the impact point, with
    // CallForHelp + 150 and no timer (SPEC-0019; test RZG). A unit is
    // reached when its centre is within the radius plus its collision
    // size (c-RXR-1, 6479: trolls at 611.1 in, 635.2 out).
    // A creep's call at an impact is held by its timer and starts it as
    // any other (SPEC-0030; c-RZJ-1: the Ogre Lord at the Archmage's
    // missile in 5917, no call of his at 5975).
    let creep_victim = state
        .unit(Some(victim))
        .is_some_and(|v| v.owner == super::creeps::CREEPS);
    let calls = !state.victim_only
        && ((impact.is_some() && !creep_victim)
            || state
                .unit(Some(victim))
                .is_some_and(|v| now >= real_of(v.call_until)));
    let (x, y) = impact.map_or((x, y), |(p, _)| (real_of(p[0]), real_of(p[1])));
    // A computer player's unit calls within 900 (SPEC-0019, "Reach";
    // c-SEA-4: the Blood Mage at 187.878342 reaching footman 41519 at 868.9).
    let computer = state.unit(Some(victim)).is_some_and(|v| {
        v.owner < super::creeps::CREEPS
            && state
                .setup
                .slots
                .get(v.owner as usize)
                .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER)
    });
    let own_radius = if computer && impact.is_none() {
        COMPUTER_CALL_RADIUS
    } else {
        real_of(state.combat.call_for_help)
    };
    let radius = own_radius + impact.map_or(0.0, |(_, area)| area);
    let call_radius = real_of(state.combat.call_for_help);
    let reach_of = |u: &super::Unit, first: bool| {
        (if first { radius } else { call_radius })
            + state
                .data
                .units
                .get(&u.type_id)
                .map_or(0.0, |t| real_of(t.collision))
    };
    let mut responders = vec![victim];
    let mut reached = vec![victim];
    // The units the victim's own call reaches.
    let mut called = Vec::new();
    let mut next = 0;
    while next < responders.len() {
        if !calls {
            break;
        }
        let (cx, cy) = match state.unit(Some(responders[next])) {
            Some(c) if next > 0 => (real_of(c.x), real_of(c.y)),
            _ => (x, y),
        };
        let first = next == 0;
        next += 1;
        // PROVISIONAL: no chain of calls (c-RXR-1, 6479; test RZG).
        if !first {
            break;
        }
        // Every unit the call reaches remembers the attacker.
        let told: Vec<u32> = state
            .units
            .iter()
            .copied()
            .filter(|&h| {
                let Some(Object::Unit(u)) = state.objects.get(&h) else {
                    return false;
                };
                let (dx, dy) = (real_of(u.x) - cx, real_of(u.y) - cy);
                u.alive
                    && h != attacker
                    && dx * dx + dy * dy <= reach_of(u, first) * reach_of(u, first)
                    && state.setup.helps(u.owner, owner)
            })
            .collect();
        reached.extend(&told);
        called = told;
        let near: Vec<u32> = state
            .units
            .iter()
            .copied()
            .filter(|&h| {
                let Some(Object::Unit(u)) = state.objects.get(&h) else {
                    return false;
                };
                let (dx, dy) = (real_of(u.x) - cx, real_of(u.y) - cy);
                h != attacker
                    && !responders.contains(&h)
                    && dx * dx + dy * dy <= reach_of(u, first) * reach_of(u, first)
                    && state.setup.helps(u.owner, owner)
                    && (answers(h) || switches(h) || records(h))
            })
            .collect();
        responders.extend(call_order(state, near));
    }
    // The group relays a hit only when its victim is engaged: it has a
    // target or takes the attacker (c-SAK-1: gnoll 16, walking home, made
    // no relay at its zero hit of 3620; kobold 10 did at 1745).
    let engaged = answers(victim)
        || switches(victim)
        || state.unit(Some(victim)).is_some_and(|v| {
            v.attack.is_some()
                || v.movement
                    .is_some_and(|m| matches!(m.order, Order::Attack { .. }))
        });
    if state.call_only || (!answers(victim) && !switches(victim) && !records(victim)) {
        responders.remove(0);
    }
    // The victim's own call comes after its group's (c-SAK-1: at 1025
    // kobold 8 called after members 9 to 14).
    let keep = usize::from(responders.first() == Some(&victim));
    let own_call = responders.split_off(keep);
    // The calls of the victim's group answer as its own does, member by
    // member (SPEC-0030; c-SAK-1: creeps 14, 16 and 18 took footman 2 at
    // his hit on kobold 8 in 1025).
    if engaged {
        for m in relay_callers(state, victim, now) {
            let Some(mu) = state.unit(Some(m)) else {
                continue;
            };
            let (cx, cy) = (real_of(mu.x), real_of(mu.y));
            let near: Vec<u32> = state
                .units
                .iter()
                .copied()
                .filter(|&h| {
                    let Some(Object::Unit(u)) = state.objects.get(&h) else {
                        return false;
                    };
                    let (dx, dy) = (real_of(u.x) - cx, real_of(u.y) - cy);
                    h != attacker
                        && !responders.contains(&h)
                        && dx * dx + dy * dy <= reach_of(u, false) * reach_of(u, false)
                        && state.setup.helps(u.owner, owner)
                        && (answers(h) || switches(h) || records(h))
                })
                .collect();
            responders.extend(call_order(state, near));
        }
    }
    let own_call: Vec<u32> = own_call
        .into_iter()
        .filter(|h| !responders.contains(h))
        .collect();
    responders.extend(own_call);
    let recording: Vec<u32> = responders.iter().copied().filter(|&h| records(h)).collect();
    let switching: Vec<u32> = responders
        .iter()
        .copied()
        .filter(|&h| switches(h))
        .collect();
    // The members of an attack captain's group reached answer before its own
    // step with the attacker (SPEC-0027; c-SEA-4: the Crypt Lord, 43414, 33702
    // and 42894 onto troll 39916 at 220.575348).
    // PROVISIONAL: before the other units' answers, no case of both read.
    // The one hit answers first, before those it calls (c-SEA-4: Blademaster 43647 at
    // 288.867310, then its image 37960 and headhunter 40122 onto ghoul 42830).
    let mut called = call_order(state, called);
    called.sort_by_key(|&h| h != victim);
    let told_at = state.event_time.unwrap_or_else(|| state.timers.time());
    // The victim alone, ahead of its call (`victim_takes`).
    if state.table.victim_first {
        if called.first() == Some(&victim)
            && !responders.contains(&victim)
            && super::table::captain_member_call_takes(state, victim, attacker)
        {
            alert(state, victim, told_at);
            super::table::captain_member_call_answered(state, victim, attacker);
        }
        return;
    }
    for &h in &called {
        alert(state, h, told_at);
    }
    // A weapon hit's victim takes the attacker before the damage; the units it calls
    // answer after its choice to move away (SPEC-0027, "Place in the hit"; c-SEA-4:
    // Blademaster 43647 hit by the Crypt Lord at 303.059885, his move away 121101 .. 121118
    // before the answers of 43593, 38455, 43590 and 38423).
    let first = usize::from(called.first() == Some(&victim));
    let taking: Vec<u32> = called
        .iter()
        .copied()
        .filter(|h| !responders.contains(h))
        .collect();
    let left = CallLeft {
        owner,
        attacker,
        called,
        done: 0,
        taking,
        reported: !(computer && calls),
    };
    if state.table.call_step_waits {
        let rest = call_answers(state, left, first);
        state.table.call_left = Some(rest);
    } else {
        let all = left.called.len();
        call_answers(state, left, all);
    }
    if calls
        && (impact.is_none() || creep_victim)
        && let Some(Object::Unit(v)) = state.objects.get_mut(&victim)
    {
        // A computer player's units as the creeps (SPEC-0019; c-SEA-4: the
        // members' calls of 170 .. 200).
        let cooldown = if v.owner == super::creeps::CREEPS || computer {
            CREEP_CALL_COOLDOWN
        } else {
            CALL_COOLDOWN
        };
        v.call_until = (now + cooldown).to_bits();
        // A captain's member's call runs its captain's enemy step with the
        // attacker (SPEC-0027, step 1a; c-SEA-4: footman 41519 hit by murloc
        // 36818 at 181.102432).
        if let Some(key) = super::table::captain_key(state, victim)
            && key >= super::table::ATTACK_CAPTAIN
            && state
                .table
                .attack_members
                .get(&key)
                .is_some_and(|m| m.contains(&victim))
        {
            let at = state.timers.time();
            // A weapon hit's victim flees before the step.
            if state.table.call_step_waits {
                state.table.call_step = Some((key, attacker, at));
            } else {
                captain_call_step(state, key, attacker, at);
            }
        }
    }
    // The other members of the victim's group try their own calls, whether
    // the victim's call was made or not (SPEC-0030, "Groups").
    let relayed = engaged && relay(state, victim, attacker, now, &mut reached);
    let calls = calls || relayed;
    if calls {
        for &h in &reached {
            // The victim itself stores nothing; the others store the
            // attacker within 2000 of them (c-SAK-1: footman 4 kept
            // kobold 19 from footman 2's calls, not kobold 10, who hit
            // footman 4 himself).
            // PROVISIONAL: the positions of that test.
            // Nor a unit under a direct order of its own, a move as an
            // attack (c-SBG-1: ogre 3, walking its script move at the
            // clap's call of 2.9, took no remembered target at 8.83).
            // Nor a creep casting its spell (c-SEA-4: troll 40642 on its Ensnare
            // order, no remembered target at its check of 173.722778).
            let direct = state.unit(Some(h)).is_some_and(|u| {
                u.casting.is_some()
                    || u.attack_move.is_none()
                        && u.movement.is_some_and(|m| m.ordered() && m.order_id != 0)
            });
            if h == victim
                || direct
                || !state
                    .unit(Some(h))
                    .zip(state.unit(Some(attacker)))
                    .is_some_and(|(u, a)| {
                        let (dx, dy) = (real_of(a.x) - real_of(u.x), real_of(a.y) - real_of(u.y));
                        dx * dx + dy * dy <= REMEMBERED_REACH * REMEMBERED_REACH
                    })
            {
                continue;
            }
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.remembered = Some(attacker);
            }
        }
    }
    // The creeps a call reaches, and the creep hit, restart a return in
    // progress (SPEC-0030).
    let when = state.event_time.unwrap_or_else(|| state.timers.time());
    if calls {
        for &h in &reached {
            super::creeps::restart_return(state, h, when);
        }
    }
    // The creeps a call reaches may cast their spells at the attacker
    // (SPEC-0047; c-RZJ-1: the Ogre Lord at 2424, creep 9 hit by footman
    // 4).
    if calls {
        for &h in &reached {
            if h != victim {
                super::creeps::consider_spell(state, h, victim, attacker, None);
            }
        }
    }
    if impact.is_none() {
        super::creeps::restart_return(state, victim, when);
    }
    for h in responders {
        // A unit on hold position answers but takes nothing out of its
        // reach (c-SBG-1: the clap's call at 2.9).
        if holds_off(state, h, attacker) {
            continue;
        }
        if recording.contains(&h) {
            state.call_acquired.push(h);
            super::table::call_answered(state, h);
            continue;
        }
        if switching.contains(&h) {
            switch_target(state, h, attacker);
            state.call_acquired.push(h);
            super::table::call_answered(state, h);
            continue;
        }
        // A unit walking an attack-move stops and takes the attacker as at
        // an acquisition.
        let walker = state.unit(Some(h)).is_some_and(walking_attack_move);
        // A member on its captain's attack goes for the attacker with no delay: at
        // an impact before the update of the tick it searches in that update and
        // walks on (c-SEA-4: ghouls 42830, 43414 and 42894 at 261.975891, on the
        // burrow that hit beetle 39552).
        let member = walker
            && state
                .unit(Some(h))
                .is_some_and(|u| u.entries.target_attack && u.entries.captain_point);
        if member && state.impact_now && impact_update_due(state) {
            stop_at(state, h, now.to_bits());
        } else if walker {
            freeze(state, h);
        }
        // A creep on its way home stops and comes (SPEC-0030; c-SAK-1: ogre
        // 18 at 2915).
        if state
            .unit(Some(h))
            .is_some_and(|u| u.creep.returning || u.creep.homebound)
        {
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.creep.returning = false;
                u.creep.homebound = false;
            }
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.creep.queued_home = true;
            }
            freeze(state, h);
        }
        let standing = state
            .unit(Some(h))
            .is_some_and(|u| u.movement.is_none_or(|m| !m.ordered()));
        let id = if walker { ORDER_ATTACK } else { 0 };
        if order(state, h, Order::Attack { target: attacker }, id, at) {
            // A player's unit answering from idle guards its place (hub #9;
            // c-SBV-1: footman 6 at 6.799975).
            if !walker
                && standing
                && state
                    .unit(Some(h))
                    .is_some_and(|u| u.owner != super::creeps::CREEPS)
            {
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.home = [u.x, u.y];
                }
                super::creeps::guard_start(state, h, now.to_bits());
            }
            state.call_acquired.push(h);
            super::table::call_answered(state, h);
            // A poison tick's answer draws no delay, it has none (SPEC-0052;
            // R of c-SEA-4 turn 1877: footman 41519 at 187.738632).
            let delay = if member || state.victim_only && impact.is_none() {
                0
            } else {
                mul(
                    state.game_random[REACTION].fraction(),
                    state.combat.reaction_delay,
                )
            };
            // It waits on the timer queue from the call (c-SAK-1: ogre 18,
            // taking the Mountain King at 34.917, stood at its update of 7028
            // and its delay ended after it, at 35.129936; footman 2, walking
            // his attack-move, at the call of 53.698528, his delay ending at
            // 53.719524; c-RZJ-1: footman 2 at the Shockwave's call of
            // 3.937711, delay 0.011478, its walk at the end, 3.949188).
            if member && state.impact_now && impact_update_due(state) {
                ordered_before_update(state, h);
            } else {
                react_until(state, h, add(now.to_bits(), delay));
            }
            // A creep that answers enters the fight (SPEC-0030).
            super::creeps::enter_fight(state, h, state.move_clock);
        }
    }
}

/// The relay of a hit on creep `victim` by `attacker` at queue time `now`
/// (SPEC-0030, "Groups"): every other living member of its group, in the
/// order of the group's places, makes its own call once its 0.5 s timer
/// has run, round itself with CreepCallForHelp; such a call starts no
/// further relay. The units the calls reach are added to `reached`;
/// whether any member called (c-RZJ-1: ogre 15 called at 3722, at the
/// fatal hit on ogre 14, and so could call again at 3827).
/// The members of victim's group that make a call at its hit at queue
/// time `now`: the living ones other than it whose call timer has run, in
/// the group's order (`relay`).
fn relay_callers(state: &State, victim: u32, now: f32) -> Vec<u32> {
    super::creeps::group_of(state, victim)
        .into_iter()
        .filter(|&c| {
            c != victim
                && state
                    .unit(Some(c))
                    .is_some_and(|u| u.alive && now >= real_of(u.call_until))
        })
        .collect()
}

/// Whether unit `h` is under Impale's stun.
fn cu_impaled(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| u.entries.impale)
}

fn relay(state: &mut State, victim: u32, attacker: u32, now: f32, reached: &mut Vec<u32>) -> bool {
    let creep_reach = real_of(state.combat.creep_call_for_help);
    let mut any = false;
    for c in super::creeps::group_of(state, victim) {
        if c == victim {
            continue;
        }
        // A member thrown up by Impale makes no call, and starts no cooldown
        // (c-SBJ-1: the ogre and kobolds 7, 8 at the swarm's hits of 9.8, called
        // by kobold 8 at 9.919998). A stunned one does (c-SAK-1).
        if cu_impaled(state, c) {
            continue;
        }
        let Some(cu) = state.unit(Some(c)).filter(|u| u.alive) else {
            continue;
        };
        if now < real_of(cu.call_until) {
            continue;
        }
        let (cx, cy, c_owner) = (real_of(cu.x), real_of(cu.y), cu.owner);
        if let Some(Object::Unit(cu)) = state.objects.get_mut(&c) {
            cu.call_until = (now + CREEP_CALL_COOLDOWN).to_bits();
        }
        any = true;
        for h in state.units.clone() {
            let Some(Object::Unit(u)) = state.objects.get(&h) else {
                continue;
            };
            let collision = state
                .data
                .units
                .get(&u.type_id)
                .map_or(0.0, |t| real_of(t.collision));
            let (dx, dy) = (real_of(u.x) - cx, real_of(u.y) - cy);
            let r = creep_reach + collision;
            if u.alive
                && h != attacker
                && !reached.contains(&h)
                && dx * dx + dy * dy <= r * r
                && state.setup.helps(u.owner, c_owner)
            {
                reached.push(h);
            }
        }
    }
    any
}

/// Whether `u` walks an attack-move with no target.
fn walking_attack_move(u: &super::Unit) -> bool {
    u.attack.is_none()
        && u.attack_move.is_some()
        && u.movement
            .is_some_and(|m| m.order == Order::Point && m.ordered())
}

/// Unit `h` takes up its attack-move `a` again after a backswing.
fn take_up(state: &mut State, h: u32, a: AttackMove) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.attack = None;
    }
    order(state, h, Order::Point, ORDER_ATTACK, a.point);
    // A new goal with its walk; the acquisition's objects go (SPEC-0024,
    // "Unit death"; c-SAK-1: footmen 4 and 5 at 2757).
    super::table::attack_move_resumed(state, h);
    set_attack_move(
        state,
        h,
        Some(AttackMove {
            resume_at: None,
            resume_q: None,
            periodic: None,
            ..a
        }),
    );
}

/// The attack-moves taken up again at backswing ends before the update time
/// `at`: before the updates (SPEC-0018; c-RZJ-1: the Archmage at 37.40833,
/// before the update of 7484).
pub(super) fn resumes_before(state: &mut State, at: u32) {
    let due: Vec<(u32, AttackMove)> = state
        .units
        .iter()
        .filter_map(|&h| match state.objects.get(&h) {
            Some(Object::Unit(u)) if u.alive => u.attack_move.map(|a| (h, a)),
            _ => None,
        })
        .filter(|(_, a)| a.resume_q.is_some_and(|q| real_of(q) <= real_of(at)))
        .collect();
    for (h, a) in due {
        take_up(state, h, a);
        // Before the updates of this tick it takes part in them.
        let tick = state.ticks;
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(m) = u.movement.as_mut()
            && m.next_update > tick
        {
            m.next_update = tick;
        }
    }
}

/// The cooldowns that expire in this tick for units attacking another
/// target than that of their last swing: each unit is tested with its
/// target's position now; in range of the attack and turned within 0.2
/// radians it swings at the expiry, else its approach starts again: it
/// stops and searches at its next update (SPEC-0019; c-RXR-1: footman 2
/// in 2629, footman 1 in 2689, grunt 10 in 4927; c-RXD-1: creep 8 at
/// 10.7699).
/// With `until`, only those expiring up to it, the rest left for later
/// in the tick.
/// The earliest cooldown expiry of this tick that `cooldown_expiries`
/// would take a chase from.
pub(super) fn next_cooldown_expiry(state: &State) -> Option<u32> {
    let start = real_of(state.move_clock).max(state.cooldowns_done.map_or(0.0, real_of));
    let end = real_of(add(state.move_clock, crate::timers::TICK));
    state
        .units
        .iter()
        .filter_map(|&h| {
            // (Not while it casts: a cast stops its attack, c-SBY-1: the Keeper
            // channelling Tranquility from 9.5 s.)
            let u = state.unit(Some(h)).filter(|u| {
                u.alive
                    && u.casting.is_none()
                    && (u.attack.is_none()
                        || u.attack.as_ref().is_some_and(|a| a.renew_at.is_some()))
            })?;
            let m = u.movement?;
            let Order::Attack { target } = m.order else {
                return None;
            };
            // An attack waiting for the cooldown goes too when its target left
            // its reach (c-RXD-1: kobold 1048690 at 35.249161).
            if u.attack.is_some() && reaches(state, h, target) {
                return None;
            }
            let e = real_of(u.cooldown_end);
            (e > start && e <= end && state.unit(Some(target)).is_some_and(|t| t.alive))
                .then_some(u.cooldown_end)
        })
        .min_by(|a, b| real_of(*a).total_cmp(&real_of(*b)))
}

pub(super) fn cooldown_expiries(state: &mut State, until: Option<u32>) {
    // Done once in a tick, up to a time or to its end.
    let done = state
        .cooldowns_done
        .filter(|&d| real_of(d) > real_of(state.move_clock))
        .unwrap_or(state.move_clock);
    if let Some(u) = until
        && real_of(u) <= real_of(done)
    {
        return;
    }
    let end = until.unwrap_or_else(|| add(state.move_clock, crate::timers::TICK));
    state.cooldowns_done = Some(end);
    let (start, end) = (real_of(done), real_of(end));
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let due: Vec<(u32, u32, i32)> = state
        .units
        .iter()
        .filter_map(|&h| {
            // (Not while it casts: a cast stops its attack, c-SBY-1: the Keeper
            // channelling Tranquility from 9.5 s.)
            let u = state.unit(Some(h)).filter(|u| {
                u.alive
                    && u.casting.is_none()
                    && (u.attack.is_none()
                        || u.attack.as_ref().is_some_and(|a| a.renew_at.is_some()))
            })?;
            let m = u.movement?;
            let Order::Attack { target } = m.order else {
                return None;
            };
            // An attack waiting for the cooldown goes too when its target left
            // its reach (c-RXD-1: kobold 1048690 at 35.249161).
            if u.attack.is_some() && reaches(state, h, target) {
                return None;
            }
            if u.entries.cooldown_chased == u.cooldown_end {
                return None;
            }
            let e = real_of(u.cooldown_end);
            // The cooldown timer's own handler: the attack start on the target
            // it holds, the same one too (c-RXD-1: kobold 1048692 at
            // 12.389934, out of reach: a chase). Nothing for a dead target
            // (c-SAK-1: the image at 56.305359).
            (e > start && e <= end && state.unit(Some(target)).is_some_and(|t| t.alive))
                .then_some((h, target, m.order_id))
        })
        .collect();
    let tick = state.ticks;
    for (h, target, order_id) in due {
        // An attack waiting for the cooldown ends with it.
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.attack = None;
        }
        // The goals of backswings ending before this expiry come first, as
        // one queue (c-SAK-1: ogre 18's before footman 2's chase at 6174).
        if let Some(end) = state.unit(Some(h)).map(|u| u.cooldown_end) {
            super::attack::after_swing_walks(state, Some(end));
        }
        let Some(at) = position_of(state, target).map(|p| relative(p, min)) else {
            continue;
        };
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        let Some(m) = u.movement else {
            continue;
        };
        let data = state.data.units.get(&u.type_id);
        let range = super::attack::range_for(state, h, Some(target));
        let other = collision_of(state, target);
        let reach = add(
            mul(range, CELL),
            mul(add(data.map_or(0, |t| t.collision), other), CELL),
        );
        let here = relative([u.x, u.y], min);
        // The routine before a swing (SPEC-0019): in range and within
        // AttackHalfAngle the swing starts; in range further off, a face
        // movement; out of range, a chase, its goal the target at this
        // tick (c-RXD-1: creep 9 at 6859).
        let in_reach = in_range(here, at, reach) || follow::contact(state, h, target);
        let turned = real_of(heading_and_turn(&m, at).1).abs() <= ATTACK_HALF_ANGLE;
        // In reach but its stored heading more than AttackHalfAngle off the
        // target: a face movement that takes a walk, as a chase (SPEC-0019,
        // "The face movement takes a walk"; c-RXD-1: kobold 1048692 2.33 rad
        // off at 35.039223).
        let in_reach = in_reach && (turned || m.faced);
        // In reach but not facing it: a face movement to where the target
        // stands now, a fixed point (SPEC-0019, "Cooldown expiry").
        if in_reach && !turned && m.faced {
            let p = position_of(state, target);
            stop_commit(state, h);
            // It is a movement of its own, the newest (SPEC-0018, "Order within the
            // batch"; as in `face_at_expiry`).
            state.orders_given += 1;
            let given = state.orders_given;
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                && let Some(m) = u.movement.as_mut()
                && let Some(p) = p
            {
                m.target = p;
                m.unlimited = true;
                m.chase = Some(u32::MAX);
                m.renew_at = None;
                m.renew_stands = false;
                m.given = given;
            }
            // A new goal with its walk, at the expiry (c-SAK-1: the image 20
            // at 49.25).
            if let Some(end) = state.unit(Some(h)).map(|u| u.cooldown_end) {
                state.table_at(end);
                super::table::walk_made_at_order(state, h);
                state.table.now = tick;
            }
            continue;
        }
        freeze(state, h);
        // On hold position with the target out of its reach: the attack
        // ends, no chase (c-SCA-1: the archer at 24.626966, the turtle gone
        // in its flight).
        let holding = state.unit(Some(h)).is_some_and(|u| u.holding);
        if holding && !in_reach {
            super::table::hold_target_lost(state, h);
            // Its Shadowmeld's step 0.01 s on (c-SCA-1: 24.636866, hub #14).
            let end = state.unit(Some(h)).map(|u| u.cooldown_end);
            if let Some(end) = end {
                state.hold_target_drops.push((add(end, AFTER_DEATH), h));
            }
            // Its acquisition steps run from 0.01 s on, every 0.5 s (c-SCA-1:
            // the archer's of 36.639957 and 37.139957, hub #14).
            if let (Some(end), Some(Object::Unit(u))) = (end, state.objects.get_mut(&h))
                && u.acquire_phase != super::NO_PHASE
            {
                u.next_acquire = add(end, AFTER_DEATH);
            }
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.attack = None;
                u.movement = None;
            }
            continue;
        }
        // Held by an Ensnare it cannot chase: it drops the target and takes up
        // its attack-move again, with a walk to its point, and checks 0.01 s on
        // (SPEC-0050, edge cases; c-SEA-4: footman 41519 at 199.219757).
        // PROVISIONAL: read for a member on its captain's attack to a point.
        if !in_reach
            && !reaches(state, h, target)
            && super::attack::held(state, h)
            && held_target_dropped(state, h)
        {
            continue;
        }
        if in_reach && turned {
            super::attack::begin(state, h, target, tick, order_id);
        } else {
            let goal = tick_start_position(state, target);
            follow::regroup(state, h);
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                && let Some(m) = u.movement.as_mut()
            {
                m.walking = false;
                m.velocity = [0, 0];
                if let Some(goal) = goal {
                    m.target = goal;
                }
                m.follow_check = !in_reach;
                // The chase out of reach replaces the renewal after the
                // swing: its search is at the next update (c-SAK-1: the
                // Mountain King, cooldown end 9538, search at 9543).
                if !in_reach {
                    m.renew_at = None;
                    m.renew_stands = false;
                    m.unlimited = false;
                }
                // Its renewals count from that search, as a timer's goal
                // (c-SEA-4: ghoul 33702's walk of 183.881653, renewed at
                // 185.418457 to troll 40642's stop place).
                if !in_reach && let Some(goal) = goal {
                    m.chase = Some(countdown(here, relative(goal, min)) + 1);
                }
                // A chase out of range is a new group, the newest (SPEC-0021;
                // c-RZJ-1: footman 7's of 7232 before the Paladin's of 7218
                // at 7250).
                if !in_reach {
                    state.orders_given += 1;
                    m.given = state.orders_given;
                }
            }
            // A chase out of reach is a new goal with its walk, at the
            // cooldown's expiry (SPEC-0024; c-SAK-1: footman 3 at 18.119986).
            // Not in a reaction delay (c-SAK-1: footman 6 at 3193, whose
            // chase came at its reaction end).
            if !in_reach
                && let Some(end) = state
                    .unit(Some(h))
                    .filter(|u| {
                        u.movement
                            .is_none_or(|m| m.reaction_end.is_none() && m.reaction.is_none())
                    })
                    .map(|u| u.cooldown_end)
            {
                state.table_at(end);
                super::table::walk_made_at_order(state, h);
                state.table.now = state.ticks;
                // It is the unit's own, no longer its group's.
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.entries.group_walk = false;
                }
            }
        }
    }
}

/// Whether a unit's movement walks now (a non-zero velocity).
/// The velocity of unit `h` walking now, world units per second.
pub(super) fn walking_velocity(state: &State, h: u32) -> Option<[u32; 2]> {
    state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .filter(walking_now)
        .map(|m| m.velocity)
}

pub(super) fn walking_now(m: &Moving) -> bool {
    m.walking && m.velocity != [0, 0]
}

/// Whether a walk is done: the unit arrived, only its facing still turns.
pub(super) fn arrived(m: &Moving) -> bool {
    m.arrived
}

/// The value of a move-to-target entry of an order queue: its arrival
/// distance before the collision size (SPEC-0030; c-SAK-1).
const MOVE_TO_TARGET: f32 = 181.0;

/// 0.01 s, the delay of the checks of the attackers of a unit that died.
pub(super) const AFTER_DEATH: u32 = 0x3C23_D70A;

/// Unit `dead` died: the attack of each unit attacking it ends, and its
/// acquisition check timer is started again to expire 0.01 s after the
/// death, or after the end of its backswing if it is in one, in the order
/// in which they took it as their target, with no draw; those that took
/// it on their own stop (c-RXR-1: the attackers of footman 4 in 2360 and
/// of grunt 12 in 2579).
pub(super) fn target_died(state: &mut State, dead: u32) {
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    let mut attackers: Vec<(u64, u32, bool)> = state
        .units
        .iter()
        .filter_map(|&h| {
            let u = state.unit(Some(h)).filter(|u| u.alive)?;
            let (target, order_id) = match (u.attack, u.movement) {
                (Some(a), _) => (a.target, a.order_id),
                (None, Some(m)) => match m.order {
                    Order::Attack { target } => (target, m.order_id),
                    _ => return None,
                },
                _ => return None,
            };
            (target == dead && u.acquire_phase != super::NO_PHASE)
                .then(|| (u.target_taken.map_or(0, |t| t.1), h, order_id == 0))
        })
        .collect();
    attackers.sort_unstable();
    let mut to_guard = Vec::new();
    for (_, h, own) in attackers {
        // Its objects kept to the target's death go with its handling, the
        // current target's first (SPEC-0024; c-SAK-1: 4764).
        super::table::attacker_lost(state, h, dead);
        // (Whether a script's attack order on it ends here.)
        let scripted = !own
            && state
                .unit(Some(h))
                .is_some_and(|u| u.attack_move.is_none() && u.entries.script_attack);
        // A script's attack order on it ends with an object, freed 0.0001 s
        // later (c-SBL-1: the Mountain King's at kobold 3's death, 2.354989).
        if !own
            && state
                .unit(Some(h))
                .is_some_and(|u| u.attack_move.is_none() && u.entries.script_attack)
        {
            let rest = super::table::script_attack_lost(state, h, now);
            super::table::attack_ended(state, h, false);
            for o in rest {
                state.table.defer(o, "attack: order end");
            }
            // Its attack on it ends (c-SBO-1: the footman after its kill of
            // kobold 5 at 7.28, idle when kobold 6 turns vulnerable at 8.5).
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                && u.attack.is_some_and(|a| a.target == dead)
            {
                u.attack = None;
            }
        }
        super::attack::swing_cut(state, h, now);
        // A creep that took a target on its way home goes on to the next
        // entry of its queue: a move to where the target stood, without
        // checks, its return timer started again; already there (within
        // 181 and its collision), that entry ends and its walk home comes,
        // as below (SPEC-0030; c-SAK-1: at footman 7's death in 4765 ogre
        // 18 walked there, kobold 19 was there).
        let queued = state
            .unit(Some(h))
            .filter(|u| u.creep.queued_home)
            .zip(position_of(state, dead))
            .is_some_and(|(u, p)| {
                let reach = MOVE_TO_TARGET
                    + state
                        .data
                        .units
                        .get(&u.type_id)
                        .map_or(0.0, |t| real_of(t.collision));
                let (dx, dy) = (sub(u.x, p[0]), sub(u.y, p[1]));
                real_of(add(mul(dx, dx), mul(dy, dy))) > reach * reach
            });
        // A return in progress starts again at the death of its target
        // (c-SAK-1: kobold 19 and ogre 18 at footman 7's death in 4765 and
        // footman 5's in 5444).
        let back = state.combat.guard_return_time;
        let start = state.creep_timers + 1;
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            let queued = std::mem::take(&mut u.creep.queued_home);
            // A creep's only: a player's unit keeps its timer (c-SBV-1: footman
            // 6, kobold 5 dead at log 5360, hub #9).
            if queued || (u.creep.return_time.is_some() && u.owner == super::creeps::CREEPS) {
                u.creep.return_time = Some(add(now, back));
                // Started anew: equal expiries fire in the order of the
                // starts.
                u.creep.started = start;
                state.creep_timers = start;
            }
        }
        if queued && let Some(point) = position_of(state, dead) {
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.attack = None;
            }
            // Stopped where it stands by the world clock (c-SAK-1: ogre 18
            // at 4765, at its position of the tick).
            let clock = state.move_clock;
            stop_at(state, h, clock);
            order(state, h, Order::Point, 0, point);
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.checks_off = true;
                u.creep.queued_home = true;
            }
            // Its attack ends with an object kept with the move, and the move
            // is a new goal with its walk (SPEC-0024; c-SAK-1: 4764).
            super::table::attack_ended(state, h, true);
            super::table::walk_made_at_order(state, h);
            super::table::attacker_done(state, h);
            continue;
        }
        let mut walk_on = None;
        state.acquire_starts += 1;
        let seq = state.acquire_starts;
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            let from = if f32::from_bits(u.backswing_end) > f32::from_bits(now) {
                u.backswing_end
            } else {
                now
            };
            // Without an attack-move, its own periodic check due in the
            // backswing goes on there and only records (c-SAK-1: the image
            // 20, ogre 18 dead at 54.398029, its check of 54.553837).
            // Under a script's attack order it ran no checks: only the one
            // at the order's end (c-SBV-1: the Mountain King, the ogre dead
            // at log 3154, his check at 17.259380, hub #9).
            let restart = add(from, AFTER_DEATH);
            if u.attack_move.is_none()
                && !scripted
                && f32::from_bits(u.backswing_end) > f32::from_bits(now)
                && real_of(u.next_acquire) < real_of(restart)
                && real_of(u.next_acquire) > real_of(now)
            {
                u.idle_periodic = Some(u.next_acquire);
            }
            u.next_acquire = restart;
            // The attack-move's check is that timer (c-RXR-1: rifleman 8,
            // grunt 12 dead at 2579, restart at its backswing end 2701).
            if let Some(a) = u.attack_move.as_mut() {
                keep_periodic(a, add(from, AFTER_DEATH));
            }
            // An attack-move goes on at once, or at the end of the
            // backswing (c-RXR-1: footman 2 searched towards its point at
            // its update of 2581).
            // Not in a backswing it walks on in the handling of the death,
            // in the order of the attackers (c-RZH-1: footmen 1, 4 and the
            // hero at 6966, their new clusters in that order).
            let left = real_of(from) - real_of(now);
            let at = state.ticks + 1 + (left / real_of(crate::timers::TICK)).ceil() as u64;
            if let Some(a) = u.attack_move.as_mut()
                && a.resume_at.is_none()
            {
                if left > 0.0 {
                    a.resume_at = Some(at);
                    a.resume_q = Some(from);
                } else {
                    walk_on = Some(a.point);
                }
            }
            // Below an attack it took on its own lies the walk back to its
            // guard point (c-RXR-1: grunt 14 at 4813). PROVISIONAL: the
            // 50 it accepts; creeps go home by SPEC-0030.
            // The walk to its guard point waits for the end of its backswing
            // (c-RXD-1: creep 9, whose hit killed unit 3 at 6665, stood in
            // its backswing); out of it, it walks at once, a player's unit as
            // a creep (c-RXR-1: grunts 1048698 and 1048699 at 11.799021).
            let swinging = f32::from_bits(u.backswing_end) > f32::from_bits(now);
            if own && swinging {
                u.guard_return = Some(at);
            }
            if own && !swinging {
                to_guard.push(h);
            }
            u.acquire_seq = seq;
            u.after_death = true;
            if own {
                u.attack = None;
            }
        }
        if let Some(point) = walk_on {
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.attack = None;
            }
            // A walker stops where it is at the death (c-RZJ-1: footmen 4
            // and 7 at the Ogre Lord's death in 7430, standing for the
            // searches of that tick).
            // A melee kill, inside the main timer queue, reads the position
            // by the clock of the tick (c-SAK-1: the Mountain King at ogre
            // 18's death in 10883); a missile's impact at its own time.
            let clock = if state.impact_now {
                now
            } else {
                state.move_clock
            };
            stop_at(state, h, clock);
            order(state, h, Order::Point, ORDER_ATTACK, point);
            // Its new goal and walk (SPEC-0024; c-SAK-1: 3185).
            super::table::attack_move_resumed(state, h);
        }
        let mut walked = false;
        if own {
            halt(state, h);
            // An attack taken by answering a call ends with an object, freed
            // 0.0001 s later; one taken by its own check makes none
            // (SPEC-0024, "Unit death"; c-SAK-1: 4764).
            // A creep's only: a player's unit makes none (c-RXR-1: headhunter
            // 1048700 at 11.799021).
            if state
                .unit(Some(h))
                .is_some_and(|u| u.entries.by_call && u.owner == super::creeps::CREEPS)
            {
                super::table::attack_ended(state, h, false);
            }
            // A creep walks back to its guard point at once, where its
            // last walk home ended (c-RXD-1: creep 8 at 6665, turning to it
            // at 6667). Not one that took the target at a call: it stays
            // (c-SAK-1: kobold 10, taken by gnoll 12's call at 4767, at
            // footman 5's death in 5442).
            // PROVISIONAL: read for a camp's call only.
            let called = state
                .unit(Some(h))
                .is_some_and(|u| (u.entries.called || u.entries.by_call) && !u.entries.game_order);
            if to_guard.contains(&h)
                && !called
                && let Some(u) = state.unit(Some(h))
            {
                let guard = u.creep.guard.unwrap_or(u.home);
                // Already there (within 50 and its collision) it stays idle
                // (c-SAK-1: kobold 10 at footman 7's death in 4765, taken
                // by gnoll 12's relay at 4767).
                let accept = GUARD_ACCEPT
                    + state
                        .data
                        .units
                        .get(&u.type_id)
                        .map_or(0.0, |t| real_of(t.collision));
                let (dx, dy) = (
                    real_of(u.x) - real_of(guard[0]),
                    real_of(u.y) - real_of(guard[1]),
                );
                if dx * dx + dy * dy > accept * accept + 1e-3 {
                    order(state, h, Order::Point, 0, guard);
                    super::table::walk_made_at_order(state, h);
                    walked = true;
                    super::table::acquisition_lost_with(state, h);
                }
            }
            // One that stays has its order end with it, unless it is in
            // its backswing (c-SAK-1: kobold 10 at 4764 and at 5442; gnolls
            // 12 and 17, swinging back at 5442, kept theirs).
            let swinging = state
                .unit(Some(h))
                .is_some_and(|u| f32::from_bits(u.backswing_end) > f32::from_bits(now));
            if !walked && !swinging {
                super::table::order_lost_with(state, h);
            }
            // In its backswing, the objects it kept to the death go at the
            // backswing's end (c-SAK-1: the image 20 at ogre 18's death in
            // 10880, freed at 10950 with its order).
            if !walked && swinging {
                super::table::lost_at_backswing_end(state, h);
            }
        }
        super::table::attacker_done(state, h);
    }
}

/// The index of the group cluster (more than one member) of unit `h`.
pub(super) fn group_of(state: &State, h: u32) -> Option<usize> {
    state
        .clusters
        .iter()
        .position(|c| c.members.len() > 1 && c.members.contains(&h))
}

/// Where moving unit `h` holds its cells during the updates of this tick:
/// at its last update, but for a member of a group whose cluster has not
/// had all its updates yet, at its update before (SPEC-0021, "Occupied
/// cells").
pub(super) fn held_at(state: &State, h: u32, m: &Moving) -> [u32; 2] {
    held_before(state, h).unwrap_or(m.origin)
}

/// The place whose cells member `h` of a group covers while its cluster has updates to
/// come in this tick: the one it had before its own.
pub(super) fn held_before(state: &State, h: u32) -> Option<[u32; 2]> {
    let before = state.start_origins.get(&h).copied()?;
    cluster_pending(state, h).then_some(before)
}

/// The velocity of moving unit `h` as the others see it during the
/// updates of this tick: its current one, but for a member of a group
/// whose cluster has not had all its updates yet, the one it had before
/// (SPEC-0021, "Occupied cells"; c-RTW-3: 918, which started at its
/// update of 5473, stood for 900's later in that tick).
pub(super) fn seen_velocity(state: &State, h: u32, m: &Moving) -> [u32; 2] {
    match state.start_velocities.get(&h) {
        Some(&before) if cluster_pending(state, h) => before,
        _ => m.velocity,
    }
}

/// Whether unit `h` is a member of a group cluster some of whose
/// members have their update of this tick still to come.
pub(super) fn cluster_pending(state: &State, h: u32) -> bool {
    state
        .clusters
        .iter()
        .find(|c| c.members.len() > 1 && c.members.contains(&h))
        .is_some_and(|c| {
            c.members
                .iter()
                .any(|x| state.start_origins.contains_key(x) && !state.updated.contains(x))
        })
}
/// Unit `h`'s chase begun at a cooldown's expiry replaces the renewal after
/// its swing: it searches at its next update.
pub(super) fn no_renewal(state: &mut State, h: u32) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.renew_at = None;
        m.renew_stands = false;
    }
}

/// Unit `h`, held by an Ensnare, lost its target out of its reach at its
/// cooldown's end: it takes up its attack-move again, with a walk to its
/// point, and checks 0.01 s on. Whether it had one.
fn held_target_dropped(state: &mut State, h: u32) -> bool {
    let Some((a, end)) = state
        .unit(Some(h))
        .and_then(|u| u.attack_move.map(|a| (a, u.cooldown_end)))
    else {
        return false;
    };
    let tick = state.ticks;
    state.table_at(end);
    super::table::hold_target_lost(state, h);
    take_up(state, h, a);
    attack_check_after(state, h, end);
    state.table.now = tick;
    true
}

/// The cooldown of unit `h`, held by an Ensnare, expires: out of reach it
/// drops `target`; in reach but not facing it, a face movement with its
/// walk, the swing at its end (SPEC-0050, edge cases; c-SEA-4: footman
/// 41519 at 197.687943 and 199.219757). Whether the swing does not start.
pub(super) fn held_expiry(state: &mut State, h: u32, target: u32, order_id: i32) -> bool {
    let Some(end) = state.unit(Some(h)).map(|u| u.cooldown_end) else {
        return false;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let in_reach = reaches(state, h, target);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && !in_reach
        && u.attack_move.is_some()
    {
        u.attack = None;
        u.movement = None;
        u.entries.cooldown_chased = end;
        return held_target_dropped(state, h);
    }
    let Some(at) = position_of(state, target) else {
        return false;
    };
    let attack = state.unit(Some(h)).and_then(|u| u.attack);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.attack = None;
        // Its walk is made below, once it is known not to face the target.
        u.entries.early_goal = in_reach;
    }
    chase(state, h, target, order_id, None, in_reach);
    let faces = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_none_or(|m| {
            real_of(heading_and_turn(&m, relative(at, min)).1).abs() <= ATTACK_HALF_ANGLE
        });
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        if in_reach && faces {
            u.attack = attack;
            u.movement = None;
            return false;
        }
        u.entries.cooldown_chased = end;
        if let Some(m) = u.movement.as_mut() {
            m.target = at;
            m.faced = true;
            m.unlimited = true;
            m.chase = Some(u32::MAX);
            m.renew_at = None;
            m.renew_stands = false;
        }
    }
    let tick = state.ticks;
    state.table_at(end);
    super::table::walk_made_at_order(state, h);
    state.table.now = tick;
    true
}

/// The swing of unit `h` would start now: when it does not face its
/// target within AttackHalfAngle, its swing is dropped and a face movement
/// starts towards the target's position now, fixed, the swing coming at
/// its end (SPEC-0019, "Cooldown expiry"). Whether it did.
pub(super) fn face_at_expiry(state: &mut State, h: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(u) = state.unit(Some(h)) else {
        return false;
    };
    let Some(a) = u.attack else {
        return false;
    };
    let Some(at) = position_of(state, a.target) else {
        return false;
    };
    let to = relative(at, min);
    let (_, turn) = match u.movement {
        Some(m) => heading_and_turn(&m, to),
        None => heading_and_turn_from(relative([u.x, u.y], min), [0, 0], u.facing, to),
    };
    if real_of(turn).abs() <= ATTACK_HALF_ANGLE {
        return false;
    }
    // One that stood ready takes up its attack order for it (c-SEA-4: the Crypt
    // Lord and ghoul 43414, peon 42416 walking off, at 271.596313 and 271.626160).
    if u.movement.is_none() {
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.attack = None;
            // Its walk is made below.
            u.entries.early_goal = true;
        }
        chase(state, h, a.target, a.order_id, None, true);
    }
    stop_commit(state, h);
    // A movement of its own, the newest (SPEC-0018, "Order within the batch";
    // c-SEA-4: ghoul 33702's of 227.246475, its walk freed before peasant 33669's
    // delivery at 227.361237).
    state.orders_given += 1;
    let given = state.orders_given;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        u.attack = None;
        m.target = at;
        // The walk before had come to its end (c-SEA-4: the image 37960 at
        // 280.589966, turning to ghoul 42830 from 280.604889 on).
        m.arrived = false;
        m.faced = true;
        m.given = given;
        m.unlimited = true;
        m.chase = Some(u32::MAX);
        m.renew_at = None;
        m.renew_stands = false;
    }
    // The face movement is a new goal with its walk, at the expiry
    // (SPEC-0024; c-SAK-1: the Blademaster at 48.293095).
    let tick = state.ticks;
    state.table_at(a.swing_q);
    super::table::walk_made_at_order(state, h);
    state.table.now = tick;
    true
}

/// The units whose attack-move goes on at a backswing's end due before
/// the next tick's clock (and before `before`), with that end: the game
/// takes the new goal there, a tick or two before the walk on here
/// (SPEC-0024; c-SAK-1: footmen 4 and 5 at 2757).
pub(super) fn attack_moves_resuming(state: &State, before: Option<u32>) -> Vec<(u32, u32)> {
    let next = real_of(add(state.move_clock, crate::timers::TICK));
    state
        .units
        .iter()
        .filter_map(|&h| {
            let u = state.unit(Some(h)).filter(|u| u.alive)?;
            let q = u.attack_move?.resume_q?;
            (u.attack_move?.resume_at.is_some()
                && real_of(q) < next
                && before.is_none_or(|b| real_of(q) < real_of(b))
                && !u.entries.early_walk)
                .then_some((h, q))
        })
        .collect()
}
/// Whether unit `h` moves under an attack order.
pub(super) fn attacks(state: &State, h: u32) -> bool {
    state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| matches!(m.order, Order::Attack { .. }))
}

/// PickupItemRange of the game's constants, plus the hero's collision
/// size (c-SBQ-1: the Archmage, collision 32, picked up the potion 156.2
/// away without a step).
/// PROVISIONAL: the collision added is read from that one case.
const PICKUP_RANGE: f32 = 150.0;

/// DropItemRange of the game's constants (c-SBR-1: the salve dropped 91.2
/// from its point).
const DROP_RANGE: f32 = 100.0;

/// The order of an item drop (`UnitDropItemPoint`; c-SBR-1: 852001).
const ORDER_DROP: i32 = 852_001;

/// Hero `h` takes a drop order for the `item` it carries at `point` (c-SBR-1
/// at 9.5): the order's objects as for a pick-up, a walk.
pub(super) fn drop_order(state: &mut State, h: u32, item: u32, point: [u32; 2]) -> bool {
    if !matches!(state.objects.get(&item), Some(Object::Item(i)) if i.carried_by == Some(h)) {
        return false;
    }
    if !order(state, h, Order::Drop { item }, ORDER_DROP, point) {
        return false;
    }
    super::table::item_ordered(state, h);
    true
}

/// Whether hero `h` can pick up `item`: an item on the ground.
fn can_pick_up(state: &State, h: u32, item: u32) -> bool {
    matches!(state.objects.get(&item), Some(Object::Item(i)) if i.carried_by.is_none() && i.life != 0)
        && state
            .unit(Some(h))
            .is_some_and(|u| u.alive && crate::data::is_hero(u.type_id))
}

/// Hero `h` takes a smart order on `item` (c-SBQ-1 at 2.999973): the order
/// and its objects, a walk made as for a move.
fn pick_up_order(state: &mut State, h: u32, item: u32) -> bool {
    let Some(at) = position_of(state, item) else {
        return false;
    };
    if !order(state, h, Order::PickUp { item }, ORDER_SMART, at) {
        return false;
    }
    super::table::item_ordered(state, h);
    true
}

/// How far a unit that cannot attack runs from its attacker (c-SBJ-1).
const FLEE: f32 = 300.0;
/// How long a creep remembers an attacker it fled from (c-SCA-1, hub #14).
const FLED_MEMORY: f32 = 10.0;

/// Whether unit `h`, hit, runs from its attacker: it cannot attack and
/// has no order, and is not on hold position.
fn flees(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        u.alive
            && u.attack_removed
            // (Or a finished one: c-SBJ-1, the Crypt Lord hit again at
            // 14.118631, his flee of 10.49 arrived.)
            && u.movement.is_none_or(|m| !m.ordered())
            && u.casting.is_none()
            && !u.holding
            && u.attack_move.is_none()
            && !super::cast::stunned(state, h)
    })
}

/// The living workers building `building` now (order `repair` on it), in
/// the order of the units.
pub(super) fn workers_of(state: &State, building: u32) -> Vec<u32> {
    state
        .units
        .iter()
        .copied()
        .filter(|h| match state.objects.get(h) {
            Some(Object::Unit(u)) if u.alive => {
                u.movement.map(|m| m.order) == Some(Order::Repair { building })
            }
            _ => false,
        })
        .collect()
}

/// Whether worker `h` at `here` (cells) is near enough to `building` to
/// take up its work: within Repair's range plus both collision sizes of
/// the building's centre (c-SBZ-1: peasant 1 stopped 136.5 from the farm,
/// 50 + 72 + 16 = 138, hub #13).
fn repair_reach(state: &State, h: u32, here: [u32; 2], building: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let collision = |o: u32| {
        state
            .unit(Some(o))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(0, |t| t.collision)
    };
    let range = state
        .data
        .abilities
        .get(&i32::from_be_bytes(*b"Ahrp"))
        .map_or(0, |a| a.range);
    let Some(at) = position_of(state, building) else {
        return false;
    };
    let reach = mul(add(add(range, collision(h)), collision(building)), CELL);
    in_range(here, relative(at, min), reach)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SPEC-0018, "Order within an update tick": `U` against the clock of
    /// its tick (the sum of `k - 1` ticks) at the ticks the spec gives.
    #[test]
    fn update_time_against_the_clock() {
        let (mut u, mut clock) = (0, 0);
        let mut found = Vec::new();
        for k in 1..=2827u64 {
            if k > 1 {
                clock = add(clock, crate::timers::TICK);
            }
            if k >= FIRST_UPDATE && k % UPDATE == PHASE {
                u = if k == FIRST_UPDATE {
                    UPDATE_STEP
                } else {
                    add(u, UPDATE_STEP)
                };
                if [307, 943, 1891, 2827].contains(&k) {
                    found.push(f32::from_bits(u) - f32::from_bits(clock));
                }
            }
        }
        let expected = [0.000_000_5f32, 0.000_093_5, 0.000_533_1, 0.001_277_0];
        assert_eq!(found.len(), expected.len());
        for (f, e) in found.iter().zip(expected) {
            assert!((f - e).abs() < 2e-7, "{found:?}");
        }
    }
}

/// `heading` after one update's turn by `off` at most `rate`.
pub(super) fn turned(heading: u32, off: u32, rate: u32) -> u32 {
    let step = if real_of(off).abs() <= real_of(rate) {
        off
    } else if real_of(off) > 0.0 {
        rate
    } else {
        rate ^ SIGN
    };
    wrapped(add(heading, step))
}

/// Whether unit `h` is on its captain's move to `target` already (the
/// AI's move order, shown as 851988).
pub(super) fn on_captain_move(state: &State, h: u32, target: [u32; 2]) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        u.shown_order.is_some_and(|(id, _)| id == 851_988)
            && u.movement
                .is_some_and(|m| m.order == Order::Point && m.target == target)
    })
}

/// Whether unit `h` is on its captain's group order to a point near enough to
/// `point` to keep it (SPEC-0027, "When a member gets the order in full, and when
/// in short form"; c-SEA-4: footman 38799 at 249.540115, 107 off).
pub(super) fn on_group_order_near(state: &State, h: u32, point: [u32; 2]) -> bool {
    const KEPT_WITHIN: f32 = 40000.0;
    on_group_move(state, h)
        && state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .is_some_and(|m| {
                let (dx, dy) = (sub(m.target[0], point[0]), sub(m.target[1], point[1]));
                real_of(add(mul(dx, dx), mul(dy, dy))) < KEPT_WITHIN
            })
}

/// Whether unit `h` is on the move of its captain's group order, to its own
/// place in the formation.
pub(super) fn on_group_move(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        u.shown_order.is_some_and(|(id, _)| id == 851_988)
            && u.attack.is_none()
            && u.movement.is_some_and(|m| m.order == Order::Point)
    })
}

/// Whether the order of unit `h` is the attack (851983), on a unit or to a point,
/// with or without a target found (SPEC-0029, "Ghouls and captain groups").
/// PROVISIONAL: one held by a net counts as walking; the rule is for one held as
/// the order starts.
pub(super) fn on_attack_order(state: &State, h: u32) -> bool {
    !super::attack::held(state, h) && on_attack(state, h)
}

/// Whether the running order of unit `h` is the attack, held by a net or not.
pub(super) fn on_attack(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        // The shown order can be an older one (c-SEA-4: the ghouls on their way
        // home at 190.098724). A member attacking in its captain's formation walks
        // with a `move` of its own (43329 and 43414 at 294.095367); one sent back to
        // its captain's place has the checks of its attack still (headhunter 38423
        // at 256.265320) and is not on it.
        let checks = u.attack_move.is_some();
        match u.movement {
            None => checks,
            Some(m) => {
                m.order_id == ORDER_ATTACK
                    || checks
                        && (u.entries.formation_attack || matches!(m.order, Order::Attack { .. }))
            }
        }
    })
}

/// Unit `h`, walking or not, stops where it is at queue time `at`.
pub(super) fn stopped_at(state: &mut State, h: u32, at: u32) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.commit(at);
        m.velocity = [0, 0];
        m.walking = false;
        [u.x, u.y] = absolute(m.origin, min);
        u.rel = Some(m.origin);
    }
}

/// Unit `h`'s attack and attack-move end for another order.
pub(super) fn attack_given_up(state: &mut State, h: u32) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.attack = None;
        u.attack_move = None;
    }
}

/// The AI move (851988) of unit `h` to `place`. It holds its ranged attack unless the unit
/// is on this very order already or keeps its own checks for enemies on it (SPEC-0019, "A
/// move order holds a ranged attack for 0.5 s"; c-SEA-4: archer 40021 at 308.000000, seven
/// others with the order to the same point without).
fn ai_move_ordered(state: &mut State, h: u32, place: [u32; 2], hold: bool) {
    let again = !state.captain_walkers.contains_key(&h)
        && state.unit(Some(h)).is_some_and(|u| {
            u.entries.ai_move.is_some()
                && u.movement
                    .is_some_and(|m| u.entries.ai_move == Some(m.given) && m.target == place)
        });
    let checks = state.unit(Some(h)).is_some_and(|u| {
        (u.illusion.is_some() || !crate::data::is_hero(u.type_id)) && real_of(u.mana.value()) > 0.0
    });
    order_held(
        state,
        h,
        Order::Point,
        ORDER_MOVE,
        place,
        hold && !again && !checks,
    );
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.shown_order = Some((851_988, state.ticks));
        u.entries.ai_move = u.movement.map(|m| m.given);
    }
}

/// The melee AI orders unit `h` to its captain's place `target` again at
/// queue time `at`, between the unit's updates: it moves on by its velocity
/// to `at`, stops there and searches at its next update; its order shown is
/// the AI's move (c-SEA-1: ghoul 10641 at 80.0, (8542.170, 4054.391),
/// searched at 80.004242).
///
/// PROVISIONAL: read on this one.
/// With `attack` the order is the captain's attack-move (851983), which holds no ranged
/// attack (SPEC-0019; c-SEA-4: headhunter 40122 at 304.224846).
pub(super) fn captain_reordered(
    state: &mut State,
    h: u32,
    at: u32,
    target: [u32; 2],
    attack: bool,
) {
    // A walking one stops at the order time; its next update searches,
    // turns to the path's first aim and sets its velocity, with no step
    // (c-SEA-4: footman 43219 at 151.010010; c-SEA-2: the footman at
    // 103.011597).
    stopped_at(state, h, at);
    state.ai_heroes_held.remove(&h);
    // Its walk's records are the order's own (`table::ai_captain_reorders`).
    state.ai_path_priority.insert(h);
    ai_move_ordered(state, h, target, !attack);
    // A standing member takes it at this tick's update (c-SEA-2: the
    // footman 11951 searching at 119.002808).
    ordered_before_update(state, h);
}

/// The same for an attack captain's re-order on enemy `target`: the attack
/// (851983) on it, taken as its target at the order (SPEC-0027, "The small
/// range check"; c-SEA-4: the Undead attack group on creep 35748 at
/// 170.000519).
pub(super) fn captain_attack_moved(state: &mut State, h: u32, at: u32, target: u32) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.commit(at);
        m.velocity = [0, 0];
        m.walking = false;
        [u.x, u.y] = absolute(m.origin, min);
        u.rel = Some(m.origin);
    }
    // The target's place at the order's time (SPEC-0019, "Chasing a moving
    // target"; c-SEA-4: murloc 36720 at (2472.270, -7607.583) at 201.0).
    let moving = state
        .unit(Some(target))
        .and_then(|t| t.movement)
        .filter(|m| m.velocity != [0, 0])
        .map(|m| absolute(m.position(at), min));
    state.ai_path_priority.insert(h);
    let Some(point) = moving.or_else(|| position_of(state, target)) else {
        return;
    };
    order(state, h, Order::Attack { target }, ORDER_ATTACK, point);
    set_attack_move(state, h, None);
    let tick = state.ticks;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        // An attack under way goes on with the captain's target: its checks
        // hold that one (c-SEA-4: footmen 43219 and 41519, fighting the camp
        // of murloc 36818, keeping it at 180.513657).
        let cooldown_end = u.cooldown_end;
        if let Some(a) = u.attack.as_mut()
            && a.target != target
        {
            a.target = target;
            if a.resume.is_none_or(|r| r <= tick) {
                a.resume = None;
                a.renew_at = None;
                a.swing_q = cooldown_end;
            }
        }
        u.shown_order = Some((ORDER_ATTACK, state.ticks));
        u.entries.captain_attack = true;
        u.entries.on_ai_move = false;
    }
    // Its target checks start again 0.01 s on (SPEC-0027; c-SEA-4: all
    // seven Undead members at 170.010498, then every 1.0 s).
    checks_restarted(state, h);
    ordered_before_update(state, h);
}

/// The target checks of unit `h` start again 0.01 s after this tick's end, or after the
/// hit the order comes from (c-SEA-4: the Orc members at q 308.998265 after the hit of q
/// 308.988265, ahead of hero 43647's of 308.999264).
/// Started in group order, members check in that order (c-SEA-4: the Human
/// members at 180.513657, 42667 before the Blood Mage).
pub(super) fn checks_restarted(state: &mut State, h: u32) {
    let from = state
        .event_time
        .filter(|_| !state.impact_now)
        .unwrap_or_else(|| add(state.move_clock, crate::timers::TICK));
    let at = add(from, AFTER_DEATH);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && u.acquire_phase != super::NO_PHASE
    {
        u.next_acquire = at;
        state.acquire_starts += 1;
        u.acquire_seq = state.acquire_starts;
    }
}

/// A melee AI's accepted building plan starts its construction (`start_buildings`, or at its builder's visit in the update batch).
fn start_ai_build(state: &mut State, plan: super::AiBuild) {
    let (_, worker, type_id, site, start, build_order, followup, cleanup) = plan;
    super::harvest::builder_started(state, worker);
    state.moving.retain(|&h| h != worker);
    state.paths.remove(&worker);
    // A builder that walked to its site keeps the heading of that walk
    // as its facing (c-SEA-1: acolyte 10269 at 1.1109 from 37.527592).
    let walked = state
        .unit(Some(worker))
        .and_then(|u| u.movement)
        .map(|m| normal(m.heading));
    if let Some(Object::Unit(u)) = state.objects.get_mut(&worker) {
        (u.x, u.y, u.facing) = (start[0], start[1], start[2]);
        u.movement = None;
        u.harvest = super::harvest::kept_at_build(u.harvest);
        // (One its start check gave up already has none: `ai_build_checks_due`.)
        u.entries.build_order = if build_order == u32::MAX {
            Vec::new()
        } else {
            vec![build_order]
        };
    }
    let undead = state
        .unit(Some(worker))
        .and_then(|u| state.data.units.get(&u.type_id))
        .is_some_and(|unit_type| unit_type.race.eq_ignore_ascii_case("undead"));
    let orc = state
        .data
        .units
        .get(&type_id)
        .is_some_and(|t| t.race == "orc");
    let other = orc
        || matches!(
            &type_id.to_be_bytes(),
            b"eate" | b"emow" | b"halt" | b"hhou" | b"hbar" | b"hbla"
        );
    let wisp = type_id == i32::from_be_bytes(*b"emow");
    state.table.ai_hall_constructing = type_id == i32::from_be_bytes(*b"edob");
    state.table.ai_constructing = undead;
    // An Undead supply building starts as the first Ziggurat does (c-SEA-4:
    // the second, at 66.776512, its work order with three parts).
    state.table.ai_supply_constructing = undead
        && state
            .data
            .units
            .get(&type_id)
            .is_some_and(|t| t.food_made > 0);
    state.table.ai_other_constructing = other;
    state.table.ai_wisp_constructing = wisp;
    state.table.ai_ancient_constructing = matches!(&type_id.to_be_bytes(), b"eaom" | b"eden");
    let building = start_construction(state, worker, type_id, site);
    state.table.ai_constructing = false;
    state.table.ai_supply_constructing = false;
    if let Some(b) = building
        && state
            .data
            .units
            .get(&type_id)
            .is_some_and(|t| t.race == "human")
        && let Some(Object::Unit(u)) = state.objects.get_mut(&b)
        && let Some(c) = u.construction.as_mut()
    {
        c.ai_standing = true;
    }
    // A Human builder standing at its work turns to the building by its turn rate till
    // within 0.2 of it and keeps that heading (SPEC-0026, "Start of work"; c-SEA-4:
    // peasant 42660, from 0.6076 to 0.0076 at 203.750336, 0.12 off, to 273.79).
    let rate = state
        .unit(Some(worker))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(PI, |t| t.turn_rate);
    if let Some(b) = building
        && state
            .unit(Some(b))
            .and_then(|u| state.data.units.get(&u.type_id))
            .is_some_and(|t| t.race == "human")
        && let (Some(at), Some(from)) = (
            state.unit(Some(b)).map(|u| [u.x, u.y]),
            state.unit(Some(worker)).map(|u| [u.x, u.y]),
        )
        && let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
    {
        let to = angle(sub(at[0], from[0]), sub(at[1], from[1]));
        let mut heading = u.movement.map_or(u.facing, |m| normal(m.heading));
        while real_of(super::facing::angle_difference(to, heading)).abs() >= ATTACK_ANGLE {
            heading = turned(heading, super::facing::angle_difference(to, heading), rate);
        }
        u.facing = heading;
    }
    state.table.ai_other_constructing = false;
    state.table.ai_wisp_constructing = false;
    state.table.ai_hall_constructing = false;
    state.table.ai_ancient_constructing = false;
    if building.is_some() {
        for object in state.objects.values_mut() {
            if let Object::Unit(u) = object {
                u.entries.walk.retain(|entry| !cleanup.contains(entry));
            }
        }
        for entry in cleanup {
            state
                .table
                .free(state.table.now, entry, "AI build: assignment walk");
        }
        if type_id == i32::from_be_bytes(*b"usep")
            && let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
        {
            u.x = add(site[0], 176.0f32.to_bits());
            u.y = add(site[1], (-48.0f32).to_bits());
            // c-SEA-1: put at (8752, 4176) at the start of 1.349999, its
            // walk still going.
            u.facing = start[2];
        } else if type_id == i32::from_be_bytes(*b"uaod")
            && let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
        {
            // c-SEA-1: put at (9264, 5040) at the start of 37.527592.
            u.x = add(site[0], (-48.0f32).to_bits());
            u.y = add(site[1], (-112.0f32).to_bits());
            if let Some(heading) = walked {
                u.facing = heading;
            }
        } else if type_id == i32::from_be_bytes(*b"oalt")
            && let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
        {
            u.facing = 5.581_044_f32.to_bits();
        } else if type_id == i32::from_be_bytes(*b"eate")
            && let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
        {
            u.facing = 5.585_423_5_f32.to_bits();
        } else if type_id == i32::from_be_bytes(*b"otrb")
            && let Some(heading) = walked
            && let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
        {
            // A peon goes into its Burrow facing its walk, and comes out so
            // (c-SEA-2: 10444 at 36.298, 109.35 as its heading; 10594 at
            // 19.198, 60.83). PROVISIONAL: ours does not keep a facing that
            // has caught up with the heading; why is not read.
            u.facing = heading;
        }
        state
            .ai_build_followups
            .push((state.ticks + UPDATE, followup));
    }
}

/// Whether a builder walking to its plan's site starts the building at
/// this visit: the first update at which it is within 100 of the site
/// (SPEC-0026; c-SEA-2: the Human Altar of Kings at 1.949998, its builder
/// 96.2 from the site, 101.4 an update before). The builder starts where
/// it stands, facing its walk.
/// PROVISIONAL: used for the Human altar only; the other races' plans keep
/// their measured delays.
fn builder_at_site(state: &mut State, plan: &mut super::AiBuild) -> bool {
    if !state.update_now {
        return false;
    }
    let Some(u) = state.unit(Some(plan.1)) else {
        return false;
    };
    let (dx, dy) = (sub(u.x, plan.3[0]), sub(u.y, plan.3[1]));
    let near = real_of(add(mul(dx, dx), mul(dy, dy))) <= 100.0 * 100.0;
    // (A plan with start checks starts by them: `ai_build_checks_due`.)
    let near = near && !state.ai_build_checks.iter().any(|&(_, w)| w == plan.1);
    if !near {
        return false;
    }
    // Facing away it turns on the spot first (SPEC-0026; c-SEA-4: peon 42457
    // ordered at 189.265457 0.91 rad off its Burrow, started at 189.350281),
    // and the test is on the heading before the update's turn.
    let turned = u
        .movement
        .is_some_and(|m| !m.walking && m.next_update > state.ticks);
    if turned {
        return false;
    }
    let facing = u.movement.map_or(u.facing, |m| m.heading);
    let site = angle(sub(plan.3[0], u.x), sub(plan.3[1], u.y));
    if u.movement.is_some()
        && real_of(super::facing::angle_difference(site, normal(facing))).abs()
            > real_of(FACING_SITE)
    {
        return false;
    }
    plan.4 = [u.x, u.y, facing];
    true
}

/// The removals past which the reach test of `ai_site` fails: more than 15.
const SITE_REACH_LIMIT: u32 = 16;

/// The site a computer player's `SetProduce` gives a building of
/// `type_id` (SPEC-0026, "Buildings ordered by a computer player"): a
/// breadth-first search over 101 x 101 points 32 apart round the midpoint
/// of the town hall `hall` and its gold mine, the points classed by the
/// ground and by the footprints and zones of the buildings there.
/// PROVISIONAL: the class of ground not connected to the centre is not
/// made.
pub(super) fn ai_site(state: &State, owner: i32, type_id: i32, hall: u32) -> Option<[u32; 2]> {
    const N: i32 = 101;
    let h = state.unit(Some(hall))?;
    let (hx, hy) = (real_of(h.x), real_of(h.y));
    let mine = state
        .units
        .iter()
        .filter_map(|&m| state.unit(Some(m)).map(|u| (m, u)))
        .filter(|(_, u)| u.alive && matches!(&u.type_id.to_be_bytes(), b"ngol" | b"ugol"))
        .min_by(|a, b| {
            let d = |u: &super::Unit| {
                let (dx, dy) = (real_of(u.x) - hx, real_of(u.y) - hy);
                dx * dx + dy * dy
            };
            d(a.1).total_cmp(&d(b.1))
        })?
        .1;
    let (cx, cy) = ((hx + real_of(mine.x)) * 0.5, (hy + real_of(mine.y)) * 0.5);
    let (x0, y0) = (cx - 1600.0, cy - 1600.0);
    let min = [
        real_of(state.world_bounds[0]),
        real_of(state.world_bounds[1]),
    ];
    let texture_of = |t: i32| {
        state
            .data
            .units
            .get(&t)
            .and_then(|t| t.path_texture.as_ref())
            .and_then(|name| state.data.path_textures.get(name))
    };
    let width = texture_of(type_id).map_or(4, |t| t.width);
    let height = texture_of(type_id).map_or(4, |t| t.height);
    // Classes, strongest first: unbuildable, taken, (apart,) zones 0 .. 3,
    // free.
    const UNBUILDABLE: u8 = 0;
    const TAKEN: u8 = 1;
    const FREE: u8 = 7;
    let zone_class = |z: u8| 3 + z;
    let mut class = vec![FREE; (N * N) as usize];
    let cell = |v: f32, lo: f32| ((v - lo) / 32.0).floor() as i32;
    if let Some(grid) = state.grid.as_ref() {
        for j in 0..N {
            for i in 0..N {
                let (px, py) = (x0 + 32.0 * i as f32, y0 + 32.0 * j as f32);
                let cx0 = cell(px - 16.0 * width as f32, min[0]);
                let cy0 = cell(py - 16.0 * height as f32, min[1]);
                let ok = (cy0..cy0 + height)
                    .all(|yy| (cx0..cx0 + width).all(|xx| grid.buildable(xx, yy)));
                if !ok {
                    class[(j * N + i) as usize] = UNBUILDABLE;
                }
            }
        }
    }
    // The footprints and zones of the buildings and the gold mines in the
    // square.
    for &b in &state.units {
        let Some(u) = state.unit(Some(b)) else {
            continue;
        };
        let Some(t) = state.data.units.get(&u.type_id) else {
            continue;
        };
        if !u.alive || !t.building {
            continue;
        }
        let Some(tex) = texture_of(u.type_id) else {
            continue;
        };
        let (z, r) = match t.buff_type.as_str() {
            "townhall" => (0, t.buff_radius.unwrap_or(6)),
            "resource" => (1, t.buff_radius.unwrap_or(6)),
            "factory" => (2, t.buff_radius.unwrap_or(6)),
            "buffer" => (3, t.buff_radius.unwrap_or(6)),
            _ => (3, 6),
        };
        let (bx, by) = (real_of(u.x), real_of(u.y));
        let fi = ((bx - 16.0 * tex.width as f32 - x0) / 32.0).floor() as i32;
        let fj = ((by - 16.0 * tex.height as f32 - y0) / 32.0).floor() as i32;
        if fi + tex.width + r < 0 || fj + tex.height + r < 0 || fi - r >= N || fj - r >= N {
            continue;
        }
        let mut mark = |i: i32, j: i32, c: u8| {
            if (0..N).contains(&i) && (0..N).contains(&j) {
                let k = (j * N + i) as usize;
                class[k] = class[k].min(c);
            }
        };
        for j in fj - r..fj + tex.height + r {
            for i in fi - r..fi + tex.width + r {
                mark(i, j, zone_class(z));
            }
        }
        for j in fj..fj + tex.height {
            for i in fi..fi + tex.width {
                mark(i, j, TAKEN);
            }
        }
    }
    // The snap of a site to the building's grid.
    let o = if (16 * width) % 64 == 0 { 0.0 } else { 32.0 };
    let snap = |v: f32| v.signum() * ((v.abs() / 64.0).floor() * 64.0 + o);
    // The reach test: a high-level path from the centre to the site, at
    // most 15 removals (SPEC-0026, "The reach test"; c-SEA-4: the Night Elf
    // Moon Well of 173.598038, all 763 queries alike; the Undead's of
    // 61.429455 and 135.432404, 419 alike, distances included). The
    // class 2 of `path` is the one that does so.
    let to_cells = |x: f32, y: f32| {
        [
            ((x - min[0]) / 32.0).to_bits(),
            ((y - min[1]) / 32.0).to_bits(),
        ]
    };
    let centre = to_cells(cx, cy);
    let reaches = |x: f32, y: f32| {
        state.grid.as_ref().is_none_or(|g| {
            crate::path::high_level_path_cost(g, centre, to_cells(x, y), 2, SITE_REACH_LIMIT)
                .is_some()
        })
    };
    let mut queued = vec![false; (N * N) as usize];
    let mut done = vec![false; (N * N) as usize];
    let mut fallback: [Option<[u32; 2]>; 4] = [None; 4];
    let mut queue = std::collections::VecDeque::new();
    queue.push_back((50, 50));
    queued[(50 * N + 50) as usize] = true;
    while let Some((i, j)) = queue.pop_front() {
        let (px, py) = (x0 + 32.0 * i as f32, y0 + 32.0 * j as f32);
        let (sx, sy) = (snap(px), snap(py));
        let si = ((sx - x0) / 32.0).round() as i32;
        let sj = ((sy - y0) / 32.0).round() as i32;
        if (0..N).contains(&si) && (0..N).contains(&sj) {
            let k = (sj * N + si) as usize;
            if !done[k] {
                let site = [sx.to_bits(), sy.to_bits()];
                let c = class[k];
                if c == FREE {
                    if reaches(sx, sy) && place_allowed(state, owner, type_id, site) {
                        return Some(site);
                    }
                } else if (3..7).contains(&c) {
                    let z = (c - 3) as usize;
                    if fallback[z].is_none()
                        && reaches(sx, sy)
                        && place_allowed(state, owner, type_id, site)
                    {
                        fallback[z] = Some(site);
                    }
                }
            }
        }
        for (di, dj) in [
            (-1, 0),
            (-1, -1),
            (-1, 1),
            (1, 0),
            (1, -1),
            (1, 1),
            (0, -1),
            (0, 1),
        ] {
            let (ni, nj) = (i + di, j + dj);
            if (0..N).contains(&ni) && (0..N).contains(&nj) && !queued[(nj * N + ni) as usize] {
                queued[(nj * N + ni) as usize] = true;
                queue.push_back((ni, nj));
            }
        }
        if (0..N).contains(&si) && (0..N).contains(&sj) {
            done[(sj * N + si) as usize] = true;
        }
    }
    fallback.iter().rev().find_map(|f| *f)
}

/// The units standing on the square of a building ordered at `site` are
/// sent just outside it with a move order (SPEC-0026, "Units on the site
/// are moved away"): two script draws each, the side nearest to it, the
/// type's collision size plus 128 out. Their records come in the build
/// order's (`table::ObjectTable::ai_produce`).
/// PROVISIONAL: read on one unit (c-SEA-4: ghoul 42830 at 3.429963); which
/// units count as near and which owners move are not read.
fn clear_site(state: &mut State, builder: u32, type_id: i32, site: [u32; 2]) {
    let Some((on, (left, right, bottom, top))) = units_on_site(state, builder, type_id, site, 0.0)
    else {
        return;
    };
    clear_site_of(state, on, (left, right, bottom, top));
}

/// The units on the square of a building of `type_id` at `site`, within
/// their own size of it, but `builder`; and the square.
fn units_on_site(
    state: &State,
    builder: u32,
    type_id: i32,
    site: [u32; 2],
    margin: f32,
) -> Option<(Vec<u32>, (f32, f32, f32, f32))> {
    let facing = super::facing::from_degrees(270f32.to_bits());
    let (x0, x1, y0, y1) =
        super::obstacles::texture_rect(state, type_id, site[0], site[1], facing)?;
    let min = [
        real_of(state.world_bounds[0]),
        real_of(state.world_bounds[1]),
    ];
    let (left, right) = (min[0] + 32.0 * x0 as f32, min[0] + 32.0 * (x1 + 1) as f32);
    let (bottom, top) = (min[1] + 32.0 * y0 as f32, min[1] + 32.0 * (y1 + 1) as f32);
    let on: Vec<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&h| h != builder)
        .filter(|&h| {
            state.unit(Some(h)).is_some_and(|u| {
                let (x, y) = (real_of(u.x), real_of(u.y));
                // Within its own size of the square too (c-SEA-4: peon
                // 42149 15.57 above the barracks' square at 81.263550).
                let r = state
                    .data
                    .units
                    .get(&u.type_id)
                    .map_or(0.0, |t| real_of(t.collision))
                    + margin;
                u.alive
                    && !u.hidden
                    && !state.data.units.get(&u.type_id).is_some_and(|t| t.building)
                    && left - r <= x
                    && x <= right + r
                    && bottom - r <= y
                    && y <= top + r
            })
        })
        .collect();
    Some((on, (left, right, bottom, top)))
}

/// `units_on_site` with the place itself in the square.
fn units_inside_site(
    state: &State,
    builder: u32,
    type_id: i32,
    site: [u32; 2],
) -> Option<(Vec<u32>, (f32, f32, f32, f32))> {
    let (mut on, square) = units_on_site(state, builder, type_id, site, 0.0)?;
    let (left, right, bottom, top) = square;
    on.retain(|&h| {
        state.unit(Some(h)).is_some_and(|u| {
            let (x, y) = (real_of(u.x), real_of(u.y));
            left <= x && x <= right && bottom <= y && y <= top
        })
    });
    Some((on, square))
}

/// Sends units `on` just outside the square (`clear_site`).
fn clear_site_of(
    state: &mut State,
    on: Vec<u32>,
    (left, right, bottom, top): (f32, f32, f32, f32),
) {
    for h in on {
        let Some((x, y, size)) = state.unit(Some(h)).map(|u| {
            let size = state
                .data
                .units
                .get(&u.type_id)
                .map_or(0.0, |t| real_of(t.collision));
            (real_of(u.x), real_of(u.y), size)
        }) else {
            continue;
        };
        let ox = 32.0 * real_of(state.random.fraction());
        let oy = 32.0 * real_of(state.random.fraction());
        let m = size + 128.0;
        let (dl, dr, db, dt) = (x - left, right - x, y - bottom, top - y);
        let (dx, dy) = (dl.min(dr), db.min(dt));
        let point = if dy <= dx {
            let y = if dy == dt {
                top + m + oy
            } else {
                bottom - m - oy
            };
            [x + ox, y]
        } else {
            let x = if dx == dr {
                right + m + ox
            } else {
                left - m - ox
            };
            [x, y + oy]
        };
        // A walking unit stops where the order finds it (c-SEA-4: ghoul 42830
        // at 3.43).
        // A worker in its gathering cycle goes back to it at the move's end
        // (c-SEA-4: peon 42149 at 81.923187).
        let target = super::harvest::target_of(state, h);
        if let Some(t) = target.filter(|_| super::harvest::cycling(state, h)) {
            state.site_resume.insert(h, t);
        }
        let at = state.move_clock;
        stop_at(state, h, at);
        order(state, h, Order::Point, ORDER_MOVE, point.map(f32::to_bits));
        // Its harvest order's kept parts go with the plan's cleanup, the
        // newest first; the order's own record stays (c-SEA-4: ghoul
        // 42830's 44901 .. 44894 at 3.430063).
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            let mut old = std::mem::take(&mut u.entries.harvest_arrive);
            let n = u.entries.order.len().saturating_sub(1);
            old.extend(u.entries.order.drain(..n));
            let table = &state.table;
            old.sort_unstable_by_key(|&e| std::cmp::Reverse(table.creation_of(e)));
            state.table.site_move_cleanup.extend(old);
        }
        state.table.site_moves.push(h);
    }
}

/// The start checks of AI plans due in this tick's step: with a unit still
/// near the site's square (two cells round it, PROVISIONAL) the check
/// fails (`start_check_failed`) and comes again 0.5 s later; else the
/// building starts (SPEC-0026; c-SEA-4: the Orc barracks at q 81.387230
/// and 81.887230).
pub(super) fn ai_build_checks_due(state: &mut State) {
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.ai_build_checks)
        .into_iter()
        .partition(|&(at, _)| f32::from_bits(at) <= f32::from_bits(state.step_end));
    state.ai_build_checks = later;
    for (at, worker) in due {
        let Some(i) = state.ai_builds.iter().position(|p| p.1 == worker) else {
            continue;
        };
        let (type_id, site) = (state.ai_builds[i].2, state.ai_builds[i].3);
        let near =
            units_on_site(state, worker, type_id, site, 24.0).filter(|(on, _)| !on.is_empty());
        let Some((near, square)) = near else {
            let plan = state.ai_builds.remove(i);
            // The failed checks' records go first in the start's run (c-SEA-4:
            // 57792 at 81.883308).
            for e in state
                .ai_build_check_records
                .remove(&worker)
                .unwrap_or_default()
            {
                state.table.defer(e, "AI build: start check");
            }
            start_ai_build(state, plan);
            continue;
        };
        let mut plan = state.ai_builds.remove(i);
        start_check_failed(state, &mut plan, near, square, at);
        state.ai_builds.insert(i, plan);
    }
}

/// A builder at its site with units on the building's square does not start:
/// they are sent off it, and the start is tried again 0.5 s later
/// (SPEC-0026; c-SEA-4: peon 43046 at its Voodoo Lounge at 221.927536, peon
/// 43345 on the site, started at 222.431488). Returns the plan of one that
/// starts.
/// PROVISIONAL: the units whose place is in the square (a peon at its tree
/// 12.9 left of the burrow's square at 189.350281, does not count).
fn site_occupied(state: &mut State, mut plan: super::AiBuild) -> Option<super::AiBuild> {
    let (worker, type_id, site) = (plan.1, plan.2, plan.3);
    let Some((near, square)) =
        units_inside_site(state, worker, type_id, site).filter(|(on, _)| !on.is_empty())
    else {
        return Some(plan);
    };
    let clock = state.move_clock;
    stop_at(state, worker, clock);
    // Its walk ends there: it stands until the building starts, closing its cells
    // (c-SEA-4: peon 43345's search of 221.957474 meets it, one cell beside).
    state.moving.retain(|&h| h != worker);
    state.paths.remove(&worker);
    // The order stays on it for the AI, without an update to come.
    if let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
        && let Some(m) = u.movement.as_mut()
    {
        m.next_update = u64::MAX / 2;
    }
    let at = state.timers.time();
    start_check_failed(state, &mut plan, near, square, at);
    // The checks start it from here on.
    plan.0 = u64::MAX;
    state.ai_builds.push(plan);
    None
}

/// The start check of AI plan `plan` at queue time `at` finds units `near` its
/// site's `square`: each that does not walk off it yet is sent off
/// (`clear_site_of`), for the others two script draws; the check's record is
/// taken and it comes again 0.5 s later.
fn start_check_failed(
    state: &mut State,
    plan: &mut super::AiBuild,
    near: Vec<u32>,
    square: (f32, f32, f32, f32),
    at: u32,
) {
    let worker = plan.1;
    for h in near {
        if state
            .unit(Some(h))
            .is_some_and(|u| !u.entries.site_move.is_empty())
        {
            state.random.fraction();
            state.random.fraction();
        } else {
            clear_site_of(state, vec![h], square);
        }
    }
    // At the first, its build order's record goes 0.0001 s later and the last
    // two, its walk, at its next update among the walks freed there, the newest
    // first (91695, 91694 after ghoul 42460's 93537, 93536; c-SEA-4: 57756 at 81.383583, 57765, 57764 at
    // 81.413467; 91686 at 221.927628, 91695, 91694 at 221.957474).
    let order = (plan.5 != u32::MAX).then_some(plan.5);
    if order.is_some() {
        plan.5 = u32::MAX;
        let next = state.ticks + UPDATE;
        for e in std::mem::take(&mut plan.6) {
            state.table.late_frees.push((next, e));
            state.table.cluster_walks.push(e);
        }
    }
    let tick = state.table.now;
    let record = state.table.site_check_failed(tick, order);
    super::table::site_moves_taken(state);
    state
        .ai_build_check_records
        .entry(worker)
        .or_default()
        .push(record);
    state
        .ai_build_checks
        .push((add(at, 0.5f32.to_bits()), worker));
}

/// Unit `h`, given a new walk while it walks, steps on at its search,
/// losing no tick (`table::ai_wisp_wood_order`).
pub(super) fn step_on(state: &mut State, h: u32) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.restart = false;
    }
}

/// The enemy unit `h` would take now within its acquisition range, rated
/// as at an acquisition check (SPEC-0048).
pub(super) fn acquirable(state: &State, h: u32) -> Option<u32> {
    Targets::new(state).nearest_enemy(state, h)
}

/// Member `h` of a captain's attack whose target died is ordered to attack
/// again on the dead unit's place `at`, and takes `target` at once (SPEC-0027;
/// c-SEA-4: five Undead members on troll 40672 at 177.569778).
pub(super) fn captain_target_retaken(state: &mut State, h: u32, at: [u32; 2], target: Option<u32>) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let _ = at;
    if let Some(t) = target
        && let Some(point) = position_of(state, t)
    {
        let clock = order_clock(state);
        let tick = state.ticks;
        let pass = state.updates_started == tick;
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(m) = u.movement.as_mut()
        {
            m.commit(clock);
            // It stops where the order finds it, to its next update (c-SEA-4:
            // the Crypt Lord, 42894, 43414 and 33702 at 220.575348, five sixths
            // of a step made at 220.580338).
            m.velocity = [0, 0];
            [u.x, u.y] = absolute(m.origin, min);
            u.rel = Some(m.origin);
            // Given it within the updates before its own turn, it has that turn with
            // the next ones: a new walk goes in ahead of those stepped (SPEC-0021; c-SEA-4:
            // grunts 43590 and 38455 at 281.445557, searching at 281.475403).
            if pass && m.next_update <= tick {
                m.next_update = tick + 1;
            }
        }
        // A new path, without the wait of the old one (c-SEA-4: ghoul 42894
        // walking at 177.849197).
        state.paths.remove(&h);
        state.path_holds.remove(&h);
        // One out of reach keeps its attack waiting for its cooldown.
        let kept = state
            .unit(Some(h))
            .and_then(|u| u.attack)
            // Not a swing at another target before its hit: that hit never
            // comes (c-SEA-4: ghoul 42894, swinging at troll 35710 from
            // 234.246918, its target dead at 234.616150: no hit at 234.641).
            .filter(|a| a.target == t || !a.swinging(state))
            .filter(|_| !reaches(state, h, t));
        order(state, h, Order::Attack { target: t }, ORDER_ATTACK, point);
        set_attack_move(state, h, None);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.entries.captain_attack = true;
            u.entries.on_ai_move = false;
            // Its first tick of motion is not lost (c-SEA-4: ghoul 43329 walking
            // from 179.630493 with a full step at 179.660431).
            if let Some(m) = u.movement.as_mut() {
                m.skip = false;
                m.restart = false;
            }
            // Its attack waiting for its cooldown goes on with the new target:
            // at the cooldown's end it swings, or walks out of reach (c-SEA-4:
            // 43329 at 177.968948, 42830 at 177.929031).
            if let Some(mut a) = kept {
                a.target = t;
                // Past its backswing it waits for the cooldown's end.
                if a.resume.is_none_or(|r| r <= state.ticks) {
                    a.resume = None;
                    a.renew_at = None;
                    a.swing_q = u.cooldown_end;
                }
                u.attack = Some(a);
            }
        }
        if kept.is_some() && !state.attacking.contains(&h) {
            state.attacking.push(h);
        }
    }
}

/// Hero `h` is sent by its captain to pick up `item` (SPEC-0027, "Heroes
/// take items"): a smart order on it, its records taken by the caller.
pub(super) fn captain_item_order(state: &mut State, h: u32, item: u32) -> bool {
    let Some(at) = position_of(state, item) else {
        return false;
    };
    // From its place at the order (c-SEA-4: the Blood Mage at 202.500000).
    freeze(state, h);
    set_attack_move(state, h, None);
    order(state, h, Order::PickUp { item }, ORDER_SMART, at)
}

/// The walk of a held ghoul towards its AI's `tree`
/// (`table::ensnared_wood_ordered`).
pub(super) fn ensnared_wood_walk(state: &mut State, h: u32, tree: u32) {
    set_attack_move(state, h, None);
    if super::harvest::held_walk(state, h, tree) {
        state.ensnared_wood.insert(h);
    }
}

/// The queue time of an order given now: that of the hit it comes from, if any
/// (c-SEA-4: footman 42667's checks at q x.130920 after the kill of 241.120926).
/// A missile's impact is an event of the world, the queue then at the end of the
/// tick (c-SEA-4: ghoul 42830's checks at q x.371170 after the order of
/// 232.360840, q 232.361176).
fn order_time(state: &State) -> u32 {
    state
        .event_time
        .filter(|_| !state.impact_now)
        .unwrap_or_else(|| state.timers.time())
}

/// Unit `h`, with mana and no real hero, was given the AI's move to its captain's place:
/// it keeps its own checks for enemies, the first 0.01 s after the order, then every
/// 0.5 s (SPEC-0027, "The AI move (851988) of a member with mana"; c-SEA-4: image 37960
/// from 295.622498, ghoul 43414 found at 299.134399).
pub(super) fn move_checks_start(state: &mut State, h: u32) {
    let at = add(order_time(state), AFTER_DEATH);
    state.acquire_starts += 1;
    let seq = state.acquire_starts;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.next_acquire = at;
        u.acquire_seq = seq;
        u.entries.skip_check = false;
        u.entries.move_checks = u.movement.map(|m| m.given);
    }
}

/// Unit `h` of a captain's group is given its group attack to `point` again
/// (SPEC-0027, "Heroes take items"; c-SEA-4: the Crypt Lord after its
/// pick-up at 178.038803): an attack-move to the point, checking 0.01 s on.
pub(super) fn captain_attack_point(state: &mut State, h: u32, point: [u32; 2]) -> bool {
    if !order(state, h, Order::Point, ORDER_ATTACK, point) {
        return false;
    }
    let attack_move = AttackMove {
        point,
        next_check: add(order_time(state), AFTER_DEATH),
        resume_at: None,
        resume_q: None,
        periodic: None,
    };
    set_attack_move(state, h, Some(attack_move));
    state.acquire_starts += 1;
    let seq = state.acquire_starts;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.entries.captain_attack = true;
        u.entries.on_ai_move = false;
        u.entries.captain_order_point = Some(point);
        u.entries.formation_attack = false;
        u.entries.order_check_seq = seq;
        u.entries.target_attack = false;
        u.entries.captain_point = true;
        u.entries.order_check = true;
    }
    true
}

/// Member `h`, walking in its group's formation since queue time `at`, is on the
/// attack to the place of its captain's target `enemy`: it checks for one of its
/// own 0.01 s on, then every 0.5 s (SPEC-0027).
pub(super) fn captain_order_checks(state: &mut State, h: u32, at: u32, enemy: u32) {
    let Some(point) = position_of(state, enemy) else {
        return;
    };
    let attack_move = AttackMove {
        point,
        next_check: add(at, AFTER_DEATH),
        resume_at: None,
        resume_q: None,
        periodic: None,
    };
    set_attack_move(state, h, Some(attack_move));
    state.acquire_starts += 1;
    let seq = state.acquire_starts;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.entries.captain_attack = true;
        u.entries.on_ai_move = false;
        u.entries.order_check_seq = seq;
        u.entries.formation_attack = true;
        u.entries.target_attack = true;
        u.entries.captain_point = true;
        u.entries.order_check = true;
    }
}

/// Unit `h`, in the backswing of an attack that is over, has its captain's order to
/// `point` left: it goes on with it at the end (`target_died`).
pub(super) fn captain_order_waits(state: &mut State, h: u32, point: [u32; 2]) {
    let attack_move = AttackMove {
        point,
        next_check: add(order_time(state), AFTER_DEATH),
        resume_at: None,
        resume_q: None,
        periodic: None,
    };
    set_attack_move(state, h, Some(attack_move));
    // Its next target it takes under that order (c-SEA-4: footman 42456 at
    // 250.388351, 103087 .. 103093).
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.entries.captain_attack = true;
        u.entries.on_ai_move = false;
        u.entries.formation_attack = false;
        u.entries.target_attack = false;
        u.entries.captain_point = true;
        // With no reaction delay.
        u.entries.order_check = true;
    }
}

/// The point unit `h` goes to on a move away from its attacker.
pub(super) fn away_point(state: &State, h: u32) -> Option<[u32; 2]> {
    let u = state
        .unit(Some(h))
        .filter(|u| u.entries.flee_order && u.entries.order.len() == 8)?;
    let min = [state.world_bounds[0], state.world_bounds[1]];
    u.movement
        .filter(|m| m.order == Order::Point)
        .map(|m| absolute(m.target, min))
}

/// Unit `h` is given its move away to `point` again.
pub(super) fn away_again(state: &mut State, h: u32, point: [u32; 2]) {
    if order(state, h, Order::Point, ORDER_MOVE, point) {
        set_attack_move(state, h, None);
    }
}

/// Unit `h`, just ensnared by `caster` at `at` and given its captain's attack
/// to its point again, is offered the caster by the second notice of the hit:
/// it takes it when it is in range with the held range (SPEC-0050, "Two notices
/// per hit"; c-SEA-4: beetle 39552 on troll 35710, 137.1 away, at 220.864746).
/// PROVISIONAL: read for a member of an attack captain's group.
pub(super) fn caster_taken_held(state: &mut State, h: u32, caster: u32, at: u32) {
    let takes = state
        .unit(Some(h))
        .is_some_and(|u| u.alive && u.casting.is_none() && !u.attack_removed)
        && super::table::captain_attack_place(state, h).is_some()
        && state.unit(Some(caster)).is_some_and(|c| c.alive)
        && within_range(state, h, caster);
    if !takes {
        return;
    }
    let Some(place) = position_of(state, caster) else {
        return;
    };
    // The point of its order given again: the captain's target may have changed
    // since, the order has not (c-SEA-4: the beetle's (10274, 7644), 35710's
    // place, the captain on 39916 since 220.575348).
    // PROVISIONAL: the caster's place stands for it.
    if !captain_attack_point(state, h, place) {
        return;
    }
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.entries.ensnare_point = Some(place);
    }
    attack_check_after(state, h, at);
    if !order(
        state,
        h,
        Order::Attack { target: caster },
        ORDER_ATTACK,
        place,
    ) {
        return;
    }
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.unlimited = true;
    }
    let delay = mul(
        state.game_random[REACTION].fraction(),
        state.combat.reaction_delay,
    );
    react_until(state, h, add(at, delay));
    super::table::acquired(state, h);
}

/// Member `h` given its captain's attack with a target checks for a better
/// one 0.01 s after the event that gave it (SPEC-0027; c-SEA-4: image 37960 at 275.207764
/// and each second from there, the check of 275.197784 having told its captain).
pub(super) fn captain_check_after(state: &mut State, h: u32) {
    let at = add(
        state.event_time.unwrap_or_else(|| state.timers.time()),
        AFTER_DEATH,
    );
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.next_acquire = at;
        u.entries.skip_check = false;
    }
}

/// Member `h` given its captain's target at an update checks for a better one 0.01 s
/// after that update (SPEC-0019, "Checks while attacking").
pub(super) fn update_check_after(state: &mut State, h: u32) {
    let at = add(state.update_time, AFTER_DEATH);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.next_acquire = at;
        u.entries.skip_check = false;
    }
}

/// Whether a computer player lets its unit `h` move away when hit
/// (`SetHeroesFlee`, `SetUnitsFlee`; SPEC-0027).
pub(super) fn may_flee(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        let set = if crate::data::is_hero(u.type_id) {
            &state.heroes_flee
        } else {
            &state.units_flee
        };
        set.contains(&u.owner)
            && state
                .setup
                .slots
                .get(u.owner as usize)
                .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER)
    })
}

/// Unit `h` took damage from `attacker`: a computer player's unit may be
/// ordered to move away from it (SPEC-0027, "Computer units moving away
/// when hit"; c-SEA-4: ghoul 43329 at life 145 from troll 40672's hit at
/// 178.023834, a move 600 away).
/// PROVISIONAL: a hero's fixed distance at low life is not read (the
/// attacker's range plus 100 is taken), nor the distance from an attacker
/// without an attack.
pub(super) fn flee_test(state: &mut State, h: u32, attacker: u32, life_before: u32) {
    let Some(u) = state
        .unit(Some(h))
        .filter(|u| u.alive && u.illusion.is_none())
    else {
        return;
    };
    let computer = state
        .setup
        .slots
        .get(u.owner as usize)
        .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER);
    if !computer {
        return;
    }
    let hero = u.type_id.to_be_bytes()[0].is_ascii_uppercase();
    let allowed = if hero {
        state.heroes_flee.contains(&u.owner)
    } else {
        state.units_flee.contains(&u.owner)
    };
    // Already moving away, an allied spell orders it again (c-SEA-4: footman
    // 43219, away since 182.788925, again at 183.118240).
    // PROVISIONAL: read on this one.
    let ally_hit = state
        .unit(Some(attacker))
        .is_some_and(|a| !enemies(state, u.owner, a.owner));
    // Not one on the AI's move to its captain (order 851988; c-SEA-4: the
    // Blood Mage at 198.141998).
    let moving = u
        .movement
        .is_some_and(|m| m.order_id == ORDER_MOVE && u.entries.ai_move != Some(m.given));
    if !allowed || (!ally_hit && moving) {
        return;
    }
    // Nor a summoned one (c-SEA-4: Carrion Beetle 39552 hit by the trolls at
    // 220.575348 and 220.615265).
    // PROVISIONAL: a type made by a spell stands for the unit's mark.
    if super::cast::is_summon_type(state, u.type_id) {
        return;
    }
    // Not one casting (c-SEA-4: ghoul 42830 on Cannibalize at life 147, hit
    // at 187.134888 just after its order).
    if u.casting.is_some() {
        return;
    }
    let Some(data) = state.data.units.get(&u.type_id) else {
        return;
    };
    let Some(a) = state
        .unit(Some(attacker))
        .filter(|a| a.alive && !a.attack_removed)
    else {
        return;
    };
    let Some(ad) = state.data.units.get(&a.type_id) else {
        return;
    };
    if real_of(data.speed) < 100.0 || ad.weapon.is_none() {
        return;
    }
    // Not from an ally that attacks it (SPEC-0027).
    let theirs = a
        .attack
        .map(|t| t.target)
        .or(match a.movement.map(|m| m.order) {
            Some(Order::Attack { target }) => Some(target),
            _ => None,
        });
    if ally_hit && theirs == Some(h) {
        return;
    }
    // Hit by an allied hero's area spell it moves away from the enemy it
    // attacks, as from that enemy's hit, having no attack against the
    // spell's source (c-SEA-4: footmen 41519 and 43219 in the Blood Mage's
    // Flame Strike at 183.781860, both 200 from murloc 36720, their target;
    // 43219 at 182.788925 from 36818, on the strike's point); else from the
    // caster, also when an enemy damaged it before (41519, moving away, at
    // 184.111176: 700 from the Blood Mage).
    let ally = !enemies(state, u.owner, a.owner);
    let own_target = u
        .attack
        .map(|t| t.target)
        .or(match u.movement.map(|m| m.order) {
            Some(Order::Attack { target }) => Some(target),
            _ => None,
        });
    let last_id = own_target.filter(|&t| state.unit(Some(t)).is_some_and(|t| t.alive));
    let last = last_id
        .and_then(|l| state.unit(Some(l)))
        .filter(|l| ally && l.alive);
    let (from, source) = match (ally, last, state.damage_from) {
        (false, _, _) => ([a.x, a.y], Some(attacker)),
        (true, Some(l), _) => ([l.x, l.y], last_id),
        // Else from the caster as from its hit (c-SEA-4: footman 43219 at
        // 183.118240, 700 from the Blood Mage, range 600).
        (true, None, _) => ([a.x, a.y], Some(attacker)),
    };
    // The life before this hit's damage (c-SEA-4: 145 at 178.023834).
    let life = real_of(life_before);
    let max = real_of(u.life.max);
    let own = super::attack::weapon_for(state, u.type_id, Some(attacker))
        .filter(|_| !ally)
        .map(|w| real_of(w.range));
    let ra = super::attack::weapon_for(state, a.type_id, Some(h)).map_or(0.0, |w| real_of(w.range));
    let target = u
        .attack
        .map(|t| t.target)
        .or(match u.movement.map(|m| m.order) {
            Some(Order::Attack { target }) => Some(target),
            _ => None,
        });
    let flees = match own {
        None => true,
        Some(rm) => {
            let band = |k: f32| life >= k * 100.0 && life <= k * 100.0 + 10.0;
            let ensnared = a.entries.in_net(f32::from_bits(state.move_clock));
            if real_of(ad.speed) <= 0.0 && (rm > ra || (ensnared && target != Some(attacker))) {
                true
            } else if (ra >= 200.0 && rm <= 200.0 && (band(2.0) || band(1.0)))
                || (!(ra >= 200.0 && rm <= 200.0) && (1..=6).any(|k| band(k as f32)))
            {
                true
            } else if !hero {
                life < 150.0
            } else {
                band(4.0)
                    || band(3.0)
                    || (crate::data::is_hero(a.type_id) && ra < 200.0 && rm > 200.0)
                    || life < 200.0
                    || life < max / 3.0
            }
        }
    };
    if !flees {
        return;
    }
    let d = match source {
        Some(s) if s != attacker => {
            let st = state.unit(Some(s)).map_or(0, |s| s.type_id);
            super::attack::weapon_for(state, st, Some(h)).map_or(0.0, |w| real_of(w.range)) + 100.0
        }
        // A hero at low life, hit by an enemy (constant read, no case seen).
        Some(_) if hero && !ally && (life < 200.0 || life < max / 3.0) => 1200.0,
        Some(_) => ra + 100.0,
        None => 200.0,
    };
    // From the place the order commits: a walking unit stopped at the hit
    // (SPEC-0027; c-SEA-4: ghoul 43329 at 180.024673, its point (9988.805,
    // 5659.361)).
    // At the tick's clock, a hit after its events too (c-SEA-4: footman 41519
    // at 183.781860, + v * 0.009978 since its update; the Blood Mage hit in
    // the tick of its update of 198.141998, at that update's place).
    // A missile's impact comes at the end of its tick (43329 above).
    let hit_at = if state.impact_now {
        state.timers.time()
    } else {
        state.move_clock
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let up = u
        .movement
        .map_or([u.x, u.y], |m| absolute(m.position(hit_at), min));
    // In world units with the SPEC-0004 operations (SPEC-0027; c-SEA-4:
    // footman 43219's (452f2777, c5f96630) at 182.788925, IEEE 2 ulp off
    // flipping its first turn).
    let (dx, dy) = (sub(up[0], from[0]), sub(up[1], from[1]));
    let len = ow3_math::natives::sqrt(add(mul(dx, dx), mul(dy, dy)));
    let d = d.to_bits();
    // Away from itself it goes where it faces (SPEC-0027, "Damage from an
    // ally or from itself"; c-SEA-4: the Blood Mage at 193.292084, facing
    // 0x4064553f, 700 off).
    let point = if source == Some(h) || real_of(len) <= 0.0 {
        let facing = u.facing;
        let k = ow3_math::div(d, FLEE.to_bits());
        [
            add(
                up[0],
                mul(mul(FLEE.to_bits(), ow3_math::natives::cos(facing)), k),
            ),
            add(
                up[1],
                mul(mul(FLEE.to_bits(), ow3_math::natives::sin(facing)), k),
            ),
        ]
    } else {
        [
            add(up[0], mul(ow3_math::div(dx, len), d)),
            add(up[1], mul(ow3_math::div(dy, len), d)),
        ]
    };
    // The order commits a walking unit at the hit (SPEC-0027).
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
        && m.velocity != [0, 0]
    {
        m.commit(hit_at);
        m.velocity = [0, 0];
        m.walking = false;
        [u.x, u.y] = absolute(m.origin, min);
    }
    super::table::ai_flee_ordered(state, h);
    // Its footprint taken by another unit, its agent goes to the first free
    // cell of the rings round its own before the walk (SPEC-0021, "A unit
    // whose cells are taken is moved at the start of its walk"; c-SEA-4:
    // ghoul 43329 to (10736, 6032) at 178.023834).
    // PROVISIONAL: tested at this order and the AI's to a worker (`ai_reassigned`)
    // only; its old cells' entries are left out.
    put_on_free_cells(state, h);
    if order(state, h, Order::Point, ORDER_MOVE, point) {
        set_attack_move(state, h, None);
        super::table::ai_flee_walk(state, h);
    }
}

/// Unit `h` is ordered to cast: its attack-move is held aside for the
/// cast, not taken up again by its periodic checks (SPEC-0041; c-SEA-4:
/// the Crypt Lord's captain attack held through its Carrion Beetles of
/// 181.062515).
/// PROVISIONAL: its resumption at the cast's end is not done.
pub(super) fn hold_attack_move(state: &mut State, h: u32) {
    let next_check = add(state.timers.time(), AFTER_DEATH);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        if let Some(a) = u.attack_move.take() {
            state.held_attack_moves.insert(h, a);
        } else if let Some(m) = u.movement
            && u.entries.captain_attack
            && matches!(m.order, Order::Point | Order::Attack { .. })
        {
            // A captain's attack without an attack-move of its own: its goal
            // point (c-SEA-4: the Crypt Lord's (10984.75, 6016.25)).
            state.held_attack_moves.insert(
                h,
                AttackMove {
                    point: m.target,
                    next_check,
                    resume_at: None,
                    resume_q: None,
                    periodic: None,
                },
            );
        } else if let Some(point) = u.entries.group_point {
            // One on a target of its own: its group's point (c-SEA-4: the
            // Crypt Lord at 187.549026, back on (11055.54, 6013.12) at
            // 188.008072).
            state.held_attack_moves.insert(
                h,
                AttackMove {
                    point,
                    next_check,
                    resume_at: None,
                    resume_q: None,
                    periodic: None,
                },
            );
        }
    }
}

/// Whether a member arrives at the first step of its new cluster, standing in reach
/// of its place there: that step comes before those of the older walks (c-SEA-4: the
/// Priestess's record 106669 of 260.025940 before 106559, 106558).
pub(super) fn cluster_arrives_at_once(state: &State) -> bool {
    let tick = state.ticks;
    let min = [state.world_bounds[0], state.world_bounds[1]];
    state
        .clusters
        .iter()
        .filter(|c| c.first <= tick && (c.updates == 0 || state.update_now && c.updates == 1))
        .any(|c| {
            // Before that step its places are not laid out yet.
            let places = c.waypoints.is_empty().then(|| first_places(state, c, min));
            c.members.iter().enumerate().any(|(i, &h)| {
                let goal = |m: &Moving| match &places {
                    Some(p) => p.get(i).copied(),
                    None => Some(member_goal(state, h, m.target)),
                };
                state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .is_some_and(|m| {
                        m.order == Order::Point
                            && !m.arrived
                            && !state.updated.contains(&h)
                            && m.velocity == [0, 0]
                            && goal(&m).is_some_and(|goal| {
                                within_reach(m.position(state.move_clock), goal, ARRIVAL)
                            })
                    })
            })
        })
}

/// The places (relative world units) the members of cluster `c` get at its first
/// step, in its order, as `groups_step` lays them out; none for a path of more
/// legs, or with a member gone.
fn first_places(state: &State, c: &Cluster, min: [u32; 2]) -> Vec<[u32; 2]> {
    let (mut members, _) = cluster_members(state, &c.members, min);
    if members.len() < 2 || members.len() != c.members.len() {
        return Vec::new();
    }
    if c.at_order.len() == members.len() {
        for (m, &p) in members.iter_mut().zip(&c.at_order) {
            m.position = p;
        }
    }
    let goal = mul_both(relative(c.goal, min), CELL);
    let leader = members[nearest(&members, goal)].position;
    let class = c
        .members
        .iter()
        .filter_map(|&h| state.unit(Some(h)))
        .map(|u| {
            crate::path::size_class(state.data.units.get(&u.type_id).map_or(0, |t| t.collision))
        })
        .max()
        .unwrap_or(0);
    let path = cluster_path(state, leader, goal, class);
    let [w] = path[..] else {
        return Vec::new();
    };
    let lead = c.lead.unwrap_or(leader);
    let angle = angle(sub(w[0], lead[0]), sub(w[1], lead[1]));
    super::formation::offsets(&members, angle)
        .iter()
        .zip(&c.members)
        .map(|(&o, &h)| {
            let place =
                replaced_place(state, h, w, o).unwrap_or([add(w[0], o[0]), add(w[1], o[1])]);
            mul_both(place, CELLS_TO_WORLD)
        })
        .collect()
}

/// The goal of unit `h` walking to `target` (absolute world), relative to
/// the world corner: a member's place as the cluster laid it out, in
/// cells, not rounded through the absolute target (c-SEA-4: footman
/// 41519's place (645.2678, 86.3801) of 152.0, y 0x42ACC29B).
fn member_goal(state: &State, h: u32, target: [u32; 2]) -> [u32; 2] {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    match state.member_places.get(&h) {
        Some(&place) => {
            let exact = mul_both(place, CELLS_TO_WORLD);
            if absolute(exact, min) == target {
                exact
            } else {
                relative(target, min)
            }
        }
        None => relative(target, min),
    }
}

/// Unit `h` takes a new walk at an event of this tick before its update
/// here: that update makes no step, turn or test for it; the walk acts
/// from its next update (SPEC-0019, "After the swing"; c-SEA-4: ghoul
/// 42894's cooldown end at 180.922806, its first turn at 180.952744).
pub(super) fn rest_this_update(state: &mut State, h: u32) {
    let tick = state.ticks;
    if state.update_now
        && state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .is_some_and(|m| m.next_update <= tick)
    {
        state.order_rests.insert(h, (tick, [0, 0]));
    }
}

/// The point of unit `h`'s attack-move held aside for a cast, taken off
/// (`hold_attack_move`).
pub(super) fn take_held_attack_point(state: &mut State, h: u32) -> Option<[u32; 2]> {
    state.held_attack_moves.remove(&h).map(|a| a.point)
}

/// Unit `h`, walking, stops at queue time `at`: its place committed then,
/// velocity 0. Whether it was walking.
pub(super) fn halt_at(state: &mut State, h: u32, at: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
        && m.velocity != [0, 0]
    {
        m.commit(at);
        m.velocity = [0, 0];
        m.walking = false;
        [u.x, u.y] = absolute(m.origin, min);
        u.rel = Some(m.origin);
        return true;
    }
    false
}

/// Whether unit `h` waits its reaction delay.
pub(super) fn reacting(state: &State, h: u32) -> bool {
    state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| m.reaction_end.is_some() || m.reaction.is_some())
}

/// Unit `h` starts its chase of `target` anew: a stop and the attack
/// order again (`attack_checks`); whether it was given.
pub(super) fn chase_anew(state: &mut State, h: u32, target: u32) -> bool {
    let order_id = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .filter(|m| m.order == (Order::Attack { target }))
        .map(|m| m.order_id);
    let (Some(id), Some(pos)) = (order_id, position_of(state, target)) else {
        return false;
    };
    stop_commit(state, h);
    // A search held since it took the target stays held (SPEC-0020, "Search throttle";
    // c-SEA-4: image 37960, searched at 302.834891, walking anew from 302.914889, its next
    // search at 303.134883).
    follow::keep_hold(state, h);
    order(state, h, Order::Attack { target }, id, pos)
}

/// Captain member `h` is sent to its captain's home with a `move`
/// (SPEC-0027, "The captain's home and the return home").
pub(super) fn captain_home_move(state: &mut State, h: u32, home: [u32; 2]) {
    freeze(state, h);
    // It stands where it stopped: the group is laid out from there (c-SEA-4: the
    // Blood Mage at (9251.303, -9294.100) at 261.000000, the formation at 2.8556).
    let min = [state.world_bounds[0], state.world_bounds[1]];
    if state.captain_second.is_some()
        && let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement
        && m.velocity == [0, 0]
    {
        [u.x, u.y] = absolute(m.origin, min);
    }
    if order(state, h, Order::Point, ORDER_MOVE, home) {
        set_attack_move(state, h, None);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.entries.home_move = u.movement.map(|m| m.given);
            u.entries.home_point = Some(home);
        }
    }
}

/// Its captain gives unit `h` the AI move (851988) to `place` in the unit's own update.
pub(super) fn captain_ai_move(state: &mut State, h: u32, place: [u32; 2]) {
    freeze(state, h);
    state.ai_path_priority.insert(h);
    ai_move_ordered(state, h, place, true);
}

/// Unit `h`'s walk made during the cluster pass: its first update with the
/// walk comes a cycle after the next one (SPEC-0021).
/// PROVISIONAL: read on a move away's end.
pub(super) fn first_step_cycle_later(state: &mut State, h: u32) {
    let tick = state.ticks;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        let next = m.next_update.max(tick + UPDATE);
        m.next_update = next + UPDATE;
        u.entries.delayed_update = Some(next);
    }
}

/// A walk made in place of one held back by `first_step_cycle_later`:
/// the unit updates in the next cycle again.
pub(super) fn first_step_restored(state: &mut State, h: u32) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(next) = u.entries.delayed_update.take()
        && next > state.ticks
        && let Some(m) = u.movement.as_mut()
    {
        m.next_update = next;
    }
}

/// Unit `h` takes its attack without its reaction delay.
pub(super) fn no_reaction(state: &mut State, h: u32) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.reaction = None;
        m.reaction_end = None;
        m.swing_waits = false;
    }
}

/// The cooldown a `move` order sets on a ranged attack (SPEC-0019, "A move
/// order holds a ranged attack for 0.5 s").
const MOVE_HOLD: f32 = 0.5;

/// A `move` order of unit `h` starts or ends at queue time `q`: a ranged
/// weapon's cooldown runs to 0.5 s from then if it would end earlier (c-SEA-4:
/// the Blood Mage's move away ended at 188.062881, its swing at 188.562881).
/// PROVISIONAL: ranged is taken as a weapon with a missile or artillery; which
/// kinds the game leaves out is not read.
fn move_hold(state: &mut State, h: u32, q: u32) {
    let Some(u) = state.unit(Some(h)) else {
        return;
    };
    let Some(weapon) = super::attack::weapon_for(state, u.type_id, None)
        .filter(|w| w.kind != crate::data::WeaponKind::Normal)
    else {
        return;
    };
    let end = add(q, MOVE_HOLD.to_bits());
    let point = super::attack::ticks(weapon.damage_point);
    let ready = state.ticks + super::attack::ticks(MOVE_HOLD.to_bits()) + point;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && real_of(u.cooldown_end) < real_of(end)
    {
        u.cooldown_end = end;
        u.weapon_ready = u.weapon_ready.max(ready);
    }
}
