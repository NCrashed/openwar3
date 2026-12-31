//! A running game: scripts on the interpreter, driven by game time.
//!
//! [`Game`] owns the interpreter and the sleeping threads; [`State`] holds
//! everything the natives work on, shared with them. Natives that are not
//! implemented here are stubs returning default values.
//!
//! Behaviour follows SPEC-0002 (time, timers, sleeps) and SPEC-0005
//! (threads and sleeping in callbacks). Points no spec covers yet are
//! marked PROVISIONAL and listed in specs/QUESTIONS.md.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use ow3_formats::map::strings::RESOLVING_NATIVES;
use ow3_jass::ast::Script;
use ow3_jass::check::{Program, Type};
use ow3_jass::semantics::Value;
use ow3_jass::vm::{LoadError, NativeFn, Natives, Outcome, RuntimeError, Thread, Vm};
use ow3_math::{add, div, i2r, mul, sub};

use crate::clock::{CHUNK_MICROS, FrameClock, Speed, Step};
use crate::data::ObjectData;
use crate::map::Map;
use crate::random::Random;
use crate::sleep::SleepQueue;
use crate::timers::{Fired, LONG_PART, TimerId, TimerQueue, raise_timeout, split_timeout};

/// Registers a native: `add` is the registering closure and `state` the
/// shared state, which the body sees as `state`.
macro_rules! native {
    ($add:ident, $shared:ident, $declaration:expr, |$vm:ident, $state:ident, $args:ident| $body:expr) => {{
        let $state = $shared.clone();
        $add(
            $declaration,
            Rc::new(move |$vm: &mut Vm, $args: &[Value]| {
                #[allow(unused_variables)]
                let $state = &$state;
                let _ = (&$vm, $args);
                $body
            }),
        );
    }};
}

mod base;
mod boards;
mod burrow;
mod cast;
pub use attack::MissileView;
pub use boards::Button;
pub use creeps::CREEPS;
mod attack;
mod auras;
mod blight;
mod creeps;
mod defend;
mod enumerate;
mod expansion;
mod facing;
pub mod fog;
pub mod follow;
mod formation;
mod graveyard;
mod harvest;
mod heroes;
mod movement;
mod obstacles;
pub mod players;
mod portal;
mod queue;
mod regions;
mod repair;
mod revive;
mod shops;
pub mod table;
mod training;
mod walking;
mod widgets;
mod wrap;

/// The first handle id (SPEC-0006).
const FIRST_HANDLE: u32 = 0x0010_0000;
/// PROVISIONAL: ids the game takes before the players, so that `Player(0)`
/// is 0x100008 as in SPEC-0006; the 16 players follow in order.
const RESERVED_HANDLES: u32 = 8;
/// `GAME_STATE_TIME_OF_DAY`, a float game state.
const GAME_STATE_TIME_OF_DAY: i32 = 2;
/// Hours of the clock per second of game time (0.05).
const HOURS_PER_SECOND: u32 = 0x3D4C_CCCD;

/// What a handle refers to.
#[derive(Clone, Debug)]
pub enum Object {
    Timer(Timer),
    Trigger(Trigger),
    TriggerAction,
    TriggerCondition,
    BoolExpr(BoolExpr),
    Event,
    /// A player slot, made on first use by `Player` and the like.
    Player(i32),
    /// Player ids, enumerated in increasing order.
    Force(BTreeSet<i32>),
    /// Unit handles in the order they were added.
    Group(Vec<u32>),
    Unit(Box<Unit>),
    Destructable(Destructable),
    Item(Item),
    Leaderboard(boards::Leaderboard),
    Multiboard(boards::Multiboard),
    MultiboardItem {
        board: u32,
        row: i32,
        column: i32,
    },
    Dialog(boards::Dialog),
    Button(boards::Button),
    /// An object of a kind the simulation does not model yet.
    Opaque,
    Location {
        x: u32,
        y: u32,
    },
    Rect {
        min_x: u32,
        min_y: u32,
        max_x: u32,
        max_y: u32,
    },
    FogModifier(fog::Modifier),
    /// A set of cells (SPEC-0049).
    Region(regions::Region),
}

/// What an entry of the timer queue stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// A run of the timer with this handle.
    Timer(u32),
    /// A queued region event (SPEC-0049).
    RegionEvent,
}

/// A `boolexpr`: a function made by `Condition` or `Filter`, or `And`,
/// `Or` and `Not` of other boolexprs.
#[derive(Clone, Copy, Debug)]
pub enum BoolExpr {
    Function(usize),
    And(Option<u32>, Option<u32>),
    Or(Option<u32>, Option<u32>),
    Not(Option<u32>),
}

/// PROVISIONAL: a placeholder destructable, as placed in `war3map.doo`.
#[derive(Clone, Debug)]
pub struct Destructable {
    type_id: i32,
    x: u32,
    y: u32,
    /// Hit points as a bit pattern, and the most there can be.
    life: u32,
    max_life: u32,
    alive: bool,
    /// The facing in radians as stored, and the cells its pathing texture
    /// covers in the grid now (SPEC-0022).
    facing: u32,
    footprint: obstacles::Footprint,
    /// The tick of its last damage and of its death, for the viewer.
    hit_at: Option<u64>,
    died_at: Option<u64>,
}

/// A destructable that was damaged or died (`Game::changed_destructables`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DestructableChange {
    pub index: usize,
    pub hit_at: Option<u64>,
    pub died_at: Option<u64>,
}

/// PROVISIONAL: a placeholder item lying on the ground.
#[derive(Clone, Debug)]
pub struct Item {
    type_id: i32,
    x: u32,
    y: u32,
    /// Hit points as a bit pattern (SPEC-0015).
    life: u32,
    /// The hero carrying it, if one picked it up.
    carried_by: Option<u32>,
    /// Its charges left.
    charges: i32,
    /// Its four objects of the engine's table, and those of its ability on
    /// the hero that carries it (`table::item_picked`).
    objects: Vec<u32>,
    held: Vec<u32>,
}

/// PROVISIONAL: a placeholder unit with what the enumerations need, until
/// units are specified.
#[derive(Clone, Debug)]
pub struct Unit {
    owner: i32,
    type_id: i32,
    x: u32,
    y: u32,
    /// Its position relative to the world corner as its movement last
    /// gave it, finer than `x`, `y` (SPEC-0018, "Units of storage").
    rel: Option<[u32; 2]>,
    /// In radians (SPEC-0013, see [`facing`]).
    facing: u32,
    /// A turn started by `SetUnitFacing`.
    turn: Option<facing::Turn>,
    /// The attack the unit is making (SPEC-0016).
    attack: Option<attack::Attacking>,
    /// An `attack` order to a point in progress (SPEC-0019).
    attack_move: Option<movement::AttackMove>,
    /// The move order it follows (SPEC-0018).
    movement: Option<movement::Moving>,
    /// A unit with a weapon looks for targets `100 * x` ticks after its
    /// creation and then every 100 ticks, `x` (a real in `0..1`) drawn
    /// when it is created (SPEC-0019, "Acquisition by idle units");
    /// [`NO_PHASE`] for a unit without a weapon.
    acquire_phase: u32,
    /// When its next acquisition check expires on the movement clock: an
    /// engine timer at its creation plus `0.5 * x` s, then every 0.5 s.
    next_acquire: u32,
    /// The number of the start of that timer, for the order of checks with
    /// the same expiry.
    acquire_seq: u64,
    /// Its check was restarted by the death of its target.
    after_death: bool,
    /// The periodic check of a unit with no attack-move, kept through the
    /// backswing after a kill, where it only records a target.
    idle_periodic: Option<u32>,
    /// It has no target check until its next order (SPEC-0045: after
    /// Divine Shield).
    checks_off: bool,
    /// The tick at which it walks back to its guard point, the place it
    /// was created at, after an attack it took on its own ended.
    guard_return: Option<u64>,
    /// The target of its attack and the number of the order that took it,
    /// kept while the attack goes on (SPEC-0019: attackers of a dead unit
    /// are handled in the order they took it).
    target_taken: Option<(u32, u64)>,
    /// The cells of 256 its box covers in the grid of calls for help, with
    /// the order in which it entered each (SPEC-0019).
    call_cells: Vec<((i64, i64), u64)>,
    /// Until when (queue time) damage to it makes no call for help.
    call_until: u32,
    /// The attacker of the last call for help that reached it, answered or
    /// not: taken by a check that finds no enemy in range (SPEC-0019).
    remembered: Option<u32>,
    /// `PauseUnit`: the unit does not act.
    paused: bool,
    /// The tick `PauseUnit` let it act again in.
    unpaused_at: Option<u64>,
    /// Made invulnerable by `SetUnitInvulnerable`.
    script_invulnerable: bool,
    /// A town hall upgrading to its type, from that tick (SPEC-0053).
    upgrading: Option<u64>,
    /// A hero's attributes in points (`SetHeroStr` and the others); 0
    /// for others.
    strength: i32,
    agility: i32,
    intelligence: i32,
    /// The agility, intelligence and strength of these that the items it
    /// carries give (SPEC-0034).
    item_bonus: [i32; 3],
    /// A hero's experience and level (SPEC-0033); level 0 for others.
    xp: i64,
    level: i64,
    /// The abilities a hero learned with their levels, the skill points it
    /// spent, and when each ability is ready again (SPEC-0035).
    skills: Vec<(i32, i32)>,
    spent: i32,
    ready: Vec<(i32, u64)>,
    /// The ability it casts or walks to cast (SPEC-0035).
    casting: Option<cast::Casting>,
    /// The counters of its chance-on-attack abilities, and the ability
    /// that procs on the swing under way, with its level (SPEC-0036).
    proc_counters: Vec<(i32, u32)>,
    procced: Option<(i32, i32)>,
    /// Stunned until this tick, and its attack slowed until a tick by a
    /// factor of its attack speed (SPEC-0037).
    stunned_until: Option<u64>,
    /// The tick a root of Entangling Roots ends: till then it neither moves
    /// nor attacks.
    rooted_until: Option<u64>,
    /// The queue time at which its order comes back after the stun.
    stun_back: Option<u32>,
    /// The stun dropped a swing of an attack it acquired (SPEC-0037).
    stun_dropped_acquired: bool,
    /// On hold position: it takes no target out of its reach (SPEC-0019).
    holding: bool,
    /// Its attack ability was removed (`UnitRemoveAbility` 'Aatk'): it
    /// takes no targets.
    attack_removed: bool,
    /// Its acquisition range set by a script (`SetUnitAcquireRange`), in
    /// place of its type's.
    acquire_range: Option<u32>,
    /// A thunder clap's movement slow on it: `DataC` (SPEC-0037).
    move_slow: Option<u32>,
    /// The tick its aura was set up in (learned, or the unit made).
    aura_setup: Option<u64>,
    /// The queue time of a learned aura's setup, the origin of its passes.
    aura_q: Option<u32>,
    /// The order of its aura's setup among all auras (SPEC-0038).
    aura_order: u64,
    slowed_until: Option<(u64, u32)>,
    /// The aura buffs it has: the aura ability, its level and the tick of
    /// the last check that found it in reach (SPEC-0038).
    buffs: Vec<(i32, i32, u64)>,
    /// The tick in which it learned Brilliance Aura, the origin of the
    /// aura's pulses (SPEC-0046).
    aura_learned: Option<u64>,
    /// Invulnerable (Divine Shield) up to this tick, exclusive
    /// (SPEC-0045).
    invulnerable_until: Option<u64>,
    /// Its Wind Walk (SPEC-0040).
    wind_walk: Option<cast::WindWalk>,
    /// An Avatar on it: the queue time of its end, its attack bonus, its life
    /// bonus and the queue time its first second ends, 0 once passed
    /// (c-SBV-1).
    avatar: Option<[u32; 4]>,
    /// Raised by Animate Dead: the records of the game sum leave it out.
    raised: bool,
    /// Set for an illusion (SPEC-0040, Mirror Image).
    illusion: Option<cast::Illusion>,
    /// Who stunned it last, and the tick of the zero hit that follows the
    /// stun's end (SPEC-0037).
    stunner: Option<u32>,
    zero_hit: Option<u64>,
    /// The earliest tick of its next hit, a cooldown after the last one.
    weapon_ready: u64,
    /// When the cooldown of its last swing expires, on the queue: a new
    /// swing waits for it (c-RXR-1: grunt 15 at 12.2299929).
    cooldown_end: u32,
    /// The start number of that cooldown timer: hits due at the same time
    /// come in the order of the cooldowns that timed their swings.
    cooldown_seq: u64,
    /// The target of that swing.
    cooldown_target: u32,
    /// When the backswing of its last hit ends, on the queue.
    backswing_end: u32,
    /// `orientInterp` of the type.
    orient_interp: u8,
    life: Regenerating,
    mana: Regenerating,
    /// Its blight-only life regeneration has already been activated. The
    /// later ground check only makes a rate part on an inactive-to-active
    /// transition (hub #15, c-SEA-1 turn 172).
    blight_regen_active: bool,
    alive: bool,
    hidden: bool,
    user_data: i32,
    /// The tick the unit died at.
    died_at: Option<u64>,
    /// Gold of a mine.
    resources: i32,
    /// A worker's gathering and its load (SPEC-0029).
    harvest: Option<harvest::Harvest>,
    /// Where it was created, and what a creep keeps (SPEC-0030).
    home: [u32; 2],
    /// The unsnapped point requested when it was created. The melee setup
    /// recycles the starting ghoul's guard position back to this point.
    guard_point: [u32; 2],
    creep: creeps::Creep,
    /// Its queued orders (SPEC-0031).
    orders: queue::Queue,
    /// A building's pathing texture in the grid (SPEC-0022).
    footprint: Option<Box<obstacles::Footprint>>,
    /// A building under construction (SPEC-0026).
    construction: Option<Box<Construction>>,
    /// The queue of a building that trains units, and its rally point
    /// (SPEC-0027).
    queue: Option<Box<training::Queue>>,
    rally: Option<[u32; 2]>,
    /// An order `GetUnitCurrentOrder` gives for a while instead of the
    /// unit's own (SPEC-0027): the id and the tick it holds until.
    shown_order: Option<(i32, u64)>,
    /// Its last region test (SPEC-0049).
    region_test: regions::Tested,
    /// The entries of the object table it holds (SPEC-0024).
    entries: table::UnitEntries,
}

/// A building under construction (SPEC-0026, "Construction progress"):
/// its life is `base + rate * (T - Tb)` from the clock `Tb` of tick
/// `begin` on, and it is finished when the next tick's clock reaches
/// `Tb + build_time`.
///
/// PROVISIONAL (SPEC-0026 does not cover it): the work stops while no
/// worker builds it, the life staying where it is, and goes on from that
/// life when a worker comes back, `base` then that life and the end the
/// time the rest takes at `rate`. Damage taken is kept apart (`lost`) and
/// taken off the growing life.
#[derive(Clone, Debug, PartialEq)]
pub struct Construction {
    base: u32,
    rate: u32,
    /// The rate alone, the factor of its helpers on it, and the worker who
    /// started it (c-SBZ-1, hub #13).
    base_rate: u32,
    factor: u32,
    pub(crate) builder: u32,
    /// It grows without a worker (an Undead building, SPEC-0026 "Other
    /// races"), and the worker hidden inside it while it builds (a wisp
    /// or a peon).
    pub(crate) alone: bool,
    pub(crate) inside: Option<u32>,
    /// Started by a computer player's builder that stands at it with no
    /// movement while it works (a Human builder of the melee AI).
    pub(crate) ai_standing: bool,
    /// Its builder turns to it before the work begins (hub #14).
    turning: bool,
    /// The helpers paying for it, and the queue times its gold and lumber
    /// timers expire (hub #13).
    paying: usize,
    pay: [Option<u32>; 2],
    /// Its helpers and the queue times they started (their 1.0 s timers),
    /// whether its first builder left, and a helper taking over: it, the
    /// tick its takeover ends and the work order it made.
    helpers: Vec<(u32, u32)>,
    gone: Option<u32>,
    taking: Option<(u32, u64, u32)>,
    max: u32,
    build_time: u32,
    begin: u64,
    tb: Option<u32>,
    /// How often the clock has started over since it (`wrap`).
    turns: u32,
    /// Whether work has begun once.
    started: bool,
    /// The life lost to damage, and the life set in the last tick.
    lost: u32,
    last: u32,
}

impl Construction {
    pub(crate) fn new(base: u32, rate: u32, max: u32, build_time: u32, begin: u64) -> Self {
        Construction {
            base,
            rate,
            base_rate: rate,
            factor: 0x3F80_0000,
            builder: 0,
            turning: false,
            paying: 0,
            pay: [None, None],
            helpers: Vec::new(),
            gone: None,
            taking: None,
            max,
            build_time,
            begin,
            tb: None,
            turns: 0,
            started: false,
            alone: false,
            inside: None,
            ai_standing: false,
            lost: 0,
            last: base,
        }
    }

    /// The life grown by clock `clock`, at least `base`.
    fn grown(&self, clock: u32) -> u32 {
        let Some(tb) = self.tb else {
            return self.base;
        };
        let life = add(
            self.base,
            mul(self.rate, wrap::passed(clock, tb, self.turns)),
        );
        if f32::from_bits(life) < f32::from_bits(self.base) {
            self.base
        } else {
            life
        }
    }

    /// Work begins at clock `tb`; when it will be done.
    fn work(&mut self, tb: u32) -> u32 {
        let left = if self.started {
            div(sub(self.max, self.base), self.rate)
        } else {
            self.build_time
        };
        self.started = true;
        self.tb = Some(tb);
        self.turns = 0;
        add(tb, left)
    }

    /// Growing from clock `clock` at its rate, when it will be done; never
    /// while it stands still.
    fn end(&self, clock: u32) -> Option<u32> {
        (self.rate != 0).then(|| add(clock, div(sub(self.max, self.base), self.rate)))
    }
}

/// `PLAYER_STATE_RESOURCE_FOOD_CAP`.
const PLAYER_STATE_RESOURCE_FOOD_CAP: i32 = 4;

/// Acolytes whose build order runs out in this tick stand idle, those before queue time
/// `until`, all of the tick without one (SPEC-0026): a timer of 1.0 s from the start's own
/// time (c-SEA-4: 33563, its Tomb of Relics started at 274.337189, released at 275.337189
/// after the Blademaster's reaction delay, over at 275.337154).
pub(crate) fn builders_released(state: &mut State, until: Option<u32>) {
    let end = add(state.move_clock, crate::timers::TICK);
    let (due, later): (Vec<_>, Vec<_>) =
        std::mem::take(&mut state.released)
            .into_iter()
            .partition(|&(_, at)| {
                f32::from_bits(at) <= f32::from_bits(end)
                    && until.is_none_or(|u| f32::from_bits(at) < f32::from_bits(u))
            });
    state.released = later;
    for (h, _) in due {
        movement::stop(state, h);
        let release = match state.objects.get_mut(&h) {
            Some(Object::Unit(u)) => {
                u.shown_order = None;
                std::mem::take(&mut u.entries.ai_build_release)
            }
            _ => Vec::new(),
        };
        if !release.is_empty() {
            state.ai_released_builders.insert(h);
            // The acolyte's one-second construction order ends in an engine
            // update. Its retained plan records surround that update's
            // transient record in their observed cleanup order (c-SEA-1,
            // turn 25, hub #15).
            let update = state
                .table
                .take(state.table.now, "AI build: release update");
            let last = release.len() - 1;
            for &entry in &release[..last] {
                state.table.defer(entry, "AI build: released plan");
            }
            state.table.defer(update, "AI build: release update");
            state.table.defer(release[last], "AI build: released plan");
        }
    }
}

/// The life of the buildings under construction in this tick (SPEC-0026,
/// "Construction progress"): from the tick `ks` work begins, `Tb` is its
/// clock (plus 0.0001 when work began at the start, set then) and the life
/// `base + rate (T - Tb)` with `T` the clock of the tick, at least `base`.
fn construction(state: &mut State, tick: u64) {
    let clock = state.move_clock;
    // Those that run out after the tick's first reaction delay come there.
    builders_released(state, movement::next_reaction_end(state));
    movement::entangling(state);
    // The buildings a worker builds now.
    let worked = movement::worked(state);
    let mut ends = Vec::new();
    let mut turned = Vec::new();
    let mut paused = Vec::new();
    for &h in &state.units {
        let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
            continue;
        };
        let Some(c) = u.construction.as_mut() else {
            continue;
        };
        if !u.alive {
            continue;
        }
        // Damage since the last tick.
        let now = u.life.value();
        if now != c.last {
            c.lost = add(c.lost, sub(c.last, now));
        }
        // A Human AI builder works standing, with no movement, to the end
        // (c-SEA-2: the farm of 16.858171 finished at 51.858368).
        // PROVISIONAL: a builder ordered away before the end is not handled.
        let standing = c.ai_standing;
        let working = worked.contains(&h) || c.alone || c.inside.is_some() || standing;
        if c.tb.is_some() && !working {
            // The worker left: the life stays.
            c.base = c.grown(clock);
            c.tb = None;
            paused.push(h);
        } else if c.tb.is_none() && working && tick >= c.begin {
            // Work that begins later, the worker moved, grows from the
            // clock itself (SPEC-0026); so does work taken up again.
            ends.push((h, c.work(clock)));
            // (A Human AI builder's step is `table::human_work_steps_due`.)
            if std::mem::take(&mut c.turning) && !standing {
                turned.push((c.builder, h));
            }
        }
        let life = if c.lost == 0 {
            c.grown(clock)
        } else {
            sub(c.grown(clock), c.lost)
        };
        u.life.set(life);
        c.last = u.life.value();
    }
    for h in paused {
        training::cancel_timer(state, training::EngineTimer::Construction(h));
    }
    for (w, b) in turned {
        table::turned_to_work(state, w, b);
    }
    for (h, end) in ends {
        training::start_timer(state, end, training::EngineTimer::Construction(h));
    }
    power_building(state);
}

/// The construction of building `h` is finished, by its timer of the
/// engine (SPEC-0026, "Completion"): it has its full life and gives its
/// food, the finish event runs, and the queues waiting for food go on.
pub(super) fn finish_construction(vm: &mut Vm, state: &Rc<RefCell<State>>, h: u32) {
    let owner = {
        let mut s = state.borrow_mut();
        let s = &mut *s;
        let Some(Object::Unit(u)) = s.objects.get_mut(&h) else {
            return;
        };
        if !u.alive {
            return;
        }
        let Some(c) = u.construction.take() else {
            return;
        };
        let (max, regen, food) = s.data.units.get(&u.type_id).map_or((0, 0, 0), |t| {
            (t.hp, widgets::life_rate(t, 0, s.night), t.food_made)
        });
        u.life = Regenerating::full(max, regen);
        let (owner, type_id) = (u.owner, u.type_id);
        // It leaves the under-construction count and is made and alive from
        // now (`movement::start_construction`; c-SEA-1, hub #15).
        widgets::type_record(s, owner, type_id, |q| {
            q[1] += 1;
            q[2] -= 1;
            q[4] += 1;
        });
        *s.setup
            .player_states
            .entry((owner, PLAYER_STATE_RESOURCE_FOOD_CAP))
            .or_default() += food;
        // A Human AI building gives its player's idle workers their orders
        // first, as a wood call with no place gives them, before its own
        // records and its builder (c-SEA-2: peasant 12272 at the house of
        // 85.725, 26701 .. 26723; the wisps of the Night Elf finishes).
        // PROVISIONAL: read on this one; who counts as idle is a guess.
        if c.ai_standing
            && let Some(mine) = ai_town_mine(s, owner, 0)
        {
            let idle: Vec<u32> = s
                .units
                .iter()
                .rev()
                .copied()
                .filter(|&w| {
                    w != c.builder
                        && s.unit(Some(w)).is_some_and(|u| {
                            u.owner == owner
                                && u.alive
                                && !u.hidden
                                && u.movement.is_none()
                                && u.shown_order.is_none()
                                && s.data.units.get(&u.type_id).is_some_and(|t| t.worker)
                        })
                })
                .collect();
            for w in idle {
                // It is no pass's first assignment: nothing of it is captured.
                let armed = std::mem::take(&mut s.table.ai_harvest_cleanup_armed);
                // With a tree for its town it goes to wood (c-SEA-4: peasant 43689
                // at the farm of 87.794296, a wood order of 20).
                let tree = ai_nearest_tree(s, w)
                    .filter(|&t| harvest::can_harvest(s, w, t))
                    .and_then(|_| ai_wood_tree(s, w));
                if let Some(tree) = tree {
                    s.table.ai_harvest_extra = 3;
                    table::ai_harvest_reassigning(s, w);
                    if !harvest::order_harvest(s, w, tree) {
                        s.table.ai_harvest_reassigning = false;
                    }
                    s.table.ai_harvest_extra = 0;
                    s.table.ai_harvest_cleanup_armed = armed;
                    continue;
                }
                s.table.ai_harvest_extra = 3;
                s.table.ai_harvest_no_place = true;
                table::ai_harvest_reassigning(s, w);
                if !harvest::order_harvest(s, w, mine) {
                    s.table.ai_harvest_reassigning = false;
                }
                s.table.ai_harvest_no_place = false;
                s.table.ai_harvest_extra = 0;
                s.table.ai_harvest_cleanup_armed = armed;
            }
        }
        let q = s.event_time.unwrap_or_else(|| s.timers.time());
        let released = table::construction_finished(s, h, c.builder, q);
        graveyard::started(s, h, q, true);
        // A Human AI builder standing at it goes back to its town's mine by a
        // timer of 0.01 started here, in the tick whose step reaches it
        // (c-SEA-4: peasant 41459, due 51.869713, two ticks after its farm;
        // c-SEA-2: due 85.736092, one tick after).
        if c.ai_standing {
            s.ai_human_returns
                .push((add(s.timers.time(), 0.01f32.to_bits()), c.builder, owner));
        }
        // A wisp or a peon inside comes out alive at the first free place
        // of the rings round the building's blocked cells, and stands
        // (SPEC-0026, "Other races"; `training::place_out`).
        // PROVISIONAL: the order 0 comes in this tick, the game's in the next.
        if let Some(w) = c.inside {
            let at = s
                .unit(Some(w))
                .map(|u| training::place_out(s, h, u.type_id));
            if let (Some([x, y]), Some(Object::Unit(u))) = (at, s.objects.get_mut(&w)) {
                u.x = x;
                u.y = y;
                u.hidden = false;
                // Its build order ends with it: the AI's wood pass takes it as
                // idle (c-SEA-1: wisp 11938 at 62.099998).
                u.shown_order = None;
            }
            movement::stop(s, w);
            // An AI's builder goes back to its town's mine (c-SEA-1: peon
            // 11299 from the Altar of Storms at 61.499996).
            // PROVISIONAL: the mine is taken as the first town's.
            if released && let Some(mine) = ai_town_mine(s, owner, 0) {
                s.table.ai_builder_released = true;
                harvest::order_harvest(s, w, mine);
                s.table.ai_builder_released = false;
                // Out of its building it turns and walks by the ordinary
                // rules from its first update, with the heading it went in
                // with (c-SEA-4: peon 42019 at 141.893967, velocity set with
                // its first turn of 0.6, its first step at 141.923904).
            }
            // An AI's wisp with a tree for it gets a wood order (c-SEA-4: wisp
            // 43365 from the Altar of Elders at 61.499996).
            if s.table.wisp_wood.take() == Some(w)
                && let Some(tree) = ai_wood_tree(s, w)
            {
                table::ai_wisp_released_wood(s, w, tree);
            }
        }
        // The work on it ends two ticks later (c-SBZ-1: 25.801769 after
        // 25.791811, 44.054104 after 44.043449), its workers' in the order
        // they took it up; the building's kept part goes after its first
        // builder (the barracks) or before a helper that took over (the
        // farm; hub #13).
        // PROVISIONAL: read on these two buildings.
        let workers = movement::workers_of(s, h);
        let mut order: Vec<u32> = c
            .helpers
            .iter()
            .map(|x| x.0)
            .filter(|w| workers.contains(w))
            .collect();
        let rest: Vec<u32> = workers
            .iter()
            .copied()
            .filter(|&w| w != c.builder && !order.contains(&w))
            .collect();
        order.extend(rest);
        let builder = workers.contains(&c.builder);
        if c.taking.is_some() {
            order.push(h);
            order.extend(builder.then_some(c.builder));
        } else {
            let mut first = Vec::from_iter(builder.then_some(c.builder));
            first.push(h);
            order.splice(0..0, first);
        }
        let tick = s.ticks + 2;
        s.table.work_ends.push((tick, h, order));
        s.constructions.push((true, h));
        owner
    };
    widgets::constructions(vm, state);
    training::food_freed(vm, state, owner);
}

/// The acquisition phase of a unit that never acquires (a NaN, never
/// drawn).
const NO_PHASE: u32 = u32::MAX;

/// The fog of the terrain as `SetTerrainFogEx` sets it (SPEC-0017,
/// "Terrain fog"): style 0 is linear from `start` to `end`, styles 1 and
/// 2 exponential by `density`; the colour components are 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrainFog {
    pub style: i32,
    pub start: f32,
    pub end: f32,
    pub density: f32,
    pub color: [f32; 3],
}

/// How a player sees a unit, for the colour of its selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Friend,
    Neutral,
    Enemy,
}

/// What the interface shows of a unit's type (`Game::unit_stats`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitStats {
    /// The damage of one hit, least and most, and the JASS attack type.
    pub damage: Option<(i32, i32)>,
    pub attack_type: Option<i32>,
    pub armor: f32,
    /// An index into `combat::ARMOR_TYPES`.
    pub armor_type: Option<usize>,
    pub speed: f32,
    pub building: bool,
}

/// A unit as [`Game::units`] shows it, for drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitView {
    pub handle: u32,
    pub type_id: i32,
    pub owner: i32,
    pub x: f32,
    pub y: f32,
    /// In radians, counterclockwise from east.
    pub facing: f32,
    pub alive: bool,
    pub hidden: bool,
    /// The tick of its death.
    pub died_at: Option<u64>,
    /// The attack it is making.
    pub attack: Option<AttackView>,
    /// Life and mana now, and their maxima.
    pub life: f32,
    pub max_life: f32,
    pub mana: f32,
    pub max_mana: f32,
    /// Moving under a move order now.
    pub walking: bool,
    /// The target of its attack order, given or acquired.
    pub target: Option<u32>,
    /// The id of the order it follows, 0 without one.
    pub order: i32,
    /// A building under construction (SPEC-0026).
    pub constructing: bool,
    /// What a worker carries: 1 gold, 2 lumber, with the amount; and the
    /// gold left in a mine (SPEC-0029).
    pub carrying: Option<(u8, i32)>,
    /// A worker hitting a tree: its next hit, the ticks between hits and
    /// its damage point in ticks.
    pub chopping: Option<(u64, u64, u64)>,
    pub resources: i32,
    /// A follower standing in its follow range, its order going on
    /// (SPEC-0019).
    pub follower_stands: bool,
    /// A hero's level and experience (0 for other units), and its
    /// strength, agility and intelligence (SPEC-0033, SPEC-0034).
    pub level: i64,
    pub xp: i64,
    pub attributes: [i32; 3],
}

/// An attack in progress, in ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttackView {
    pub target: u32,
    /// The tick of the next hit.
    pub next_hit: u64,
    /// Ticks between hits, and from the start of a swing to its hit.
    pub cooldown: u64,
    pub damage_point: u64,
}

/// A regenerating value (life or mana) as SPEC-0013 computes it: the
/// value set last, its stamp on the world clock (SPEC-0018) and the rate
/// per second; the value read at the world clock `t` is
/// `add(base, mul(rate, sub(t, stamp)))`, at most `max`. All bit patterns
/// of reals. Every change re-bases it at the clock of its tick, and the
/// rate is a running sum of the parts added and removed (SPEC-0013,
/// SPEC-0033; c-SAK-1: the Blademaster's mana rate 0x3F7FFFFE after
/// 0.9 + 1.0 - 0.9).
///
/// A hero's regeneration starts 0.0001 s after it is created or after an
/// attribute change: the stamp is that much later. This reproduces the
/// footman and paladin life samples bit for bit; PROVISIONAL: the paladin
/// mana samples differ by one unit of the last place at 3 of 60 ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Regenerating {
    base: u32,
    /// The time from the stamp to the clock of this tick.
    elapsed: u32,
    rate: u32,
    max: u32,
    /// The stamp is the shortest timer timeout after the change.
    delayed: bool,
    /// The stamp; `None` until the clock of the change is taken, at the
    /// next tick.
    stamp: Option<u32>,
    /// How often the clock has started over since the stamp (`wrap`).
    turns: u32,
}

impl Regenerating {
    fn full(max: u32, rate: u32) -> Regenerating {
        Regenerating {
            base: max,
            elapsed: 0,
            rate,
            max,
            delayed: false,
            stamp: None,
            turns: 0,
        }
    }

    /// The current value.
    pub fn value(&self) -> u32 {
        let value = if self.rate == 0 || self.elapsed == 0 {
            self.base
        } else {
            add(self.base, mul(self.rate, self.elapsed))
        };
        if f32::from_bits(value) > f32::from_bits(self.max) {
            self.max
        } else {
            value
        }
    }

    /// The rate, per second.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The value at world clock `t`, read from the stored value, rate and
    /// stamp (SPEC-0013, "The stored record").
    pub fn value_at(&self, t: u32) -> u32 {
        let Some(stamp) = self.stamp else {
            return self.base;
        };
        let value = if self.rate == 0 {
            self.base
        } else {
            (f32::from_bits(self.base)
                + f32::from_bits(self.rate)
                    * (f32::from_bits(t) - f32::from_bits(stamp) + 300.0 * self.turns as f32))
                .to_bits()
        };
        if f32::from_bits(value) > f32::from_bits(self.max) {
            self.max
        } else {
            value
        }
    }

    /// One tick of game time: `now` is the clock of the tick before, at
    /// which the changes of that tick were made, `next` the clock of this
    /// tick.
    fn advance(&mut self, now: u32, next: u32) {
        let (delayed, turns) = (&mut self.delayed, &mut self.turns);
        let stamp = *self.stamp.get_or_insert_with(|| {
            *turns = 0;
            if std::mem::take(delayed) {
                add(now, crate::timers::MIN_TIMEOUT)
            } else {
                now
            }
        });
        if self.rate == 0 {
            return;
        }
        if self.value() == self.max {
            // Full, it stays full until a change re-bases it.
            self.base = self.max;
            self.elapsed = 0;
            self.stamp = Some(next);
            self.turns = 0;
            return;
        }
        self.elapsed = wrap::passed(next, stamp, self.turns);
    }

    /// Goes on from the current value at `rate` (PROVISIONAL: the
    /// arithmetic of a change between day and night is not measured).
    fn retarget(&mut self, rate: u32) {
        self.base = self.value();
        self.elapsed = 0;
        self.rate = rate;
        self.stamp = None;
    }

    /// An attribute change: re-based now, `added` put on the running
    /// rate, then `removed` taken off, stamped 0.0001 s later (SPEC-0033;
    /// c-SAK-1: the Blademaster's mana at his level-up of 6053).
    fn change_rate(&mut self, added: u32, removed: u32) {
        self.base = self.value();
        self.elapsed = 0;
        self.rate = sub(add(self.rate, added), removed);
        self.delayed = true;
        self.stamp = None;
    }

    /// Hidden by a Mirror Image: `part` is taken off the rate, which stops
    /// at 0, re-based at the clock of the tick and stamped 0.0001 s later
    /// (SPEC-0040; c-SAK-1: the Blademaster's mana 55.972824 from the
    /// cost on, his life rate 1.35 -> 0.25).
    pub(super) fn hide(&mut self, part: u32) {
        // Re-based at the clock of the tick (the effect's; the hiding
        // itself comes 0.0001 s later and loses that much).
        self.base = self.value();
        self.elapsed = 0;
        let rate = sub(self.rate, part);
        self.rate = if f32::from_bits(rate) < 0.0 { 0 } else { rate };
        self.delayed = true;
        self.stamp = None;
    }

    /// Shown again: re-based now, `part` put on the rate (SPEC-0040;
    /// c-SAK-1: the mana rate 0 + 1.0, exactly 1.0).
    pub(super) fn show(&mut self, part: u32) {
        self.base = self.value();
        self.elapsed = 0;
        self.rate = add(self.rate, part);
        self.stamp = None;
    }

    /// Pays `cost` at world clock `at`, that of the tick the payment is counted in.
    pub(super) fn pay(&mut self, cost: u32, at: u32) {
        let value = match self.stamp {
            Some(stamp) if self.rate != 0 => add(
                self.base,
                mul(self.rate, wrap::passed(at, stamp, self.turns)),
            ),
            _ => self.value(),
        };
        let value = if f32::from_bits(value) > f32::from_bits(self.max) {
            self.max
        } else {
            value
        };
        self.set(sub(value, cost));
        self.stamp = Some(at);
        self.turns = 0;
    }

    /// Sets the value, limited to `0..=max`.
    fn set(&mut self, value: u32) {
        let v = f32::from_bits(value);
        self.base = if v > f32::from_bits(self.max) {
            self.max
        } else if v < 0.0 {
            0
        } else {
            value
        };
        self.elapsed = 0;
        self.stamp = None;
    }
}

#[derive(Clone, Debug, Default)]
pub struct Timer {
    queued: Option<TimerId>,
    /// The timeout given to `TimerStart`, raised to at least 0.0001: what
    /// `TimerGetTimeout` reads and the period of a periodic timer.
    timeout: u32,
    /// Length of the current run: the timeout, or after `ResumeTimer` the
    /// time that was left at the pause (SPEC-0002).
    run: u32,
    /// The part of the run in the queue now, and the parts before it. A
    /// run under 120 s is one part.
    part: u32,
    done: u32,
    /// Parts of a long timer still to queue after the current one: whole
    /// 120 s parts, then the last part (SPEC-0002).
    parts_left: u32,
    last_part: Option<u32>,
    /// Set by the first start; a timer never started reads 0 throughout.
    started: bool,
    periodic: bool,
    /// The start number of its first start, kept by a periodic timer's
    /// restarts (SPEC-0002).
    first: Option<crate::timers::TimerId>,
    callback: Option<usize>,
    /// Remaining time of a paused timer.
    paused: Option<u32>,
    /// The trigger this timer fires, for `TriggerRegisterTimerEvent`.
    fires_trigger: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Trigger {
    enabled: bool,
    actions: Vec<usize>,
    /// Boolexpr handles, tested in the order added.
    conditions: Vec<u32>,
}

/// Event responses of the running thread, kept across its sleeps.
#[derive(Clone, Copy, Debug, Default)]
struct Context {
    expired_timer: Option<u32>,
    triggering_trigger: Option<u32>,
    enum_player: Option<u32>,
    filter_player: Option<u32>,
    enum_unit: Option<u32>,
    filter_unit: Option<u32>,
    enum_destructable: Option<u32>,
    filter_destructable: Option<u32>,
    enum_item: Option<u32>,
    filter_item: Option<u32>,
    /// Responses of the event that started the thread.
    event_id: Option<i32>,
    triggering_unit: Option<u32>,
    killing_unit: Option<u32>,
    triggering_player: Option<u32>,
    triggering_widget: Option<u32>,
    clicked_button: Option<u32>,
    clicked_dialog: Option<u32>,
    /// `GetEventDamage` and `GetEventDamageSource` (SPEC-0015).
    event_damage: Option<u32>,
    damage_source: Option<u32>,
    /// `GetTrainedUnit` and `GetTrainedUnitType` (SPEC-0027).
    trained_unit: Option<u32>,
    trained_type: Option<i32>,
    /// `GetIssuedOrderId` (SPEC-0027).
    issued_order: Option<i32>,
    /// `GetSummonedUnit` and `GetSummoningUnit` (SPEC-0044).
    summoned_unit: Option<u32>,
    summoning_unit: Option<u32>,
    /// `GetTriggeringRegion` (SPEC-0049).
    triggering_region: Option<u32>,
}

/// Work waiting for a sleep check.
#[derive(Debug)]
enum Task {
    Thread {
        thread: Thread,
        context: Context,
    },
    /// A trigger's actions run one after another; `thread` runs action
    /// `next - 1` and the remaining ones follow it.
    Trigger {
        actions: Vec<usize>,
        next: usize,
        thread: Thread,
        context: Context,
    },
}

/// A unit's motion after an update: tick, unit, committed position and
/// velocity (world units relative to the corner), stored heading and
/// the point steered to (as given to the motion).
pub type AgentRecord = (u64, u32, [u32; 2], [u32; 2], u32, [u32; 2]);

/// Game state shared with the natives.
pub(super) type AiBuild = (u64, u32, i32, [u32; 2], [u32; 3], u32, Vec<u32>, Vec<u32>);

pub struct State {
    pub clock: FrameClock,
    pub timers: TimerQueue<Slot>,
    objects: HashMap<u32, Object>,
    /// Handles of the player slots made so far, by id.
    players: BTreeMap<i32, u32>,
    /// Player slots and the rest of the lobby and `config` setup.
    pub setup: players::Setup,
    /// Script random numbers (SPEC-0007). PROVISIONAL: the state at the
    /// start is that of `SetRandomSeed(0)`.
    pub random: Random,
    /// The game generators of SPEC-0007, reseeded with the script's.
    pub game_random: Vec<Random>,
    /// The boolexpr made by `Condition` or `Filter` for each function: the
    /// same function gives the same handle (SPEC-0006).
    conditions: HashMap<usize, u32>,
    /// Units in the order they were created.
    units: Vec<u32>,
    /// The groups of the neutral hostile creeps, each its members in the
    /// order they joined (SPEC-0030, "Groups").
    creep_groups: Vec<Vec<u32>>,
    /// Destructables in the order they were placed or created.
    destructables: Vec<u32>,
    /// The destructables of the map file (`war3map.doo`), in its order.
    pub(super) map_destructables: Vec<u32>,
    /// Items on the ground in the order they were created.
    items: Vec<u32>,
    /// Event registrations in the order they were made.
    events: Vec<widgets::Registration>,
    /// The regions in the order they were made, how many were made, the
    /// crossings of units whose filters have not run, the events waiting
    /// for their slots on the timer queue, and the crossings so far
    /// (SPEC-0049).
    regions: Vec<u32>,
    region_seq: u64,
    crossings: std::collections::VecDeque<regions::Crossing>,
    region_events: Vec<regions::Queued>,
    region_entries: u64,
    /// Triggers registered for dialogs and their buttons.
    dialog_events: Vec<boards::DialogEvent>,
    /// The leaderboard shown to each player.
    player_leaderboards: BTreeMap<i32, Option<u32>>,
    /// Unit, destructable and item types of the map.
    pub data: ObjectData,
    /// Simulation ticks so far.
    pub ticks: u64,
    /// Units turning, in the order of the calls.
    turning: Vec<u32>,
    /// Whether it is night for the `night` regeneration type, and the
    /// hour of the tick before (SPEC-0013, "Night").
    night: bool,
    last_hour: f32,
    /// Units attacking, in the order their attacks began.
    attacking: Vec<u32>,
    /// Missiles in flight, in the order of their launch (SPEC-0016).
    missiles: Vec<attack::Missile>,
    /// Units with a move order, in the order given.
    moving: Vec<u32>,
    /// Interface strings for `GetLocalizedString` (SPEC-0010).
    localized: BTreeMap<String, String>,
    /// The whole map, as bit patterns of reals: min x, min y, max x, max y.
    pub world_bounds: [u32; 4],
    /// Where ground units may walk (SPEC-0020), and the paths units
    /// follow, by handle.
    grid: Option<crate::path::Grid>,
    /// Where amphibious units move (hub #14); swapped with `grid` while
    /// such a unit searches (`follow::steer`).
    amphibious: Option<crate::path::Grid>,
    /// The clock of the movement system: 0.005 added every tick in the
    /// engine arithmetic (SPEC-0018).
    move_clock: u32,
    /// The time of the update cycle at its last update tick (SPEC-0018).
    pub(super) update_time: u32,
    /// The movement clock of the tick before (SPEC-0018).
    pub(super) last_move_clock: u32,
    /// This tick is an update tick (SPEC-0018).
    update_now: bool,
    /// The last tick with an update of the movers.
    last_update_tick: u64,
    /// Auras set up so far, for their order in a step (SPEC-0038).
    aura_setups: u64,
    /// The number of the last update cycle, 1 for the first (SPEC-0018).
    update_cycle: u64,
    /// Orders of a player are being given, between two ticks: a unit they
    /// stop moves in the next tick first (SPEC-0019).
    player_orders: bool,
    /// The velocities of the moving units at the start of the updates of
    /// this tick: who counts as moving for a look-ahead check (SPEC-0021).
    start_velocities: std::collections::BTreeMap<u32, [u32; 2]>,
    /// The units that took a new goal standing at their own update in
    /// this tick (SPEC-0019, "After the swing").
    renewed_now: std::collections::BTreeSet<u32>,
    /// The positions of the moving units at their last updates before the
    /// updates of this tick, and the units updated so far in this tick:
    /// a member of a group keeps its cells until its whole cluster is
    /// updated (SPEC-0021, "Occupied cells").
    start_origins: std::collections::BTreeMap<u32, [u32; 2]>,
    pub(crate) updated: std::collections::BTreeSet<u32>,
    /// The tick whose updates have started (`table::walk_dropped`).
    updates_started: u64,
    /// The iterations of local searches in the current window (SPEC-0021).
    budget: follow::Budget,
    paths: std::collections::BTreeMap<u32, follow::Follow>,
    /// The held searches of units whose path went with a new group: the
    /// tick their next search may run (SPEC-0019, "A held search").
    path_holds: std::collections::BTreeMap<u32, u64>,
    /// The waypoint a cast walk reached, for its next path
    /// (`follow::segment_reached`).
    ways_passed: std::collections::BTreeMap<u32, [u32; 2]>,
    /// Units whose group was made by the chase right after a swing with
    /// the target in reach: no search and no look-ahead until their next
    /// group (SPEC-0021).
    quiet_paths: std::collections::BTreeSet<u32>,
    /// Mirror Images under way (SPEC-0040).
    mirrors: Vec<cast::Mirror>,
    /// Units that took a target at a call in this tick, for their
    /// `EVENT_UNIT_ACQUIRED_TARGET` (SPEC-0019).
    call_acquired: Vec<u32>,
    /// Heroes that picked up an item at their updates of this tick: (hero,
    /// item), for `widgets::items_picked`.
    picked_up: Vec<(u32, u32)>,
    /// The heroes whose pick-up records came at their visits, for their
    /// pick-up events (`widgets::captain_items_picked`).
    picked_events: Vec<u32>,
    /// The automatic Carrion Beetles checks of heroes, by hero: the queue
    /// time of the next (`cast::beetle_checks_due`).
    beetle_checks: BTreeMap<u32, u32>,
    /// The finished Graveyards and their corpses (SPEC-0054).
    graveyards: graveyard::Graveyards,
    /// The Orc Burrows that called their peons (SPEC-0055).
    burrows: burrow::Burrows,
    /// The orders that wait behind the Town Portals of the heroes: the captain's key and
    /// whether it is a `move` (SPEC-0057, "The channel").
    portal_waiting: BTreeMap<u32, (i32, bool)>,
    /// The hero arriving, its attack still off.
    arriving: Option<u32>,
    /// When the units were last told of an enemy: the queue time the 3.0 s started
    /// (SPEC-0025, "Alerted").
    alerted: BTreeMap<u32, u32>,
    /// The peons on their way into a burrow, with it and the work they left.
    boarding: BTreeMap<u32, (u32, Option<harvest::Harvest>)>,
    /// Those of them that stand in reach of it and go in at their next update.
    board_stands: BTreeSet<u32>,
    /// Those that reached it in this update.
    boarded: Vec<(u32, u32, u32)>,
    /// The next alarm check of each computer player's building: world time and
    /// building (`burrow::alarms_due`).
    alarms: Vec<(u32, u32)>,
    /// The units each of those buildings knows from its last alarm check, in the order of
    /// its list.
    alarm_lists: BTreeMap<u32, Vec<u32>>,
    /// The queue times of the buildings' next fire checks: the time and the building
    /// (`burrow::fires_due`).
    fire_checks: Vec<(u32, u32)>,
    /// Per computer player, what its AI knows of its base (SPEC-0027, "An enemy at
    /// the base: which captain goes").
    bases: base::Bases,
    /// While a timer of the engine runs, the clock of its tick.
    engine_clock: Option<u32>,
    /// The pauses of the computer players' footmen in Defend (SPEC-0027).
    defend_timers: defend::Timers,
    /// The timer checks of Cannibalize of the computer players' ghouls, by
    /// ghoul: the queue time of the next (`cast::cannibalize_checks_due`).
    cannibalize_checks: BTreeMap<u32, u32>,
    /// The 1.0 s checks for enemies of the computer players' ghouls on wood, by ghoul
    /// (`harvest::ghoul_checks_due`).
    ghoul_checks: BTreeMap<u32, harvest::GhoulCheck>,
    /// The number of the next sleep of an AI thread (`AiRuntime::resume_due`).
    ai_sleeps_given: u64,
    /// Repairs that workers start by themselves (SPEC-0056).
    repairs: repair::Repairs,
    /// The units healing on a corpse (`cast::cannibalize_heals`).
    eating: BTreeMap<u32, cast::Eating>,
    /// The units poisoned by an Envenomed Weapons hit, to the clock its
    /// poison ends (SPEC-0027; c-SEA-4: footman 41519 at 181.731125).
    poisoned: BTreeMap<u32, u32>,
    /// The poison damage over time on a unit (SPEC-0052): the queue time
    /// of its next tick, the damage per tick and the poisoner.
    pub(super) poison_ticks: BTreeMap<u32, (u32, u32, u32)>,
    /// Creeps ordered to cast in a tick before their update there: the cast
    /// is tested from this tick on (SPEC-0050; c-SEA-4: troll 40672 ordered at
    /// 182.000565, its cast starting at 182.030502).
    cast_tests_from: BTreeMap<u32, u64>,
    /// Units given a new order in a tick before their update there: that
    /// update only steps, then stands with the heading of its velocity
    /// (SPEC-0019, "After the swing"; c-SEA-4: ghoul 43329 at 179.480804).
    order_rests: BTreeMap<u32, (u64, [u32; 2])>,
    /// Set while an attack is chased or a target acquired: those orders
    /// arm no Carrion Beetles check (SPEC-0041).
    beetles_quiet: bool,
    /// Casters of a Flame Strike walked to: its mover comes at the cast's
    /// start (`cast::start`).
    flame_pending: BTreeSet<u32>,
    /// Attack-moves held aside through a cast (`movement::hold_attack_move`).
    held_attack_moves: BTreeMap<u32, movement::AttackMove>,
    /// Hero members of an attack captain on a spell their player's AI
    /// ordered: the captain's attack is given again at its end
    /// (`table::captain_attack_regiven`).
    ai_spell_casters: BTreeSet<u32>,
    /// Heroes that dropped an item at their updates of this tick: (hero,
    /// item, point), for `widgets::items_dropped`.
    dropped: Vec<(u32, u32, [u32; 2])>,
    /// Heroes being revived: their altar, the revive's kept objects and
    /// its first object (`revive`).
    reviving: BTreeMap<u32, (u32, Vec<u32>, u32)>,
    /// Creep spells decided in this tick, ordered after its checks
    /// (SPEC-0047): caster, ability, target.
    creep_casts: Vec<(u32, i32, u32, u32)>,
    /// Units whose cast's effect ran before this tick's updates.
    early_effects: Vec<u32>,
    /// Units whose Impale stun ended in this tick (`table::impale_ends`).
    impale_ends: Vec<u32>,
    /// Flame Strikes landing: the caster, the second phase's amount
    /// (DataC) and step (DataD).
    flame_second: Vec<(u32, u32, u32)>,
    /// Chain Lightnings and Healing Waves on their way (SPEC-0040).
    bounces: Vec<cast::Bounce>,
    /// The Earthquakes acting (c-SBW-1).
    quakes: Vec<cast::Quake>,
    /// Workers that took up work on a building under construction in this
    /// tick, and the building (`power_building`).
    helpers_started: Vec<(u32, u32)>,
    /// The building a worker given `stop` was building (`table::hold_ordered`).
    building_left: Option<u32>,
    /// The Deaths and Decays acting (c-SBX-1).
    decays: Vec<cast::Decay>,
    starfalls: Vec<cast::Starfall>,
    tranquilities: Vec<cast::Tranquility>,
    bladestorms: Vec<cast::Bladestorm>,
    /// Construction starts whose rest waits for their event's triggers:
    /// worker, building, whether it turns to it first.
    pending_starts: Vec<(u32, u32, bool)>,
    /// The fades of holding units with Shadowmeld to start: the time, the
    /// unit, and whether the fade runs its whole length (else it is let go
    /// 0.01 s on, as after a hold-position order).
    hold_fades: Vec<(u32, u32, bool)>,
    /// Holding units that dropped their target, whose fade starts 0.5 s
    /// after the time (c-SCA-1 at 24.636866).
    hold_target_drops: Vec<(u32, u32)>,
    /// Units whose cast's end ran before this tick's updates.
    early_ends: Vec<u32>,
    pub(super) call_only: bool,
    pub(super) victim_only: bool,
    /// Where the damage dealt now comes from, when not from its source
    /// unit: a Flame Strike's point (SPEC-0027, "Computer units moving away
    /// when hit").
    pub(super) damage_from: Option<[u32; 2]>,
    /// The queue time of the tick's first area step before the casts run:
    /// the backswing ends after it wait for the casts (c-SEA-4: ghoul
    /// 43414's walk at q 184.773117 after the Flame Strike step of q
    /// 184.773056, before a check at 184.774).
    pub(super) swing_cap: Option<u32>,
    /// The clock of the step a spell missile arriving now arrived at.
    pub(super) stepped_at: Option<u32>,
    pub(super) reacquire: Vec<u32>,
    /// Missiles of attacks that arrived at the end of the last tick, with
    /// the queue time of their impact.
    pub(super) held_impacts: Vec<(attack::Missile, u32)>,
    /// The missiles that walk (`walking`).
    pub(super) webs: walking::Webs,
    /// The held impacts of the next tick are done already (`Game::begin_tick`).
    pub(super) held_done: bool,
    /// Workers that started to wait at a gold mine in this tick.
    pub(super) harvest_waiters: Vec<u32>,
    /// The first step of each building made: its queue time and handle
    /// (`harvest::building_steps_before`).
    pub(super) building_steps: Vec<(u32, u32)>,
    /// The blight check of each unit made with blight regeneration: its
    /// queue time and handle (`widgets::blight_checks_before`).
    pub(super) blight_checks: Vec<(u32, u32)>,
    /// Each critter's next wander (queue time) and whether it walks one
    /// (`widgets::critters_before`).
    pub(super) critters: BTreeMap<u32, (u32, bool)>,
    /// The cells of the buildings' red parts, with how many buildings
    /// cover each: an entry of the cell occupancy that blocks ground units
    /// (SPEC-0022, "Buildings in the cell occupancy").
    pub(super) building_cells: BTreeMap<(i32, i32), u32>,
    /// The cells of the living trees' red parts, with how many trees cover
    /// each: entries of the cell occupancy as a building's (c-SEA-4: tree
    /// 9755 in cell (637, 68) at 112.131584).
    pub(super) tree_cells: BTreeMap<(i32, i32), u32>,
    /// The update cycle of each worker at its gold mine: the first update
    /// tick at or after its arrival (`harvest`).
    pub(super) mine_arrivals: std::collections::BTreeMap<u32, u64>,
    /// Workers come out of their mines whose walk back is searched from
    /// where they went in, relative to the world corner (`follow`).
    pub(super) mine_entries: std::collections::BTreeMap<u32, [u32; 2]>,
    /// Workers out of their mines with none waiting, to be put at their
    /// exit points at their next update (`harvest::exits_at_updates`).
    pub(super) pending_exits: std::collections::BTreeSet<u32>,
    /// The queue time up to which this tick's cooldown expiries are
    /// handled.
    cooldowns_done: Option<u32>,
    /// The path decisions of the units, when a test asks for them.
    pub path_trace: Option<Vec<follow::PathEvent>>,
    /// Accepted melee-AI workers whose replacement order gets its first
    /// high-level path in the next update even after the shared budget.
    pub(super) ai_path_priority: BTreeSet<u32>,
    /// The AI captains' group orders (`movement::updates`).
    pub(super) ai_group_orders: BTreeSet<u64>,
    /// The world time of the whole or half second whose captain checks run:
    /// a commit made by them is at that time (SPEC-0019; c-SEA-4: footman
    /// 43219 at 190.000000, inside the tick from 189.998932).
    pub(super) captain_second: Option<u32>,
    /// The tick whose step has moved the units (`movement::step`): before it
    /// the movement clock is still the last tick's.
    pub(super) stepped: u64,
    /// Whether every AddAssault since a player's InitAssault was met.
    pub(super) ai_assault_full: BTreeMap<i32, bool>,
    /// Group members whose place was replaced, it being blocked or far to walk
    /// from their waypoint (`movement::send_to_places`).
    pub(super) members_replaced: BTreeSet<u32>,
    /// Units whose last arrival came on a walking update (`movement::updates`).
    pub(super) walking_arrivals: BTreeSet<u32>,
    /// A melee AI captain's arrival pair, its own agent's move, kept by the
    /// member whose updates check it: whether the agent has searched, and
    /// the checks left after that (`table::ai_captain_reorders`).
    pub(super) member_pairs: BTreeMap<u32, (Vec<u32>, bool, u32)>,
    /// The heading of each melee AI captain's own agent (0 at the start).
    pub(super) captain_headings: BTreeMap<i32, u32>,
    /// The levels of the researches each player finished, by (player, id).
    pub(super) upgrade_levels: BTreeMap<(i32, i32), i32>,
    /// The alliance target of each player's AI (`SetAllianceTarget`).
    pub(super) ai_alliance_targets: BTreeMap<i32, Option<u32>>,
    /// The target unit of each attack captain (`AttackMoveKill`).
    pub(super) ai_attack_targets: BTreeMap<i32, Option<u32>>,
    /// The units of `AttackMoveKill` the attack captains still hold
    /// (`captain_targets_checked`).
    ai_attack_held: BTreeMap<i32, u32>,
    /// The expansion place each melee AI has chosen (`expansion`).
    ai_expansions: BTreeMap<i32, expansion::Choice>,
    /// And its target point, where its group goes.
    pub(super) ai_attack_points: BTreeMap<i32, [u32; 2]>,
    /// The captains' own agents by captain key (SPEC-0027).
    pub(super) captain_agents: BTreeMap<i32, follow::CaptainAgent>,
    /// The kept records of a worker's order 852660, freed at its delivery.
    pub(super) assault_return_kept: BTreeMap<u32, Vec<u32>>,
    /// Late captain records due in this tick, freed at its update.
    pub(super) late_due: Vec<u32>,
    /// Workers the melee AI reassigned whose path its order dropped: their
    /// fresh search is a reassigned one (`follow::reassign_local`), which
    /// passes their player's busy workers (c-SEA-1: peon 11089 past 11229
    /// at 0.12).
    pub(super) ai_reassigned_fresh: BTreeSet<u32>,
    /// The hits of weapons without a missile, when a test asks for them:
    /// tick, the queue time of the hit (its damage point timer's expiry),
    /// the queue time at the end of the tick and the target.
    pub hit_trace: Option<Vec<(u64, u32, u32, u32)>>,
    /// The motion state of each unit after its updates, when a test asks
    /// for it: tick, unit, committed position and velocity (world units
    /// relative to the corner), stored heading.
    pub agent_trace: Option<Vec<AgentRecord>>,
    /// The place of each group member's last search, in cells
    /// (SPEC-0025, "When a member searches again").
    member_places: BTreeMap<u32, [u32; 2]>,
    /// Each member's place as laid out now, in cells.
    member_now: BTreeMap<u32, [u32; 2]>,
    /// Creep timers started so far (SPEC-0030).
    pub(super) creep_timers: u64,
    /// Cooldown timers started so far (`Unit::cooldown_seq`).
    pub(super) cooldown_starts: u64,
    /// The backswing-end checks of attackers that switched targets in
    /// their backswing: (tick, attacker, new target).
    pub(super) attack_checks: Vec<(u64, u32, u32)>,
    /// Units that switched target in a backswing ending later in the tick
    /// out of reach of the new one: its chase starts at that end, with its
    /// walk (unit, target, end; `attack::after_swing_walks`).
    pub(super) swing_switches: Vec<(u32, u32, u32)>,
    /// The units whose pending attack check came from a switch in a backswing.
    pub(super) switch_checks: BTreeSet<u32>,
    /// The engine's table of internal objects (SPEC-0024).
    pub(super) table: table::ObjectTable,
    /// The unit events being dispatched, with the object each took once
    /// one of its registrations fired (SPEC-0024, "Event objects").
    event_objects: Vec<Option<u32>>,
    /// The hours before and after the clock's last step.
    clock_step: Option<(u32, u32)>,
    /// Events fired now took their objects already (`table::call_answered`).
    quiet_events: bool,
    /// Units whose acquisition in this tick only recorded a target.
    record_only: Vec<u32>,
    /// The functions used as trigger actions so far (`TriggerAddAction`).
    pub(super) action_codes: BTreeSet<usize>,
    /// The groups of the second pool: the first unit's place and the members.
    pub(super) pool_groups: Vec<(f32, f32, u32)>,
    /// The expiries of the checks that made the last batch's
    /// acquisitions, by unit.
    check_times: Vec<(u32, u32)>,
    /// Summoned units and the tick in which their time runs out
    /// (SPEC-0044).
    pub(super) timed_life: Vec<(u64, u32)>,
    /// Summons dying in the tick that holds a queue time (SPEC-0044).
    pub(super) timed_life_q: Vec<(u32, u32)>,
    /// The shockwaves under way (SPEC-0047).
    pub(super) waves: Vec<cast::Wave>,
    /// The calls of missile impacts are being handled (SPEC-0019).
    pub(super) impact_now: bool,
    /// A missile that walks hits between the updates of the units (SPEC-0016).
    pub(super) among_updates: bool,
    /// Heroes that gained a level, once a level, whose level events have
    /// not run yet.
    pub(super) leveled: Vec<u32>,
    /// The timers `TimerStart` started at least once (SPEC-0024).
    pub(super) timers_started: std::collections::BTreeSet<u32>,
    /// Each player's type records (SPEC-0024, "Game sum G"): per unit
    /// type, in the order made, the values `q0` .. `q6`.
    pub(super) type_records: std::collections::BTreeMap<i32, Vec<(i32, [u32; 7])>>,
    /// Heroes whose parts of the level are made anew before their level
    /// events (`table::level_changed`).
    pub(super) level_parts: Vec<u32>,
    /// Entries into cells of the grid of calls for help so far.
    pub(super) call_entries: u64,
    /// Groups ordered together whose formation is laid out at their first
    /// update (SPEC-0025).
    clusters: Vec<movement::Cluster>,
    /// Orders given so far (SPEC-0021, order of handling).
    pub(super) orders_given: u64,
    /// The numbers of the orders given to groups (SPEC-0025).
    group_orders: BTreeSet<u64>,
    /// The members of each queued group order that have started it, the
    /// latest first (SPEC-0031, "Groups"), by the number in
    /// `queue::Queued::Group`.
    queued_groups: Vec<Vec<u32>>,
    /// Starts of acquisition check timers so far.
    acquire_starts: u64,
    /// The queue time of what happens now outside a timer callback: the
    /// expiry of the hit being dealt, or the end of the tick for the
    /// missiles (SPEC-0016).
    event_time: Option<u32>,
    /// A queued group order is being laid out again: its members walking
    /// on take their new places without a stop.
    regrouping: bool,
    /// Workers that reached their building sites at this tick's updates,
    /// with the type and the site (SPEC-0026).
    starting: Vec<(u32, i32, [u32; 2])>,
    /// Accepted melee-AI building plans waiting for their observed engine
    /// start: tick, worker, type, site, its pose when accepted, the build
    /// order record and retained production records.
    ai_builds: Vec<AiBuild>,
    /// The start checks of AI plans whose builder stands within reach of
    /// its site: queue time and builder (`movement::ai_build_checks_due`).
    ai_build_checks: Vec<(u32, u32)>,
    /// The records the failed start checks took, by builder.
    ai_build_check_records: BTreeMap<u32, Vec<u32>>,
    /// Workers moved off a building's site, with the target of the
    /// gathering they go back to at the end of the move
    /// (`movement::clear_site`).
    site_resume: BTreeMap<u32, u32>,
    /// Retained production records released by later build updates.
    ai_build_followups: Vec<(u64, Vec<u32>)>,
    /// Compact engine records due after a later check of a pending worker
    /// production plan.
    ai_worker_updates: Vec<u64>,
    /// Later engine-update phases of repeated single-worker production
    /// plans: world-clock expiry and player.
    ai_produce_followups: Vec<(u32, i32)>,
    /// Supply-building requests retained by the melee AI after SetProduce
    /// declined them, by player.
    ai_pending_supply: BTreeMap<i32, i32>,
    /// Retained supply plans that become worker orders on the world clock:
    /// expiry, player and building type.
    ai_supply_orders: Vec<(u32, i32, i32)>,
    /// Undead AI builders released from an earlier construction and held at
    /// that construction's side until a pending plan reuses them.
    ai_released_builders: BTreeSet<u32>,
    /// Released Undead builders walking to a retained supply plan. Their
    /// construction start uses the accepted AI plan layout.
    ai_supply_builders: BTreeSet<u32>,
    /// Initial melee-AI miners whose local path reaches an occupied mine at
    /// an observed update: tick, worker and mine. The ordinary mine queue
    /// transition handles their state and table records at that tick.
    ai_mine_waits: Vec<(u64, u32, u32)>,
    /// The cells of the town markers of the melee AI (SPEC-0021, "Town
    /// markers of the melee AI"): standing for searches of the ground
    /// kind, not for workers in the gathering cycle.
    town_markers: Vec<(i32, i32)>,
    /// Workers pushed aside in the tick of their arrival at a mine, in their
    /// standby: worker, stage, the tick its next stage is due and the tick
    /// of its first stage, and its order-parameter record (`harvest::standby`).
    pub(super) mine_standby: Vec<(u32, u8, u64, u32, u32)>,
    /// The workers whose standby starts in this tick, with their arrivals' records
    /// (`harvest::standby_taken`).
    pub(super) standby_takes: Vec<(u32, Vec<u32>)>,
    /// The melee AI's hero skill function of each player (`SetHeroLevels`),
    /// the hero it is asked about (`GetHeroId`, `GetHeroLevelAI`), and
    /// the skill it chose for a player's hero type at each level (SPEC-0035).
    pub(super) ai_hero_levels: BTreeMap<i32, usize>,
    pub(super) ai_hero_asked: (i32, i32),
    pub(super) ai_skills: BTreeMap<(i32, i32, i64), i32>,
    /// The computer players' new heroes, standing turned to their captain
    /// until the AI's re-order (c-SEA-1: the Blademaster from 124.265144
    /// to 125.004509 at (9168, 8496); the Priestess from 124.599960).
    pub(super) ai_heroes_held: BTreeSet<u32>,
    /// The kept records of a carrying worker's order that ends at its
    /// drop-off without a delivery (`harvest::no_delivery`).
    pub(super) no_deliver_kept: BTreeMap<u32, Vec<u32>>,
    /// Human AI builders going back to their mines: the due time, the builder
    /// and its player (`finish_construction`).
    pub(super) ai_human_returns: Vec<(u32, u32, i32)>,
    /// The end of this tick's step of the timer queue: what comes due up to it
    /// fires in the tick.
    pub(super) step_end: u32,
    /// The blight of the ground (SPEC-0026).
    blight: blight::Blight,
    /// The second of the attack captains' last own timers
    /// (`captain_targets_checked`).
    captain_targets_at: u32,
    /// The world clock at which the last night fell.
    pub(super) night_at: u32,
    /// The units with Shadowmeld: whether each was idle at the start of the
    /// tick, its last order's number and that order's tick
    /// (`widgets::idle_fades_seen`).
    idle_hiders: BTreeMap<u32, (bool, u64, u64)>,
    /// The fades of units idle later in the night (`widgets::IdleFade`).
    idle_fades: BTreeMap<u32, widgets::IdleFade>,
    /// Workers pushed aside, with the tick (`harvest::push_aside`).
    pub(super) pushed: BTreeMap<u32, u64>,
    /// Workers pushed off their mine, standing to the tick given
    /// (`harvest::push_aside`).
    pub(super) pushed_off: BTreeMap<u32, u64>,
    /// Moved workers whose failing wait start waits for their turn to the
    /// mine: worker, mine, tick (`harvest::push_these`).
    pub(super) wait_fails: Vec<(u32, u32, u64)>,
    /// The worker going into its mine whose push is being made: hidden
    /// already for the searches of the units it pushes.
    pub(super) going_in: Option<u32>,
    /// A push of a pushed unit in turn is being made (`harvest::push_these`).
    pub(super) chain_push: bool,
    /// Where each computer player's melee AI keeps its captain: its mine
    /// marker (c-SEA-1: the Undead's at (8928, 4448)).
    pub(super) ai_captains: BTreeMap<i32, [u32; 2]>,
    /// Where each captain object stands, off its home (`town_markers`).
    pub(super) ai_captain_places: BTreeMap<i32, [u32; 2]>,
    /// Those initial miners after the observed wait transition. Their
    /// measured placement is outside another starting worker's local route.
    ai_mine_waiting: BTreeSet<u32>,
    /// The clusters stepped in this tick: each member with its cluster's first
    /// one, and whether it is marked, passed by in the local searches of the
    /// others of that cluster alone (SPEC-0025).
    marked: BTreeMap<u32, (u32, bool)>,
    /// Timers of the engine on the movement clock, by expiry and start
    /// (SPEC-0027).
    engine_timers: BTreeMap<(u32, u64), training::EngineTimer>,
    engine_started: u64,
    /// Inside a tick; orders given between ticks take the clock of the
    /// next one (SPEC-0027).
    in_tick: bool,
    /// Buildings started (false) and finished (true) in this tick, whose
    /// events run after the timers (SPEC-0026).
    constructions: Vec<(bool, u32)>,
    /// Units summoned in this tick: (summoner, summoned), for their events
    /// (SPEC-0044).
    summons: Vec<(u32, u32)>,
    /// The gold mines being worked, and the workers that reached their
    /// mine, tree (false) or drop-off (true) at the updates of this tick
    /// (SPEC-0029).
    mines: BTreeMap<u32, harvest::Mine>,
    /// The mines that pay for their workers without trips (SPEC-0029).
    paying: BTreeMap<u32, harvest::PayingMine>,
    /// The trees with a wisp on them: the wisp and its next lumber's queue
    /// time (SPEC-0029).
    wisp_trees: BTreeMap<u32, (u32, u32)>,
    /// Where each wisp on a tree stood before it was put there.
    wisp_sat_from: BTreeMap<u32, [u32; 2]>,
    /// The melee AI's wood trees per player and the place of the last one
    /// handed out (SPEC-0029, "The melee AI's wood order").
    ai_tree_lists: BTreeMap<i32, (Vec<u32>, usize)>,
    /// The tree of its AI list each worker was last named for
    /// (`ai_wood_tree`).
    ai_tree_holders: BTreeMap<u32, u32>,
    /// By player, the job each worker has from the AI's latest pass.
    ai_job_marks: BTreeMap<i32, Rc<RefCell<BTreeMap<u32, harvest::Resource>>>>,
    /// Workers sent to wood while carrying gold: they deliver and then stand
    /// (`harvest::deliver`).
    deliver_then_stand: BTreeSet<u32>,
    /// The values of the trees of each AI list, in its order.
    ai_tree_values: BTreeMap<i32, Vec<u32>>,
    /// Acolytes that came within reach of their haunted mine while walking
    /// (`harvest::tick`).
    paid_walking: BTreeSet<u32>,
    /// Workers that reached their drop-off by the distance, turned to it:
    /// they deliver in that update (`harvest::tick`).
    deliver_at_once: BTreeSet<u32>,
    /// Units walking on a move to their captain object (`training`), with
    /// the reach in cells they arrive within at their cluster's places.
    captain_walkers: BTreeMap<u32, u32>,
    /// The group orders given on the captain unit to more than one member
    /// (SPEC-0027, "The group order on the captain unit"), as `Moving::given`.
    captain_group_walks: BTreeSet<u64>,
    /// Those of them that walk in a formation, to the renewal of their goals.
    captain_group_renewals: BTreeMap<u64, movement::GroupRenewal>,
    /// The order of each unit moving on its captain and its updates left to
    /// the next renewal of its goal, the place of the captain's agent.
    captain_targets: BTreeMap<u32, (u64, u32)>,
    /// Per attack captain, the units its small range check found at its
    /// last run (`table::captain_small_check`).
    captain_small_seen: BTreeMap<i32, Vec<u32>>,
    /// The arrival events of captains' agents near their targets: tick and
    /// captain key (`table::captain_agent_arrivals`).
    agent_arrivals: Vec<(u64, i32)>,
    /// Per creep with Ensnare, the units its range event found at its last
    /// run (`creeps::ensnare_checks`).
    ensnare_seen: BTreeMap<u32, std::collections::BTreeSet<u32>>,
    /// The creeps woken with an Ensnare, in the order of their waking, and the
    /// world clock of their watch's next run.
    ensnare_runs: Vec<(u32, u32)>,
    /// The world clock to which the neutral player refuses its creeps' requests.
    ensnare_pause: u32,
    /// The sleeping creeps near one hit in this event, waking after its answer
    /// (`movement::retaliate`).
    camp_woken: Vec<u32>,
    /// The shops' buyers and stock, and the uses of a salve asked for (`shops`).
    shops: shops::Shops,
    /// The computer players whose AI has the option "heroes take items".
    heroes_take_items: std::collections::BTreeSet<i32>,
    /// The computer players whose AI lets units, and heroes, move away when
    /// hit (`movement::flee_test`).
    units_flee: std::collections::BTreeSet<i32>,
    heroes_flee: std::collections::BTreeSet<i32>,
    /// The players with `SetGroupsFlee` on, and the attack captains whose group is
    /// marked weak (SPEC-0027, "The weak group").
    groups_flee: BTreeSet<i32>,
    captains_weak: BTreeSet<i32>,
    /// Per attack captain, the items its small range check found at its
    /// last run (`table::captain_small_checks`).
    captain_small_items: BTreeMap<i32, std::collections::BTreeSet<u32>>,
    /// Those its outer check found, and the captains whose next outer check
    /// hands every item in range (`table::captain_outer_items`).
    captain_outer_items: BTreeMap<i32, std::collections::BTreeSet<u32>>,
    captain_items_again: std::collections::BTreeSet<i32>,
    /// The captains whose group is on its way home (`CaptainRetreating`;
    /// SPEC-0027, "The retreat state").
    captains_retreating: BTreeSet<i32>,
    /// The homes of the attack captains that met their own town hall away from
    /// home (`table::captain_meets_hall`).
    captain_homes: BTreeMap<i32, [u32; 2]>,
    /// Their members within the outer range at the last check.
    captain_outer_seen: BTreeMap<i32, std::collections::BTreeSet<u32>>,
    /// The held ghouls walking to their AI's tree (`table::ensnared_wood_ordered`).
    ensnared_wood: BTreeSet<u32>,
    /// The goal of an attack captain's group order other than its target, for
    /// the call that lays it out (`ai_attack_move_kill`).
    pub(super) captain_goal_override: BTreeMap<i32, [u32; 2]>,
    /// The goal a group order's cluster leaders are chosen against at the
    /// order, when it differs from the goal they walk to (`form_clusters`).
    pub(super) cluster_lead_goal: Option<[u32; 2]>,
    /// Attack captains whose own agent leads their group's walk (the members'
    /// speed cap), set by `ai_attack_move_kill` for a group not gathered.
    pub(super) agent_leads: BTreeSet<i32>,
    /// Acolytes that leave their buildings' orders at a queue time (SPEC-0026).
    released: Vec<(u32, u32)>,
    /// Trees of life on their way to entangle a gold mine (SPEC-0029).
    entangling: Vec<movement::Entangling>,
    harvest_reached: Vec<(u32, u32, bool)>,
    /// Acolytes that reached their haunted mine, put on their places at the
    /// tick given, two updates later (c-SEA-1: acolyte 11576 stops at 0.21,
    /// stands at 0.24 and is put on its place at 0.27).
    paid_placements: Vec<(u32, u32, u64)>,
    /// Workers that deliver at their next update, with its tick
    /// (SPEC-0029).
    deliveries: Vec<(u32, u64)>,
    /// How many timers of hits on trees were started (`harvest::chop_start`).
    chop_starts: u64,
    /// How many times the game's internal objects that the turn
    /// checksums count (`C` and `D` of SPEC-0024) changed, and the ticks
    /// and the queue times of the changes to come.
    pub objects_changed: u32,
    object_ticks: Vec<u64>,
    object_timers: Vec<(u32, u32)>,
    /// Ground heights for `GetLocationZ` (SPEC-0014).
    heights: crate::heights::Heights,
    /// The fog of war of each player (SPEC-0032).
    fog: fog::Fog,
    /// The terrain and unit models of `SetDayNightModels` (SPEC-0017), as
    /// the script names them.
    pub day_night_models: Option<(String, String)>,
    /// The fog of `SetTerrainFogEx` (SPEC-0017), if the script set one.
    pub terrain_fog: Option<TerrainFog>,
    /// Damage constants (SPEC-0015).
    pub combat: crate::combat::Combat,
    /// Camera bounds as bit patterns: min x, min y, max x, max y.
    camera_bounds: [u32; 4],
    /// Where scripts last put or panned the local player's camera
    /// (`SetCameraPosition`, `PanCameraTo` and the like), and how many times.
    camera_target: Option<([f32; 2], u32)>,
    next_handle: u32,
    /// Texts shown to the local player, in order.
    pub output: Vec<String>,
    /// Lines given to `Preload`, in order.
    pub preload: Vec<String>,
    /// Errors that ended threads. The game ends such threads silently.
    pub errors: Vec<RuntimeError>,
    context: Context,
    sleep_time: u64,
    /// `config` is running, and it called a native that returns a string.
    in_config: bool,
    config_called_string_native: bool,
    /// Tasks that went to sleep inside natives, with their durations.
    parked: Vec<(Task, u32)>,
}

impl State {
    fn new() -> Self {
        let mut state = State {
            clock: FrameClock::new(),
            timers: TimerQueue::new(),
            objects: HashMap::new(),
            players: BTreeMap::new(),
            setup: players::Setup::single_player(),
            random: Random::game_start().0,
            game_random: Random::game_start().1,
            units: Vec::new(),
            creep_groups: Vec::new(),
            destructables: Vec::new(),
            map_destructables: Vec::new(),
            items: Vec::new(),
            events: Vec::new(),
            regions: Vec::new(),
            region_seq: 0,
            crossings: std::collections::VecDeque::new(),
            region_events: Vec::new(),
            region_entries: 0,
            dialog_events: Vec::new(),
            player_leaderboards: BTreeMap::new(),
            data: ObjectData::default(),
            ticks: 0,
            turning: Vec::new(),
            night: false,
            last_hour: f32::NAN,
            attacking: Vec::new(),
            missiles: Vec::new(),
            moving: Vec::new(),
            localized: BTreeMap::new(),
            world_bounds: [0; 4],
            grid: None,
            amphibious: None,
            move_clock: 0,
            update_time: 0,
            last_move_clock: 0,
            update_now: false,
            last_update_tick: 0,
            aura_setups: 0,
            update_cycle: 0,
            player_orders: false,
            start_velocities: std::collections::BTreeMap::new(),
            renewed_now: std::collections::BTreeSet::new(),
            start_origins: std::collections::BTreeMap::new(),
            updated: std::collections::BTreeSet::new(),
            updates_started: 0,
            budget: follow::Budget::default(),
            paths: std::collections::BTreeMap::new(),
            path_holds: std::collections::BTreeMap::new(),
            ways_passed: std::collections::BTreeMap::new(),
            quiet_paths: std::collections::BTreeSet::new(),
            mirrors: Vec::new(),
            call_acquired: Vec::new(),
            picked_up: Vec::new(),
            picked_events: Vec::new(),
            beetle_checks: BTreeMap::new(),
            graveyards: BTreeMap::new(),
            burrows: BTreeMap::new(),
            alerted: BTreeMap::new(),
            portal_waiting: BTreeMap::new(),
            arriving: None,
            boarding: BTreeMap::new(),
            board_stands: BTreeSet::new(),
            boarded: Vec::new(),
            alarms: Vec::new(),
            alarm_lists: BTreeMap::new(),
            fire_checks: Vec::new(),
            bases: BTreeMap::new(),
            engine_clock: None,
            defend_timers: BTreeMap::new(),
            cannibalize_checks: BTreeMap::new(),
            ghoul_checks: BTreeMap::new(),
            ai_sleeps_given: 0,
            repairs: repair::Repairs::default(),
            eating: BTreeMap::new(),
            poisoned: BTreeMap::new(),
            poison_ticks: BTreeMap::new(),
            cast_tests_from: BTreeMap::new(),
            order_rests: BTreeMap::new(),
            beetles_quiet: false,
            flame_pending: BTreeSet::new(),
            held_attack_moves: BTreeMap::new(),
            ai_spell_casters: BTreeSet::new(),
            dropped: Vec::new(),
            reviving: BTreeMap::new(),
            creep_casts: Vec::new(),
            early_effects: Vec::new(),
            impale_ends: Vec::new(),
            flame_second: Vec::new(),
            bounces: Vec::new(),
            quakes: Vec::new(),
            helpers_started: Vec::new(),
            building_left: None,
            decays: Vec::new(),
            starfalls: Vec::new(),
            tranquilities: Vec::new(),
            bladestorms: Vec::new(),
            pending_starts: Vec::new(),
            hold_fades: Vec::new(),
            hold_target_drops: Vec::new(),
            early_ends: Vec::new(),
            call_only: false,
            victim_only: false,
            damage_from: None,
            swing_cap: None,
            stepped_at: None,
            reacquire: Vec::new(),
            held_impacts: Vec::new(),
            webs: walking::Webs::default(),
            held_done: false,
            harvest_waiters: Vec::new(),
            building_steps: Vec::new(),
            blight_checks: Vec::new(),
            critters: BTreeMap::new(),
            building_cells: BTreeMap::new(),
            tree_cells: BTreeMap::new(),
            mine_arrivals: std::collections::BTreeMap::new(),
            mine_entries: std::collections::BTreeMap::new(),
            pending_exits: std::collections::BTreeSet::new(),
            cooldowns_done: None,
            path_trace: None,
            ai_path_priority: BTreeSet::new(),
            ai_group_orders: BTreeSet::new(),
            captain_second: None,
            stepped: 0,
            ai_assault_full: BTreeMap::new(),
            members_replaced: BTreeSet::new(),
            walking_arrivals: BTreeSet::new(),
            member_pairs: BTreeMap::new(),
            captain_headings: BTreeMap::new(),
            upgrade_levels: BTreeMap::new(),
            ai_alliance_targets: BTreeMap::new(),
            ai_attack_targets: BTreeMap::new(),
            ai_attack_held: BTreeMap::new(),
            ai_expansions: BTreeMap::new(),
            ai_attack_points: BTreeMap::new(),
            captain_agents: BTreeMap::new(),
            assault_return_kept: BTreeMap::new(),
            late_due: Vec::new(),
            ai_reassigned_fresh: BTreeSet::new(),
            hit_trace: None,
            agent_trace: None,
            member_places: BTreeMap::new(),
            member_now: BTreeMap::new(),
            creep_timers: 0,
            cooldown_starts: 0,
            attack_checks: Vec::new(),
            swing_switches: Vec::new(),
            switch_checks: BTreeSet::new(),
            table: table::ObjectTable::default(),
            event_objects: Vec::new(),
            clock_step: None,
            quiet_events: false,
            record_only: Vec::new(),
            action_codes: BTreeSet::new(),
            pool_groups: Vec::new(),
            check_times: Vec::new(),
            timed_life: Vec::new(),
            timed_life_q: Vec::new(),
            waves: Vec::new(),
            impact_now: false,
            among_updates: false,
            leveled: Vec::new(),
            timers_started: Default::default(),
            type_records: Default::default(),
            level_parts: Vec::new(),
            call_entries: 0,
            clusters: Vec::new(),
            orders_given: 0,
            group_orders: BTreeSet::new(),
            queued_groups: Vec::new(),
            acquire_starts: 0,
            event_time: None,
            regrouping: false,
            starting: Vec::new(),
            ai_builds: Vec::new(),
            ai_build_checks: Vec::new(),
            ai_build_check_records: BTreeMap::new(),
            site_resume: BTreeMap::new(),
            ai_build_followups: Vec::new(),
            ai_worker_updates: Vec::new(),
            ai_produce_followups: Vec::new(),
            ai_pending_supply: BTreeMap::new(),
            ai_supply_orders: Vec::new(),
            ai_released_builders: BTreeSet::new(),
            ai_supply_builders: BTreeSet::new(),
            ai_mine_waits: Vec::new(),
            town_markers: Vec::new(),
            mine_standby: Vec::new(),
            standby_takes: Vec::new(),
            ai_hero_levels: BTreeMap::new(),
            ai_hero_asked: (0, 0),
            ai_skills: BTreeMap::new(),
            ai_heroes_held: BTreeSet::new(),
            no_deliver_kept: BTreeMap::new(),
            ai_human_returns: Vec::new(),
            step_end: 0,
            blight: blight::Blight::default(),
            captain_targets_at: 0,
            night_at: 0,
            idle_hiders: BTreeMap::new(),
            idle_fades: BTreeMap::new(),
            pushed: BTreeMap::new(),
            pushed_off: BTreeMap::new(),
            wait_fails: Vec::new(),
            going_in: None,
            chain_push: false,
            ai_captains: BTreeMap::new(),
            ai_captain_places: BTreeMap::new(),
            ai_mine_waiting: BTreeSet::new(),
            marked: BTreeMap::new(),
            engine_timers: BTreeMap::new(),
            engine_started: 0,
            in_tick: false,
            constructions: Vec::new(),
            summons: Vec::new(),
            mines: BTreeMap::new(),
            paying: BTreeMap::new(),
            wisp_trees: BTreeMap::new(),
            wisp_sat_from: BTreeMap::new(),
            ai_tree_lists: BTreeMap::new(),
            ai_tree_holders: BTreeMap::new(),
            ai_job_marks: BTreeMap::new(),
            deliver_then_stand: BTreeSet::new(),
            ai_tree_values: BTreeMap::new(),
            paid_walking: BTreeSet::new(),
            deliver_at_once: BTreeSet::new(),
            captain_walkers: BTreeMap::new(),
            captain_group_walks: BTreeSet::new(),
            captain_group_renewals: BTreeMap::new(),
            captain_targets: BTreeMap::new(),
            captain_small_seen: BTreeMap::new(),
            agent_arrivals: Vec::new(),
            ensnare_seen: BTreeMap::new(),
            ensnare_runs: Vec::new(),
            ensnare_pause: 0,
            camp_woken: Vec::new(),
            shops: Default::default(),
            heroes_take_items: std::collections::BTreeSet::new(),
            units_flee: std::collections::BTreeSet::new(),
            heroes_flee: std::collections::BTreeSet::new(),
            groups_flee: BTreeSet::new(),
            captains_weak: BTreeSet::new(),
            captain_small_items: BTreeMap::new(),
            captain_outer_items: BTreeMap::new(),
            captain_items_again: std::collections::BTreeSet::new(),
            captains_retreating: BTreeSet::new(),
            captain_homes: BTreeMap::new(),
            captain_outer_seen: BTreeMap::new(),
            ensnared_wood: BTreeSet::new(),
            captain_goal_override: BTreeMap::new(),
            cluster_lead_goal: None,
            agent_leads: BTreeSet::new(),
            released: Vec::new(),
            entangling: Vec::new(),
            harvest_reached: Vec::new(),
            paid_placements: Vec::new(),
            deliveries: Vec::new(),
            chop_starts: 0,
            objects_changed: 0,
            object_ticks: Vec::new(),
            object_timers: Vec::new(),
            heights: crate::heights::Heights::default(),
            fog: fog::Fog::default(),
            combat: crate::combat::Combat::default(),
            day_night_models: None,
            terrain_fog: None,
            camera_bounds: [0; 4],
            camera_target: None,
            conditions: HashMap::new(),
            next_handle: FIRST_HANDLE + RESERVED_HANDLES,
            output: Vec::new(),
            preload: Vec::new(),
            errors: Vec::new(),
            context: Context::default(),
            sleep_time: 0,
            in_config: false,
            config_called_string_native: false,
            parked: Vec::new(),
        };
        for id in 0..players::SLOTS {
            state.player_handle(id);
        }
        state
    }

    fn create(&mut self, object: Object) -> u32 {
        let handle = self.next_handle;
        self.next_handle += 1;
        self.objects.insert(handle, object);
        handle
    }

    /// The handle of player slot `id`, made on first use.
    fn player_handle(&mut self, id: i32) -> u32 {
        if let Some(&handle) = self.players.get(&id) {
            return handle;
        }
        let handle = self.create(Object::Player(id));
        self.players.insert(id, handle);
        handle
    }

    /// The tick the game counts an event at queue time `q` in: this one,
    /// the next when `q` reaches the next tick's clock, the one before when
    /// it lies before this tick's (the game's tick of a queue time is that
    /// of the world clock, SPEC-0018).
    fn table_at(&mut self, q: u32) {
        let next = add(self.move_clock, crate::timers::TICK);
        let (q, now, next) = (
            f32::from_bits(q),
            f32::from_bits(self.move_clock),
            f32::from_bits(next),
        );
        self.table.now = if q >= next {
            // The 0.0001 s timers of this tick expire before it (c-SAK-1:
            // the frees of 2615 before the bolt's impact at 13.073807).
            self.table.flush(self.ticks);
            // One past the tick's end comes after the next turn's checksum,
            // one at its very end before (c-SBL-1: the Storm Bolt's effect at
            // 4.5999947, after turn 47's; c-SAK-1: its impact at 3.699956, in
            // turn 38's).
            if q > next && self.table.boundary.is_none() {
                self.table.boundary = Some((self.table.next_entry(), self.table.next_creation()));
            }
            self.ticks + 1
        } else if q < now {
            self.ticks - 1
        } else {
            self.ticks
        };
    }

    /// The world clock while an event of queue time `q` runs: the start of the tick that
    /// holds it, one at a tick's very end in it still.
    fn clock_of(&self, q: u32) -> u32 {
        let next = add(self.move_clock, crate::timers::TICK);
        if f32::from_bits(q) > f32::from_bits(next) {
            next
        } else if f32::from_bits(q) < f32::from_bits(self.move_clock) {
            self.last_move_clock
        } else {
            self.move_clock
        }
    }

    /// Unit `h` drops its path: a new one is searched at its next update,
    /// and its walk's objects go (SPEC-0024, "Walks").
    fn drop_path(&mut self, h: u32) {
        self.paths.remove(&h);
        self.ways_passed.remove(&h);
        table::walk_dropped(self, h);
    }

    /// The internal objects of the checksum change now, in tick `tick`
    /// (later in this game), or by a timer expiring at queue time
    /// `expiry` (SPEC-0024).
    fn objects_change(&mut self) {
        self.objects_changed += 1;
    }

    fn objects_change_in(&mut self, tick: u64) {
        self.object_ticks.push(tick);
    }

    fn objects_change_at(&mut self, expiry: u32, of: u32) {
        self.object_timers.push((expiry, of));
    }

    /// The changes due in this tick: those of its number, and the timers
    /// its queue interval holds.
    fn objects_due(&mut self) {
        let tick = self.ticks;
        // Mana crossing the costs of learned abilities (PROVISIONAL: checked
        // at the end of the tick).
        let heroes: Vec<u32> = self
            .units
            .iter()
            .copied()
            .filter(|&h| {
                self.unit(Some(h))
                    .is_some_and(|u| u.alive && !u.entries.mana_watches.is_empty())
            })
            .collect();
        for &h in &heroes {
            table::mana_watches(self, h, 0);
        }
        for h in std::mem::take(&mut self.table.ends_late) {
            table::old_order_ended(self, h);
        }
        if self.update_now {
            let at = self.update_time;
            self.table.missiles_first(at);
        }
        // The frees of a payment made at the very end of the last tick come before
        // those of this tick's own events (c-SEA-4: the entangled mine's 113123, 113124
        // at 280.604950, paid at 280.604858, before peasant 43549's 112927 at 280.604980).
        let first = add(self.move_clock, 0.0001f32.to_bits());
        self.table.payments_first(first);
        let mut checked = heroes.clone();
        checked.sort_by(|&a, &b| {
            let (ka, kb) = (
                table::watch_check_key(self, a),
                table::watch_check_key(self, b),
            );
            f32::from_bits(ka.0)
                .total_cmp(&f32::from_bits(kb.0))
                .then(ka.1.cmp(&kb.1))
        });
        // Those due before these frees come ahead of them, with their own frees (c-SEA-4: the
        // Blademaster's at 287.812805 and 287.812897).
        let from = self.table.deferred_count();
        for &h in &checked {
            table::watches_checked(self, h, first);
        }
        self.table.flush_since(from, tick);
        self.table.flush(tick);
        // The watches' checks come after the 0.0001 s frees (c-SAK-1: the
        // Mountain King's watch at 7903 after the frees of 7902).
        let next = add(self.move_clock, crate::timers::TICK);
        for &h in &checked {
            table::watches_checked(self, h, next);
        }
        // A watch made anew frees the old one 0.0001 s later, before the
        // next tick (c-SAK-1: 55.605343 and 55.605442).
        self.table.flush(tick);
        // Then the timers of the queue (c-SAK-1: the death queue objects at
        // 3353, after the 0.0001 s frees).
        let limit = self.timers.time();
        table::day_rates_due(self, limit);
        self.table.flush_q(tick, limit);
        // The world clock's timers of the tick (a corpse's end).
        let clock = add(self.move_clock, crate::timers::TICK);
        // Retained AI supply orders are timers on the world clock (c-SEA-1:
        // the first Ziggurat order at 3.431666, between the samples at
        // 3.429962635 and 3.434962511).
        movement::ai_supply_orders_due(self, clock);
        table::ai_produce_followups_due(self, clock);
        self.table.flush_clock(tick, clock);
        table::site_moves_taken(self);
        let next = f32::from_bits(add(self.move_clock, crate::timers::TICK));
        let before = self.object_ticks.len() + self.object_timers.len();
        self.object_ticks.retain(|&t| t != tick);
        self.object_timers
            .retain(|&(e, _)| f32::from_bits(e) > next);
        let due = before - self.object_ticks.len() - self.object_timers.len();
        self.objects_changed += due as u32;
    }

    fn player_id(&self, handle: Option<u32>) -> Option<i32> {
        match self.objects.get(&handle?)? {
            Object::Player(id) => Some(*id),
            _ => None,
        }
    }

    fn force(&mut self, handle: Option<u32>) -> Option<&mut BTreeSet<i32>> {
        match self.objects.get_mut(&handle?)? {
            Object::Force(players) => Some(players),
            _ => None,
        }
    }

    fn group(&mut self, handle: Option<u32>) -> Option<&mut Vec<u32>> {
        match self.objects.get_mut(&handle?)? {
            Object::Group(units) => Some(units),
            _ => None,
        }
    }

    fn unit(&self, handle: Option<u32>) -> Option<&Unit> {
        match self.objects.get(&handle?)? {
            Object::Unit(unit) => Some(unit),
            _ => None,
        }
    }

    fn timer(&mut self, handle: Option<u32>) -> Option<&mut Timer> {
        match self.objects.get_mut(&handle?)? {
            Object::Timer(timer) => Some(timer),
            _ => None,
        }
    }

    fn trigger(&mut self, handle: Option<u32>) -> Option<&mut Trigger> {
        match self.objects.get_mut(&handle?)? {
            Object::Trigger(trigger) => Some(trigger),
            _ => None,
        }
    }

    /// Starts a run of `length` seconds. A run of 120 s or more is queued
    /// as parts (SPEC-0002).
    fn start_timer(&mut self, handle: u32, length: u32) {
        self.start_timer_as(handle, length, None);
    }

    /// [`start_timer`](Self::start_timer), a periodic restart under the
    /// start number `first` of the timer's first start.
    fn start_timer_as(
        &mut self,
        handle: u32,
        length: u32,
        first_start: Option<crate::timers::TimerId>,
    ) {
        let length = raise_timeout(length);
        let (n, rest) = split_timeout(length);
        let (first, parts_left, last_part) = if n == 0 {
            (rest, 0, None)
        } else {
            (LONG_PART, n - 1, Some(rest))
        };
        let id = match first_start {
            Some(n) => self.timers.start_as(first, Slot::Timer(handle), n),
            None => self.timers.start(first, Slot::Timer(handle)),
        };
        if let Some(timer) = self.timer(Some(handle)) {
            timer.first = Some(first_start.unwrap_or(id));
            timer.queued = Some(id);
            timer.paused = None;
            timer.started = true;
            timer.run = length;
            timer.part = first;
            timer.done = 0;
            timer.parts_left = parts_left;
            timer.last_part = last_part;
        }
    }

    /// Queues the next part of a long timer whose current part expired.
    /// Returns false when no part is left and the timer fires.
    fn next_part(&mut self, handle: u32) -> bool {
        let Some(timer) = self.timer(Some(handle)) else {
            return false;
        };
        let part = if timer.parts_left > 0 {
            timer.parts_left -= 1;
            LONG_PART
        } else if let Some(rest) = timer.last_part.take() {
            rest
        } else {
            return false;
        };
        timer.done = add(timer.done, timer.part);
        timer.part = part;
        let id = self.timers.start(part, Slot::Timer(handle));
        if let Some(timer) = self.timer(Some(handle)) {
            timer.queued = Some(id);
        }
        true
    }

    fn stop_timer(&mut self, handle: u32) {
        let queued = self.timer(Some(handle)).and_then(|t| t.queued.take());
        if let Some(id) = queued {
            self.timers.cancel(id);
        }
    }

    /// `TimerGetRemaining`: `sub(e, q)` of a running timer, the saved value
    /// of a paused one, 0 otherwise (SPEC-0002).
    ///
    /// PROVISIONAL: a long timer reads the length of its run minus the
    /// parts done and the time spent in the current part, which keeps
    /// `TimerGetElapsed` exact as in test PZ; the game's operations are not
    /// specified.
    fn remaining(&mut self, handle: Option<u32>) -> u32 {
        let now = self.timers.time();
        let Some(timer) = self.timer(handle) else {
            return 0;
        };
        if let Some(paused) = timer.paused {
            return paused;
        }
        let (queued, run, part, done) = (timer.queued, timer.run, timer.part, timer.done);
        let long = timer.parts_left > 0 || timer.last_part.is_some() || done != 0;
        let Some(expiry) = queued.and_then(|id| self.timers.expiry(id)) else {
            return 0;
        };
        let left = sub(expiry, now);
        if long {
            sub(run, add(done, sub(part, left)))
        } else {
            left
        }
    }

    /// `TimerGetElapsed`: the run length minus the remaining time while it
    /// runs, the timeout minus the saved time while paused, the timeout
    /// once expired, and 0 before the first start (SPEC-0002).
    fn elapsed(&mut self, handle: Option<u32>) -> u32 {
        let remaining = self.remaining(handle);
        let Some(timer) = self.timer(handle).filter(|t| t.started) else {
            return 0;
        };
        let base = if timer.queued.is_some() {
            timer.run
        } else {
            timer.timeout
        };
        sub(base, remaining)
    }
}

pub struct Game<'a> {
    pub vm: Vm,
    pub state: Rc<RefCell<State>>,
    sleeps: SleepQueue<Task>,
    ai: Rc<RefCell<AiEngine>>,
    marker: std::marker::PhantomData<&'a ()>,
}

#[derive(Clone)]
struct AiTemplate {
    program: Program,
    scripts: [Script; 3],
}

#[derive(Default)]
struct AiEngine {
    templates: BTreeMap<String, AiTemplate>,
    contexts: Vec<AiContext>,
    next_sleep: u64,
}

struct AiContext {
    player: i32,
    vm: Vm,
    sleeps: AiSleepQueue,
    parked: Rc<RefCell<Vec<(Thread, u32)>>>,
}

/// The sleeping threads of an AI context, by expiry on the timer queue
/// (a positive real's bits, so in the order of the reals) and the order
/// of sleeping.
#[derive(Default)]
struct AiSleepQueue {
    sleepers: BTreeMap<(u32, u64), Thread>,
}

impl AiSleepQueue {
    /// A thread sleeps `duration` from queue time `q`: a timer of the queue
    /// expiring at `add(q, max(fmod(duration, 120.0), 0.0001))` (SPEC-0002,
    /// "AI threads").
    fn sleep(&mut self, q: u32, duration: u32, order: u64, thread: Thread) {
        const MIN_TIMEOUT: f32 = 0.0001;
        let reduced = ow3_math::fmod(duration, 120.0f32.to_bits());
        let timeout = if f32::from_bits(reduced) < MIN_TIMEOUT {
            MIN_TIMEOUT.to_bits()
        } else {
            reduced
        };
        // A whole multiple of 120 s wakes at its own queue time, not 0.0001
        // s on (c-SEA-4: the Human AI's Sleep(240.0) at q 130.099991, its
        // next natives at q 130.099991; the Night Elf's at 138.099991).
        // PROVISIONAL: why the long timer's parts are not run is not read.
        let whole = f32::from_bits(duration) >= 120.0 && f32::from_bits(reduced) < MIN_TIMEOUT;
        let expiry = if whole { q } else { ow3_math::add(q, timeout) };
        self.sleepers.insert((expiry, order), thread);
    }

    /// The expiries moved back by `by` (`wrap`).
    fn clocks_back(&mut self, by: u32) {
        self.sleepers = std::mem::take(&mut self.sleepers)
            .into_iter()
            .map(|((at, order), thread)| ((wrap::key(at, by), order), thread))
            .collect();
    }

    /// The threads whose expiry satisfies `due`, taken out.
    fn due(&mut self, due: impl Fn(u32) -> bool) -> Vec<((u32, u64), Thread)> {
        let keys: Vec<(u32, u64)> = self
            .sleepers
            .keys()
            .copied()
            .filter(|&(expiry, _)| due(expiry))
            .collect();
        keys.into_iter()
            .filter_map(|key| self.sleepers.remove(&key).map(|thread| (key, thread)))
            .collect()
    }
}

impl AiEngine {
    /// The skills each computer hero in training will learn: its player's
    /// script function asked for every level of its type (SPEC-0035), ahead
    /// of the training's end and the level-ups (the function only reads).
    fn hero_skills(&mut self, state: &Rc<RefCell<State>>) {
        let due: Vec<(i32, i32)> = state
            .borrow()
            .engine_timers
            .values()
            .filter_map(|t| match *t {
                training::EngineTimer::AiWorker { owner, type_id, .. }
                    if crate::data::is_hero(type_id) =>
                {
                    Some((owner, type_id))
                }
                _ => None,
            })
            .filter(|&(owner, id)| !state.borrow().ai_skills.contains_key(&(owner, id, 1)))
            .collect();
        for (owner, type_id) in due {
            let Some(function) = state.borrow().ai_hero_levels.get(&owner).copied() else {
                continue;
            };
            let Some(context) = self.contexts.iter_mut().find(|c| c.player == owner) else {
                continue;
            };
            let levels = state.borrow().combat.heroes.max_level;
            for level in 1..=levels {
                state.borrow_mut().ai_hero_asked = (type_id, level as i32);
                if let Ok((Outcome::Finished(Some(Value::Integer(skill))), _)) =
                    context.vm.start_thread(function, Vec::new())
                {
                    let key = (owner, type_id, level);
                    state.borrow_mut().ai_skills.insert(key, skill);
                }
            }
        }
    }

    fn from_map(map: &Map) -> Result<Self, LoadError> {
        let mut templates = BTreeMap::new();
        for name in ["human.ai", "orc.ai", "undead.ai", "elf.ai"] {
            let refs = map
                .ai_script_refs(name)
                .ok_or_else(|| LoadError(format!("Scripts\\{name} not found")))?;
            let program = map.check_ai(name).map_err(|e| LoadError(e.to_string()))?;
            templates.insert(
                name.to_owned(),
                AiTemplate {
                    program,
                    scripts: refs.map(Clone::clone),
                },
            );
        }
        Ok(AiEngine {
            templates,
            contexts: Vec::new(),
            next_sleep: 0,
        })
    }

    fn start(
        &mut self,
        state: &Rc<RefCell<State>>,
        player: i32,
        difficulty: i32,
        name: &str,
    ) -> Result<(), LoadError> {
        let name = name
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(name)
            .to_ascii_lowercase();
        let Some(template) = self.templates.get(&name).cloned() else {
            return Ok(());
        };
        let parked = Rc::new(RefCell::new(Vec::new()));
        let mut natives = Natives::default().stub_missing();
        register_natives(&mut natives, state, &template.program, None);
        register_ai_natives(&mut natives, state, player, difficulty, parked.clone());
        // Stubbed AI natives participate in the same call stream as map
        // natives. Existing first-call models cover the table-visible
        // engine work of several of them.
        let counted = state.clone();
        let names: RefCell<BTreeMap<String, &'static str>> = RefCell::default();
        natives.set_stub_hook(Rc::new(move |name: &str| {
            let name = *names
                .borrow_mut()
                .entry(name.to_owned())
                .or_insert_with(|| Box::leak(name.to_owned().into_boxed_str()));
            let mut state = counted.borrow_mut();
            state.table.call += 1;
            state.table.call_name = name;
            if state.table.log.is_some() {
                state.table.call_log.push(name);
            }
            table::first_call(&mut state, name);
        }));
        let refs: Vec<&Script> = template.scripts.iter().collect();
        let mut vm = Vm::load(&template.program, &refs, &natives)?;
        // The queue's time now, from which its threads sleep.
        let now = state.borrow().timers.time();
        let main_sleep = if let Some(main) = vm.program().function_index("main") {
            match vm.start_thread(main, Vec::new()) {
                Ok((Outcome::Sleep(duration), thread)) => Some((duration, thread)),
                Ok((Outcome::Finished(_), _)) => None,
                Err(error) => {
                    state.borrow_mut().errors.push(error);
                    None
                }
            }
        } else {
            None
        };
        let mut context = AiContext {
            player,
            vm,
            sleeps: AiSleepQueue::default(),
            parked,
        };
        context.park(now, &mut self.next_sleep);
        if let Some((duration, thread)) = main_sleep {
            context.sleeps.sleep(now, duration, self.next_sleep, thread);
            self.next_sleep += 1;
        }
        self.contexts.push(context);
        self.contexts.sort_by_key(|c| c.player);
        Ok(())
    }

    /// The times of its sleeping threads moved back by `by` (`wrap`).
    fn clocks_back(&mut self, by: u32) {
        self.contexts
            .iter_mut()
            .for_each(|c| c.sleeps.clocks_back(by));
    }

    /// Resumes the threads whose expiry satisfies `due_at`, in the order of
    /// their expiries; each sleeps on from its own expiry (SPEC-0002, "AI
    /// threads").
    /// threads").
    fn resume_due(&mut self, state: &Rc<RefCell<State>>, due_at: impl Fn(u32) -> bool + Copy) {
        // Sleeping strands from all player contexts share one ordering. A
        // strand started synchronously reaches Sleep before its caller.
        let mut due = Vec::new();
        for (context, ai) in self.contexts.iter_mut().enumerate() {
            due.extend(
                ai.sleeps
                    .due(due_at)
                    .into_iter()
                    .map(|((expiry, order), thread)| (expiry, order, context, thread)),
            );
        }
        due.sort_by_key(|&(expiry, order, ..)| (expiry, order));
        let mut next_sleep = self.next_sleep;
        for (time, order, context, mut thread) in due {
            state.borrow_mut().ai_sleeps_given = next_sleep;
            // The ghouls' checks for enemies run in one queue with the threads (c-SEA-4:
            // those of 282.097198 before the harvest pass, those of 283.097046 after
            // the Orc one).
            harvest::ghoul_checks_due(&mut state.borrow_mut(), Some((time, order)), due_at);
            // The critters' wanders due before it come first (c-SEA-1: nsea
            // 9516 at q 111.098152 before the AI wake at q 111.099998).
            widgets::critters_before(&mut state.borrow_mut(), Some(time));
            // So do the units' checks for blight (c-SEA-4: ghoul 43414's 116060 before the
            // Undead AI's assault, both at 289.429413).
            widgets::blight_checks_before(&mut state.borrow_mut(), Some(time));
            // So do the walks of backswings ending before it (c-SEA-4: troll
            // 40642's and murloc 36720's at q 187.4329 before the Human AI's
            // wake at q 187.433319).
            attack::after_swing_walks(&mut state.borrow_mut(), Some(time));
            // So do the frees of the queue's timers (c-SEA-4: a missile's 103450 ..
            // 103446 before the old orders' of the AI's harvest pass at 257.096039).
            state.borrow_mut().table.queue_before(time);
            // Its natives see the queue at its expiry (SPEC-0027, "Timers of
            // the engine").
            let outer = state.borrow_mut().timers.enter(time);
            let context = &mut self.contexts[context];
            let sleep = match context.vm.resume(&mut thread) {
                Ok(Outcome::Sleep(duration)) => Some((duration, thread)),
                Ok(Outcome::Finished(_)) => None,
                Err(error) => {
                    state.borrow_mut().errors.push(error);
                    None
                }
            };
            context.park(time, &mut next_sleep);
            if let Some((duration, thread)) = sleep {
                context.sleeps.sleep(time, duration, next_sleep, thread);
                next_sleep += 1;
            }
            state.borrow_mut().timers.enter(outer);
        }
        state.borrow_mut().ai_sleeps_given = next_sleep;
        harvest::ghoul_checks_due(&mut state.borrow_mut(), None, due_at);
        self.next_sleep = next_sleep;
    }
}

impl AiContext {
    fn park(&mut self, now: u32, next_sleep: &mut u64) {
        for (thread, duration) in self.parked.borrow_mut().drain(..) {
            self.sleeps.sleep(now, duration, *next_sleep, thread);
            *next_sleep += 1;
        }
    }
}

impl<'a> Game<'a> {
    /// Loads checked scripts. Natives not implemented here are stubs.
    pub fn load(program: &'a Program, scripts: &[&'a Script]) -> Result<Game<'a>, LoadError> {
        Game::with_state(program, scripts, State::new(), AiEngine::default())
    }

    /// Loads a map's checked scripts, with the players, trigger strings,
    /// destructables and bounds of the map, as single player. Run `config`
    /// and `main` next, or use [`Game::start`].
    pub fn load_map(program: &'a Program, map: &'a Map) -> Result<Game<'a>, LoadError> {
        Self::load_map_with_table(program, map, None)
    }

    /// Loads `map` as [`Game::load_map`], with the object table set to
    /// `table` (its log kept) before the script's globals are made, as their
    /// natives take objects (hub #15: Blizzard.j's CreateTimer and
    /// CreateGroup before `config`).
    pub fn load_map_with_table(
        program: &'a Program,
        map: &'a Map,
        table: Option<table::ObjectTable>,
    ) -> Result<Game<'a>, LoadError> {
        let mut state = State::new();
        if let Some(mut table) = table {
            table.log = Some(Vec::new());
            table.clocks = Some(Vec::new());
            state.table = table;
        }
        state.setup = players::Setup::from_map(map);
        let b = &map.world_bounds;
        state.world_bounds = [b.min_x, b.min_y, b.max_x, b.max_y].map(f32::to_bits);
        state.heights = map.heights.clone();
        state.fog = fog::Fog::new(state.heights.cells());
        state.grid = map.pathing.clone();
        state.amphibious = map.amphibious.clone();
        state.combat = map.combat.clone();
        state.camera_bounds = bounds_of(&map.info.camera_bounds.map(f32::to_bits));
        state.data = map.data.clone();
        state.localized = map.localized.clone();
        for d in &map.destructables {
            // PROVISIONAL: placed with the life percentage of the editor.
            let max_life = state
                .data
                .destructables
                .get(&d.type_id)
                .copied()
                .unwrap_or(0);
            let life = div(mul(max_life, i2r(i32::from(d.life_percent))), i2r(100));
            // The angle of the file in radians, as a facing in degrees
            // would be stored (SPEC-0022).
            let facing = facing::from_degrees(facing::to_degrees(d.angle.to_bits()));
            let (x, y) = obstacles::place_destructable(
                &state,
                d.type_id,
                d.x.to_bits(),
                d.y.to_bits(),
                facing,
                true,
            );
            let destructable = Destructable {
                type_id: d.type_id,
                x,
                y,
                life,
                max_life,
                alive: true,
                facing,
                footprint: obstacles::Footprint::default(),
                hit_at: None,
                died_at: None,
            };
            let handle = state.create(Object::Destructable(destructable));
            state.destructables.push(handle);
            obstacles::refresh_destructable(&mut state, handle);
            state.map_destructables.push(handle);
        }
        let ai = AiEngine::from_map(map)?;
        Game::with_state(program, &map.script_refs(), state, ai)
    }

    /// Starts the map as the game does (SPEC-0008): `config`, then the
    /// slots are filled, then `main`. A map whose `config` calls a native
    /// that returns a string does not start.
    pub fn start(&mut self) -> Result<(), StartError> {
        self.state.borrow_mut().in_config = true;
        self.run("config");
        let failed = {
            let mut state = self.state.borrow_mut();
            state.in_config = false;
            state.config_called_string_native
        };
        if failed {
            return Err(StartError(
                "config called a native that returns a string".to_owned(),
            ));
        }
        self.state.borrow_mut().setup.fill();
        table::players_loaded(&mut self.state.borrow_mut());
        self.run("main");
        self.init_ended();
        Ok(())
    }

    /// Starts the map as a lobby set it up, for a replay: `config`, then
    /// the slots of `lobby` with `local` the local player, then `main`. The
    /// generators start as in every game (SPEC-0007, "State at game
    /// start"): the random seed of a replay's header is not used.
    pub fn start_lobby(
        &mut self,
        lobby: &[players::LobbySlot],
        local: i32,
    ) -> Result<(), StartError> {
        self.state.borrow_mut().in_config = true;
        self.run("config");
        {
            let mut state = self.state.borrow_mut();
            state.in_config = false;
            if state.config_called_string_native {
                return Err(StartError(
                    "config called a native that returns a string".to_owned(),
                ));
            }
            state.setup.fill_lobby(lobby, local);
            table::players_loaded(&mut state);
        }
        self.run("main");
        self.init_ended();
        Ok(())
    }

    /// The end of the map's init, before the first tick: the time-of-day
    /// clock's rate part and watch are made (c-SCC-1: 11988, 11989 after the
    /// script, in turn 1's checksum, hub #15). Only for a clock set away
    /// from 0:00 by then (c-SCC-1: the melee start at 8:00; c-SBT-1 at 0:00
    /// then, set later, has none).
    /// PROVISIONAL: the condition is read from these two.
    fn init_ended(&mut self) {
        let mut state = self.state.borrow_mut();
        if f32::from_bits(state.setup.clock_base) != 0.0 {
            table::play_started(&mut state);
        }
    }

    fn with_state(
        program: &'a Program,
        scripts: &[&'a Script],
        state: State,
        ai: AiEngine,
    ) -> Result<Game<'a>, LoadError> {
        let state = Rc::new(RefCell::new(state));
        let ai = Rc::new(RefCell::new(ai));
        let mut natives = Natives::default().stub_missing();
        register_natives(&mut natives, &state, program, Some(ai.clone()));
        // The natives not built yet count as calls too, for the table's log.
        let counted = state.clone();
        let names: RefCell<BTreeMap<String, &'static str>> = RefCell::default();
        natives.set_stub_hook(Rc::new(move |name: &str| {
            let name = *names
                .borrow_mut()
                .entry(name.to_owned())
                .or_insert_with(|| Box::leak(name.to_owned().into_boxed_str()));
            let mut s = counted.borrow_mut();
            s.table.call += 1;
            s.table.call_name = name;
            if s.table.log.is_some() {
                s.table.call_log.push(name);
            }
            table::first_call(&mut s, name);
        }));
        let vm = Vm::load(program, scripts, &natives)?;
        Ok(Game {
            vm,
            state,
            sleeps: SleepQueue::new(),
            ai,
            marker: std::marker::PhantomData,
        })
    }

    /// Runs a function by name as a new thread, as the game runs `config`
    /// and `main`. Does nothing if the function does not exist.
    pub fn run(&mut self, name: &str) {
        if let Some(index) = self.vm.program().function_index(name) {
            run_new_thread(&mut self.vm, &self.state, index, Context::default(), true);
            self.park();
        }
    }

    /// Advances the game by `micros` of real time.
    /// Lets `micros` of real time pass, in steps of one chunk, so the game
    /// keeps up with it. To simulate a stall, pass the stalled time to
    /// [`Game::add_real_time`] instead; at most 4 s of it are made up.
    pub fn advance(&mut self, micros: u64) {
        let mut left = micros;
        while left > 0 {
            let step = left.min(CHUNK_MICROS);
            left -= step;
            self.add_real_time(step);
        }
    }

    /// Adds real time at once and runs the chunks it makes due.
    pub fn add_real_time(&mut self, micros: u64) {
        self.state.borrow_mut().clock.add_real_time(micros);
        loop {
            let Some(chunk) = self.state.borrow_mut().clock.next_chunk() else {
                break;
            };
            for step in chunk {
                match step {
                    Step::Tick { sleep_time } => {
                        self.state.borrow_mut().sleep_time = sleep_time;
                        self.tick();
                    }
                    Step::SleepCheck { time } => {
                        self.state.borrow_mut().sleep_time = time;
                        for task in self.sleeps.due(time) {
                            continue_task(&mut self.vm, &self.state, task);
                            self.park();
                        }
                    }
                }
            }
        }
    }

    /// Advances the game by whole seconds of real time.
    pub fn advance_seconds(&mut self, seconds: f64) {
        self.advance((seconds * 1_000_000.0).round() as u64);
    }

    /// The effects of casts due before the first walk after a swing that ends
    /// before `limit` come ahead of it (c-SEA-4: the Crypt Lord's beetle at q
    /// 238.560837, troll 40034's walk at q 238.561386).
    fn effects_before_walks(&mut self, limit: Option<u32>) {
        let walk = attack::first_swing_walk(&self.state.borrow(), limit);
        if let Some(w) = walk {
            cast::effects_before(&mut self.vm, &self.state, w);
        }
    }

    /// Moves tasks that went to sleep into the sleep queue.
    fn park(&mut self) {
        // The filters of the crossings of what just ran (SPEC-0049).
        regions::dispatch(&mut self.vm, &self.state);
        let (parked, now) = {
            let mut state = self.state.borrow_mut();
            (std::mem::take(&mut state.parked), state.sleep_time)
        };
        for (task, duration) in parked {
            self.sleeps.sleep(now, duration, task);
        }
    }

    /// One tick of game time, without the real time that `advance` feeds:
    /// the sleep clock does not move. For tests that look at every tick.
    pub fn step(&mut self) {
        self.tick();
    }

    /// The impacts of attacks' missiles that arrived at the end of the last
    /// tick hit now, counted in the next tick: before the turn's checksum
    /// and its actions (c-RXR-1: the hit of 6.649756 in turn 67's).
    pub fn begin_tick(&mut self) {
        if self.state.borrow().held_done {
            return;
        }
        {
            let mut s = self.state.borrow_mut();
            s.held_done = true;
            s.ticks += 1;
            s.table.now = s.ticks;
        }
        attack::held_impacts(&mut self.vm, &self.state);
        // So do the timers of the engine that expire by the next tick's
        // clock: they fire as the clock passes them, before the turn's
        // checksum (c-SEA-1: the Blademaster's training ending at
        // 124.265144, in checkpoint 1238 of 124.269913).
        let clock = self.state.borrow().move_clock;
        if self.state.borrow().ticks > 1 {
            self.state.borrow_mut().move_clock = add(clock, crate::timers::TICK);
        }
        let stepped = {
            let mut s = self.state.borrow_mut();
            let ticks = s.ticks;
            std::mem::replace(&mut s.stepped, ticks)
        };
        self.ai.borrow_mut().hero_skills(&self.state);
        let from = self.state.borrow().table.deferred_count();
        training::fire_engine_timers(&mut self.vm, &self.state);
        // Their 0.0001 s frees run at the same queue time, still before the
        // checksum (c-SEA-3: Troll Burrow 1936 finished at 69.197777, its
        // frees in checkpoint 692 of 69.200180).
        {
            let mut s = self.state.borrow_mut();
            let tick = s.table.now;
            s.table.flush_due_since(from, tick);
            // Then the mines' payments that came after them, with their
            // deferred frees (`harvest::pay_mines_after_engine`).
            harvest::pay_mines_after_engine(&mut s);
            let limit = s.move_clock;
            s.table.flush_clock(tick, limit);
        }
        self.state.borrow_mut().move_clock = clock;
        self.state.borrow_mut().stepped = stepped;
        let mut s = self.state.borrow_mut();
        s.ticks -= 1;
        s.table.now = s.ticks;
    }

    /// The actions of a turn are counted in the tick that follows them
    /// (c-RTW-3: a player's move at 10.924168, the start of tick 2186).
    pub fn actions_begin(&mut self) {
        let mut s = self.state.borrow_mut();
        s.table.now = s.ticks + 1;
    }

    fn tick(&mut self) {
        // A sleeping AI thread is a timer of the queue: it wakes in the tick
        // whose step covers its expiry, before that tick's update cycle if
        // its expiry is below the cycle's `U`, else after it (SPEC-0002,
        // "AI threads"; SPEC-0018, "Order within an update tick").
        let elapsed = self.state.borrow().ticks;
        let (step_end, update) = {
            let state = self.state.borrow();
            let end = add(state.timers.time(), crate::timers::TICK);
            (end, movement::coming_update_time(&state))
        };
        self.state.borrow_mut().step_end = step_end;
        let in_step = move |expiry: u32| f32::from_bits(expiry) <= f32::from_bits(step_end);
        // The 0.0001 s frees held back in the last tick (`Table::hold`).
        let mut held = Vec::new();
        if elapsed > 0 {
            let mut state = self.state.borrow_mut();
            state.table.flush(elapsed);
            held = std::mem::take(&mut state.table.held);
            // Those of a tick that ends less than 0.0001 s before a whole second come
            // after the events of the second, before the frees these make (SPEC-0002;
            // c-SEA-4: the group 120005 of 299.999939 at 300.000031, 120345 of
            // 300.999912 at 301.000012).
            let end = add(state.move_clock, crate::timers::TICK);
            let freed = add(end, crate::timers::MIN_TIMEOUT);
            state.table.hold = f32::from_bits(end).floor() + 1.0 < f32::from_bits(freed);
        }
        {
            let mut state = self.state.borrow_mut();
            state.ticks += 1;
            state.in_tick = true;
            table::captain_watches_noted(&mut state);
            state.table.boundary = None;
            let tick = state.ticks;
            state.table.now = tick;
            state.swing_cap = cast::first_step_q(&state);
            widgets::idle_fades_seen(&mut state);
            // The world clock of this tick, for the lists of the game.
            let clock = state.timers.time();
            let moved = state.table.clock_moved;
            if let Some(c) = state.table.clocks.as_mut() {
                c.push((tick, add(clock, moved)));
            }
            // The dispels of finished Human AI buildings due in this tick
            // (`table::construction_finished`).
            let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.table.dispel_marks)
                .into_iter()
                .partition(|&(mark, _)| f32::from_bits(clock) >= f32::from_bits(mark));
            state.table.dispel_marks = later;
            for (_, entries) in due {
                for e in entries {
                    state.table.defer(e, "building: dispel");
                }
            }
            // The tick of an update cycle is told ahead to about one tick: each
            // goes at the cycle nearest to its own.
            let near = if update.is_some() { tick + 2 } else { tick };
            let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.table.late_frees)
                .into_iter()
                .partition(|&(at, _)| at <= near);
            state.table.late_frees = later;
            // At the movement update of the tick, the critters due before it
            // first (`Game::tick`; c-SEA-4: nsea 41006 at q 146.330185 before
            // 70518 at q 146.334579; 62644 at 110.572441 before a critter due
            // later).
            state.late_due.extend(due.into_iter().map(|(_, e)| e));
        }
        // The hours before and after the clock's step, for its events.
        let clock_step;
        let ensnare_at;
        {
            let mut state = self.state.borrow_mut();
            let state = &mut *state;
            let tick = state.ticks;
            table::unpause_starts(state);
            // The clock (SPEC-0017): the hours set last plus 0.05 per second
            // of game time since, with the game time summed tick by tick.
            // PROVISIONAL: past midnight it starts again from the hour less
            // 24, which matches the game to 2e-6 hours but not bit for bit.
            let setup = &mut state.setup;
            setup.clock_time = ow3_math::add(setup.clock_time, crate::timers::TICK);
            // A suspended clock stands (`SuspendTimeOfDay`).
            if setup.clock_suspended {
                setup.clock_start = setup.clock_time;
            }
            let mut hours = ow3_math::add(
                setup.clock_base,
                mul(sub(setup.clock_time, setup.clock_start), HOURS_PER_SECOND),
            );
            if f32::from_bits(hours) >= 24.0 {
                hours = sub(hours, 24f32.to_bits());
                setup.clock_base = hours;
                setup.clock_start = setup.clock_time;
            }
            let before = setup
                .float_game_states
                .get(&GAME_STATE_TIME_OF_DAY)
                .copied();
            setup
                .float_game_states
                .insert(GAME_STATE_TIME_OF_DAY, hours);
            // The events see the world's clock, which the first tick does not
            // move: with an hour set before it they come one tick later
            // (c-SEA-4: 18.0 at world clock 200.000000, after the captains'
            // checks of that second).
            let step = before.map(|b| (b, hours));
            let last = std::mem::replace(&mut state.clock_step, step);
            clock_step = if setup.clock_early { last } else { step };
            // Night for the `night` regeneration type (SPEC-0013): from the
            // first hour above 18.01 to one tick after the hour passes
            // 6.01. PROVISIONAL: jumps of a suspended clock are decided by
            // the same rule (open question 4).
            let hour = f32::from_bits(hours);
            let night = hour > 18.01 || hour <= 6.01 || state.last_hour <= 6.01;
            // Whether the clock ran there, not set by a script.
            let ran = (0.0..0.05).contains(&(hour - state.last_hour));
            state.last_hour = hour;
            if night != state.night {
                state.night = night;
                widgets::night_changed(state, ran);
            }
            // Life and mana regenerate every tick (SPEC-0013), read at the
            // clock this tick will have (SPEC-0018), changes of the last
            // tick stamped at its clock.
            let now = state.move_clock;
            let next = if tick > 1 {
                add(now, crate::timers::TICK)
            } else {
                now
            };
            for h in &state.units {
                if let Some(Object::Unit(unit)) = state.objects.get_mut(h)
                    && unit.alive
                {
                    unit.life.advance(now, next);
                    unit.mana.advance(now, next);
                }
            }
            table::recycled_guards_prepare(state);
            // At each whole and half second, the small range checks
            // (SPEC-0027, "Timers"; c-SEA-4: the Human attack captain at
            // 180.500000), before the outer ones of the same second (the
            // Crypt Lord's item order 98145 before archer 42897's 98161 at
            // 235.000000), and those before the checks of the captains on
            // their way home (the Orc group's 89497 .. 89545 before the Blood
            // Mage's home order at 207.000000). The frees go in the same order.
            let half = (f32::from_bits(next) * 2.0).floor();
            let second = (half > f32::from_bits(now) * 2.0).then(|| (half * 0.5).to_bits());
            let mut small = Vec::new();
            if let Some(second) = second {
                state.captain_second = Some(second);
                let from = state.table.deferred_count();
                table::captain_small_checks(state, second);
                small = state.table.deferred_since(from);
                state.captain_second = None;
            }
            let from = state.table.deferred_count();
            let mut old = table::ai_captain_reorders(state, next);
            // Their frees come before what the tick holds, for a swing's end at its very end
            // (`attack::after_swing_walks`).
            if let Some(second) = second
                && f32::from_bits(add(second, crate::timers::MIN_TIMEOUT)) <= f32::from_bits(next)
            {
                state.table.mark_early(from);
            }
            if let Some(second) = second {
                state.captain_second = Some(second);
                // What the reorders themselves give up waits for the tick's end
                // (c-SEA-4: 86315 .. 86312 of the join at 200.000000).
                let from = state.table.deferred_count();
                state.table.deferred_again(small);
                // Its frees come 0.0001 s after it, before what the tick still has
                // (c-SEA-4: 232.500092 before beetle 39552's walk of 232.500549).
                let freed = ow3_math::add(second, 1e-4_f32.to_bits());
                let flushed = table::captain_before_update(state)
                    || f32::from_bits(freed) <= f32::from_bits(next);
                if flushed {
                    for e in std::mem::take(&mut old) {
                        state.table.defer(e, "AI captain: order");
                    }
                }
                table::captain_home_checks(state, second);
                if flushed {
                    for (entry, tag) in held.drain(..) {
                        state.table.free(tick, entry, tag);
                    }
                    state.table.flush_from(tick, from);
                }
                state.captain_second = None;
            }
            for (entry, tag) in held {
                state.table.free(tick, entry, tag);
            }
            for e in old {
                state.table.free(tick, e, "AI captain: order");
            }
            ensnare_at = (
                (f32::from_bits(next) * 2.0).floor() > f32::from_bits(now) * 2.0,
                next,
            );
        }
        // The time-of-day events the running clock passes in this tick
        // (SPEC-0017).
        if let Some((before, after)) = clock_step
            && f32::from_bits(after) > f32::from_bits(before)
        {
            players::game_state_events(
                &mut self.vm,
                &self.state,
                GAME_STATE_TIME_OF_DAY,
                before,
                after,
                true,
            );
        }
        // The impacts of attacks' missiles that arrived at the end of the
        // tick before, after its frees (c-RZJ-1: the elemental's at
        // 8.094643, after the frees of 8.089743).
        if !std::mem::take(&mut self.state.borrow_mut().held_done) {
            attack::held_impacts(&mut self.vm, &self.state);
        }
        // The creeps' Ensnare range events (SPEC-0050): at each half second, or
        // every half second from their waking; after those impacts, which come at
        // the tick's own clock (c-SEA-4: footman 43219 hit at 248.292709, then
        // troll 39946's order at q 248.293701).
        {
            let mut state = self.state.borrow_mut();
            let (whole, next) = ensnare_at;
            creeps::ensnare_checks(&mut state, whole, next);
            harvest::standby(&mut state);
        }
        {
            let mut state = self.state.borrow_mut();
            let state = &mut *state;
            let tick = state.ticks;
            // Moving units advance every tick, before the timers (SPEC-0018).
            movement::step(state);
            construction(state, tick);
            blight::step(state);
            state.turning.retain(|h| {
                let Some(Object::Unit(unit)) = state.objects.get_mut(h) else {
                    return false;
                };
                let Some(turn) = unit.turn.as_mut() else {
                    return false;
                };
                let (facing, going) = turn.advance(unit.facing, tick);
                unit.facing = facing;
                if !going {
                    unit.turn = None;
                }
                going
            });
        }
        // The AI threads due before the update cycle, once the units stand
        // at this tick's clock. Their deferred frees come with the tick's
        // others (c-SEA-1, turn 301: after a critter's wander at 30.100189).
        // Those due after an engine timer of the tick run after it (c-SEA-4:
        // the Undead thread of 79.429558 after the ghoul trained at
        // 79.429451, its SetProduce finding the Crypt free).
        let engine_first = {
            let s = self.state.borrow();
            s.engine_timers
                .keys()
                .map(|k| k.0)
                .find(|&k| f32::from_bits(s.move_clock) >= f32::from_bits(k))
        };
        let before_update = move |expiry: u32| {
            in_step(expiry) && update.is_none_or(|u| f32::from_bits(expiry) < f32::from_bits(u))
        };
        if elapsed > 0 {
            // The hits due before a ghoul stops at the sight of an enemy.
            let stop = harvest::first_ghoul_stop(&self.state.borrow(), before_update);
            if let Some(at) = stop {
                // The queue's time stays the tick's own.
                let outer = self.state.borrow().timers.time();
                attack::hits_ahead_of(&mut self.vm, &self.state, at);
                self.state.borrow_mut().timers.enter(outer);
            }
            self.ai.borrow_mut().resume_due(&self.state, move |expiry| {
                before_update(expiry)
                    && engine_first.is_none_or(|e| f32::from_bits(expiry) < f32::from_bits(e))
            });
        }
        // Timers of the engine come before the script's (SPEC-0027): the
        // ends of trainings and constructions.
        self.ai.borrow_mut().hero_skills(&self.state);
        training::fire_engine_timers(&mut self.vm, &self.state);
        if elapsed > 0 && engine_first.is_some() {
            self.ai.borrow_mut().resume_due(&self.state, before_update);
        }
        table::work_ends_due(&mut self.state.borrow_mut());
        // The start checks of AI plans, timers of the queue before the units'
        // visits (c-SEA-4: the Orc barracks' of q 81.387230 before the walks
        // freed at 81.383484).
        movement::ai_build_checks_due(&mut self.state.borrow_mut());
        self.park();
        // The unit updates come at the time `U` of the update cycle among
        // the script's timers of the tick (SPEC-0018, "Order within an
        // update tick"), and with them the buildings they start and the
        // events of those (SPEC-0026).
        let at = movement::update_time(&mut self.state.borrow_mut());
        let mut tick = self.state.borrow_mut().timers.begin_whole_tick();
        if let Some(at) = at {
            loop {
                let fired = self
                    .state
                    .borrow_mut()
                    .timers
                    .next_due_before(&mut tick, at);
                let Some(fired) = fired else {
                    break;
                };
                let first = attack::first_swing_walk(&self.state.borrow(), Some(fired.expiry));
                if let Some(e) = first {
                    attack::hits_ahead_of(&mut self.vm, &self.state, e);
                }
                attack::after_swing_walks(&mut self.state.borrow_mut(), Some(fired.expiry));
                // The hits due before this timer come first, as one queue
                // (SPEC-0018; c-SAK-1: the hit at 16.999964 before the script
                // order at 17.0 in 3401).
                let from = self.state.borrow().table.deferred_count();
                attack::hits_ahead_of(&mut self.vm, &self.state, fired.expiry);
                self.state.borrow_mut().table.mark_early(from);
                self.state.borrow_mut().table.queue_before(fired.expiry);
                self.fire(fired);
                self.park();
            }
            // What happens at the updates sees the queue time `U`.
            self.state.borrow_mut().timers.move_to(at);
            table::recycled_guards_arrived(&mut self.state.borrow_mut());
        }
        // A salve asked for just before the last tick's end is used first (c-SEA-4: q
        // 307.745303).
        shops::uses_due(&mut self.state.borrow_mut());
        // The looks of the shops come before the hits (c-SEA-4: the Voodoo Lounge's
        // 115785 at q 288.4315, then ghoul 42460 hit and moving away, 115786 ..).
        // PROVISIONAL: not interleaved with them by expiry.
        shops::looks(&mut self.state.borrow_mut());
        // The hits whose timers expire before `U` come before the updates
        // (SPEC-0018; c-RZJ-1: the Paladin's hit at 31.4073 killed kobold 8
        // before the update at 31.4103 in tick 6283, where footman 4 went
        // on with its attack-move).
        // PROVISIONAL: after the script timers before `U`, not interleaved
        // with them by expiry.
        if let Some(at) = at {
            attack::hits_before(&mut self.vm, &self.state, Some(at));
            movement::resumes_before(&mut self.state.borrow_mut(), at);
        }
        // Wind Walk fades, at the start of the tick before the updates
        // (SPEC-0040).
        cast::fades(&mut self.state.borrow_mut());
        walking::buffs_due(&mut self.state.borrow_mut());
        // The checks that expire before `U` (SPEC-0019).
        // PROVISIONAL: after the hits before `U`, not interleaved with them
        // by expiry.
        if let Some(at) = at {
            let acquired = movement::acquisitions_before(&mut self.state.borrow_mut(), Some(at));
            widgets::acquired(&mut self.vm, &self.state, &acquired);
        }
        // Reaction delays that end now: new goals, before the updates.
        // Without updates in the tick, those before its first hit (c-SAK-1:
        // the hit at 14.299965 before a reaction end at 14.299970 in 2861).
        // The goals of backswings ending before `U` (c-SAK-1: the Mountain
        // King's at 5880, before ogre 13's update freed its old walk).
        if let Some(at) = at {
            attack::after_swing_walks(&mut self.state.borrow_mut(), Some(at));
        }
        let bound = at.or_else(|| attack::first_hit_in_tick(&self.state.borrow()));
        // The effects of casts due before the first of those ends come
        // first (c-RZJ-1: the Shockwave at 3.737711 before a reaction end
        // at 3.738891 in 748).
        let first_end = movement::next_reaction_end(&self.state.borrow());
        if let Some(end) = first_end {
            cast::effects_before(&mut self.vm, &self.state, end);
        }
        // The queue's timers before the first of them post their frees
        // first (c-RXR-1: a missile's objects at q 18.778688 before a
        // reaction end at 18.779358 in 3757).
        if let Some(end) = first_end {
            self.state.borrow_mut().table.queue_before(end);
        }
        movement::reaction_ends(&mut self.state.borrow_mut(), bound, true);
        if let Some(at) = at {
            cast::effects_before(&mut self.vm, &self.state, at);
            // The critters' wanders due before the updates come first (c-SCC-1:
            // the wander of 9.509405 before a critter's order end there).
            // The buildings' first alarms due before `U` come before the
            // updates, the critters' wanders before them first (c-SEA-4: the
            // alarm of 111.112144 before the walks freed at its update).
            let first_step = harvest::first_building_step(&self.state.borrow())
                .filter(|&s| f32::from_bits(s) < f32::from_bits(at));
            if first_step.is_some() {
                widgets::critters_before(&mut self.state.borrow_mut(), first_step);
            }
            harvest::building_steps_before(&mut self.state.borrow_mut(), Some(at));
            cast::beetle_checks_due(&mut self.state.borrow_mut(), Some(at));
            cast::cannibalize_checks_due(&mut self.state.borrow_mut(), Some(at));
            repair::checks_due(&mut self.state.borrow_mut(), Some(at));
            repair::passes_due(&mut self.state.borrow_mut(), Some(at));
            graveyard::corpses_before(&mut self.state.borrow_mut(), Some(at));
            defend::ends_before(&mut self.state.borrow_mut(), Some(at));
            // So do the blight checks (c-SEA-4: those of ghouls 33702 and 43414 at q
            // 253.428665 and 253.429550, before the walks freed at the update).
            let blight = widgets::first_blight_check(&self.state.borrow())
                .filter(|&b| f32::from_bits(b) < f32::from_bits(at));
            if blight.is_some() {
                widgets::critters_before(&mut self.state.borrow_mut(), blight);
                widgets::blight_checks_before(&mut self.state.borrow_mut(), Some(at));
            }
            // So do the hits on trees and the workers turning back from them (c-SEA-4:
            // peasant 33669 at q 293.058533, before the walks freed at the update of q
            // 293.058594).
            harvest::turns_and_exits_before(&mut self.vm, &self.state, Some(at));
            harvest::trees_hit_before(&mut self.vm, &self.state, Some(at), true);
            widgets::critters_before(&mut self.state.borrow_mut(), Some(at));
            movement::builders_sent_back(&mut self.state.borrow_mut(), Some(at));
            harvest::felled_swings_over(&mut self.state.borrow_mut(), at);
            // Ahead of the captains' records that go at the updates (c-SEA-4:
            // footman 42667's 101911 at q 245.898483, 101910, 101590 and 101589
            // freed at q 245.900528).
            cast::ensnares_before(&mut self.state.borrow_mut(), f32::from_bits(at));
        }
        if let Some(at) = at {
            captain_targets_checked(&mut self.state.borrow_mut(), Some(at));
        }
        table::captain_agent_arrivals(&mut self.state.borrow_mut());
        // They go at an update cycle alone (c-SEA-4: 91385, then the walk
        // 90919, 90918, then 90785, 90784 at 214.278442, the order of
        // 214.263474).
        if at.is_some() {
            late_records_freed(&mut self.state.borrow_mut(), true);
        }
        // The missiles' timers before `U` free ahead of what the updates give up
        // (c-SEA-4: 94720 .. 94716 at q 230.719650 before critter 41006's order
        // ended at the update of 230.721146), and ahead of the early ones of a hit
        // after them (c-RZJ-1: 3884 .. 3880 before 4315, 4314 at q 31.495813).
        if let Some(at) = at {
            let mut state = self.state.borrow_mut();
            let missiles = state.table.missiles_first(at);
            state.table.mark_early_first(missiles);
        }
        movement::updates(&mut self.vm, &self.state);
        if at.is_some() {
            // A tree taken there is walked to from the next cycle on.
            harvest::wisps_turn(&mut self.state.borrow_mut());
            late_records_freed(&mut self.state.borrow_mut(), false);
        }
        // The AI threads due after the update cycle of this tick.
        if elapsed > 0 && update.is_some() {
            let stop = harvest::first_ghoul_stop(&self.state.borrow(), in_step);
            if let Some(at) = stop {
                // The queue's time stays the tick's own.
                let outer = self.state.borrow().timers.time();
                attack::hits_ahead_of(&mut self.vm, &self.state, at);
                self.state.borrow_mut().timers.enter(outer);
            }
            self.ai.borrow_mut().resume_due(&self.state, in_step);
        }
        // Workers out of their mines put at their exit points (hub #15).
        harvest::exits_at_updates(&mut self.state.borrow_mut());
        widgets::critter_walks_ended(&mut self.state.borrow_mut());
        // A helper that started in its update speeds its building from the
        // clock of that tick (c-SBZ-1: the barracks at 11.249113, hub #13).
        power_building(&mut self.state.borrow_mut());
        widgets::items_picked(&mut self.vm, &self.state);
        widgets::items_dropped(&mut self.vm, &self.state);
        movement::attack_moves_arrived(&mut self.state.borrow_mut());
        harvest::deliveries(&mut self.state.borrow_mut());
        table::walks_freed(&mut self.state.borrow_mut());
        table::homes_arrived(&mut self.state.borrow_mut());
        // The filters of the walkers that crossed region edges at their
        // commits (SPEC-0049). PROVISIONAL: after all the updates, at the
        // queue time `U` of the updates.
        regions::dispatch(&mut self.vm, &self.state);
        // Those that end after the updates, up to the next tick's clock.
        if at.is_some() {
            // Up to the first hit of the tick; the rest after the hits
            // (c-SAK-1: the hit at 14.299965 before a reaction end at
            // 14.299970 in 2861).
            let hit = attack::first_hit_in_tick(&self.state.borrow());
            movement::reaction_ends_before(&mut self.state.borrow_mut(), hit);
        }
        movement::start_buildings(&mut self.state.borrow_mut());
        // Units whose order ended start their next queued one (SPEC-0031).
        queue::pass(&mut self.state.borrow_mut());
        widgets::constructions(&mut self.vm, &self.state);
        // Workers gathering (SPEC-0029): what those that reached their
        // mines, trees and drop-offs at the updates do, mines and trees.
        harvest::tick(&mut self.vm, &self.state);
        self.park();
        loop {
            let Some(fired) = self.state.borrow_mut().timers.next_due(&mut tick) else {
                break;
            };
            let first = attack::first_swing_walk(&self.state.borrow(), Some(fired.expiry));
            if let Some(e) = first {
                attack::hits_ahead_of(&mut self.vm, &self.state, e);
            }
            attack::after_swing_walks(&mut self.state.borrow_mut(), Some(fired.expiry));
            // The hits due before this timer come first, as one queue
            // (SPEC-0018; c-SAK-1: the hit at 16.999964 before the script
            // order at 17.0 in 3401).
            let from = self.state.borrow().table.deferred_count();
            attack::hits_ahead_of(&mut self.vm, &self.state, fired.expiry);
            self.state.borrow_mut().table.mark_early(from);
            self.state.borrow_mut().table.queue_before(fired.expiry);
            // So do the hits on trees (c-SDE-1, hub #15).
            harvest::turns_and_exits_before(&mut self.vm, &self.state, Some(fired.expiry));
            harvest::trees_hit_before(&mut self.vm, &self.state, Some(fired.expiry), true);
            harvest::mines_left_before(&mut self.vm, &self.state, Some(fired.expiry));
            harvest::building_steps_before(&mut self.state.borrow_mut(), Some(fired.expiry));
            widgets::blight_checks_before(&mut self.state.borrow_mut(), Some(fired.expiry));
            graveyard::corpses_before(&mut self.state.borrow_mut(), Some(fired.expiry));
            defend::ends_before(&mut self.state.borrow_mut(), Some(fired.expiry));
            widgets::critters_before(&mut self.state.borrow_mut(), Some(fired.expiry));
            self.fire(fired);
            self.park();
        }
        // `RecycleGuardPosition` completes just after the one-second map
        // timer when this tick has no ordinary unit-update boundary.
        table::recycled_guards_arrived(&mut self.state.borrow_mut());
        let back = harvest::first_turn_back(&self.state.borrow());
        if let Some(back) = back {
            harvest::mines_left_before(&mut self.vm, &self.state, Some(back));
        }
        // The hits on trees after the tick's first acquisition check come
        // after the checks (c-SEA-4: footman 42667's check at q 185.822968
        // before peasant 43733's felling hit at q 185.826172).
        let check = movement::first_check(&self.state.borrow());
        harvest::turns_and_exits_before(&mut self.vm, &self.state, check);
        harvest::trees_hit_before(&mut self.vm, &self.state, check, true);
        // So do the workers coming out of their mines (c-SEA-4: murloc 36720's
        // check at q 189.241669 before peasant 43619 out at q 189.244217).
        // PROVISIONAL: not with a critter's move, a building's step or a payment
        // after the check: those still run here, ahead of the checks.
        let bound = check.filter(|&c| !harvest::later_queue_events(&self.state.borrow(), c));
        harvest::mines_left_before(&mut self.vm, &self.state, bound);
        // The critters' wanders due before a building's step come first
        // (c-SEA-2: nsea 9549 at q 6.516141 before the Ziggurat's first alarm
        // check at q 6.518315).
        let first_step = harvest::first_building_step(&self.state.borrow());
        if first_step.is_some() {
            widgets::critters_before(&mut self.state.borrow_mut(), first_step);
        }
        captain_targets_checked(&mut self.state.borrow_mut(), None);
        widgets::idle_fades_due(&mut self.state.borrow_mut(), false);
        // The after-swing walks due before a building's first alarm check
        // come first (c-SEA-4: troll 40034's at q 222.561478 before the
        // Voodoo Lounge's check).
        if first_step.is_some() {
            attack::after_swing_walks(&mut self.state.borrow_mut(), first_step);
        }
        harvest::building_steps_before(&mut self.state.borrow_mut(), None);
        cast::beetle_checks_due(&mut self.state.borrow_mut(), None);
        cast::cannibalize_checks_due(&mut self.state.borrow_mut(), None);
        repair::checks_due(&mut self.state.borrow_mut(), None);
        repair::passes_due(&mut self.state.borrow_mut(), None);
        repair::paid(&mut self.state.borrow_mut());
        repair::watch_all(&mut self.state.borrow_mut());
        graveyard::corpses_before(&mut self.state.borrow_mut(), None);
        defend::ends_before(&mut self.state.borrow_mut(), None);
        // The critters' wanders due before a blight check come first (c-SEA-4:
        // nsea 40862's at 213.425217 before the ghouls' checks, their rates
        // freed after its order's records).
        let blight = widgets::first_blight_check(&self.state.borrow());
        if blight.is_some() {
            widgets::critters_before(&mut self.state.borrow_mut(), blight);
        }
        widgets::blight_checks_before(&mut self.state.borrow_mut(), None);
        // The after-swing walks due before the first of those wanders come
        // first (c-SEA-4: ghoul 33702's at 174.113510 before nsea 40942's
        // wander at 174.113876).
        let first_wander = widgets::first_critter_due(&self.state.borrow());
        // So do the hits due before it, but for those after the tick's first
        // check (c-SEA-4: troll 40034's launch at q 240.470749 before nsea
        // 40782's wander at q 240.473083).
        if let Some(w) = first_wander {
            let limit = movement::first_check(&self.state.borrow())
                .filter(|&c| f32::from_bits(c) < f32::from_bits(w))
                .unwrap_or(w);
            attack::hits_before(&mut self.vm, &self.state, Some(limit));
        }
        if first_wander.is_some() {
            attack::after_swing_walks(&mut self.state.borrow_mut(), first_wander);
        }
        // Those due after the tick's first check come after the checks (c-SEA-4:
        // headhunter 43593's at q 292.916626 before nsea 40862's wander at q
        // 292.919403).
        // Between the checks by its time (112071 at q 276.576202, before those of q
        // 276.576416).
        // PROVISIONAL: with a payment of a mine in the tick they stay ahead of the checks.
        let wander_late = movement::first_check(&self.state.borrow()).filter(|&c| {
            first_wander.is_some_and(|w| f32::from_bits(c) < f32::from_bits(w))
                && !harvest::payment_due(&self.state.borrow())
        });
        widgets::critters_before(&mut self.state.borrow_mut(), wander_late);
        // A payment comes at the end of the tick's queue, after its hits
        // (c-SEA-4: footman 43219's launch at q 248.170883 before the payment of
        // Tree 42760 at q 248.172958).
        // Before a missile that lands, which comes after the queue (c-SEA-4: the
        // payment at q 256.168854, burrow 41919's missile at 256.170807).
        // The hits due before it come first then too (c-SEA-4: a tree felled by peasant
        // 41459 at q 287.751770, the payment at q 287.753052).
        let paid_late = {
            let s = self.state.borrow();
            harvest::payment_due(&s)
                && attack::first_hit_in_tick(&s).is_some()
                && !attack::missile_lands(&s)
        };
        if !paid_late {
            let first = harvest::first_payment(&self.state.borrow());
            if let Some(e) = first {
                attack::hits_before(&mut self.vm, &self.state, Some(e));
                harvest::trees_hit_before(&mut self.vm, &self.state, Some(e), true);
            }
            harvest::pay_mines(&mut self.state.borrow_mut());
        }
        self.state.borrow_mut().timers.end_tick(tick);
        // The attack-moves going on at backswing ends of this tick, in the
        // order of those ends (c-SAK-1: footmen 2 and 3 at 3285).
        attack::attack_move_resumes(&mut self.state.borrow_mut(), None);
        // The hits due before the tick's first cooldown expiry come first
        // (c-RZJ-1: a hit at 13.319974 before a chase at 13.319983).
        let expiry = movement::next_cooldown_expiry(&self.state.borrow());
        if let Some(e) = expiry {
            harvest::mines_left_before(&mut self.vm, &self.state, Some(e));
            attack::hits_before(&mut self.vm, &self.state, Some(e));
        }
        movement::attack_moves(&mut self.state.borrow_mut());
        // The checks of the auras (SPEC-0038).
        auras::tick(&mut self.state.borrow_mut());
        // The hits that come before the first check of the tick.
        let first = movement::first_check(&self.state.borrow());
        // The queue's timers before it free ahead of what it makes
        // (c-RZJ-1: Shockwave hit buffs ending at 13.229921 before the
        // check of 13.229922).
        if let Some(at) = first {
            self.state.borrow_mut().table.queue_before(at);
        }
        if first.is_some() {
            attack::hits_before(&mut self.vm, &self.state, first);
        }
        // The checks and the hits are timers of the queue: in the order of
        // their expiries (c-SAK-1: the hit at 7.009974 before the Mountain
        // King's check at 7.010000 in 1403).
        // The ends of stuns are timers before the checks (c-SAK-1: 18.073807
        // before the check at 18.077003 in 3616).
        // The goals of backswings ending before them come first (2583).
        // The casts that end before the first stun end of the tick come first
        // (c-SBI-1: the Shadow Hunter's at 7.969973 before War Stomp's stuns
        // at 7.970000).
        let first_stun = table::next_stun_end(&self.state.borrow());
        if let Some(q) = first_stun {
            cast::effects_before(&mut self.vm, &self.state, q);
        }
        {
            let mut s = self.state.borrow_mut();
            if let Some(q) = table::next_stun_end(&s) {
                attack::after_swing_walks(&mut s, Some(q));
            }
        }
        table::stun_ends(&mut self.state.borrow_mut());
        table::impale_ends(&mut self.vm, &self.state);
        // The goals of backswings ending before the first check, or with it
        // (their timers are the older), come first (c-RXR-1: a goal at
        // 12.899995 before footman 3's check at that time).
        let check = movement::first_check(&self.state.borrow());
        if let Some(q) = check {
            self.effects_before_walks(Some(q + 1));
            attack::after_swing_walks(&mut self.state.borrow_mut(), Some(q + 1));
        }
        let mut first_batch = true;
        // Bounded: each round takes at least one hit (a guard against a
        // hit that never comes off the queue).
        for _ in 0..1024 {
            let hit = attack::next_hit(&self.state.borrow());
            // A backswing's goal before the hit bounds the checks: those
            // before it take their targets first (c-RXR-1: the checks of
            // 23.769983 before a goal at 23.769987 in 4754).
            let walk = attack::first_swing_walk(&self.state.borrow(), None)
                .filter(|&w| hit.is_none_or(|h| f32::from_bits(w) < f32::from_bits(h)));
            // A critter's wander held back bounds them as well.
            let wander = wander_late
                .and_then(|_| widgets::first_critter_due(&self.state.borrow()))
                .filter(|&c| {
                    walk.or(hit)
                        .is_none_or(|b| f32::from_bits(c) < f32::from_bits(b))
                });
            let bound = wander.or(walk).or(hit);
            let acquired = movement::acquisitions(&mut self.state.borrow_mut(), bound, first_batch);
            if first_batch {
                // Reaction delays that end after the first check, after the
                // acquisitions of the checks before them (c-RZH-1: a reaction
                // end at 26.300463 after the checks at 26.299831 in 5260;
                // c-SAK-1: one at 18.009829 before the check at
                // 18.009998 in 3603).
                let (before, after) =
                    movement::checked_before_reaction_end(&self.state.borrow(), &acquired);
                widgets::acquired(&mut self.vm, &self.state, &before);
                movement::after_checks(&mut self.state.borrow_mut(), hit);
                first_batch = false;
                widgets::acquired(&mut self.vm, &self.state, &after);
            } else {
                widgets::acquired(&mut self.vm, &self.state, &acquired);
            }
            if let Some(c) = wander {
                widgets::critters_before(&mut self.state.borrow_mut(), Some(c + 1));
                continue;
            }
            if let Some(w) = walk {
                // The workers out of their mines before it first (c-SEA-4: peon
                // 42416 at q 174.903458, ghoul 43329's walk at 174.903519).
                // And the workers turning back from their trees (c-SEA-4: peasant
                // 33135 before footman 43219's walk at 242.908905).
                harvest::turns_and_exits_before(&mut self.vm, &self.state, Some(w));
                harvest::trees_hit_before(&mut self.vm, &self.state, Some(w), true);
                harvest::mines_left_before(&mut self.vm, &self.state, Some(w));
                self.effects_before_walks(Some(w + 1));
                attack::after_swing_walks(&mut self.state.borrow_mut(), Some(w + 1));
                continue;
            }
            if hit.is_none() {
                break;
            }
            // The goals of backswings ending before it, or with it (their
            // timers are the older), first (c-RXR-1: footman 6's walk before
            // the hits of 10.939996).
            if let Some(q) = hit {
                harvest::mines_left_before(&mut self.vm, &self.state, Some(q));
                self.effects_before_walks(Some(q + 1));
                attack::after_swing_walks(&mut self.state.borrow_mut(), Some(q + 1));
            }
            // The hits due with the earliest one.
            attack::hits_before(&mut self.vm, &self.state, hit.map(|e| e + 1));
            // No hit came before the next check (a hit due with it, or a
            // stunned attacker's): the rest come after the checks.
            if attack::next_hit(&self.state.borrow()) == hit {
                let rest = movement::acquisitions(&mut self.state.borrow_mut(), None, false);
                widgets::acquired(&mut self.vm, &self.state, &rest);
                break;
            }
        }
        if check.is_some() {
            harvest::turns_and_exits_before(&mut self.vm, &self.state, None);
            harvest::trees_hit_before(&mut self.vm, &self.state, None, true);
            harvest::mines_left_before(&mut self.vm, &self.state, None);
        }
        if wander_late.is_some() {
            widgets::critters_before(&mut self.state.borrow_mut(), None);
        }
        builders_released(&mut self.state.borrow_mut(), None);
        // The creep spells decided at the checks' calls are ordered by
        // their timer after them (SPEC-0047; c-RZJ-1: the Ogre Lord's
        // Shockwave at 3.177711, after the camp's acquisitions).
        {
            let mut s = self.state.borrow_mut();
            for (h, ability, target, at) in std::mem::take(&mut s.creep_casts) {
                let previous = s.event_time.replace(at);
                cast::creep_cast(&mut s, h, ability, 1, target);
                s.event_time = previous;
            }
        }
        // The poisons' ticks (SPEC-0052).
        // PROVISIONAL: their place among the tick's timers is not read.
        widgets::poison_ticks(&mut self.vm, &self.state);
        // The zero hits after stuns, after the checks (SPEC-0037).
        attack::zero_hits(&mut self.vm, &self.state);
        attack::hits(&mut self.vm, &self.state);
        // One asked for at a hit whose time is still in this tick (c-SEA-4: q 308.989264).
        shops::uses_due(&mut self.state.borrow_mut());
        attack::after_swing_walks(&mut self.state.borrow_mut(), None);
        // The reaction delays that end after the hits, those after the
        // first area step of the tick after the casts (c-SEA-4: ghoul 42460's
        // walk at q 183.784729 after the Flame Strike step of q 183.783096).
        let step = cast::first_step_q(&self.state.borrow());
        movement::after_checks(&mut self.state.borrow_mut(), step);
        // The units that took a target at a call fire their events too
        // (c-SAK-1: creeps 15, 17, 18 and 19 at 1127, switching).
        let called = std::mem::take(&mut self.state.borrow_mut().call_acquired);
        widgets::acquired_at_call(&mut self.vm, &self.state, &called);
        // Casts of abilities (SPEC-0035).
        cast::tick(&mut self.vm, &self.state);
        // The backswing ends held back by the tick's first area step.
        let capped = self.state.borrow_mut().swing_cap.take();
        if step.is_some() {
            movement::after_checks(&mut self.state.borrow_mut(), None);
        }
        if capped.is_some() {
            attack::after_swing_walks(&mut self.state.borrow_mut(), None);
        }
        // The units the casts made enter their regions (SPEC-0049).
        regions::dispatch(&mut self.vm, &self.state);
        widgets::summons(&mut self.vm, &self.state);
        // Creeps waking, giving up their chases and home again (SPEC-0030).
        creeps::tick(&mut self.state.borrow_mut());
        if paid_late {
            harvest::pay_mines(&mut self.state.borrow_mut());
        }
        // What the units see (SPEC-0032).
        fog::tick(&mut self.state.borrow_mut());
        // Creep spells decided later in the tick (PROVISIONAL: their
        // timer's place there is not read).
        {
            let mut s = self.state.borrow_mut();
            for (h, ability, target, at) in std::mem::take(&mut s.creep_casts) {
                let previous = s.event_time.replace(at);
                cast::creep_cast(&mut s, h, ability, 1, target);
                s.event_time = previous;
            }
        }
        // Internal objects of the checksum freed or made now (SPEC-0024).
        {
            let mut s = self.state.borrow_mut();
            let limit = s.timers.time();
            table::slow_ends(&mut s, limit);
        }
        table::stuns(&mut self.state.borrow_mut());
        widgets::idle_fades_due(&mut self.state.borrow_mut(), true);
        self.state.borrow_mut().objects_due();
        self.park();
        self.state.borrow_mut().in_tick = false;
        // Past 300 s the queue's time starts over (SPEC-0002).
        let moved = self.state.borrow_mut().timers.start_over();
        if let Some(by) = moved {
            self.state.borrow_mut().clocks_back(by);
            self.ai.borrow_mut().clocks_back(by);
        }
    }

    fn fire(&mut self, fired: Fired<Slot>) {
        let handle = match fired.payload {
            Slot::Timer(handle) => handle,
            Slot::RegionEvent => {
                regions::fire(&mut self.vm, &self.state, fired.id, fired.expiry);
                return;
            }
        };
        let (callback, trigger) = {
            let mut state = self.state.borrow_mut();
            let Some(timer) = state.timer(Some(handle)) else {
                return;
            };
            timer.queued = None;
            if state.next_part(handle) {
                return;
            }
            let Some(timer) = state.timer(Some(handle)) else {
                return;
            };
            (timer.callback, timer.fires_trigger)
        };
        if let Some(trigger) = trigger {
            fire_trigger(&mut self.vm, &self.state, trigger, Context::default());
        } else if let Some(callback) = callback {
            let context = Context {
                expired_timer: Some(handle),
                ..Context::default()
            };
            // A timer callback that sleeps ends at the sleep (SPEC-0005).
            run_new_thread(&mut self.vm, &self.state, callback, context, false);
        }
        // PROVISIONAL: triggers registered for the expiry run after the
        // callback, in the order they were registered.
        let triggers: Vec<u32> = self
            .state
            .borrow()
            .events
            .iter()
            .filter_map(|r| match *r {
                widgets::Registration::TimerExpire { trigger, timer } if timer == handle => {
                    Some(trigger)
                }
                _ => None,
            })
            .collect();
        for trigger in triggers {
            let context = Context {
                expired_timer: Some(handle),
                ..Context::default()
            };
            fire_trigger(&mut self.vm, &self.state, trigger, context);
        }
        // A periodic timer starts again after its callback, one period
        // after the expiry that fired, unless the callback started,
        // destroyed or paused it (SPEC-0002). The queue time is still that
        // expiry.
        let mut state = self.state.borrow_mut();
        // It keeps the start number of its first start (SPEC-0002; c-SAK-1:
        // the script's 0.5 s timer before Wind Walk's at 22.0).
        let restart = state
            .timer(Some(handle))
            .filter(|t| t.periodic && t.queued.is_none() && t.paused.is_none())
            .map(|t| (t.timeout, t.first));
        if let Some((period, first)) = restart {
            state.start_timer_as(handle, period, first);
        }
    }

    /// Hero `unit`'s level and its share of the way to the next level
    /// (1 at the highest level), SPEC-0033.
    pub fn hero_progress(&self, unit: u32) -> Option<(i64, f32)> {
        let state = self.state.borrow();
        let u = state.unit(Some(unit)).filter(|u| u.level > 0)?;
        let rules = &state.combat.heroes;
        if u.level >= rules.max_level {
            return Some((u.level, 1.0));
        }
        let (from, to) = (rules.xp_for_level(u.level), rules.xp_for_level(u.level + 1));
        let share = (u.xp - from) as f32 / (to - from).max(1) as f32;
        Some((u.level, share.clamp(0.0, 1.0)))
    }

    /// The missiles in flight (SPEC-0016).
    pub fn missiles(&self) -> Vec<MissileView> {
        attack::views(&self.state.borrow())
    }

    /// The units that exist, in the order they were created, as a viewer
    /// sees them.
    pub fn units(&self) -> Vec<UnitView> {
        let state = self.state.borrow();
        state
            .units
            .iter()
            .filter_map(|&handle| match state.objects.get(&handle) {
                Some(Object::Unit(u)) => Some(UnitView {
                    handle,
                    type_id: u.type_id,
                    owner: u.owner,
                    x: f32::from_bits(u.x),
                    y: f32::from_bits(u.y),
                    facing: f32::from_bits(u.facing),
                    alive: u.alive,
                    hidden: u.hidden,
                    died_at: u.died_at,
                    attack: u.attack.map(|a| a.view(&state, u.type_id)),
                    life: if u.alive {
                        f32::from_bits(u.life.value())
                    } else {
                        0.0
                    },
                    max_life: f32::from_bits(u.life.max),
                    mana: f32::from_bits(u.mana.value()),
                    max_mana: f32::from_bits(u.mana.max),
                    walking: u.movement.is_some_and(|m| m.walking()),
                    target: u.movement.and_then(|m| m.target()),
                    order: queue::shown_order(&state, handle)
                        .or(u
                            .stunned_until
                            .filter(|&t| state.ticks < t)
                            .map(|_| cast::ORDER_STUNNED))
                        .or(u.casting.map(|c| c.order_id))
                        .or(harvest::paid_working(&state, handle).then_some(harvest::ORDER_HARVEST))
                        .unwrap_or_else(|| u.movement.map_or(0, |m| m.order_id())),
                    constructing: u.construction.is_some(),
                    carrying: harvest::carried(&state, handle).map(|(r, n)| match r {
                        harvest::Resource::Gold => (1, n),
                        harvest::Resource::Lumber => (2, n),
                    }),
                    resources: u.resources,
                    follower_stands: u.movement.is_some_and(|m| m.follower_stands()),
                    level: u.level,
                    xp: u.xp,
                    attributes: [u.strength, u.agility, u.intelligence],
                    chopping: harvest::chopping(&state, handle),
                }),
                _ => None,
            })
            .collect()
    }

    /// What the interface shows of unit `h`'s type: its damage range and
    /// attack type, its armor and armor type, its speed.
    pub fn unit_stats(&self, h: u32) -> Option<UnitStats> {
        let state = self.state.borrow();
        let u = state.unit(Some(h))?;
        let t = state.data.units.get(&u.type_id)?;
        // A hero adds its primary attribute to the damage and its agility
        // to the armor (SPEC-0034).
        let hero = crate::data::is_hero(u.type_id);
        let primary = if hero {
            match t.primary_attribute {
                1 => u.strength,
                2 => u.agility,
                3 => u.intelligence,
                _ => 0,
            }
        } else {
            0
        };
        let more = attack::upgrade_dice(&state, u.owner, u.type_id);
        let weapon = t.weapon.as_ref().map(|w| {
            (
                primary + w.damage + w.dice + more,
                primary + w.damage + (w.dice + more) * w.sides,
                w.attack_type,
            )
        });
        let armor = if hero {
            state.combat.hero_armor(t.armor, ow3_math::i2r(u.agility))
        } else {
            t.armor
        };
        Some(UnitStats {
            damage: weapon.map(|(lo, hi, _)| (lo, hi)),
            attack_type: weapon.map(|(_, _, a)| a),
            armor: f32::from_bits(armor),
            armor_type: t.armor_type,
            speed: f32::from_bits(t.speed),
            building: t.building,
        })
    }

    /// `GetPlayerState` of player `player` (an index) for state `state`.
    pub fn player_state(&self, player: i32, state: i32) -> i32 {
        let s = self.state.borrow();
        s.setup
            .player_states
            .get(&(player, state))
            .copied()
            .unwrap_or(0)
    }

    /// Game ticks so far (0.005 s of game time each).
    pub fn ticks(&self) -> u64 {
        self.state.borrow().ticks
    }

    /// The time of day in hours (`GAME_STATE_TIME_OF_DAY`).
    ///
    /// A game starts at 8:00 and the clock runs one hour per 20 s; without
    /// game state it is noon.
    pub fn time_of_day(&self) -> f32 {
        let state = self.state.borrow();
        state
            .setup
            .float_game_states
            .get(&GAME_STATE_TIME_OF_DAY)
            .map_or(12.0, |&bits| f32::from_bits(bits))
    }

    /// The terrain and unit models the script chose for the light.
    pub fn day_night_models(&self) -> Option<(String, String)> {
        self.state.borrow().day_night_models.clone()
    }

    /// The terrain fog the script set, if any.
    pub fn terrain_fog(&self) -> Option<TerrainFog> {
        self.state.borrow().terrain_fog
    }

    /// Sets where ground units may walk (SPEC-0020), as a map's
    /// `war3map.wpm` would.
    pub fn set_pathing(&mut self, grid: crate::path::Grid) {
        self.state.borrow_mut().grid = Some(grid);
    }

    /// The ground height at (`x`, `y`) as `GetLocationZ` gives it.
    pub fn ground_z(&self, x: f32, y: f32) -> f32 {
        f32::from_bits(self.state.borrow().heights.at(x.to_bits(), y.to_bits()))
    }

    /// Orders a player gives, as the natives `IssuePointOrder`,
    /// `IssueTargetOrder` and `IssueImmediateOrder` with the same names
    /// would; each returns what the native returns.
    pub fn issue_point_order(&mut self, unit: u32, order: &str, x: f32, y: f32) -> bool {
        let target = [x.to_bits(), y.to_bits()];
        let mut state = self.state.borrow_mut();
        state.player_orders = true;
        let done = movement::point_order(&mut state, unit, order, target);
        // Its objects, as a script's order's (c-RTW-3: an attack-move at
        // 8.3496).
        if done && order == "attack" {
            table::attack_point_ordered(&mut state, unit);
        }
        // A right click on the ground moves (c-RTW-3: 15.548391); its native
        // gives false though the unit obeys.
        let smart = order == "smart"
            && state
                .unit(Some(unit))
                .and_then(|u| u.movement)
                .is_some_and(|m| m.order_id() == movement::ORDER_SMART);
        if (done && order == "move") || smart {
            table::move_point_ordered(&mut state, unit);
        }
        if done && order == "patrol" {
            table::patrol_ordered(&mut state, unit);
        }
        state.player_orders = false;
        done
    }

    /// A point order given to `units` together, as a player gives it to
    /// a selection: they walk in formation (SPEC-0025). Whether any took
    /// it.
    pub fn issue_group_point_order(&mut self, units: &[u32], order: &str, x: f32, y: f32) -> bool {
        let target = [x.to_bits(), y.to_bits()];
        let mut state = self.state.borrow_mut();
        state.player_orders = true;
        let done = movement::group_point_order(&mut state, units, order, target);
        // The members nearest to the goal first (c-RTW-3: the footmen at
        // 24.021969, by their squared distances).
        let mut moved: Vec<u32> = units
            .iter()
            .copied()
            .filter(|&h| {
                state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .is_some_and(|m| {
                        m.given == state.orders_given
                            && matches!(m.order_id(), movement::ORDER_MOVE | movement::ORDER_SMART)
                    })
            })
            .collect();
        let squared = |s: &State, h: u32| {
            s.unit(Some(h)).map_or(f32::MAX, |u| {
                let (dx, dy) = (x - f32::from_bits(u.x), y - f32::from_bits(u.y));
                dx * dx + dy * dy
            })
        };
        moved.sort_by(|&a, &b| squared(&state, a).total_cmp(&squared(&state, b)));
        if !moved.is_empty() {
            table::group_move_ordered(&mut state, &moved);
        }
        state.player_orders = false;
        done
    }

    /// Orders given with Shift (SPEC-0031): queued behind the unit's
    /// current order, or carried out at once by a unit without one.
    /// Whether the unit took it.
    pub fn queue_point_order(&mut self, unit: u32, order: &str, x: f32, y: f32) -> bool {
        let Some(name) = movement::known_order(order) else {
            return false;
        };
        let target = [x.to_bits(), y.to_bits()];
        queue::push(
            &mut self.state.borrow_mut(),
            unit,
            queue::Queued::Point { name, target },
        )
    }

    pub fn queue_target_order(&mut self, unit: u32, order: &str, target: u32) -> bool {
        let Some(name) = movement::known_order(order) else {
            return false;
        };
        queue::push(
            &mut self.state.borrow_mut(),
            unit,
            queue::Queued::Target { name, target },
        )
    }

    pub fn queue_immediate_order(&mut self, unit: u32, order: &str) -> bool {
        let Some(name) = movement::known_order(order) else {
            return false;
        };
        queue::push(
            &mut self.state.borrow_mut(),
            unit,
            queue::Queued::Immediate { name },
        )
    }

    /// A group order given with Shift: each of `units` queues a walk to
    /// its place, laid out from their places of the order before
    /// (SPEC-0031, "Groups").
    pub fn queue_group_point_order(&mut self, units: &[u32], order: &str, x: f32, y: f32) {
        if let Some(name) = movement::known_order(order) {
            let target = [x.to_bits(), y.to_bits()];
            let mut state = self.state.borrow_mut();
            // The members nearest to the point first, as for a group order
            // (c-RTW-3: the queue entries of 26.196604).
            let squared = |s: &State, h: u32| {
                s.unit(Some(h)).map_or(f32::MAX, |u| {
                    let (dx, dy) = (x - f32::from_bits(u.x), y - f32::from_bits(u.y));
                    dx * dx + dy * dy
                })
            };
            let mut units = units.to_vec();
            units.sort_by(|&a, &b| squared(&state, a).total_cmp(&squared(&state, b)));
            queue::push_group(&mut state, &units, name, target);
        }
    }

    /// Where a building of `type_id` ordered at (`x`, `y`) stands: on the
    /// grid of its pathing texture (SPEC-0022), facing 270 degrees.
    pub fn building_site(&self, type_id: i32, x: f32, y: f32) -> (f32, f32) {
        let state = self.state.borrow();
        let facing = facing::from_degrees(270f32.to_bits());
        let (x, y) = obstacles::site(&state, type_id, x.to_bits(), y.to_bits(), facing);
        (f32::from_bits(x), f32::from_bits(y))
    }

    /// The types of which `player` has a living unit that is not under
    /// construction, for the requirements of the command card.
    pub fn finished_types(&self, player: i32) -> std::collections::BTreeSet<i32> {
        let state = self.state.borrow();
        state
            .units
            .iter()
            .filter_map(|&h| state.unit(Some(h)))
            .filter(|u| u.alive && u.owner == player && u.construction.is_none())
            .map(|u| u.type_id)
            .collect()
    }

    /// What building `h` trains, the head first, and the share of the
    /// head's training done (SPEC-0027); `None` for an empty queue.
    pub fn training(&self, h: u32) -> Option<(Vec<i32>, f32)> {
        let state = self.state.borrow();
        let queue = state.unit(Some(h))?.queue.as_ref()?;
        let head = *queue.types().first()?;
        let build_time = state.data.units.get(&head).map_or(0, |t| t.build_time);
        Some((
            queue.types().to_vec(),
            queue.progress(state.move_clock, build_time),
        ))
    }

    /// The share of building `h`'s construction done, by its life grown
    /// from a tenth to all (SPEC-0026); `None` for a finished one.
    pub fn construction_progress(&self, h: u32) -> Option<f32> {
        let state = self.state.borrow();
        let c = state.unit(Some(h))?.construction.as_ref()?;
        let grown = f32::from_bits(c.grown(state.move_clock));
        let (max, tenth) = (
            f32::from_bits(c.max),
            f32::from_bits(mul(c.max, 0x3DCC_CCCD)),
        );
        Some(if max > tenth {
            ((grown - tenth) / (max - tenth)).clamp(0.0, 1.0)
        } else {
            0.0
        })
    }

    /// The `prio` of unit type `type_id`, which orders the subgroups of a
    /// selection (SPEC-0028).
    pub fn type_prio(&self, type_id: i32) -> i32 {
        self.state
            .borrow()
            .data
            .units
            .get(&type_id)
            .map_or(0, |t| t.prio)
    }

    /// Where scripts last put the local player's camera, and how many times
    /// they did, so that a viewer sees each move once.
    pub fn camera_target(&self) -> Option<([f32; 2], u32)> {
        self.state.borrow().camera_target
    }

    /// The fog of war of `player` (SPEC-0032): the cells across and up and
    /// their states row by row from the bottom ([`fog::MASKED`] and the
    /// others); `None` before its units first revealed anything.
    pub fn fog(&self, player: i32) -> Option<((u32, u32), Vec<u8>)> {
        let state = self.state.borrow();
        let grid = state.fog.grid(player)?.to_vec();
        Some((state.fog.size(), grid))
    }

    /// Whether the units of `player` revealed anything yet.
    pub fn fog_started(&self, player: i32) -> bool {
        self.state.borrow().fog.grid(player).is_some()
    }

    /// The fog state of point (`x`, `y`) for `player`.
    pub fn fog_at(&self, player: i32, x: f32, y: f32) -> u8 {
        let state = self.state.borrow();
        state
            .heights
            .cell_of(x.to_bits(), y.to_bits())
            .map_or(fog::MASKED, |(i, j)| state.fog.state(player, i, j))
    }

    /// `FogEnable` and `FogMaskEnable` as the script left them.
    pub fn fog_enabled(&self) -> (bool, bool) {
        let state = self.state.borrow();
        (state.fog.enabled, state.fog.mask_enabled)
    }

    /// The camera bounds (`GetCameraBoundMinX` and the rest): the least x
    /// and y, then the greatest.
    pub fn camera_bounds(&self) -> [f32; 4] {
        self.state.borrow().camera_bounds.map(f32::from_bits)
    }

    /// The destructables that were damaged or died, for the viewer: the
    /// index of each in the order they were made (the map's placed ones
    /// first, in the order of `Map::destructables`), and the ticks of its
    /// last damage and its death.
    pub fn changed_destructables(&self) -> Vec<DestructableChange> {
        let state = self.state.borrow();
        state
            .destructables
            .iter()
            .enumerate()
            .filter_map(|(index, h)| match state.objects.get(h) {
                Some(Object::Destructable(d)) if d.hit_at.is_some() || d.died_at.is_some() => {
                    Some(DestructableChange {
                        index,
                        hit_at: d.hit_at,
                        died_at: d.died_at,
                    })
                }
                _ => None,
            })
            .collect()
    }

    /// The living tree nearest to (`x`, `y`) within `radius`: its handle
    /// and position.
    pub fn tree_near(&self, x: f32, y: f32, radius: f32) -> Option<(u32, f32, f32)> {
        let state = self.state.borrow();
        let mut best: Option<(u32, f32, f32, f32)> = None;
        for (&h, o) in &state.objects {
            let Object::Destructable(d) = o else {
                continue;
            };
            if !d.alive || !state.data.trees.contains(&d.type_id) {
                continue;
            }
            let (tx, ty) = (f32::from_bits(d.x), f32::from_bits(d.y));
            let e = (tx - x).powi(2) + (ty - y).powi(2);
            if e <= radius * radius && best.is_none_or(|b| e < b.3 || (e == b.3 && h < b.0)) {
                best = Some((h, tx, ty, e));
            }
        }
        best.map(|(h, x, y, _)| (h, x, y))
    }

    /// Whether `player` may place a building of `type_id` at (`x`, `y`)
    /// (SPEC-0026, "Where a building may be placed").
    pub fn place_allowed(&self, player: i32, type_id: i32, x: f32, y: f32) -> bool {
        movement::place_allowed(
            &self.state.borrow(),
            player,
            type_id,
            [x.to_bits(), y.to_bits()],
        )
    }

    /// Orders worker `unit` to build a building of `type_id` at (`x`,
    /// `y`) (SPEC-0026).
    pub fn issue_build_order(&mut self, unit: u32, type_id: i32, x: f32, y: f32) -> bool {
        let target = [x.to_bits(), y.to_bits()];
        movement::build_order(&mut self.state.borrow_mut(), unit, type_id, target)
    }

    /// A player's revive order on dead hero `hero` given to `altar`.
    pub fn revive_hero(&mut self, altar: u32, hero: u32) -> bool {
        revive::start(&mut self.vm, &self.state, altar, hero)
    }

    pub fn issue_target_order(&mut self, unit: u32, order: &str, target: u32) -> bool {
        let mut state = self.state.borrow_mut();
        let done = movement::target_order(&mut state, unit, order, target);
        // Following a unit takes a move's objects (c-RTW-3: a right click
        // on a footman at 19.797678).
        let follows = state
            .unit(Some(unit))
            .and_then(|u| u.movement)
            .is_some_and(|m| matches!(m.order, movement::Order::Follow { .. }));
        if follows && matches!(order, "smart" | "move") {
            table::move_target_ordered(&mut state, unit);
        }
        done
    }

    pub fn issue_immediate_order(&mut self, unit: u32, order: &str) -> bool {
        let done = if order == "cancel" {
            training::cancel(&mut self.vm, &self.state, unit)
        } else {
            movement::immediate_order(&mut self.state.borrow_mut(), unit, order)
        };
        self.park();
        done
    }

    /// Orders building `unit` to train a unit of `type_id` (SPEC-0027).
    pub fn issue_train_order(&mut self, unit: u32, type_id: i32) -> bool {
        let done = training::train(&mut self.vm, &self.state, unit, type_id);
        self.park();
        done
    }

    /// How player `player` sees unit `unit`: its own or an ally's, an
    /// enemy's or neither (neutral passive, for one).
    pub fn relation(&self, player: i32, unit: u32) -> Option<Relation> {
        let state = self.state.borrow();
        let owner = state.unit(Some(unit))?.owner;
        Some(if owner == player || state.setup.is_ally(player, owner) {
            Relation::Friend
        } else if movement::enemies(&state, player, owner) {
            Relation::Enemy
        } else {
            Relation::Neutral
        })
    }

    /// Whether units `a` and `b` belong to enemies.
    pub fn hostile(&self, a: u32, b: u32) -> bool {
        movement::hostile(&self.state.borrow(), a, b)
    }

    /// Texts shown to the local player so far.
    pub fn output(&self) -> Vec<String> {
        self.state.borrow().output.clone()
    }

    /// The parts `E` and `R` of the turn checksum (SPEC-0024): the sums of
    /// the script generator and of the game generators.
    pub fn generator_sums(&self) -> (u32, u32) {
        let state = self.state.borrow();
        (
            state.random.checksum(),
            crate::checksum::generators_sum(&state.game_random),
        )
    }

    /// The game sum `G` of the turn checksum (SPEC-0024): the players 0 to
    /// 11, each with its type records, its two fields of 1.0 and, without
    /// a selection, its empty selection sum.
    ///
    /// PROVISIONAL: the selections, the 7-entry list and the second list
    /// of the type records are taken empty.
    pub fn game_sum(&self) -> u32 {
        self.game_sum_with(&[ow3_formats::replay::fold(0, u32::MAX); 12])
    }

    /// Player `player`'s public record for `type_id`, when one exists
    /// (SPEC-0024, "Game sum G").
    pub fn type_record(&self, player: i32, type_id: i32) -> Option<[u32; 7]> {
        self.state
            .borrow()
            .type_records
            .get(&player)?
            .iter()
            .find_map(|(record_type, values)| (*record_type == type_id).then_some(*values))
    }

    /// `game_sum` with the players' selection sums `Y` (SPEC-0024).
    pub fn game_sum_with(&self, ys: &[u32; 12]) -> u32 {
        use ow3_formats::replay::fold;
        let state = self.state.borrow();
        let one = 1.0f32.to_bits();
        let mut g = 12;
        for player in 0..12 {
            let mut t = 0;
            let start = start_records();
            let list = state.type_records.get(&player).unwrap_or(&start);
            for (_, q) in list {
                let x = (q[2] ^ q[1]).rotate_left(3);
                let y = (q[4] ^ q[0]).rotate_left(3);
                let z = (q[5] ^ q[3]).rotate_left(3);
                let r = (((x ^ y).rotate_left(3) ^ z).rotate_left(3) ^ q[6]).rotate_left(3);
                t = fold(t, r);
            }
            let mut h = fold(fold(t, one), one);
            // Its list of dead heroes, in the order they joined it (c-SBP-1:
            // paladin 12 at the end of its death time, 7.69968).
            // PROVISIONAL: a revival is not read.
            let now = state.timers.time();
            let mut dead: Vec<(u32, [u32; 2])> = state
                .units
                .iter()
                .filter_map(|&o| state.unit(Some(o)))
                .filter(|u| u.owner == player)
                .filter_map(|u| Some((u.entries.dead_listed?, u.entries.id?)))
                .filter(|(q, _)| f32::from_bits(*q) <= f32::from_bits(now))
                .collect();
            dead.sort_by(|a, b| f32::from_bits(a.0).total_cmp(&f32::from_bits(b.0)));
            for (_, id) in dead {
                h = fold(h, (id[0] ^ id[1]).rotate_left(3));
            }
            let y = ys[player as usize];
            g = fold(g, fold(y, h));
        }
        g
    }

    /// The checksum part of each game generator (SPEC-0007), in order.
    pub fn generator_parts(&self) -> Vec<u32> {
        self.state
            .borrow()
            .game_random
            .iter()
            .map(|r| r.checksum())
            .collect()
    }

    /// The number of handles given out so far: grows with every object
    /// the game makes (units, timers, triggers and the like).
    /// How many times the internal objects the turn checksums count
    /// changed so far (SPEC-0024).
    pub fn objects_changed(&self) -> u32 {
        self.state.borrow().objects_changed
    }

    /// Sets the object table, for example as the game has it at 1.0 s,
    /// and keeps its takings and freeings when `log` is set.
    pub fn set_table(&self, mut table: table::ObjectTable, log: bool) {
        if log {
            table.log = Some(Vec::new());
            table.clocks = Some(Vec::new());
        }
        self.state.borrow_mut().table = table;
    }

    /// The world clock at the start of each tick since the table was set
    /// with its log.
    pub fn table_clocks(&self) -> Vec<(u64, u32)> {
        self.state.borrow().table.clocks.clone().unwrap_or_default()
    }

    /// Sets the time after which the queue starts over, 300 s in the game
    /// (SPEC-0002), for tests.
    pub fn set_queue_length(&mut self, seconds: f32) {
        self.state.borrow_mut().timers.set_length(seconds.to_bits());
    }

    /// The next entry and the next creation number of the object table.
    pub fn table_next(&self) -> (u32, u32) {
        let s = self.state.borrow();
        if let Some(b) = s.table.boundary {
            return b;
        }
        (s.table.next_entry(), s.table.next_creation())
    }

    /// The takings and freeings of the object table kept so far.
    pub fn table_log(&self) -> Vec<table::TableEvent> {
        self.state.borrow().table.log.clone().unwrap_or_default()
    }

    /// The first `n` entries of the object table's free list, the next
    /// taken first.
    pub fn table_free_head(&self, n: usize) -> Vec<u32> {
        self.state.borrow().table.free_head(n)
    }

    /// The names of the natives called since the table was set with its log.
    pub fn table_calls(&self) -> Vec<&'static str> {
        self.state.borrow().table.call_log.clone()
    }

    pub fn handles_made(&self) -> u32 {
        self.state.borrow().next_handle
    }

    /// Whether a unit walks in a group's cluster or by a group order
    /// (SPEC-0025).
    pub fn grouped(&self, unit: u32) -> bool {
        movement::grouped(&self.state.borrow(), unit)
    }

    /// The committed position (relative to the world's lower left corner)
    /// and the velocity of a unit following an order, as bits (SPEC-0018,
    /// "Movement arithmetic"), and its target.
    pub fn motion_of(&self, unit: u32) -> Option<([u32; 2], [u32; 2], [u32; 2])> {
        let state = self.state.borrow();
        let u = state.unit(Some(unit))?;
        let m = u.movement.as_ref()?;
        Some((m.origin, m.velocity, m.target_point()))
    }

    /// The lines the script has given `Preload`, in order.
    pub fn preload(&self) -> Vec<String> {
        self.state.borrow().preload.clone()
    }

    /// Calls of AI natives that are still stubbed, by player. Useful while
    /// bringing a supplied AI script's world-facing contract online.
    pub fn ai_stub_calls(&self) -> Vec<(i32, String, u64)> {
        self.ai
            .borrow()
            .contexts
            .iter()
            .flat_map(|context| {
                context
                    .vm
                    .stub_calls()
                    .map(move |(name, count)| (context.player, name.to_owned(), count))
            })
            .collect()
    }
}

/// Runs `f` with `context` as the event responses, restoring the previous
/// ones afterwards.
fn with_context<T>(state: &Rc<RefCell<State>>, context: Context, f: impl FnOnce() -> T) -> T {
    let previous = std::mem::replace(&mut state.borrow_mut().context, context);
    let result = f();
    state.borrow_mut().context = previous;
    result
}

/// Starts `function` in a new thread. When it sleeps it is parked if
/// `may_sleep`, otherwise it ends there. Errors end it silently.
fn run_new_thread(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    function: usize,
    context: Context,
    may_sleep: bool,
) {
    match with_context(state, context, || vm.start_thread(function, Vec::new())) {
        Ok((Outcome::Sleep(duration), thread)) if may_sleep => {
            state
                .borrow_mut()
                .parked
                .push((Task::Thread { thread, context }, duration));
        }
        Ok(_) => {}
        Err(error) => state.borrow_mut().errors.push(error),
    }
}

fn continue_task(vm: &mut Vm, state: &Rc<RefCell<State>>, task: Task) {
    match task {
        Task::Thread {
            mut thread,
            context,
        } => match with_context(state, context, || vm.resume(&mut thread)) {
            Ok(Outcome::Sleep(duration)) => state
                .borrow_mut()
                .parked
                .push((Task::Thread { thread, context }, duration)),
            Ok(Outcome::Finished(_)) => {}
            Err(error) => state.borrow_mut().errors.push(error),
        },
        Task::Trigger {
            actions,
            next,
            mut thread,
            context,
        } => {
            let outcome = with_context(state, context, || vm.resume(&mut thread));
            match outcome {
                Ok(Outcome::Sleep(duration)) => {
                    let task = Task::Trigger {
                        actions,
                        next,
                        thread,
                        context,
                    };
                    state.borrow_mut().parked.push((task, duration));
                }
                Ok(Outcome::Finished(_)) => run_actions(vm, state, actions, next, context),
                Err(error) => {
                    state.borrow_mut().errors.push(error);
                    run_actions(vm, state, actions, next, context);
                }
            }
        }
    }
}

/// Runs a trigger's actions from `next`, each in its own thread. An action
/// that sleeps parks the rest; an action that fails is followed by the next
/// one (SPEC-0005).
fn run_actions(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    actions: Vec<usize>,
    mut next: usize,
    context: Context,
) {
    while let Some(&action) = actions.get(next) {
        next += 1;
        match with_context(state, context, || vm.start_thread(action, Vec::new())) {
            Ok((Outcome::Sleep(duration), thread)) => {
                let task = Task::Trigger {
                    actions,
                    next,
                    thread,
                    context,
                };
                state.borrow_mut().parked.push((task, duration));
                return;
            }
            Ok(_) => {}
            Err(error) => state.borrow_mut().errors.push(error),
        }
    }
}

/// `TriggerEvaluate`: every condition must hold. A condition that sleeps
/// counts as false (SPEC-0005). PROVISIONAL: evaluation stops at the first
/// false condition, and each condition runs in its own thread.
fn evaluate_trigger(vm: &mut Vm, state: &Rc<RefCell<State>>, trigger: u32, base: Context) -> bool {
    let Some(conditions) = state
        .borrow_mut()
        .trigger(Some(trigger))
        .map(|t| t.conditions.clone())
    else {
        return false;
    };
    let context = Context {
        triggering_trigger: Some(trigger),
        ..base
    };
    // SPEC-0006: every condition is evaluated, also after a false one.
    let results: Vec<bool> = conditions
        .into_iter()
        .map(|condition| test_boolexpr(vm, state, Some(condition), context))
        .collect();
    results.into_iter().all(|ok| ok)
}

/// Runs a boolean function in its own thread: true only if it returns
/// true. One that sleeps ends there and counts as false, as one that ends
/// by an error (SPEC-0005).
fn run_test(vm: &mut Vm, state: &Rc<RefCell<State>>, function: usize, context: Context) -> bool {
    match with_context(state, context, || vm.start_thread(function, Vec::new())) {
        Ok((Outcome::Finished(Some(Value::Boolean(true))), _)) => true,
        Ok(_) => false,
        Err(error) => {
            state.borrow_mut().errors.push(error);
            false
        }
    }
}

/// Tests a boolexpr given to a native; a `null` filter accepts everything.
fn test_boolexpr(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    expr: Option<u32>,
    context: Context,
) -> bool {
    expr.is_none() || test_operand(vm, state, expr, context)
}

/// Tests a boolexpr operand. `And` and `Or` test the right operand only
/// when the left one does not decide; a `null` or destroyed operand of
/// `And` is false (SPEC-0006). PROVISIONAL: also of `Or` and `Not`.
fn test_operand(
    vm: &mut Vm,
    state: &Rc<RefCell<State>>,
    expr: Option<u32>,
    context: Context,
) -> bool {
    let object = expr.and_then(|h| state.borrow().objects.get(&h).cloned());
    let Some(Object::BoolExpr(expr)) = object else {
        return false;
    };
    match expr {
        BoolExpr::Function(function) => run_test(vm, state, function, context),
        BoolExpr::And(a, b) => {
            test_operand(vm, state, a, context) && test_operand(vm, state, b, context)
        }
        BoolExpr::Or(a, b) => {
            test_operand(vm, state, a, context) || test_operand(vm, state, b, context)
        }
        BoolExpr::Not(a) => !test_operand(vm, state, a, context),
    }
}

/// `TriggerExecute`: runs the actions; the caller continues once they end
/// or one sleeps (SPEC-0005).
fn execute_trigger(vm: &mut Vm, state: &Rc<RefCell<State>>, trigger: u32, base: Context) {
    let Some(actions) = state
        .borrow_mut()
        .trigger(Some(trigger))
        .map(|t| t.actions.clone())
    else {
        return;
    };
    let context = Context {
        triggering_trigger: Some(trigger),
        ..base
    };
    run_actions(vm, state, actions, 0, context);
}

/// A trigger's event happened: if it is enabled and its conditions hold,
/// its actions run.
/// A unit event starts being dispatched (SPEC-0024, "Event objects").
fn begin_event(state: &Rc<RefCell<State>>) {
    state.borrow_mut().event_objects.push(None);
}

/// The unit event dispatched last ends: its object is freed 0.0001 s
/// later.
fn end_event(state: &Rc<RefCell<State>>) {
    let mut s = state.borrow_mut();
    if let Some(Some(e)) = s.event_objects.pop() {
        s.table.defer(e, "event");
    }
}

fn fire_trigger(vm: &mut Vm, state: &Rc<RefCell<State>>, trigger: u32, base: Context) {
    // A unit event takes an object of the engine's table at its first
    // registration that fires, and every registration that fires one
    // more, all freed 0.0001 s later (SPEC-0024, "Event objects").
    // PROVISIONAL: other events take only the registration's.
    let object = if state.borrow().quiet_events {
        None
    } else {
        let mut s = state.borrow_mut();
        let tick = s.table.now;
        if let Some(None) = s.event_objects.last() {
            let e = s.table.take(tick, "event");
            *s.event_objects.last_mut().unwrap() = Some(e);
        }
        // Freed after what the trigger's actions free (c-SBQ-1: the death
        // event of 9.329535, its object after the pause its action gives).
        Some(s.table.take(tick, "event object"))
    };
    let enabled = state
        .borrow_mut()
        .trigger(Some(trigger))
        .is_some_and(|t| t.enabled);
    if enabled && evaluate_trigger(vm, state, trigger, base) {
        execute_trigger(vm, state, trigger, base);
    }
    if let Some(e) = object {
        state.borrow_mut().table.defer(e, "event object");
    }
}

fn handle(value: &Value) -> Option<u32> {
    match value {
        Value::Handle(h) => *h,
        _ => None,
    }
}

/// The handle of a `Convert*` value, whose id is the integer itself.
fn converted(value: i32) -> Value {
    Value::Handle(Some(value as u32))
}

fn integer(value: &Value) -> i32 {
    match value {
        Value::Integer(i) => *i,
        _ => 0,
    }
}

fn real(value: &Value) -> u32 {
    match value {
        Value::Real(r) => *r,
        _ => 0,
    }
}

pub(super) fn code(value: &Value) -> Option<usize> {
    match value {
        Value::Code(c) => *c,
        _ => None,
    }
}

fn string(value: &Value) -> Option<&str> {
    match value {
        Value::String(s) => s.as_deref(),
        _ => None,
    }
}

/// The units an AI count query sees.  A requested unit already present in a
/// training queue counts for `GetUnitCount`, while `GetUnitCountDone` only
/// sees live, completed units (hub #15, c-SEA-1 turn 3).
/// The gold and lumber the AI sees a unit of `type_id` cost. A hero costs
/// nothing while the player has no hero (c-SEA-1 at 61.599998: the
/// Priestess of the Moon, 0 and 0, started with 230 gold and 0 lumber).
/// PROVISIONAL: read on this one hero, the player's first.
fn ai_unit_cost(state: &State, player: i32, type_id: i32) -> (i32, i32) {
    let Some(t) = state.data.units.get(&type_id) else {
        return (0, 0);
    };
    let has_hero = || {
        state
            .units
            .iter()
            .filter_map(|&h| state.unit(Some(h)))
            .any(|u| {
                u.owner == player
                    && u.alive
                    && (crate::data::is_hero(u.type_id)
                        || u.queue
                            .as_ref()
                            .is_some_and(|q| q.types().iter().any(|&id| crate::data::is_hero(id))))
            })
    };
    if crate::data::is_hero(type_id) && !has_hero() {
        return (0, 0);
    }
    (t.gold_cost, t.lumber_cost)
}

/// Whether an AI player has hero `type_id` in training. A hero that waits
/// for food has no training yet: neither its type record nor `GetUnitCount`
/// counts it, and the AI asks for it again at its next wakes (c-SEA-1: the
/// Priestess of the Moon at 61.599998 and 63.599998, the Blademaster from
/// 63.266663 to its start at 69.266663).
fn ai_hero_training(state: &State, player: i32, type_id: i32) -> bool {
    state.engine_timers.values().any(|t| {
        matches!(t, training::EngineTimer::AiWorker { owner, type_id: id, .. }
            if *owner == player && *id == type_id)
    })
}

fn ai_unit_count(state: &State, player: i32, type_id: i32, done: bool) -> i32 {
    // The wisp an Ancient uses up counts no more from its start (SPEC-0026,
    // "Other races"; c-SEA-1 at 61.599998: wisp 10585 in the Ancient of
    // War is left out, 10264 in the Moon Well is counted).
    let used_up: Vec<u32> = state
        .units
        .iter()
        .filter_map(|&h| state.unit(Some(h)))
        .filter(|b| {
            state
                .data
                .units
                .get(&b.type_id)
                .is_some_and(|t| table::roots_type(state, t))
        })
        .filter_map(|b| b.construction.as_ref().and_then(|c| c.inside))
        .collect();
    let present = state
        .units
        .iter()
        .filter(|h| !used_up.contains(h))
        .filter_map(|&h| state.unit(Some(h)))
        // A building under construction counts once, through `q2` of the
        // type record below (SPEC-0026; c-SEA-1 at 31.266666: one Altar of
        // Storms and one Orc Burrow under construction count 1 each).
        .filter(|u| {
            u.owner == player && u.type_id == type_id && u.alive && u.construction.is_none()
        })
        // A hall upgrading to the type counts, not done (SPEC-0053), through
        // `q2` too.
        .filter(|u| u.upgrading.is_none())
        .count();
    let queued = if done {
        0
    } else {
        state
            .units
            .iter()
            .filter_map(|&h| state.unit(Some(h)))
            .filter(|u| u.owner == player && u.alive)
            .filter_map(|u| u.queue.as_ref())
            .map(|q| q.types().iter().filter(|&&id| id == type_id).count())
            .sum()
    };
    let pending = if done {
        0
    } else {
        state
            .type_records
            .get(&player)
            .and_then(|records| records.iter().find(|(id, _)| *id == type_id))
            .map_or(0, |(_, record)| record[2] as usize)
    };
    // So does one ordered whose builder is still on its way (c-SEA-4: the
    // Human AI's fourth farm, ordered at 143.766663, counted at 151.766647
    // before its start of 152.541824).
    let ordered = if done {
        0
    } else {
        state
            .units
            .iter()
            .filter_map(|&h| state.unit(Some(h)))
            .filter(|u| u.owner == player && u.alive)
            .filter(|u| {
                u.movement
                    .is_some_and(|m| m.order == movement::Order::Build { type_id })
            })
            .count()
    };
    (present + queued + pending + ordered) as i32
}

/// The two town markers a computer player's melee AI places as it starts
/// (SPEC-0021, "Town markers of the melee AI"): with H its town hall and M
/// its gold mine, one at (H + M) / 2 and one 300 from H away from M. Each
/// holds the cell of its point, placed as a unit of size class 0 off the
/// units standing there (`widgets::marker_place`).
/// PROVISIONAL: the mine is the town's nearest (open question 6).
fn town_markers(state: &mut State, player: i32) {
    use ow3_math::natives::sqrt;
    let Some(&hall) = ai_town_halls(state, player).first() else {
        return;
    };
    let Some(mine) = ai_town_mine(state, player, 0) else {
        return;
    };
    let (Some(h), Some(m)) = (state.unit(Some(hall)), state.unit(Some(mine))) else {
        return;
    };
    let (h, m) = ([h.x, h.y], [m.x, m.y]);
    let half = 0.5f32.to_bits();
    let mid = [mul(add(h[0], m[0]), half), mul(add(h[1], m[1]), half)];
    let d = [sub(h[0], m[0]), sub(h[1], m[1])];
    let length = sqrt(add(mul(d[0], d[0]), mul(d[1], d[1])));
    let far = 300.0f32.to_bits();
    let back = [
        add(h[0], div(mul(far, d[0]), length)),
        add(h[1], div(mul(far, d[1]), length)),
    ];
    let min = [state.world_bounds[0], state.world_bounds[1]];
    state.ai_captains.insert(player, mid);
    for p in [back, mid] {
        let p = widgets::marker_place(state, p);
        let at = movement::relative(p, min).map(|c| mul(c, (1.0f32 / 32.0).to_bits()));
        state.town_markers.push(crate::path::cell_of(at));
    }
    // The captain itself stands there too, put off the markers as a unit: a
    // unit sent to the captain object walks to that place, its re-orders
    // go to its home (c-SEA-4: the Human captain at (8944, -9840), its home
    // (8896, -9888); c-SEA-1: at its home).
    // PROVISIONAL: its placement is not read.
    let place = widgets::marker_place(state, mid);
    state.ai_captain_places.insert(player, place);
    // Each captain's own agent stands at its place from the start
    // (SPEC-0027; c-SEA-4: all six in the cells from the first tick).
    follow::agent_stand(state, player, player, place);
    // The attack captain's home is the other marker's point (c-SEA-4: the
    // Human (8330.23, -9491.96), the Undead and Night Elf ones alike).
    state
        .ai_captains
        .insert(player + table::ATTACK_CAPTAIN, back);
    let place = widgets::marker_place(state, back);
    state
        .ai_captain_places
        .insert(player + table::ATTACK_CAPTAIN, place);
    follow::agent_stand(state, player + table::ATTACK_CAPTAIN, player, place);
}

fn ai_town_halls(state: &State, player: i32) -> Vec<u32> {
    state
        .units
        .iter()
        .copied()
        .filter(|&h| {
            state.unit(Some(h)).is_some_and(|u| {
                u.owner == player
                    && u.alive
                    && u.construction.is_none()
                    && state
                        .data
                        .units
                        .get(&u.type_id)
                        .is_some_and(|t| t.classes.iter().any(|c| c == "townhall"))
            })
        })
        .collect()
}

/// The mine associated with town `town`: the nearest live mine to that
/// town hall.  The supplied melee AI numbers towns from zero (hub #15,
/// c-SEA-1 turn 3).
fn ai_town_mine(state: &State, player: i32, town: i32) -> Option<u32> {
    let hall = *ai_town_halls(state, player).get(usize::try_from(town).ok()?)?;
    let hall = state.unit(Some(hall))?;
    state
        .units
        .iter()
        .copied()
        .filter(|&h| {
            harvest::is_mine(state, h)
                || state
                    .unit(Some(h))
                    .is_some_and(|u| u.alive && u.resources > 0)
        })
        .filter_map(|h| {
            let mine = state.unit(Some(h))?;
            let dx = f32::from_bits(mine.x) - f32::from_bits(hall.x);
            let dy = f32::from_bits(mine.y) - f32::from_bits(hall.y);
            Some((mine.owner != player, dx * dx + dy * dy, h))
        })
        .min_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        })
        .map(|(_, _, h)| h)
}

/// The melee AI's list of wood trees for the worker's town (SPEC-0029,
/// "The melee AI's wood order"; c-SEA-4: all four towns): the trees within
/// 1200 of the town hall's centre, visited by buckets of 256 row by row
/// from the south, west to east, the newest first in a bucket; each with
/// its path value (`path::ai_tree_value`) takes the first place holding the
/// largest value if its own is lower; the 8 places are then sorted by
/// selection.
/// The trees of the list (`ai_tree_list_filled`).
fn ai_tree_list(state: &State, worker: u32) -> Vec<u32> {
    ai_tree_list_filled(state, worker, &[])
        .into_iter()
        .map(|(_, h)| h)
        .collect()
}

/// The list with its values, its empty places filled around each finished
/// building of the worker's player that takes lumber, the newest first. With no
/// place empty at a building it ends there, unsorted; the sort comes after the
/// last one (SPEC-0029, "More than one building"; c-SEA-4: the Orc list at
/// 200.097931 filled around the War Mill, tree 3966 in the last place).
/// PROVISIONAL: the order of the buildings is a guess.
fn ai_tree_list_filled(state: &State, worker: u32, held: &[(u32, Option<u32>)]) -> Vec<(u32, u32)> {
    let Some(owner) = state.unit(Some(worker)).map(|u| u.owner) else {
        return Vec::new();
    };
    let mut places: [(u32, Option<u32>); 8] = [(99_999, None); 8];
    for (i, &slot) in held.iter().take(8).enumerate() {
        places[i] = slot;
    }
    let buildings: Vec<u32> = state
        .units
        .iter()
        .rev()
        .copied()
        .filter(|&h| harvest::takes(state, h, owner, harvest::Resource::Lumber))
        .collect();
    let mut sorted = true;
    for building in buildings {
        if places.iter().all(|&(_, h)| h.is_some()) {
            sorted = false;
            break;
        }
        ai_tree_places_filled(state, building, &mut places);
    }
    if sorted {
        for i in 0..places.len() {
            let mut least = i;
            for j in i + 1..places.len() {
                if places[j].0 < places[least].0 {
                    least = j;
                }
            }
            places.swap(i, least);
        }
    }
    places
        .iter()
        .filter_map(|&(v, h)| h.map(|h| (v, h)))
        .collect()
}

/// The trees around `building` go into the list's `places`: those held keep
/// their places and values, the others are searched for the rest (c-SEA-4:
/// the Undead list at 81.098640, 20948 kept at 26, 20906 in at 30).
fn ai_tree_places_filled(state: &State, building: u32, places: &mut [(u32, Option<u32>); 8]) {
    const RADIUS: f32 = 1200.0;
    const BUCKET: f32 = 256.0;
    let held = *places;
    let (Some(hall), Some(grid)) = (state.unit(Some(building)), state.grid.as_ref()) else {
        return;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let (hx, hy) = (f32::from_bits(hall.x), f32::from_bits(hall.y));
    let (mx, my) = (f32::from_bits(min[0]), f32::from_bits(min[1]));
    let bucket = |x: f32, y: f32| {
        (
            ((y - my) / BUCKET).floor() as i32,
            ((x - mx) / BUCKET).floor() as i32,
        )
    };
    let (low, high) = (
        bucket(hx - RADIUS, hy - RADIUS),
        bucket(hx + RADIUS, hy + RADIUS),
    );
    let mut visits: Vec<((i32, i32), std::cmp::Reverse<u32>, u32)> = state
        .objects
        .iter()
        .filter_map(|(&h, object)| match object {
            Object::Destructable(tree)
                if tree.alive && state.data.trees.contains(&tree.type_id) =>
            {
                let (x, y) = (f32::from_bits(tree.x), f32::from_bits(tree.y));
                let b = bucket(x, y);
                let inside = (low.0..=high.0).contains(&b.0) && (low.1..=high.1).contains(&b.1);
                let (dx, dy) = (x - hx, y - hy);
                (inside && dx * dx + dy * dy <= RADIUS * RADIUS).then_some((
                    b,
                    std::cmp::Reverse(h),
                    h,
                ))
            }
            _ => None,
        })
        .collect();
    visits.sort();
    let cells = |p: [u32; 2]| follow::to_cells(movement::relative(p, min));
    let hall_cells = cells([hall.x, hall.y]);
    let no_cells: &[(i32, i32)] = &[];
    let (hall_red, hall_green) = hall
        .footprint
        .as_deref()
        .map_or((no_cells, no_cells), |f| (f.red(), f.green()));
    let mut grid = grid.clone();
    grid.stamp(hall_red, hall_green, false);
    for (_, _, h) in visits {
        if held.iter().any(|&(_, t)| t == Some(h)) {
            continue;
        }
        let Some(Object::Destructable(tree)) = state.objects.get(&h) else {
            continue;
        };
        let value = crate::path::ai_tree_value(
            &mut grid,
            cells([tree.x, tree.y]),
            hall_cells,
            (tree.footprint.red(), tree.footprint.green()),
        );
        let Some(value) = value else {
            continue;
        };
        // The first place holding the largest value.
        let mut worst = 0;
        for i in 1..places.len() {
            if places[i].0 > places[worst].0 {
                worst = i;
            }
        }
        if value < places[worst].0 {
            places[worst] = (value, Some(h));
        }
    }
}

/// Whether the worker has a tree of its town list it can harvest.
fn ai_wisp_has_tree(state: &State, worker: u32) -> bool {
    ai_nearest_tree(state, worker).is_some_and(|t| harvest::can_harvest(state, worker, t))
}

/// The first tree of the worker's town list.
fn ai_nearest_tree(state: &State, worker: u32) -> Option<u32> {
    let owner = state.unit(Some(worker))?.owner;
    match state.ai_tree_lists.get(&owner) {
        // The first that still stands (c-SEA-4: the Human town at 52.1,
        // its first tree felled).
        Some((list, _)) => list
            .iter()
            .copied()
            .find(|t| matches!(state.objects.get(t), Some(Object::Destructable(d)) if d.alive)),
        None => ai_tree_list(state, worker).first().copied(),
    }
}

/// The tree the AI hands out to a worker it sends to wood: the next place
/// of its town list, made at its first wood assignment and then kept. A
/// place whose tree is gone is skipped (SPEC-0029, "The melee AI's wood
/// order"; c-SEA-4: ghoul 42830 gets the first tree at 2.1, the second at
/// 4.1).
fn ai_wood_tree(state: &mut State, worker: u32) -> Option<u32> {
    ai_wood_tree_picked(state, worker, true)
}

/// The next place of the town list for `worker`. Unless `checked`, the list is
/// not looked over first and a place may give a tree felled since (SPEC-0029, "A
/// tree felled while a worker walks to it"; c-SEA-4: peasant 43689 at
/// 218.359955, tree 9692 again).
fn ai_wood_tree_picked(state: &mut State, worker: u32, checked: bool) -> Option<u32> {
    let owner = state.unit(Some(worker))?.owner;
    if !state.ai_tree_lists.contains_key(&owner) {
        let made = ai_tree_list_filled(state, worker, &[]);
        state
            .ai_tree_values
            .insert(owner, made.iter().map(|&(v, _)| v).collect());
        let list = made.into_iter().map(|(_, h)| h).collect();
        state.ai_tree_lists.insert(owner, (list, usize::MAX));
    }
    if checked {
        ai_tree_list_check(state, worker);
    }
    let (list, cursor) = state.ai_tree_lists.get(&owner)?.clone();
    // One taking its lumber back is sent on to the hall: the cursor stays
    // (c-SEA-4: peasant 41372 at 129.095581, the next pick at 132.099335
    // the tree after peasant 42087's of 129.095581).
    // PROVISIONAL: which tree its order holds is not read.
    if harvest::returning_lumber(state, worker) {
        let place = cursor.wrapping_add(1) % list.len().max(1);
        return list.get(place).copied();
    }
    let mut place = cursor;
    for _ in 0..list.len() {
        place = place.wrapping_add(1) % list.len();
        let tree = list[place];
        if !checked || matches!(state.objects.get(&tree), Some(Object::Destructable(t)) if t.alive)
        {
            state.ai_tree_lists.insert(owner, (list, place));
            state.ai_tree_holders.insert(worker, tree);
            return Some(tree);
        }
    }
    None
}

/// The check of player's wood list at a wood assignment: dead trees' places
/// are emptied and, if one is, the list is filled again and sorted, its
/// cursor kept (SPEC-0029, "The melee AI's wood order"; c-SEA-4: the Orc
/// list at 164.097794, tree 3959 dead since 163.044983).
fn ai_tree_list_check(state: &mut State, worker: u32) {
    let Some(owner) = state.unit(Some(worker)).map(|u| u.owner) else {
        return;
    };
    // A list with a tree gone is filled again at a pick, its cursor kept:
    // the gone trees' places empty, the others with their values, then the
    // search fills the empty ones and the list is sorted again (c-SEA-4: the
    // Undead list at 81.098640 without 20899, with 20906 in at 30, the
    // others keeping the values of 2.1).
    let gone = state.ai_tree_lists.get(&owner).is_some_and(|(list, _)| {
        list.iter()
            .any(|t| !matches!(state.objects.get(t), Some(Object::Destructable(d)) if d.alive))
    });
    if gone {
        let held: Vec<(u32, Option<u32>)> = {
            let (list, _) = &state.ai_tree_lists[&owner];
            let values = state
                .ai_tree_values
                .get(&owner)
                .cloned()
                .unwrap_or_default();
            list.iter()
                .enumerate()
                .map(|(i, &t)| {
                    let alive =
                        matches!(state.objects.get(&t), Some(Object::Destructable(d)) if d.alive);
                    match (alive, values.get(i)) {
                        (true, Some(&v)) => (v, Some(t)),
                        _ => (99_999, None),
                    }
                })
                .collect()
        };
        let made = ai_tree_list_filled(state, worker, &held);
        state
            .ai_tree_values
            .insert(owner, made.iter().map(|&(v, _)| v).collect());
        if let Some(entry) = state.ai_tree_lists.get_mut(&owner) {
            entry.0 = made.into_iter().map(|(_, h)| h).collect();
        }
    }
}

/// Worker `h` of an AI, in no captain's group, lost its last order: one its latest
/// pass had on wood is sent to the next tree of the list at once (SPEC-0029, "A
/// marked worker that becomes idle"; c-SEA-4: ghouls 41748 at 256.966705 and 38997
/// at 257.115936, 43329 with no mark at 256.608551).
/// PROVISIONAL: called at the end of the return order of `AddAssault` and of a move away
/// (`table::flee_arrived`) alone; the gold mark is not built.
fn ai_worker_idle(state: &mut State, h: u32) {
    if let Some(tree) = ai_idle_tree(state, h) {
        ai_idle_sent(state, h, tree);
    }
}

/// Whether the latest pass of its AI had worker `h`, in no captain's group, on wood.
fn ai_on_wood(state: &State, h: u32) -> bool {
    let marked = state.unit(Some(h)).is_some_and(|u| {
        state
            .ai_job_marks
            .get(&u.owner)
            .is_some_and(|m| m.borrow().get(&h) == Some(&harvest::Resource::Lumber))
    });
    marked && !state.table.captain_members.values().any(|m| m.contains(&h))
}

/// The tree that such a worker gets, taken from the list.
fn ai_idle_tree(state: &mut State, h: u32) -> Option<u32> {
    if !ai_on_wood(state, h) {
        return None;
    }
    // Its list is not looked over (c-SEA-4: tree 20920 of place 0, felled at
    // 252.498962, places 5 .. 7 as before at 256.966705 .. 257.115936).
    ai_wood_tree_picked(state, h, false).filter(|&tree| harvest::can_harvest(state, h, tree))
}

/// It is sent there.
fn ai_idle_sent(state: &mut State, h: u32, tree: u32) {
    // The records of its order are those of a released builder's (c-SEA-4:
    // 105717 kept, 105729 .. 105725 freed), its job the AI's own.
    state.table.ai_builder_released = true;
    harvest::order_harvest(state, h, tree);
    state.table.ai_builder_released = false;
    harvest::given_by_ai(state, h);
}

/// `AddAssault(qty, id)` of `player`'s AI (SPEC-0027, "Which units
/// `AddAssault` takes"): its units of type `id` in the attack group count
/// first, whatever they do; then the others, the newest first, leave the
/// defense group, join it and are ordered to the attack captain at once
/// (c-SEA-4: the Human Blood Mage, then footmen 42667 and 41519 at
/// 133.765869), one below half of its life passed over and one with a load
/// sent home, not counted; last each one below half of its life outside
/// counts without an order (c-SEA-4: ghoul 33702 with 125 of 330 at
/// 254.429947). One on the attack order is passed over (c-SEA-4: headhunter
/// 40122 of the defense group at 295.264343). True when `qty` are counted.
/// PROVISIONAL: the melee AI's `SetIgnoreInjured(true)` is taken as given; a
/// member with a load, the order 851982 and the class passed over and the types with
/// two forms are not built.
fn add_assault(state: &mut State, player: i32, qty: usize, id: i32) -> bool {
    let key = player + table::ATTACK_CAPTAIN;
    let of_type = |state: &State, h: u32| state.unit(Some(h)).is_some_and(|u| u.type_id == id);
    let injured = |state: &State, h: u32| {
        state.unit(Some(h)).is_some_and(|u| {
            f32::from_bits(u.life.value()) < f32::from_bits(mul(u.life.max, 0.5f32.to_bits()))
        })
    };
    let mut members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    // A member below half of its life goes to the defense captain first, no
    // hero (c-SEA-4: footmen 43219 and 42667 at 262.761841).
    let leaving: Vec<u32> = members
        .iter()
        .copied()
        .filter(|&h| of_type(state, h) && injured(state, h) && !crate::data::is_hero(id))
        .collect();
    members.retain(|h| !leaving.contains(h));
    for h in leaving {
        captain_changed(state, h, key, player);
    }
    let have = members.iter().filter(|&&h| of_type(state, h)).count();
    let mut need = qty.saturating_sub(have);
    let outside: Vec<u32> = state
        .units
        .iter()
        .rev()
        .copied()
        .filter(|&h| !members.contains(&h) && of_type(state, h))
        .filter(|&h| {
            state
                .unit(Some(h))
                .is_some_and(|u| u.owner == player && u.alive && !u.hidden)
        })
        .collect();
    // One carrying a load is sent home with it and joins later (c-SEA-4: the
    // Undead AddAssault(6, ugho) of 159.432495, two joining, four sent home
    // with their lumber).
    for &h in &outside {
        if need == 0 {
            return true;
        }
        if injured(state, h) || movement::on_attack(state, h) {
            continue;
        }
        if harvest::carried(state, h).is_some_and(|(_, n)| n > 0) {
            let walking = state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .is_some_and(|m| m.velocity != [0, 0]);
            harvest::order_back(state, h);
            // Placed again off a standing unit (c-SEA-4: ghoul 42830 from
            // (9167.31, 4504.58) to (9168, 4464) at 159.432495, ghoul 33702
            // standing 27.1 away).
            // PROVISIONAL: only a walking one; one at its tree is not moved.
            if walking {
                harvest::replace(state, h);
                // Its first tick of motion is not lost (c-SEA-4: that ghoul a full
                // step on at 159.472412).
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
                    && let Some(m) = u.movement.as_mut()
                {
                    m.first_step_kept();
                }
            }
            // It delivers and then stands idle (c-SEA-4: ghoul 42830 at
            // 160.580109).
            state.deliver_then_stand.insert(h);
            table::ai_assault_return(state, h);
            // Its walk is the order's (`table::ai_assault_return`).
            state.ai_path_priority.insert(h);
        } else {
            captain_changed(state, h, player, key);
            need -= 1;
        }
    }
    need <= outside
        .iter()
        .filter(|&&h| injured(state, h) && !movement::on_attack(state, h))
        .count()
}

/// `RemoveInjuries` of `player`'s AI (SPEC-0027, "Which unit `RemoveInjuries`
/// takes"): of the members of its attack group at half of their life or less, no
/// hero and none with timed life, the one with the lowest part of its life goes to
/// the defense group. It keeps its order and its walk (c-SEA-4: footman 38520
/// with 77.48 of 420 at 259.762299, two others below half staying).
/// PROVISIONAL: a captain that knows a fountain of health is not built.
fn remove_injuries(state: &mut State, player: i32) {
    let key = player + table::ATTACK_CAPTAIN;
    let members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let mut lowest: Option<(u32, f32)> = None;
    for h in members {
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        if !u.alive || crate::data::is_hero(u.type_id) || cast::is_summon_type(state, u.type_id) {
            continue;
        }
        let part = f32::from_bits(u.life.value()) / f32::from_bits(u.life.max);
        if part <= 0.5 && lowest.is_none_or(|(_, least)| part < least) {
            lowest = Some((h, part));
        }
    }
    let Some((h, _)) = lowest else {
        return;
    };
    for groups in [
        &mut state.table.captain_members,
        &mut state.table.attack_members,
    ] {
        if let Some(group) = groups.get_mut(&key) {
            group.retain(|&m| m != h);
        }
    }
    state.table.captain_in_range.remove(&h);
    state.table.captain_counted.remove(&h);
    state
        .table
        .captain_members
        .entry(player)
        .or_default()
        .insert(0, h);
    table::member_record_renewed(state, h);
}

/// Unit `h` leaves the captain's group `from` for `key`, ordered to that
/// captain at once.
fn captain_changed(state: &mut State, h: u32, from: i32, key: i32) {
    for groups in [
        &mut state.table.captain_members,
        &mut state.table.attack_members,
    ] {
        if let Some(group) = groups.get_mut(&from) {
            group.retain(|&m| m != h);
        }
    }
    state.table.ai_captain_moves.retain(|&(_, m)| m != h);
    state.table.captain_in_range.remove(&h);
    state.table.captain_counted.remove(&h);
    state
        .table
        .captain_members
        .entry(key)
        .or_default()
        .insert(0, h);
    state.table.ai_captain_moves.push((u32::MAX, h));
    // Where the captain is now (c-SEA-4: the Human defense captain on its way
    // at 262.761841).
    let Some(place) =
        base::agent_place(state, key).or_else(|| state.ai_captain_places.get(&key).copied())
    else {
        return;
    };
    let type_id = state.unit(Some(h)).map_or(0, |u| u.type_id);
    movement::point_order(state, h, "move", place);
    let reach = training::captain_reach(state, type_id);
    state.captain_walkers.insert(h, reach);
    table::ai_assault_ordered(state, h);
}

/// Natives whose meaning belongs to a player-bound AI VM. The ordinary
/// native set is registered first, so shared operations (`Player`, random
/// numbers and world queries) use the same state as the map VM; these
/// implementations then replace the AI-specific stubs.
fn register_ai_natives(
    natives: &mut Natives,
    state: &Rc<RefCell<State>>,
    player: i32,
    difficulty: i32,
    parked: Rc<RefCell<Vec<(Thread, u32)>>>,
) {
    let mut add = |declaration: &str, f: NativeFn| {
        let counted = state.clone();
        let name: &'static str = Box::leak(
            players::native_name(declaration)
                .to_owned()
                .into_boxed_str(),
        );
        natives.register(
            declaration,
            Rc::new(move |vm, args| {
                let mut s = counted.borrow_mut();
                s.table.call += 1;
                s.table.call_name = name;
                if s.table.log.is_some() {
                    s.table.call_log.push(name);
                }
                table::first_call(&mut s, name);
                drop(s);
                f(vm, args)
            }),
        );
    };

    // The hero skill choice of the AI script (SPEC-0035): its function,
    // called when a hero of the player is made, reads the hero asked about.
    let levels = state.clone();
    add(
        "native SetHeroLevels takes code func returns nothing",
        Rc::new(move |_, args| {
            if let Some(function) = code(&args[0]) {
                levels.borrow_mut().ai_hero_levels.insert(player, function);
            }
            Ok(None)
        }),
    );
    let asked = state.clone();
    add(
        "native GetHeroId takes nothing returns integer",
        Rc::new(move |_, _| Ok(Some(Value::Integer(asked.borrow().ai_hero_asked.0)))),
    );
    let asked = state.clone();
    add(
        "native GetHeroLevelAI takes nothing returns integer",
        Rc::new(move |_, _| Ok(Some(Value::Integer(asked.borrow().ai_hero_asked.1)))),
    );
    // The options "units flee" and "heroes flee" (SPEC-0027, "Computer units
    // moving away when hit"), and "groups flee" ("The weak group").
    for (name, option) in [
        ("native SetUnitsFlee takes boolean state returns nothing", 0),
        (
            "native SetHeroesFlee takes boolean state returns nothing",
            1,
        ),
        (
            "native SetGroupsFlee takes boolean state returns nothing",
            2,
        ),
    ] {
        let flees = state.clone();
        add(
            name,
            Rc::new(move |_, args| {
                let on = matches!(args.first(), Some(Value::Boolean(true)));
                let mut s = flees.borrow_mut();
                let set = match option {
                    0 => &mut s.units_flee,
                    1 => &mut s.heroes_flee,
                    _ => &mut s.groups_flee,
                };
                if on {
                    set.insert(player);
                } else {
                    set.remove(&player);
                }
                Ok(None)
            }),
        );
    }
    // The option "heroes buy items" (SPEC-0027, "Computer heroes buy at a shop").
    let buys = state.clone();
    add(
        "native SetHeroesBuyItems takes boolean state returns nothing",
        Rc::new(move |_, args| {
            let on = matches!(args.first(), Some(Value::Boolean(true)));
            let mut s = buys.borrow_mut();
            if on {
                s.shops.buy_items.insert(player);
            } else {
                s.shops.buy_items.remove(&player);
            }
            Ok(None)
        }),
    );
    // The option "heroes take items" (SPEC-0027, "Heroes take items").
    let takes = state.clone();
    add(
        "native SetHeroesTakeItems takes boolean state returns nothing",
        Rc::new(move |_, args| {
            let on = matches!(args.first(), Some(Value::Boolean(true)));
            let mut s = takes.borrow_mut();
            if on {
                s.heroes_take_items.insert(player);
            } else {
                s.heroes_take_items.remove(&player);
            }
            Ok(None)
        }),
    );
    add(
        "native GetAiPlayer takes nothing returns integer",
        Rc::new(move |_, _| Ok(Some(Value::Integer(player)))),
    );
    add(
        "native MeleeDifficulty takes nothing returns integer",
        Rc::new(move |_, _| Ok(Some(Value::Integer(difficulty)))),
    );
    // The attack group's target (SPEC-0030, "The melee AI's creep targets").
    let alliance = state.clone();
    add(
        "native SetAllianceTarget takes unit id returns nothing",
        Rc::new(move |_, args| {
            let target = handle(&args[0]);
            alliance
                .borrow_mut()
                .ai_alliance_targets
                .insert(player, target);
            Ok(None)
        }),
    );
    let alliance = state.clone();
    add(
        "native GetAllianceTarget takes nothing returns unit",
        Rc::new(move |_, _| {
            let target = alliance
                .borrow()
                .ai_alliance_targets
                .get(&player)
                .copied()
                .flatten();
            Ok(Some(Value::Handle(target)))
        }),
    );
    // Whether a unit is hidden by an invisibility: at night by its Shadowmeld,
    // or in a Wind Walk (c-SEA-4: the Orc script gathers its group again every
    // 3.0 s from 211.264709 on, its target nmrm 36371 hidden for the night).
    let hidden = state.clone();
    add(
        "native UnitInvis takes unit id returns boolean",
        Rc::new(move |_, args| {
            let s = hidden.borrow();
            let invisible = handle(&args[0]).is_some_and(|h| {
                widgets::hides_at_night(&s, h)
                    || s.unit(Some(h))
                        .is_some_and(|u| u.alive && u.wind_walk.is_some())
            });
            Ok(Some(Value::Boolean(invisible)))
        }),
    );
    let attack = state.clone();
    add(
        "native AttackMoveKill takes unit target returns nothing",
        Rc::new(move |_, args| {
            let target = handle(&args[0]);
            let mut s = attack.borrow_mut();
            ai_attack_move_kill(&mut s, player, target);
            Ok(None)
        }),
    );
    let expansions = state.clone();
    add(
        "native GetNextExpansion takes nothing returns integer",
        Rc::new(move |_, _| {
            let place = expansion::next_expansion(&mut expansions.borrow_mut(), player);
            Ok(Some(Value::Integer(place)))
        }),
    );
    let foes = state.clone();
    add(
        "native GetExpansionFoe takes nothing returns unit",
        Rc::new(move |_, _| {
            let foe = expansion::expansion_foe(&mut foes.borrow_mut(), player);
            Ok(Some(Value::Handle(foe)))
        }),
    );
    // The creep group the AI's attack goes for (SPEC-0030, "The melee AI's
    // creep targets").
    let camps = state.clone();
    add(
        "native GetCreepCamp takes integer min, integer max, boolean flyers returns unit",
        Rc::new(move |_, args| {
            let (min, max, air) = (
                integer(&args[0]),
                integer(&args[1]),
                matches!(args[2], Value::Boolean(true)),
            );
            let mut s = camps.borrow_mut();
            let camp = ai_creep_camp(&mut s, player, min, max, air);
            Ok(Some(Value::Handle(camp)))
        }),
    );
    // Researches (`common.ai`'s StartUpgrade; c-SEA-4: the Undead
    // Cannibalize, Ruac, at the Crypt at 155.430817).
    // A level counts one in progress too (c-SEA-4: GetUpgradeLevel(Ruac) 1
    // from 157.43, the research ending at 185.430817).
    let upgrades = state.clone();
    add(
        "native GetUpgradeLevel takes integer id returns integer",
        Rc::new(move |_, args| {
            let id = integer(&args[0]);
            let s = upgrades.borrow();
            let done = s.upgrade_levels.get(&(player, id)).copied().unwrap_or(0);
            let running = s
                .engine_timers
                .values()
                .filter(|t| {
                    matches!(t, training::EngineTimer::AiResearch { owner, id: r, .. }
                        if *owner == player && *r == id)
                })
                .count() as i32;
            Ok(Some(Value::Integer(done + running)))
        }),
    );
    let upgrades = state.clone();
    add(
        "native GetUpgradeGoldCost takes integer id returns integer",
        Rc::new(move |_, args| {
            let s = upgrades.borrow();
            let (gold, _, _) = upgrade_cost(&s, player, integer(&args[0]));
            Ok(Some(Value::Integer(gold)))
        }),
    );
    let upgrades = state.clone();
    add(
        "native GetUpgradeWoodCost takes integer id returns integer",
        Rc::new(move |_, args| {
            let s = upgrades.borrow();
            let (_, lumber, _) = upgrade_cost(&s, player, integer(&args[0]));
            Ok(Some(Value::Integer(lumber)))
        }),
    );
    let upgrades = state.clone();
    add(
        "native SetUpgrade takes integer id returns boolean",
        Rc::new(move |_, args| {
            let id = integer(&args[0]);
            let mut s = upgrades.borrow_mut();
            // It gives 0 also when the research starts (c-SEA-4: Ruac at
            // 155.430817).
            start_ai_research(&mut s, player, id);
            Ok(Some(Value::Boolean(false)))
        }),
    );
    // The assault group of the attack captain (c-SEA-4: the Human AI's of
    // 133.765869). Its members stay through InitAssault; CaptainIsFull is
    // false once an AddAssault since then left a unit of its type outside.
    let assault = state.clone();
    add(
        "native InitAssault takes nothing returns nothing",
        Rc::new(move |_, _| {
            assault.borrow_mut().ai_assault_full.insert(player, true);
            Ok(None)
        }),
    );
    let assault = state.clone();
    add(
        "native AddAssault takes integer qty, integer id returns boolean",
        Rc::new(move |_, args| {
            let (qty, id) = (integer(&args[0]).max(0) as usize, integer(&args[1]));
            let mut s = assault.borrow_mut();
            let met = add_assault(&mut s, player, qty, id);
            if !met {
                s.ai_assault_full.insert(player, false);
            }
            Ok(Some(Value::Boolean(met)))
        }),
    );
    let assault = state.clone();
    add(
        "native CaptainIsFull takes nothing returns boolean",
        Rc::new(move |_, _| {
            let full = assault
                .borrow()
                .ai_assault_full
                .get(&player)
                .copied()
                .unwrap_or(true);
            Ok(Some(Value::Boolean(full)))
        }),
    );
    // PROVISIONAL: read as 99 for three units with some damage, 100 later;
    // the group's life against its maximum, in percent, is a guess.
    let assault = state.clone();
    add(
        "native CaptainReadiness takes nothing returns integer",
        Rc::new(move |_, _| {
            let s = assault.borrow();
            let members = s
                .table
                .captain_members
                .get(&(player + table::ATTACK_CAPTAIN))
                .cloned()
                .unwrap_or_default();
            let (mut life, mut max) = (0.0f64, 0.0f64);
            for h in members {
                if let Some(u) = s.unit(Some(h)).filter(|u| u.alive) {
                    life += f64::from(f32::from_bits(u.life.value()));
                    max += f64::from(f32::from_bits(u.life.max));
                }
            }
            let readiness = if max > 0.0 {
                (100.0 * life / max) as i32
            } else {
                100
            };
            Ok(Some(Value::Integer(readiness)))
        }),
    );
    // The mean life percent of the attack group's non-hero members,
    // truncated (c-SEA-4: 87 at 184.764816 with three hurt footmen and a
    // hurt Blood Mage). 100 for a group without such members is a guess.
    let assault = state.clone();
    add(
        "native CaptainReadinessHP takes nothing returns integer",
        Rc::new(move |_, _| {
            let s = assault.borrow();
            let members = s
                .table
                .captain_members
                .get(&(player + table::ATTACK_CAPTAIN))
                .cloned()
                .unwrap_or_default();
            let (mut sum, mut count) = (0.0f64, 0u32);
            for h in members {
                if let Some(u) = s
                    .unit(Some(h))
                    .filter(|u| u.alive && !crate::data::is_hero(u.type_id))
                {
                    let max = f64::from(f32::from_bits(u.life.max));
                    if max > 0.0 {
                        sum += 100.0 * f64::from(f32::from_bits(u.life.value())) / max;
                        count += 1;
                    }
                }
            }
            let readiness = if count > 0 {
                (sum / f64::from(count)) as i32
            } else {
                100
            };
            Ok(Some(Value::Integer(readiness)))
        }),
    );
    // (SPEC-0027; c-SEA-4: true at 189.430115, after the Undead group's home
    // order of 188.502045.)
    let assault = state.clone();
    add(
        "native CaptainRetreating takes nothing returns boolean",
        Rc::new(move |_, _| {
            let key = player + table::ATTACK_CAPTAIN;
            let retreating = assault.borrow().captains_retreating.contains(&key);
            Ok(Some(Value::Boolean(retreating)))
        }),
    );
    // Its attack group's injured members go to the defense group (SPEC-0027;
    // c-SEA-4: footman 38520 with 74 of its life at 259.762299).
    let hurt = state.clone();
    add(
        "native RemoveInjuries takes nothing returns nothing",
        Rc::new(move |_, _| {
            remove_injuries(&mut hurt.borrow_mut(), player);
            Ok(None)
        }),
    );
    // True with a living target or next target of its captain (SPEC-0027, "In
    // combat"; c-SEA-4: the Undead at 237.430298 .. 240.429062).
    // PROVISIONAL: the defense captain keeps no targets here, always false.
    let assault = state.clone();
    add(
        "native CaptainInCombat takes boolean attackCaptain returns boolean",
        Rc::new(move |_, args| {
            let attack = matches!(args[0], Value::Boolean(true));
            let state = assault.borrow();
            let key = player + table::ATTACK_CAPTAIN;
            let fights = attack
                && [&state.table.attack_targets, &state.table.attack_next]
                    .iter()
                    .filter_map(|held| held.get(&key))
                    .any(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
            Ok(Some(Value::Boolean(fights)))
        }),
    );
    // True while the AI keeps an enemy at its base (c-SEA-4: the Orc AI at
    // 244.266083 .. 248.262772 with ghouls 42830 and 33702, false again at
    // 250.263611).
    // PROVISIONAL: read from the answers alone, no other condition known.
    let threatened = state.clone();
    add(
        "native TownThreatened takes nothing returns boolean",
        Rc::new(move |_, _| {
            let kept = base::keeps_enemy(&threatened.borrow(), player);
            Ok(Some(Value::Boolean(kept)))
        }),
    );
    #[derive(Clone, Copy)]
    struct ProductionPlan {
        qty: i32,
        at: u64,
        temporary: bool,
        repeated: bool,
    }

    // Requested count, acceptance tick and update phase of each production
    // plan in this player's isolated AI context.
    let planned = Rc::new(RefCell::new(BTreeMap::<i32, ProductionPlan>::new()));
    // Worker types whose accepted plan has already reached its later
    // production update in this AI context. A newly accepted plan replaces
    // the request state, but does not make that one-time update repeat.
    let updated_worker_plans = Rc::new(RefCell::new(BTreeSet::<i32>::new()));
    let builder_available = Rc::new(RefCell::new(false));
    let counted = state.clone();
    add(
        "native GetUnitCount takes integer unitid returns integer",
        Rc::new(move |_, args| {
            let type_id = integer(&args[0]);
            Ok(Some(Value::Integer(ai_unit_count(
                &counted.borrow(),
                player,
                type_id,
                false,
            ))))
        }),
    );
    let counted = state.clone();
    add(
        "native GetUnitCountDone takes integer unitid returns integer",
        Rc::new(move |_, args| {
            Ok(Some(Value::Integer(ai_unit_count(
                &counted.borrow(),
                player,
                integer(&args[0]),
                true,
            ))))
        }),
    );
    let costs = state.clone();
    add(
        "native GetUnitGoldCost takes integer unitid returns integer",
        Rc::new(move |_, args| {
            let cost = ai_unit_cost(&costs.borrow(), player, integer(&args[0])).0;
            Ok(Some(Value::Integer(cost)))
        }),
    );
    let costs = state.clone();
    add(
        "native GetUnitWoodCost takes integer unitid returns integer",
        Rc::new(move |_, args| {
            let cost = ai_unit_cost(&costs.borrow(), player, integer(&args[0])).1;
            Ok(Some(Value::Integer(cost)))
        }),
    );
    let food = state.clone();
    add(
        "native GetFoodMade takes integer unitid returns integer",
        Rc::new(move |_, args| {
            let made = food
                .borrow()
                .data
                .units
                .get(&integer(&args[0]))
                .map_or(0, |t| t.food_made);
            Ok(Some(Value::Integer(made)))
        }),
    );
    let mines = state.clone();
    add(
        "native TownHasMine takes integer townid returns boolean",
        Rc::new(move |_, args| {
            Ok(Some(Value::Boolean(
                ai_town_mine(&mines.borrow(), player, integer(&args[0])).is_some(),
            )))
        }),
    );
    let halls = state.clone();
    add(
        "native TownHasHall takes integer townid returns boolean",
        Rc::new(move |_, args| {
            let town = usize::try_from(integer(&args[0])).ok();
            Ok(Some(Value::Boolean(town.is_some_and(|town| {
                town < ai_town_halls(&halls.borrow(), player).len()
            }))))
        }),
    );
    let mines = state.clone();
    add(
        "native TownWithMine takes nothing returns integer",
        Rc::new(move |_, _| {
            let state = mines.borrow();
            let town = (0..ai_town_halls(&state, player).len())
                .find(|&town| ai_town_mine(&state, player, town as i32).is_some())
                .map_or(-1, |town| town as i32);
            Ok(Some(Value::Integer(town)))
        }),
    );
    let mines = state.clone();
    add(
        "native GetMinesOwned takes nothing returns integer",
        Rc::new(move |_, _| {
            let state = mines.borrow();
            let count = (0..ai_town_halls(&state, player).len())
                .filter(|&town| ai_town_mine(&state, player, town as i32).is_some())
                .count();
            Ok(Some(Value::Integer(count as i32)))
        }),
    );
    let gold = state.clone();
    add(
        "native GetGoldOwned takes nothing returns integer",
        Rc::new(move |_, _| {
            let state = gold.borrow();
            let mut seen = BTreeSet::new();
            let amount = (0..ai_town_halls(&state, player).len())
                .filter_map(|town| ai_town_mine(&state, player, town as i32))
                .filter(|mine| seen.insert(*mine))
                .filter_map(|mine| state.unit(Some(mine)).map(|u| u.resources))
                .sum();
            Ok(Some(Value::Integer(amount)))
        }),
    );
    let production = state.clone();
    let production_plans = planned.clone();
    let production_updated_worker_plans = updated_worker_plans.clone();
    let production_builder_available = builder_available.clone();
    add(
        "native SetProduce takes integer qty, integer id, integer town returns boolean",
        Rc::new(move |_, args| {
            let qty = integer(&args[0]).max(0);
            let type_id = integer(&args[1]);
            let mut state = production.borrow_mut();
            let (worker, building, supply) = state
                .data
                .units
                .get(&type_id)
                .map_or((false, false, false), |t| {
                    (t.worker, t.building, t.food_made > 0)
                });
            // A unit another of the player's finished buildings trains is
            // started there like a worker (c-SEA-1: a ghoul at the Crypt at
            // 61.433331, six records, the 3rd and 4th kept).
            let trainer = (!worker && !building)
                .then(|| {
                    state.units.iter().copied().find(|&b| {
                        state.unit(Some(b)).is_some_and(|u| {
                            u.owner == player
                                && u.alive
                                && u.construction.is_none()
                                && state
                                    .data
                                    .units
                                    .get(&u.type_id)
                                    .is_some_and(|t| t.trains.contains(&type_id))
                        })
                    })
                })
                .flatten();
            let worker = worker || trainer.is_some();
            let cost = ai_unit_cost(&state, player, type_id);
            let planned_at = production_plans.borrow().get(&type_id).copied();
            let worker_pending = worker
                && ai_unit_count(&state, player, type_id, false)
                    > ai_unit_count(&state, player, type_id, true);
            let building_pending = building
                && state
                    .ai_builds
                    .iter()
                    .any(|(_, builder, _, _, _, _, _, _)| {
                        state
                            .unit(Some(*builder))
                            .is_some_and(|unit| unit.owner == player)
                    })
                // Busy while a worker of the player is on a build order it
                // has not started, or an acolyte keeps its build order after
                // its start (c-SEA-4: uzig refused at 0.1 and 1.43, accepted
                // at 3.43 and 61.429455).
                || building
                    && state.units.iter().any(|&w| {
                        state.unit(Some(w)).is_some_and(|u| {
                            u.owner == player
                                && u.alive
                                && u.movement.is_some_and(|m| {
                                    matches!(m.order, movement::Order::Build { .. })
                                })
                        })
                    })
                || building
                    && state.released.iter().any(|&(w, _)| {
                        state
                            .unit(Some(w))
                            .is_some_and(|u| u.owner == player && u.alive)
                    });
            // A building is refused while an earlier plan of the player has
            // not started; once it has, the script may ask for another
            // (c-SEA-1: a second Orc Burrow at 31.266666).
            let already = if worker {
                worker_pending
            } else {
                building_pending
            };
            // Not while its trainer researches (c-SEA-4: the Crypt on Ruac from
            // 155.430817, no ghoul started).
            let researching = trainer.is_some_and(|b| {
                state.engine_timers.values().any(|t| {
                    matches!(t, training::EngineTimer::AiResearch { building, .. } if *building == b)
                })
            });
            // Nor while each building that trains it is training another type
            // (c-SEA-4: the Orc's ohun refused at 203.264, its barracks 41593 on
            // a grunt to 205.264572, started at the next pass of 207.263).
            let hero = crate::data::is_hero(type_id);
            let training = trainer.is_some()
                && !hero
                && state.units.iter().copied().all(|b| {
                    ai_producer_busy(&state, b)
                        || !state.unit(Some(b)).is_some_and(|u| {
                            u.owner == player
                                && u.alive
                                && u.construction.is_none()
                                && state
                                    .data
                                    .units
                                    .get(&u.type_id)
                                    .is_some_and(|t| t.trains.contains(&type_id))
                        })
                });
            let accepted = !already
                && !researching
                && !training
                && qty > 0
                && (worker && qty == 1
                    || building
                        && !building_pending
                        && (!supply
                            || *production_builder_available.borrow()
                            || !state.ai_pending_supply.contains_key(&player)));
            // Not while its producer trains one: a training does not queue behind
            // another (c-SEA-4: SetProduce(2, ugho) = 0 at 111.431969, no
            // records, the Crypt's ghoul of 99.43 in training).
            // PROVISIONAL: the producer taken as busy by a training of the same
            // type; a second producer is not read.
            let producer_busy = state.engine_timers.values().any(|t| {
                matches!(t, training::EngineTimer::AiWorker { owner, type_id: id, .. }
                    if *owner == player && *id == type_id)
            });
            let producer_busy = producer_busy || researching || training;
            let temporary = !accepted && worker && qty > 1 && !producer_busy;
            let later_temporary_worker = worker
                && qty == 1
                && planned_at.is_some_and(|plan| plan.temporary && state.ticks > plan.at);
            let repeated_single_worker = worker
                && qty == 1
                && already
                && !harvest::is_wisp_type(&state, type_id)
                && !production_updated_worker_plans.borrow().contains(&type_id)
                && planned_at.is_some_and(|plan| {
                    !plan.temporary && !plan.repeated && state.ticks >= plan.at.saturating_add(600)
                });
            // A hero asked for again while it trains makes its four records
            // and starts nothing more (c-SEA-1: the Priestess of the Moon at
            // 63.599998, 19911 .. 19914). PROVISIONAL: why it is accepted is
            // not read.
            let hero_again =
                crate::data::is_hero(type_id) && ai_hero_training(&state, player, type_id);
            let starts_worker = worker && (accepted || temporary && !already) && !hero_again;
            let mut worker_records = None;
            // Room for its food: a training starts only with it (SPEC-0027).
            let food_room = {
                let food = state
                    .data
                    .units
                    .get(&type_id)
                    .map_or(0, |unit| unit.food_used);
                let used = state
                    .setup
                    .player_states
                    .get(&(player, 5))
                    .copied()
                    .unwrap_or(0);
                let cap = state
                    .setup
                    .player_states
                    .get(&(player, PLAYER_STATE_RESOURCE_FOOD_CAP))
                    .copied()
                    .unwrap_or(0);
                used + food <= cap
            };
            let mut hero_waits = false;
            // (One accepted here is ordered at once, not left pending: c-SEA-4,
            // the acolyte of the Ziggurat of 61.429 sent to its mine at 70.1.)
            if building && supply && qty > 0 && !accepted {
                state.ai_pending_supply.entry(player).or_insert(type_id);
            }
            if repeated_single_worker {
                production_updated_worker_plans.borrow_mut().insert(type_id);
                let at = ow3_math::add(state.timers.time(), 0.165f32.to_bits());
                // Its records are those of a retained supply plan's build order
                // (the Undead Ziggurat of 3.43): with none retained, none
                // (c-SEA-2: the Human plan of 3.766666 makes nothing at 3.93).
                // PROVISIONAL: the timing is still tied to this call.
                // Its followup at 0.5599 s more is the Orc peon's mine exit
                // of 3.99 (c-SEA-1 and c-SEA-2), and comes with them alone
                // (c-SEA-2: nothing at 4.49).
                if !state.ai_pending_supply.is_empty() {
                    state.table.ai_produce_at_clock(at);
                    // That transition is the Undead's build order to its
                    // newest acolyte; it frees that acolyte's previous order
                    // records (c-SEA-1 at 3.43: its harvest order of 3.1).
                    // PROVISIONAL: the builder is taken as the newest acolyte.
                    let builder = state.units.iter().rev().copied().find(|&h| {
                        state
                            .unit(Some(h))
                            .is_some_and(|u| u.alive && u.type_id.to_be_bytes() == *b"uaco")
                    });
                    state.table.ai_produce_keeps_cleanup =
                        builder.is_none() || state.table.ai_harvest_cleanup_worker != builder;
                    state
                        .ai_produce_followups
                        .push((ow3_math::add(at, 0.5599f32.to_bits()), player));
                }
                let pending: Vec<_> = state
                    .ai_pending_supply
                    .iter()
                    .map(|(&owner, &type_id)| (at, owner, type_id))
                    .collect();
                state.ai_supply_orders.extend(pending);
            } else if accepted || temporary {
                let tick = state.table.now;
                if accepted
                    && matches!(
                        &type_id.to_be_bytes(),
                        b"obar" | b"hhou" | b"hbar" | b"hbla"
                    )
                {
                    // Its records are taken with those of the units moved off
                    // its site (`movement::ai_build_order`).
                    if let Some(hall) = ai_town_halls(&state, player).into_iter().next() {
                        movement::ai_build_order(
                            &mut state,
                            player,
                            hall,
                            type_id,
                            0,
                            Vec::new(),
                            Vec::new(),
                        );
                    }
                } else if accepted
                    && building
                    && let Some(hall) = state.units.iter().copied().find(|&h| {
                        state.unit(Some(h)).is_some_and(|u| {
                            u.owner == player
                                && u.alive
                                && u.construction.is_none()
                                && u.upgrading.is_none()
                                && state
                                    .data
                                    .units
                                    .get(&u.type_id)
                                    .is_some_and(|t| t.upgrade_to.contains(&type_id))
                        })
                    })
                {
                    // The hall itself upgrades (SPEC-0053, "The order"; c-SEA-4: the
                    // Necropolis at 187.429276, 83042 .. 83051, the Tree of Life at
                    // 283.599457, 114619 .. 114628): its order and task action, the
                    // upgrade ability with its value, the night regeneration of the new
                    // type, the sight change, the attack ability of one that had none, the
                    // upgrade time with its alarm, and an order and a task that go at the
                    // end of the tick with the first two.
                    // PROVISIONAL: its duration, its work meanwhile and its end are not
                    // read; the tree's nine parts by day were not seen.
                    let old = state.unit(Some(hall)).map_or(type_id, |u| u.type_id);
                    let armed = |id: i32| {
                        state
                            .data
                            .units
                            .get(&id)
                            .is_some_and(|t| t.weapon.is_some())
                    };
                    let new_attack = armed(type_id) && !armed(old);
                    let by_night = state.night
                        && state
                            .data
                            .units
                            .get(&type_id)
                            .is_some_and(|t| t.regen_type == crate::data::RegenType::Night);
                    let sight = 4 + usize::from(by_night);
                    let count = 9 + usize::from(by_night) + usize::from(new_attack);
                    let made = state.table.take_n(tick, count, "SetProduce: upgrade");
                    // After the first its night regeneration and the record left by its
                    // last wisp go (c-SEA-4: 87525 and 97511 of the Tree of Life at
                    // 283.599548).
                    let night = table::night_parts_ended(&mut state, hall);
                    let wisp = state
                        .table
                        .ai_worker_completion_retained
                        .remove(&player)
                        .unwrap_or_default();
                    let first = [made[1]].into_iter().chain(night).chain(wisp);
                    for e in first.chain([made[0], made[count - 1], made[count - 2]]) {
                        state.table.defer_at(tick, e, "SetProduce: upgrade");
                    }
                    if by_night {
                        table::night_part_kept(&mut state, hall, made[4]);
                    }
                    // The sight changes to the new type's within 3.0 s (c-SEA-4: 83046
                    // until 190.429367, 114624 until 286.599548).
                    let q = state.event_time.unwrap_or_else(|| state.timers.time());
                    state.table.free_at_q(
                        ow3_math::add(q, 3.0f32.to_bits()),
                        made[sight],
                        "SetProduce: upgrade",
                    );
                    // The hall is no longer one of its old type, and one of the
                    // new type is under construction (G of c-SEA-4 turn 1873).
                    widgets::type_record(&mut state, player, old, |q| {
                        q[4] = q[4].wrapping_sub(1);
                    });
                    widgets::type_record(&mut state, player, type_id, |q| q[2] += 1);
                    // The attack ability of the new type draws the phase of its
                    // acquisition checks as a new unit's (R of the same turn), not where
                    // the old one had an attack too (c-SEA-4: the Tree of Ages, R from
                    // turn 2838 on).
                    // PROVISIONAL: it is not used, no check is read during the
                    // upgrade.
                    if new_attack {
                        state.game_random[crate::random::ATTACK_DICE].fraction();
                    }
                    if let Some(Object::Unit(u)) = state.objects.get_mut(&hall) {
                        u.type_id = type_id;
                        u.upgrading = Some(tick);
                    }
                } else if accepted && building {
                    let made = state.table.take_n(tick, 17, "SetProduce");
                    state.table.free(tick, made[14], "SetProduce");
                    let last = state.table.take(tick, "SetProduce");
                    let hall = ai_town_halls(&state, player).into_iter().next();
                    let worker_cleanup = if let Some(hall) = hall {
                        movement::ai_build_order(
                            &mut state,
                            player,
                            hall,
                            type_id,
                            made[7],
                            vec![made[16], made[15]],
                            vec![made[6], made[5], made[4], made[3], made[2], made[0], last],
                        )
                    } else {
                        Vec::new()
                    };
                    state.table.defer_at(tick, made[1], "SetProduce");
                    if matches!(
                        &type_id.to_be_bytes(),
                        b"otrb" | b"uaod" | b"hhou" | b"hbar" | b"hbla" | b"edob"
                    ) {
                        for entry in worker_cleanup {
                            state.table.defer(entry, "AI build: old worker order");
                        }
                    } else if type_id == i32::from_be_bytes(*b"emow") {
                        for entry in worker_cleanup {
                            state.table.defer(entry, "AI build: old worker order");
                        }
                        // This boundary reuses the pending assignment state;
                        // its releases are the coincident critter lifecycle,
                        // not a second copy of the same entries.
                        state.table.ai_harvest_cleanup_armed = false;
                        state.table.ai_harvest_cleanup.clear();
                    } else {
                        // Only its own player's (c-SEA-2: not peasant 10268's at the
                        // Night Elf build call of 31.595697).
                        let own = state
                            .table
                            .ai_harvest_cleanup_worker
                            .and_then(|w| state.unit(Some(w)))
                            .is_none_or(|u| u.owner == player);
                        if own {
                            table::ai_harvest_cleanup(&mut state, tick);
                        }
                        // A builder wisp's wood order goes after those (c-SEA-4:
                        // wisp 41930's 49058 .. 49051 at the Ancient of War of
                        // 31.595797).
                        for entry in worker_cleanup {
                            state.table.defer(entry, "AI build: old worker order");
                        }
                    }
                    for &entry in made[8..14].iter().rev() {
                        state.table.defer_at(tick, entry, "SetProduce");
                    }
                } else {
                    // A produced wisp reserved by the next production pass:
                    // the ordinary request's two middle records remain the
                    // worker-production timer payload (c-SEA-1, turn 157).
                    let wisp_reserved = accepted
                        && worker
                        && planned_at.is_some()
                        && harvest::is_wisp_type(&state, type_id);
                    // A hero's request makes four records, all freed in the
                    // next tick: the second, first, last and third last
                    // (c-SEA-1: the Priestess of the Moon at 61.599998,
                    // 19551 .. 19554). One that starts its training puts two
                    // more in the middle, kept with the training (c-SEA-1:
                    // the Blademaster at 69.266663, 20499 and 20500 of
                    // 20497 .. 20502). A hero that waits for food makes the
                    // four only (SPEC-0027; c-SEA-1: the Priestess of the
                    // Moon, at 61.599998 with 10 of 10 food used).
                    // PROVISIONAL: that food decides it is a guess.
                    let hero = crate::data::is_hero(type_id);
                    let (made, kept) = if hero {
                        let starts = !hero_again && food_room;
                        hero_waits = !starts;
                        let made = state.table.take_n(
                            tick,
                            if starts { 6 } else { 4 },
                            "SetProduce: hero",
                        );
                        let n = made.len();
                        for i in [1, 0, n - 1, n - 2] {
                            state.table.defer_at(tick, made[i], "SetProduce: hero");
                        }
                        let kept = starts.then(|| [made[2], made[3]]);
                        (made, kept)
                    } else {
                        // One without room for its food waits as a hero does: four
                        // records, freed 1, 0, 3, 2 (c-SEA-4: the Night Elf archer of
                        // 137.597900 at 20 of 20 food).
                        if !food_room && starts_worker {
                            hero_waits = true;
                            let made = state.table.take_n(tick, 4, "SetProduce");
                            for i in [1, 0, 3, 2] {
                                state.table.defer_at(tick, made[i], "SetProduce");
                            }
                            (made, None)
                        } else {
                            let made = state.table.take_n(tick, 6, "SetProduce");
                            state.table.defer_at(tick, made[1], "SetProduce");
                            let kept = Some([made[2], made[3]]);
                            (made, kept)
                        }
                    };
                    if wisp_reserved {
                        for entry in state
                            .table
                            .ai_worker_completion_retained
                            .remove(&player)
                            .unwrap_or_default()
                        {
                            state.table.defer_at(tick, entry, "AI worker completion");
                        }
                    }
                    // A hero waiting for food starts no training yet.
                    if starts_worker && !hero_waits {
                        worker_records = Some(kept);
                    }
                    if temporary {
                        if let Some(hall) = ai_town_halls(&state, player).into_iter().next() {
                            table::ai_production_cleanup(&mut state, hall);
                        }
                    }
                    if let [first, _, _, _, fifth, sixth] = made[..]
                        && !hero
                    {
                        for entry in [first, sixth, fifth] {
                            state.table.defer_at(tick, entry, "SetProduce");
                        }
                    }
                }
            }
            if accepted {
                if worker && planned_at.is_some() && !worker_pending {
                    *production_builder_available.borrow_mut() = true;
                } else if building {
                    *production_builder_available.borrow_mut() = false;
                }
                if !starts_worker {
                    let (gold, lumber) = cost;
                    *state.setup.player_states.entry((player, 1)).or_default() -= gold;
                    *state.setup.player_states.entry((player, 2)).or_default() -= lumber;
                }
                production_plans.borrow_mut().insert(
                    type_id,
                    ProductionPlan {
                        qty,
                        at: state.ticks,
                        temporary: false,
                        repeated: false,
                    },
                );
            } else if repeated_single_worker {
                if let Some(plan) = production_plans.borrow_mut().get_mut(&type_id) {
                    plan.qty = qty;
                    plan.repeated = true;
                }
            } else if temporary {
                production_plans
                    .borrow_mut()
                    .entry(type_id)
                    .or_insert(ProductionPlan {
                        qty: 1,
                        at: state.ticks,
                        temporary: true,
                        repeated: false,
                    });
            } else if later_temporary_worker {
                // The first retry advances the partial worker reservation
                // to its stable phase. It takes no object (c-SEA-1, turns
                // 18 and 38, hub #15; the take of turn 18 is the Crypt's
                // first alarm check, SPEC-0026).
                production_plans.borrow_mut().insert(
                    type_id,
                    ProductionPlan {
                        qty,
                        at: state.ticks,
                        temporary: false,
                        repeated: false,
                    },
                );
            }
            // A hero waiting for food, or asked for again while it trains,
            // leaves its record alone (c-SEA-1: the Priestess of the Moon's
            // stays (1, 0, 0, 0, 0, 0, 8) at 61.599998; the Blademaster's
            // start at 69.266663 changes it).
            if worker && (accepted || temporary) && !hero_waits && !hero_again {
                widgets::type_record(&mut state, player, type_id, |q| {
                    q[2] = q[2].wrapping_add(1);
                });
            }
            if starts_worker {
                let (gold, lumber) = cost;
                let food = state
                    .data
                    .units
                    .get(&type_id)
                    .map_or(0, |unit| unit.food_used);
                // A unit waiting for food pays nothing yet (c-SEA-4: the Night
                // Elf archer of 137.597900, asked again at 139.598740).
                // PROVISIONAL: a waiting hero keeps paying at once (c-SEA-1).
                if !(hero_waits && !crate::data::is_hero(type_id)) {
                    *state.setup.player_states.entry((player, 1)).or_default() -= gold;
                    *state.setup.player_states.entry((player, 2)).or_default() -= lumber;
                }
                // A hero waiting for food takes none yet.
                if !hero_waits {
                    *state.setup.player_states.entry((player, 5)).or_default() += food;
                }
            }
            if let Some(records) = worker_records
                && let Some(hall) =
                    trainer.or_else(|| ai_town_halls(&state, player).into_iter().next())
            {
                let build_time = state
                    .data
                    .units
                    .get(&type_id)
                    .map_or(0, |unit| unit.build_time);
                // A timer of the engine, on the movement clock (SPEC-0027; c-SEA-1:
                // the peon started at 15.263439, finished at 30.263439).
                let expiry = ow3_math::add(state.move_clock, build_time);
                training::start_timer(
                    &mut state,
                    expiry,
                    training::EngineTimer::AiWorker {
                        owner: player,
                        hall,
                        type_id,
                        records,
                    },
                );
            }
            Ok(Some(Value::Boolean(accepted)))
        }),
    );
    // The AI native consumes a shared-generator value even for equal
    // bounds: PickMeleeHero's ranges 1..3, 1..2 and 1..1 account for all
    // nine c-SEA-1 initialization draws. Map JASS keeps SPEC-0007's
    // non-advancing equal-bounds rule.
    let random = state.clone();
    add(
        "native GetRandomInt takes integer lowBound, integer highBound returns integer",
        Rc::new(move |_, args| {
            let low = integer(&args[0]);
            let high = integer(&args[1]);
            let mut state = random.borrow_mut();
            let value = if low == high {
                state.random.step();
                low
            } else {
                state.random.integer(low, high)
            };
            Ok(Some(Value::Integer(value)))
        }),
    );
    add(
        "native Sleep takes real seconds returns nothing",
        Rc::new(move |vm, args| {
            vm.sleep(real(&args[0]));
            Ok(None)
        }),
    );
    let errors = state.clone();
    add(
        "native StartThread takes code func returns nothing",
        Rc::new(move |vm, args| {
            {
                let mut state = errors.borrow_mut();
                let tick = state.table.now;
                state.table.take(tick, "StartThread");
            }
            let Some(function) = code(&args[0]) else {
                return Ok(None);
            };
            match vm.start_thread(function, Vec::new()) {
                Ok((Outcome::Sleep(duration), thread)) => {
                    parked.borrow_mut().push((thread, duration));
                }
                Ok((Outcome::Finished(_), _)) => {}
                Err(error) => errors.borrow_mut().errors.push(error),
            }
            Ok(None)
        }),
    );
    let assigned = Rc::new(RefCell::new(BTreeSet::<u32>::new()));
    // The new workers a gold call of the pass found past its count, left
    // for a wood call (c-SEA-1: peon 10609 at 31.096).
    let left_new = Rc::new(RefCell::new(Vec::<u32>::new()));
    let harvest_cycle = Rc::new(RefCell::new(0usize));
    // The AI's harvest record of each worker: this pass's value and the
    // memory of the previous pass, gold or wood. ClearHarvestAI moves the
    // value into the memory; a call counts the workers whose memory is its
    // resource before it takes new ones (c-SEA-1: the Orc passes from 0.1 to
    // 71.1, `c-SEA-1.orc-harvest-state.tsv`).
    let values = Rc::new(RefCell::new(BTreeMap::<u32, harvest::Resource>::new()));
    let memory = Rc::new(RefCell::new(BTreeMap::<u32, harvest::Resource>::new()));
    let clear = assigned.clone();
    let clear_left = left_new.clone();
    let clear_cycle = harvest_cycle.clone();
    let cleared = state.clone();
    state
        .borrow_mut()
        .ai_job_marks
        .insert(player, values.clone());
    let (clear_values, clear_memory) = (values.clone(), memory.clone());
    add(
        "native ClearHarvestAI takes nothing returns nothing",
        Rc::new(move |_, _| {
            *clear_memory.borrow_mut() = std::mem::take(&mut *clear_values.borrow_mut());
            clear.borrow_mut().clear();
            clear_left.borrow_mut().clear();
            *clear_cycle.borrow_mut() += 1;
            table::ai_harvest_cleared(&mut cleared.borrow_mut());
            Ok(None)
        }),
    );
    let harvesting = state.clone();
    let gold_workers = assigned.clone();
    let gold_left = left_new.clone();
    let gold_cycle = harvest_cycle.clone();
    let (gold_values, gold_memory) = (values.clone(), memory.clone());
    add(
        "native HarvestGold takes integer town, integer peons returns nothing",
        Rc::new(move |_, args| {
            let town = integer(&args[0]);
            let wanted = integer(&args[1]).max(0) as usize;
            let mut state = harvesting.borrow_mut();
            let Some(mine) = ai_town_mine(&state, player, town) else {
                return Ok(None);
            };
            harvest::ai_gold_started(&mut state, player, mine);
            let cycle = *gold_cycle.borrow();
            let repeat = cycle > 1;
            let settled = cycle > 2;
            let existing: Vec<u32> = if repeat {
                state
                    .units
                    .iter()
                    .rev()
                    .copied()
                    .filter(|&h| {
                        // A newly trained worker walking with its training's
                        // order is given a new one (SPEC-0027, "End of
                        // training").
                        state.unit(Some(h)).is_some_and(|u| {
                            u.owner == player
                                && u.alive
                                && !u.movement.is_some_and(|m| m.ai_worker_produced)
                        }) && !gold_workers.borrow().contains(&h)
                            // On gold in the previous pass and gathering gold now,
                            // at any point of its trip (SPEC-0029, "The melee AI's
                            // worker counts"; c-SEA-4: the Orc and Human counts of
                            // 2.1), or a paid worker at its mine.
                            && (gold_memory.borrow().get(&h) == Some(&harvest::Resource::Gold)
                                && harvest::ai_gold_gathering(&state, h)
                                || harvest::ai_gold_assigned(&state, h, mine, settled)
                            // A worker that does not pay for its gold counts
                            // only when the previous pass had it on gold, or,
                            // in a settled pass, when the previous one had it on
                            // nothing and it walks to the mine under its gold
                            // order (c-SEA-2: peasant 12132 at 4.1, then
                            // counted again at 7.1 walking back).
                            // PROVISIONAL: read on c-SEA-1 and c-SEA-2 only.
                            && (harvest::pays_for(&state, h, mine)
                                || gold_memory.borrow().get(&h)
                                    == Some(&harvest::Resource::Gold)
                                || settled
                                    && harvest::carried(&state, h).is_none()
                                    && !gold_memory.borrow().contains_key(&h)
                                    && !harvest::builder_released(&state, h)
                                    && state.unit(Some(h)).and_then(|u| u.movement).is_some_and(
                                        |m| matches!(m.order, movement::Order::Gather { target } if target == mine),
                                    )))
                    })
                    .take(wanted)
                    .collect()
            } else {
                Vec::new()
            };
            gold_workers.borrow_mut().extend(existing.iter().copied());
            for &h in &existing {
                gold_values.borrow_mut().insert(h, harvest::Resource::Gold);
            }
            // Each call puts that many more workers on gold: those already on
            // it count only if no earlier call of the pass counted them
            // (c-SEA-1: the Night Elf HarvestGold(0, 1) after HarvestGold(0,
            // 4) gives wisp 10114 a gold order at 61.099636).
            let already = existing.len();
            let remaining = wanted.saturating_sub(already);
            // A worker counted here whose order came from its release by a
            // finished building is given the AI's own order (c-SEA-1: peon
            // 11299 at 62.099998, counted second by HarvestGold(0, 4)).
            // PROVISIONAL: the count is read from the result only.
            let released: Vec<u32> = existing
                .iter()
                .copied()
                .filter(|&h| harvest::builder_released(&state, h))
                .collect();
            let workers: Vec<u32> = state
                .units
                .iter()
                .rev()
                .copied()
                .filter(|h| !gold_workers.borrow().contains(h))
                // Nor one called into a burrow (SPEC-0055).
                .filter(|h| !state.boarding.contains_key(h))
                // Nor one that repairs (SPEC-0029; c-SEA-4: peon 42556 at
                // 266.099640, 43277 alone taken).
                .filter(|&h| movement::repaired_by(&state, h).is_none())
                .filter(|&h| {
                    state.unit(Some(h)).is_some_and(|u| {
                        // A repeated pass may replace a moving worker's
                        // return order while it carries resources, but does
                        // not take other walkers or a worker hidden in its
                        // accepted construction (c-SEA-1, turn 33), nor an
                        // acolyte keeping its build order for 1 s after its
                        // start (c-SEA-1: acolyte 10269 to 38.547031).
                        u.owner == player
                            && u.alive
                            && (
                                !repeat
                                    || !u.hidden
                                    && !state.released.iter().any(|&(w, _)| w == h)
                                    && !builds(&state, h)
                                    // nor one walking to build (c-SEA-2: peasant
                                    // 12272 to its barracks at 20.1)
                                    && !u.movement.is_some_and(|m| {
                                        matches!(m.order, movement::Order::Build { .. })
                                    })
                                // Any other that can gather gold is a candidate,
                                // one on wood too, whatever it does now (SPEC-0029,
                                // "The melee AI's worker counts"; c-SEA-1: 11021 at
                                // 3.1, given wood at 0.1, re-ordered on its way back).
                            )
                    }) && harvest::can_harvest(&state, h, mine)
                })
                .collect();
            // A newly trained worker walking to this mine with its training's
            // order is a new one, first among them (SPEC-0027, "End of
            // training"; c-SEA-2: trained peon 12471 at 64.098).
            let mut workers = workers;
            let mut renewed = Vec::new();
            if repeat {
                let trained: Vec<u32> = state
                    .units
                    .iter()
                    .rev()
                    .copied()
                    .filter(|&h| {
                        !workers.contains(&h)
                            && state.unit(Some(h)).is_some_and(|u| {
                                u.owner == player
                                    && u.alive
                                    && !u.hidden
                                    && u.movement.is_some_and(|m| m.ai_worker_produced)
                            })
                            && harvest::ai_gold_targeted_mine(&state, h, mine)
                    })
                    .collect();
                workers.splice(0..0, trained.iter().copied());
            }
            // The count takes the first new workers; those past it are left to a
            // wood call of the pass (c-SEA-1: trained peons 10609 at 31.096 and
            // 11967 at 64.098, taken by HarvestWood(0, 1)).
            // PROVISIONAL: the order among new workers is a guess.
            if workers.len() > remaining {
                let rest = workers.split_off(remaining);
                if repeat {
                    let mut left = gold_left.borrow_mut();
                    for h in rest {
                        if !left.contains(&h) {
                            left.push(h);
                        }
                    }
                }
            }
            renewed.extend(workers.iter().copied().filter(|h| {
                state
                    .unit(Some(*h))
                    .and_then(|u| u.movement)
                    .is_some_and(|m| m.ai_worker_produced)
            }));
            workers.splice(0..0, released);
            let paid_placement = workers
                .iter()
                .copied()
                .filter(|&h| harvest::pays_for(&state, h, mine) && !harvest::is_wisp(&state, h))
                .min_by(|&a, &b| {
                    let distance = |h| {
                        let Some(worker) = state.unit(Some(h)) else {
                            return f32::INFINITY;
                        };
                        let Some(mine) = state.unit(Some(mine)) else {
                            return f32::INFINITY;
                        };
                        let dx = f32::from_bits(worker.x) - f32::from_bits(mine.x);
                        let dy = f32::from_bits(worker.y) - f32::from_bits(mine.y);
                        dx * dx + dy * dy
                    };
                    distance(a).total_cmp(&distance(b))
                });
            // A later pass that sees more than one returning gold carrier
            // leaves their active return orders alone. They still count
            // toward this pass's assignment total (c-SEA-1, turn 62).
            if repeat
                && workers.len() > 1
                && workers
                    .iter()
                    .all(|&worker| harvest::carried(&state, worker).is_some())
            {
                gold_workers.borrow_mut().extend(workers.iter().copied());
                for &h in &workers {
                    gold_values.borrow_mut().insert(h, harvest::Resource::Gold);
                }
                return Ok(None);
            }
            for worker in workers {
                let mut worker = worker;
                // One with lumber gets the order itself (c-SEA-4: peon 43261 at
                // 243.098511, 101228 .. 101246).
                if repeat
                    && matches!(
                        harvest::carried(&state, worker),
                        Some((harvest::Resource::Gold, _))
                    )
                {
                    let slot = state.units.iter().rev().copied().find(|&h| {
                        !gold_workers.borrow().contains(&h)
                            && harvest::can_harvest(&state, h, mine)
                            && !state.boarding.contains_key(&h)
                            && state.unit(Some(h)).is_some_and(|u| {
                                u.owner == player
                                    && u.alive
                                    && !u.hidden
                                    && u.movement.is_some()
                                    && harvest::carried(&state, h).is_none()
                            })
                    });
                    if let Some(slot) = slot {
                        gold_workers.borrow_mut().insert(slot);
                        gold_workers.borrow_mut().insert(worker);
                        gold_values
                            .borrow_mut()
                            .insert(worker, harvest::Resource::Gold);
                        worker = slot;
                    }
                }
                let paid = harvest::pays_for(&state, worker, mine);
                // A worker walking with a load has none of the three (c-SEA-2:
                // Orc peon 11051 at 2.1, its return order replaced, 19); one
                // standing with it has them (11051 at 4.1, idle since 2.85, 22).
                let walking_load = harvest::carried(&state, worker).is_some()
                    && state
                        .unit(Some(worker))
                        .is_some_and(|u| u.movement.is_some());
                state.table.ai_harvest_extra = usize::from(!paid && !walking_load) * 3;
                table::ai_harvest_reassigning(&mut state, worker);
                let first = state.table.next_creation();
                let from_wood =
                    gold_memory.borrow().get(&worker) == Some(&harvest::Resource::Lumber);
                if harvest::order_harvest(&mut state, worker, mine) {
                    // A former wood worker carrying a load stands at its
                    // drop-off without delivering (c-SEA-2: Orc peon 11051).
                    if from_wood {
                        // PROVISIONAL: its kept records are its order's fourth
                        // to eleventh, read on this one (13428 .. 13435).
                        let kept = state.table.entries_created(first + 3, first + 11);
                        harvest::no_delivery(&mut state, worker, kept);
                    }
                    if repeat && !paid {
                        table::retain_repeated_harvest_arrival(&mut state, worker);
                        table::retain_repeated_harvest_walk(&mut state, worker);
                    }
                    movement::ai_reassigned(&mut state, worker, repeat);
                    if renewed.contains(&worker)
                        && let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
                        && let Some(m) = u.movement.as_mut()
                    {
                        m.ai_worker_produced = false;
                    }
                    let reserved_undead_builder =
                        state.ai_builds.iter().any(|(_, h, type_id, ..)| {
                            *h == worker && type_id.to_be_bytes() == *b"usep"
                        });
                    let reserved_supply_builder = state.ai_released_builders.contains(&worker)
                        && state.ai_pending_supply.contains_key(&player);
                    if reserved_undead_builder || reserved_supply_builder {
                        movement::hold_ai_order(&mut state, worker);
                    }
                    if paid {
                        state.table.ai_harvest_fewer =
                            usize::from(!harvest::is_wisp(&state, worker));
                        table::harvest_ordered(&mut state, worker, false);
                        if repeat && !harvest::is_wisp(&state, worker) {
                            table::retain_repeated_harvest_walk(&mut state, worker);
                        }
                        state.table.ai_harvest_fewer = 0;
                        if Some(worker) == paid_placement {
                            table::ai_paid_placement(&mut state, worker, mine, repeat);
                        }
                    }
                    gold_workers.borrow_mut().insert(worker);
                    // A trained worker it takes is on gold too (c-SEA-2: peon 12471
                    // from 64.098 counted on gold at 66.097).
                    gold_values
                        .borrow_mut()
                        .insert(worker, harvest::Resource::Gold);
                } else {
                    state.table.ai_harvest_reassigning = false;
                }
                state.table.ai_harvest_extra = 0;
            }
            Ok(None)
        }),
    );
    let harvesting = state.clone();
    let wood_workers = assigned.clone();
    let wood_left = left_new.clone();
    let wood_cycle = harvest_cycle.clone();
    let (wood_values, wood_memory) = (values.clone(), memory.clone());
    add(
        "native HarvestWood takes integer town, integer peons returns nothing",
        Rc::new(move |_, args| {
            let wanted = integer(&args[1]).max(0) as usize;
            let mut state = harvesting.borrow_mut();
            let repeat = *wood_cycle.borrow() > 1;
            // The idle ghouls in no captain's group come before the count, each
            // taking a place (SPEC-0029, "Idle ghouls come first"; c-SEA-4: ghoul
            // 43329 at 223.095108, 41748 at its tree then not counted).
            let idle_ghouls: Vec<u32> = if wanted > 0 && repeat && integer(&args[0]) == 0 {
                state
                    .units
                    .iter()
                    .rev()
                    .copied()
                    .filter(|h| !wood_workers.borrow().contains(h))
                    .filter(|&h| {
                        harvest::ai_wood_harvester(&state, h)
                            && !harvest::is_wisp(&state, h)
                            && !state.table.captain_members.values().any(|m| m.contains(&h))
                            && state.unit(Some(h)).is_some_and(|u| {
                                u.owner == player
                                    && u.alive
                                    && !u.hidden
                                    && !state.data.units.get(&u.type_id).is_some_and(|t| t.worker)
                                    && u.movement.is_none()
                                    && u.shown_order.is_none()
                                    && u.attack.is_none()
                                    && u.casting.is_none()
                            })
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let wanted = wanted.saturating_sub(idle_ghouls.len());
            // The plain workers the previous pass had on wood count first,
            // newest first, with no order; one on a build order is skipped
            // (c-SEA-1: 10461 and 11967 at 71.099136).
            let counted: Vec<u32> = state
                .units
                .iter()
                .rev()
                .copied()
                .filter(|h| !wood_workers.borrow().contains(h))
                .filter(|h| !state.boarding.contains_key(h))
                .filter(|&h| movement::repaired_by(&state, h).is_none())
                .filter(|&h| {
                    // A ghoul carrying lumber counts without the mark (SPEC-0029;
                    // c-SEA-4: 41748 at 225.095947).
                    (wood_memory.borrow().get(&h) == Some(&harvest::Resource::Lumber)
                        || harvest::ai_wood_harvester(&state, h)
                            && !state
                                .unit(Some(h))
                                .and_then(|u| state.data.units.get(&u.type_id))
                                .is_some_and(|t| t.worker)
                            && matches!(harvest::carried(&state, h), Some((harvest::Resource::Lumber, _))))
                        // A wisp on its way to its tree or in it (c-SEA-4: the wisp
                        // sent at 30.1 is not sent again at 31.1, nor 33631 in its
                        // tree at 48.1).
                        && (!harvest::is_wisp(&state, h)
                            || state.unit(Some(h)).and_then(|u| u.movement).is_some_and(|m| {
                                matches!(m.order, movement::Order::Gather { target } if harvest::is_tree(&state, target))
                            }) || state.wisp_trees.values().any(|&(w, _)| w == h))
                        && state.unit(Some(h)).is_some_and(|u| {
                            u.owner == player
                                && u.alive
                                && (state.data.units.get(&u.type_id).is_some_and(|t| t.worker)
                                    // A ghoul too, while on its harvest (c-SEA-4:
                                    // five ghouls kept at 150.096909; 42830 on its
                                    // captain move not at 4.099941).
                                    || harvest::ai_wood_harvester(&state, h)
                                        && harvest::ai_wood_gathering(&state, h))
                                // Nor one moving off a building's site, which loses its
                                // mark (SPEC-0029; c-SEA-4: peon 43345 at 222.097183).
                                && !u.movement.is_some_and(|m| {
                                    matches!(m.order, movement::Order::Build { .. } | movement::Order::Point)
                                })
                                // One standing idle is ordered again (c-SEA-4:
                                // peasant 41372, its walk to the hall ended at
                                // 129.265228, sent to a tree at 132.099335).
                                && (harvest::is_wisp(&state, h)
                                    || u.movement.is_some()
                                    || u.shown_order.is_some())
                                // Nor one released by its building since: it was building
                                // in the last pass (c-SEA-4: peon 42019, released at
                                // 141.883, a new worker of HarvestWood(0, 10) at 143.096).
                                && !harvest::builder_released(&state, h)
                        })
                })
                .take(wanted)
                .collect();
            for &h in &counted {
                wood_workers.borrow_mut().insert(h);
                wood_values
                    .borrow_mut()
                    .insert(h, harvest::Resource::Lumber);
            }
            let wanted = wanted - counted.len();
            // The step for its idle ghouls checks nothing (c-SEA-4: 43329 at
            // 257.096039, 38997 the second of two).
            // Its count not met, it checks its wood list before it sends
            // anyone, also when it then finds no one (SPEC-0029; c-SEA-4:
            // the Orc HarvestWood(0, 10) of 164.097794, tree 3959 dead).
            if wanted > 0
                && state.ai_tree_lists.contains_key(&player)
                && let Some(any) = state
                    .units
                    .iter()
                    .copied()
                    .find(|&h| state.unit(Some(h)).is_some_and(|u| u.owner == player))
            {
                ai_tree_list_check(&mut state, any);
            }
            // The town's first tree, the same for all its workers.
            let first_tree = std::cell::OnceCell::new();
            let workers: Vec<(u32, Option<u32>)> = state
                .units
                .iter()
                .rev()
                .copied()
                .filter(|h| !wood_workers.borrow().contains(h))
                .filter(|h| !state.boarding.contains_key(h))
                .filter_map(|h| {
                    let worker = state.unit(Some(h)).is_some_and(|u| {
                        let data_worker =
                            state.data.units.get(&u.type_id).is_some_and(|t| t.worker);
                        // A wisp still on its way to its tree is taken again (c-SEA-4:
                        // 41816, trained at 14.1, re-ordered at 15.1).
                        let to_tree = harvest::is_wisp(&state, h)
                            && u.movement.is_some_and(|m| {
                                matches!(m.order, movement::Order::Gather { target } if harvest::is_tree(&state, target))
                            });
                        // So is a worker walking on its training's order (SPEC-0027,
                        // "End of training"; c-SEA-4: peon 33480, trained at 30.27,
                        // sent to wood at 31.1).
                        let trained = u.movement.is_some_and(|m| m.ai_worker_produced);
                        let idle = u.movement.is_none() && u.shown_order.is_none() || to_tree || trained;
                        // One that lost its mark is taken anew from its tree
                        // (c-SEA-4: peon 43345 at 223.095108).
                        let unmarked = wood_memory.borrow().get(&h) != Some(&harvest::Resource::Lumber)
                            && harvest::ai_wood_gathering(&state, h)
                            && u.movement.is_some_and(|m| {
                                !matches!(m.order, movement::Order::Build { .. } | movement::Order::Point)
                            });
                        u.owner == player
                            && u.alive
                            && (!repeat || !harvest::is_wisp(&state, h) || idle)
                            && (data_worker && (!repeat || idle || unmarked)
                                || !data_worker
                                    && harvest::ai_wood_harvester(&state, h)
                                    // A ghoul fighting, casting or eating is left,
                                    // one walking with a captain's group taken out of
                                    // it (SPEC-0029, "Ghouls and captain groups";
                                    // c-SEA-4: five of them at 190.098724).
                                    && u.attack.is_none()
                                    && u.casting.is_none()
                                    // Nor is one on the attack order, with a target or
                                    // not (c-SEA-4: ghouls 38997, 41748, 33702, 43329 and
                                    // 43414 at 294.095367 left, 42830 walking to its
                                    // captain taken).
                                    && !movement::on_attack_order(&state, h)
                                    && !u.movement.is_some_and(|m| {
                                        matches!(m.order, movement::Order::Attack { .. })
                                    })
                                    && (u.movement.is_none() || repeat))
                    });
                    worker.then(|| {
                        // A starting lumber harvester revisited by a later
                        // AI pass records the assignment without receiving
                        // another world order (c-SEA-1, turn 33).
                        let retained = repeat
                            && state
                                .unit(Some(h))
                                .and_then(|u| state.data.units.get(&u.type_id))
                                .is_some_and(|t| !t.worker)
                            && harvest::ai_wood_harvester(&state, h)
                            // Only one the AI had on wood before (c-SEA-4: ghoul 42830's
                            // first wood assignment at 2.1 gives it a tree).
                            && wood_memory.borrow().get(&h) == Some(&harvest::Resource::Lumber)
                            // and gathering wood now (4.1: walking off the Ziggurat's
                            // site, it is given a tree again).
                            && harvest::ai_wood_gathering(&state, h)
                            // and with an order: one held by an Ensnare whose walk
                            // ended is ordered again (c-SEA-4: ghoul 43329 at
                            // 191.096649).
                            && state
                                .unit(Some(h))
                                .is_some_and(|u| u.movement.is_some() || u.shown_order.is_some());
                        let tree = (!retained)
                            .then(|| *first_tree.get_or_init(|| ai_nearest_tree(&state, h)))
                            .flatten()
                            .filter(|&tree| harvest::can_harvest(&state, h, tree));
                        (h, tree)
                    })
                })
                // One walking on its training's order only with a tree to go to
                // (c-SEA-1: peon 1049397 at 31.1, no tree near its town, left
                // to gold).
                .filter(|&(h, tree)| {
                    tree.is_some()
                        || !state
                            .unit(Some(h))
                            .and_then(|u| u.movement)
                            .is_some_and(|m| m.ai_worker_produced)
                })
                .collect();
            // Those the previous pass had on wood come before new ones, but
            // for wisps (c-SEA-1: ghoul 11503 before 10641 at 80.099998; wisp
            // 2219, on wood, taken as new at 62.1).
            let mut workers = workers;
            workers.sort_by_key(|&(h, _)| {
                !idle_ghouls.contains(&h)
                    && (harvest::is_wisp(&state, h)
                        || wood_memory.borrow().get(&h) != Some(&harvest::Resource::Lumber))
            });
            workers.sort_by_key(|(h, _)| !idle_ghouls.contains(h));
            workers.truncate(idle_ghouls.len() + wanted);
            let taken = workers.len();
            for (worker, tree) in workers {
                // One that carries gold takes no tree of the list: it walks to
                // its hall first, the cursor stays (c-SEA-4: peasant 43689 at
                // 85.096443).
                let gold = matches!(
                    harvest::carried(&state, worker),
                    Some((harvest::Resource::Gold, _))
                );
                let tree = if gold {
                    tree
                } else {
                    tree.and_then(|_| {
                        let checked = !idle_ghouls.contains(&worker);
                        ai_wood_tree_picked(&mut state, worker, checked)
                    })
                };
                match tree {
                    Some(tree) => {
                        // A wisp the pass finds on its order to a tree is given
                        // it again (c-SEA-4: 43103 at 0.1).
                        if harvest::wisp_tree(&state, worker, tree)
                            && state
                                .unit(Some(worker))
                                .and_then(|u| u.movement)
                                .is_some_and(|m| matches!(m.order, movement::Order::Gather { .. }))
                        {
                            table::ai_wisp_wood_order(&mut state, worker, tree);
                            wood_workers.borrow_mut().insert(worker);
                            wood_values
                                .borrow_mut()
                                .insert(worker, harvest::Resource::Lumber);
                            continue;
                        }
                        let now = state.timers.time();
                        if state
                            .unit(Some(worker))
                            .is_some_and(|u| u.entries.in_net(f32::from_bits(now)))
                        {
                            table::ensnared_wood_ordered(&mut state, worker, tree);
                            wood_workers.borrow_mut().insert(worker);
                            wood_values
                                .borrow_mut()
                                .insert(worker, harvest::Resource::Lumber);
                            continue;
                        }
                        state.table.ai_harvest_extra =
                            usize::from(!harvest::wisp_tree(&state, worker, tree)) * 3;
                        table::ai_harvest_reassigning(&mut state, worker);
                        let first = state.table.next_creation();
                        if harvest::order_harvest(&mut state, worker, tree) {
                            // One taking its lumber back is sent on to the hall and stops
                            // there without delivering, as one with a load at a gold call
                            // (c-SEA-4: peasant 41372 at 129.095581, 67505 .. 67498 freed
                            // at 129.265228).
                            if harvest::returning_lumber(&state, worker) {
                                let kept = state.table.entries_created(first + 3, first + 11);
                                harvest::no_delivery(&mut state, worker, kept);
                            }
                            if repeat {
                                table::retain_repeated_harvest_walk(&mut state, worker);
                            }
                            movement::ai_reassigned(&mut state, worker, repeat);
                            wood_workers.borrow_mut().insert(worker);
                            wood_values
                                .borrow_mut()
                                .insert(worker, harvest::Resource::Lumber);
                        } else {
                            state.table.ai_harvest_reassigning = false;
                        }
                    }
                    None if harvest::is_wisp(&state, worker) => {
                        let tick = state.table.now;
                        let made = state.table.take_n(tick, 3, "AI wood assignment");
                        for &entry in [made[1], made[2], made[0]].iter() {
                            state.table.defer(entry, "AI wood assignment");
                        }
                        wood_workers.borrow_mut().insert(worker);
                        wood_values
                            .borrow_mut()
                            .insert(worker, harvest::Resource::Lumber);
                    }
                    None => {
                        // With no tree on the map the engine still records a
                        // worker's wood assignment, but gives no world order.
                        // One at work on its tree keeps it with nothing made
                        // (c-SEA-4: ghoul 42830 at 7.1), as one carrying its
                        // lumber back (19.1) or walking to its tree (20.1).
                        let working = state.unit(Some(worker)).and_then(|u| u.movement).is_some_and(|m| {
                            matches!(m.order, movement::Order::Work { target } if harvest::is_tree(&state, target))
                        }) || harvest::ai_wood_gathering(&state, worker);
                        if working {
                        } else if repeat && harvest::ai_wood_harvester(&state, worker) {
                            table::ai_wood_without_target(&mut state, worker);
                        } else {
                            state.table.ai_harvest_extra = 4;
                            table::ai_harvest_reassigning(&mut state, worker);
                            table::harvest_ordered(&mut state, worker, false);
                            // A new movement at the front of the list, its
                            // walk with it (SPEC-0018; c-SEA-1: peon 11021 at
                            // 0.1, visited before the other peons at 0.12, its
                            // walk freed first at 0.6).
                            table::walk_entry_started(&mut state, worker);
                            let given = state.orders_given;
                            if let Some(Object::Unit(u)) = state.objects.get_mut(&worker)
                                && let Some(m) = u.movement.as_mut()
                            {
                                m.given = given;
                            }
                            state.ai_path_priority.insert(worker);
                            // It is re-ordered as by a gold call: a walker stops
                            // and searches again (c-SEA-2: peasant 12064 at 0.1,
                            // advanced by its velocity and searched at 0.12).
                            movement::ai_reassigned(&mut state, worker, repeat);
                        }
                        wood_workers.borrow_mut().insert(worker);
                        wood_values
                            .borrow_mut()
                            .insert(worker, harvest::Resource::Lumber);
                    }
                }
                state.table.ai_harvest_extra = 0;
            }
            // A released builder the pass has not taken is a new wood worker.
            // With no tree for it, its order goes to its town's mine and
            // takes the no-place record first (c-SEA-1: peon 10494 in
            // HarvestWood(0, 10) at 71.099136, 20762). PROVISIONAL: read on
            // this one; which workers count as new is read on released
            // builders only.
            let released: Vec<u32> = state
                .units
                .iter()
                .rev()
                .copied()
                .filter(|h| !wood_workers.borrow().contains(h))
                .filter(|&h| {
                    harvest::builder_released(&state, h)
                        && state
                            .unit(Some(h))
                            .is_some_and(|u| u.owner == player && u.alive)
                })
                .take(wanted.saturating_sub(taken))
                .collect();
            // Then the new workers a gold call of the pass left, the same way
            // (c-SEA-1: trained peon 10609 at 31.096 by HarvestWood(0, 1)).
            let mut released = released;
            let more: Vec<u32> = wood_left
                .borrow()
                .iter()
                .copied()
                .filter(|h| !wood_workers.borrow().contains(h) && !released.contains(h))
                // Not one on a move of its own, off a building's site (SPEC-0029;
                // c-SEA-4: peon 43345 at 222.097183).
                .filter(|&h| {
                    !state
                        .unit(Some(h))
                        .and_then(|u| u.movement)
                        .is_some_and(|m| m.order == movement::Order::Point && !m.ai_worker_produced)
                })
                .filter(|&h| {
                    state
                        .unit(Some(h))
                        .is_some_and(|u| u.owner == player && u.alive)
                })
                .take(wanted.saturating_sub(taken + released.len()))
                .collect();
            wood_left.borrow_mut().retain(|h| !more.contains(h));
            released.extend(more);
            for worker in released {
                // With a tree for its town it goes to wood like the others
                // (c-SEA-4: Human builder released at 52.1, 20 records of a
                // wood order); without one, to the mine (c-SEA-1, c-SEA-2).
                // One that carries gold takes no tree of the list (as above).
                let gold = matches!(
                    harvest::carried(&state, worker),
                    Some((harvest::Resource::Gold, _))
                );
                let near = ai_nearest_tree(&state, worker)
                    .filter(|&t| harvest::can_harvest(&state, worker, t));
                let tree = if gold {
                    near
                } else {
                    near.and_then(|_| ai_wood_tree(&mut state, worker))
                };
                if let Some(tree) = tree {
                    state.table.ai_harvest_extra =
                        usize::from(!harvest::wisp_tree(&state, worker, tree)) * 3;
                    table::ai_harvest_reassigning(&mut state, worker);
                    let first = state.table.next_creation();
                    if harvest::order_harvest(&mut state, worker, tree) {
                        // One taking its lumber back is sent on to the hall and stops
                        // there without delivering, as one with a load at a gold call
                        // (c-SEA-4: peasant 41372 at 129.095581, 67505 .. 67498 freed
                        // at 129.265228).
                        if harvest::returning_lumber(&state, worker) {
                            let kept = state.table.entries_created(first + 3, first + 11);
                            harvest::no_delivery(&mut state, worker, kept);
                        }
                        if repeat {
                            table::retain_repeated_harvest_walk(&mut state, worker);
                        }
                        movement::ai_reassigned(&mut state, worker, repeat);
                        wood_workers.borrow_mut().insert(worker);
                        wood_values
                            .borrow_mut()
                            .insert(worker, harvest::Resource::Lumber);
                    } else {
                        state.table.ai_harvest_reassigning = false;
                    }
                    state.table.ai_harvest_extra = 0;
                    continue;
                }
                let Some(mine) = ai_town_mine(&state, player, 0) else {
                    break;
                };
                // One that carries a load is ordered as by a gold call with its
                // load: none of the three, its no-place record kept with the order
                // (c-SEA-2: peasant 12272 at 83.098, 19 records as peon 11051's at
                // 2.1). PROVISIONAL: read on this one.
                let carrying = harvest::carried(&state, worker).is_some();
                state.table.ai_harvest_extra = if carrying { 0 } else { 3 };
                state.table.ai_harvest_no_place = !carrying;
                table::ai_harvest_reassigning(&mut state, worker);
                let first = state.table.next_creation();
                if harvest::order_harvest(&mut state, worker, mine) {
                    // It stops at its drop-off without delivering, as a former
                    // wood worker with a load (c-SEA-2: peasant 12272 at 83.75,
                    // 26192 .. 26185 freed, its walk at 83.78).
                    if carrying {
                        let kept = state.table.entries_created(first + 3, first + 11);
                        harvest::no_delivery(&mut state, worker, kept);
                    }
                    if repeat {
                        table::retain_repeated_harvest_arrival(&mut state, worker);
                        table::retain_repeated_harvest_walk(&mut state, worker);
                    }
                    movement::ai_reassigned(&mut state, worker, repeat);
                    wood_workers.borrow_mut().insert(worker);
                    wood_values
                        .borrow_mut()
                        .insert(worker, harvest::Resource::Lumber);
                } else {
                    state.table.ai_harvest_reassigning = false;
                }
                state.table.ai_harvest_no_place = false;
                state.table.ai_harvest_extra = 0;
            }
            Ok(None)
        }),
    );
    let captains = state.clone();
    add(
        "native CreateCaptains takes nothing returns nothing",
        Rc::new(move |_, _| {
            let mut state = captains.borrow_mut();
            let tick = state.table.now;
            state.table.take_n(tick, 18, "CreateCaptains");
            Ok(None)
        }),
    );
}

// `rustfmt` wraps short native bodies in braces inside the `native!` calls.
#[allow(unused_braces)]
fn register_natives(
    natives: &mut Natives,
    state: &Rc<RefCell<State>>,
    program: &Program,
    ai: Option<Rc<RefCell<AiEngine>>>,
) {
    // Natives that resolve trigger strings get their arguments resolved.
    let shared = state.clone();
    let mut add = |declaration: &str, f: NativeFn| {
        let f = if RESOLVING_NATIVES.contains(&players::native_name(declaration)) {
            players::resolving(f, shared.clone())
        } else {
            f
        };
        // SPEC-0008: a native returning a string, called in `config`, keeps
        // the map from starting.
        let f = if declaration.trim_end().ends_with("returns string") {
            players::noting_config(f, shared.clone())
        } else {
            f
        };
        // The objects of the engine's table it takes (SPEC-0024).
        let objects = table::native_objects(players::native_name(declaration));
        let f: NativeFn = if objects > 0 {
            let state = shared.clone();
            let tag: &'static str = Box::leak(
                players::native_name(declaration)
                    .to_string()
                    .into_boxed_str(),
            );
            Rc::new(move |vm: &mut Vm, args: &[Value]| {
                let mut made_now: Vec<u32> = Vec::new();
                {
                    let mut s = state.borrow_mut();
                    let tick = s.table.now;
                    // A timer started before takes none when started again
                    // (c-SAK-1: the 120 s timer of the map start, started
                    // again in its callback at 120.05 s).
                    let again = tag == "TimerStart"
                        && match args.first() {
                            Some(Value::Handle(Some(h))) => !s.timers_started.insert(*h),
                            _ => false,
                        };
                    if !again {
                        let made = s.table.take_n(tick, objects, tag);
                        made_now = made.clone();
                        // A unit event registration goes with its trigger
                        // (`DestroyTrigger`).
                        if tag == "TriggerRegisterUnitEvent"
                            && let Some(Value::Handle(Some(t))) = args.first()
                        {
                            s.table
                                .trigger_regs
                                .entry(*t)
                                .or_default()
                                .extend(made.iter().copied());
                        }
                        // A started timer's object goes with it (`DestroyTimer`).
                        if tag == "TimerStart"
                            && let Some(Value::Handle(Some(t))) = args.first()
                            && let Some(&e) = made.first()
                        {
                            s.table.timer_starts.insert(*t, e);
                        }
                        if tag == "TriggerExecute" && s.ticks == 0 {
                            s.table.executed.extend(made.first().copied());
                        }
                        if matches!(
                            tag,
                            "CreateGroup"
                                | "Location"
                                | "GetUnitLoc"
                                | "GetStartLocationLoc"
                                | "CreateTimer"
                        ) {
                            s.table.group_made = made.first().copied();
                        }
                        // A game-state event registration's second goes at the start
                        // of play (c-SCC-1: 9994, `table::play_started`).
                        if tag == "TriggerRegisterGameStateEvent" && s.ticks == 0 {
                            s.table.play_frees.0.push(made[1]);
                        }
                    }
                }
                let result = f(vm, args);
                // A trigger's objects go with it (`DestroyTrigger`).
                if tag == "CreateTrigger"
                    && let Ok(Some(Value::Handle(Some(t)))) = &result
                {
                    state
                        .borrow_mut()
                        .table
                        .trigger_objects
                        .insert(*t, made_now.clone());
                }
                // A group's or a location's object goes with it (`DestroyGroup`,
                // `RemoveLocation`).
                if matches!(
                    tag,
                    "CreateGroup"
                        | "Location"
                        | "GetUnitLoc"
                        | "GetStartLocationLoc"
                        | "CreateTimer"
                ) && let Ok(Some(Value::Handle(Some(g)))) = &result
                {
                    let mut s = state.borrow_mut();
                    if let Some(e) = s.table.group_made.take() {
                        s.table.group_objects.insert(*g, e);
                    }
                }
                result
            })
        } else {
            f
        };
        // Each call is counted, for the table's log.
        let counted = shared.clone();
        let name: &'static str = Box::leak(
            players::native_name(declaration)
                .to_string()
                .into_boxed_str(),
        );
        let f: NativeFn = Rc::new(move |vm: &mut Vm, args: &[Value]| {
            let mut s = counted.borrow_mut();
            s.table.call += 1;
            s.table.call_name = name;
            if s.table.log.is_some() {
                s.table.call_log.push(name);
            }
            table::first_call(&mut s, name);
            drop(s);
            f(vm, args)
        });
        natives.register(declaration, f);
    };

    // Timers (SPEC-0002).
    native!(
        add,
        state,
        "native CreateTimer takes nothing returns timer",
        |vm, state, args| {
            let handle = state.borrow_mut().create(Object::Timer(Timer::default()));
            Ok(Some(Value::Handle(Some(handle))))
        }
    );
    native!(
        add,
        state,
        "native DestroyTimer takes timer whichTimer returns nothing",
        |vm, state, args| {
            if let Some(handle) = handle(&args[0]) {
                let mut state = state.borrow_mut();
                // Its objects go 0.0001 s later: its making's, then its start's
                // (c-SCC-1: 10032, 10033 at 0.0101, hub #15).
                if let Some(e) = state.table.group_objects.remove(&handle) {
                    state.table.defer(e, "timer");
                }
                if let Some(e) = state.table.timer_starts.remove(&handle) {
                    state.table.defer(e, "timer start");
                }
                state.stop_timer(handle);
                state.objects.remove(&handle);
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native TimerStart takes timer whichTimer, real timeout, boolean periodic, code handlerFunc returns nothing",
        |vm, state, args| {
            let Some(h) = handle(&args[0]) else {
                return Ok(None);
            };
            let mut state = state.borrow_mut();
            state.stop_timer(h);
            let Some(timer) = state.timer(Some(h)) else {
                return Ok(None);
            };
            timer.timeout = raise_timeout(real(&args[1]));
            timer.periodic = args[2] == Value::Boolean(true);
            timer.callback = code(&args[3]);
            state.start_timer(h, real(&args[1]));
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native TimerGetRemaining takes timer whichTimer returns real",
        |vm, state, args| {
            Ok(Some(Value::Real(
                state.borrow_mut().remaining(handle(&args[0])),
            )))
        }
    );
    native!(
        add,
        state,
        "native TimerGetElapsed takes timer whichTimer returns real",
        |vm, state, args| {
            Ok(Some(Value::Real(
                state.borrow_mut().elapsed(handle(&args[0])),
            )))
        }
    );
    native!(
        add,
        state,
        "native TimerGetTimeout takes timer whichTimer returns real",
        |vm, state, args| {
            Ok(Some(Value::Real(
                state
                    .borrow_mut()
                    .timer(handle(&args[0]))
                    .map_or(0, |t| t.timeout),
            )))
        }
    );
    native!(
        add,
        state,
        "native PauseTimer takes timer whichTimer returns nothing",
        |vm, state, args| {
            let Some(h) = handle(&args[0]) else {
                return Ok(None);
            };
            let mut state = state.borrow_mut();
            if state.timer(Some(h)).is_some_and(|t| t.queued.is_some()) {
                let remaining = state.remaining(Some(h));
                state.stop_timer(h);
                if let Some(timer) = state.timer(Some(h)) {
                    timer.paused = Some(remaining);
                }
            } else if let Some(timer) = state.timer(Some(h))
                && timer.periodic
                && timer.paused.is_none()
            {
                // Inside its own callback a periodic timer does not start
                // again (c-CH1: MV_Tick paused at mv_t 800 counted no more).
                // PROVISIONAL: a resume runs a full period.
                timer.paused = Some(timer.timeout);
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native ResumeTimer takes timer whichTimer returns nothing",
        |vm, state, args| {
            let Some(h) = handle(&args[0]) else {
                return Ok(None);
            };
            let mut state = state.borrow_mut();
            if let Some(remaining) = state.timer(Some(h)).and_then(|t| t.paused) {
                state.start_timer(h, remaining);
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native GetExpiredTimer takes nothing returns timer",
        |vm, state, args| { Ok(Some(Value::Handle(state.borrow().context.expired_timer))) }
    );

    // Threads (SPEC-0005).
    native!(
        add,
        state,
        "native TriggerSleepAction takes real timeout returns nothing",
        |vm, state, args| {
            vm.sleep(real(&args[0]));
            Ok(None)
        }
    );
    // Script functions by name, with whether they take parameters.
    let functions: HashMap<String, (usize, bool)> = program
        .functions
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.native)
        .map(|(i, f)| (f.name.clone(), (i, !f.parameters.is_empty())))
        .collect();
    native!(
        add,
        state,
        "native ExecuteFunc takes string funcName returns nothing",
        |vm, state, args| {
            // SPEC-0006: the name is case-sensitive, an unknown name does
            // nothing, and a returned value is discarded. PROVISIONAL: a
            // function with parameters ends the caller (the game showed no
            // further output).
            match string(&args[0]).and_then(|name| functions.get(name)) {
                Some(&(_, true)) => Err(vm.fail("ExecuteFunc of a function with parameters")),
                Some(&(function, false)) => {
                    let context = state.borrow().context;
                    run_new_thread(vm, state, function, context, true);
                    Ok(None)
                }
                None => Ok(None),
            }
        }
    );

    // Triggers.
    native!(
        add,
        state,
        "native CreateTrigger takes nothing returns trigger",
        |vm, state, args| {
            let trigger = Trigger {
                enabled: true,
                actions: Vec::new(),
                conditions: Vec::new(),
            };
            Ok(Some(Value::Handle(Some(
                state.borrow_mut().create(Object::Trigger(trigger)),
            ))))
        }
    );
    native!(
        add,
        state,
        "native DestroyTrigger takes trigger whichTrigger returns nothing",
        |vm, state, args| {
            if let Some(h) = handle(&args[0]) {
                let mut s = state.borrow_mut();
                s.objects.remove(&h);
                // Its objects at the end of the tick, the last first, its
                // unit event registrations 0.0001 s later (c-SEA-4: creep
                // 35748's drop trigger, 35781 .. 35779, then 35782, 35783 at
                // 177.569962).
                for e in s
                    .table
                    .trigger_objects
                    .remove(&h)
                    .unwrap_or_default()
                    .into_iter()
                    .rev()
                {
                    s.table.defer(e, "DestroyTrigger");
                }
                let later =
                    ow3_math::add(s.event_time.unwrap_or_else(|| s.timers.time()), 0x38D1_B717);
                for e in s.table.trigger_regs.remove(&h).unwrap_or_default() {
                    s.table.free_at_q(later, e, "DestroyTrigger");
                }
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native TriggerAddAction takes trigger whichTrigger, code actionFunc returns triggeraction",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            // Its object, and one more the first time its function is used
            // as an action (c-SCC-1: MeleeGrantHeroItems' one function for
            // every player, 2 then 1, hub #15).
            let first = code(&args[1]).is_some_and(|f| state.action_codes.insert(f));
            let tick = state.table.now;
            state
                .table
                .take_n(tick, 1 + usize::from(first), "TriggerAddAction");
            if let (Some(trigger), Some(f)) = (state.trigger(handle(&args[0])), code(&args[1])) {
                trigger.actions.push(f);
            }
            Ok(Some(Value::Handle(Some(
                state.create(Object::TriggerAction),
            ))))
        }
    );
    native!(
        add,
        state,
        "native TriggerAddCondition takes trigger whichTrigger, boolexpr condition returns triggercondition",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            let condition = handle(&args[1])
                .filter(|h| matches!(state.objects.get(h), Some(Object::BoolExpr(_))));
            if let (Some(trigger), Some(c)) = (state.trigger(handle(&args[0])), condition) {
                trigger.conditions.push(c);
            }
            Ok(Some(Value::Handle(Some(
                state.create(Object::TriggerCondition),
            ))))
        }
    );
    // The same function gives the same boolexpr, through either native
    // (SPEC-0006). PROVISIONAL: after `DestroyBoolExpr` a new one is made.
    for declaration in [
        "native Condition takes code func returns conditionfunc",
        "native Filter takes code func returns filterfunc",
    ] {
        native!(add, state, declaration, |vm, state, args| {
            let Some(function) = code(&args[0]) else {
                return Ok(Some(Value::Handle(None)));
            };
            let mut state = state.borrow_mut();
            let existing = state
                .conditions
                .get(&function)
                .copied()
                .filter(|h| matches!(state.objects.get(h), Some(Object::BoolExpr(_))));
            let h = existing.unwrap_or_else(|| {
                let h = state.create(Object::BoolExpr(BoolExpr::Function(function)));
                state.conditions.insert(function, h);
                h
            });
            Ok(Some(Value::Handle(Some(h))))
        });
    }
    native!(
        add,
        state,
        "native TriggerRegisterTimerEvent takes trigger whichTrigger, real timeout, boolean periodic returns event",
        |vm, state, args| {
            let Some(trigger) = handle(&args[0]) else {
                return Ok(None);
            };
            let mut state = state.borrow_mut();
            let timer = Timer {
                timeout: raise_timeout(real(&args[1])),
                periodic: args[2] == Value::Boolean(true),
                fires_trigger: Some(trigger),
                ..Timer::default()
            };
            let h = state.create(Object::Timer(timer));
            state.start_timer(h, real(&args[1]));
            Ok(Some(Value::Handle(Some(state.create(Object::Event)))))
        }
    );
    native!(
        add,
        state,
        "native TriggerExecute takes trigger whichTrigger returns nothing",
        |vm, state, args| {
            if let Some(trigger) = handle(&args[0]) {
                let base = state.borrow().context;
                execute_trigger(vm, state, trigger, base);
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native TriggerEvaluate takes trigger whichTrigger returns boolean",
        |vm, state, args| {
            let result = handle(&args[0]).is_some_and(|trigger| {
                let base = state.borrow().context;
                evaluate_trigger(vm, state, trigger, base)
            });
            Ok(Some(Value::Boolean(result)))
        }
    );
    native!(
        add,
        state,
        "constant native GetTriggeringTrigger takes nothing returns trigger",
        |vm, state, args| {
            Ok(Some(Value::Handle(
                state.borrow().context.triggering_trigger,
            )))
        }
    );
    for (declaration, enabled) in [
        (
            "native EnableTrigger takes trigger whichTrigger returns nothing",
            true,
        ),
        (
            "native DisableTrigger takes trigger whichTrigger returns nothing",
            false,
        ),
    ] {
        native!(add, state, declaration, |vm, state, args| {
            if let Some(trigger) = state.borrow_mut().trigger(handle(&args[0])) {
                trigger.enabled = enabled;
            }
            Ok(None)
        });
    }
    native!(
        add,
        state,
        "native IsTriggerEnabled takes trigger whichTrigger returns boolean",
        |vm, state, args| {
            let enabled = state
                .borrow_mut()
                .trigger(handle(&args[0]))
                .is_some_and(|t| t.enabled);
            Ok(Some(Value::Boolean(enabled)))
        }
    );

    // A `Convert*` value is not an object: its handle id is the integer
    // itself (test B1). This covers every `ConvertX takes integer returns
    // some handle type` native the scripts declare.
    for function in &program.functions {
        if function.native
            && function.name.starts_with("Convert")
            && function.parameters == [Type::Integer]
            && let Some(returns @ Type::Handle(_)) = function.returns
        {
            let declaration = format!(
                "constant native {} takes integer i returns {}",
                function.name,
                program.type_name(returns)
            );
            native!(add, state, &declaration, |vm, state, args| {
                Ok(Some(converted(integer(&args[0]))))
            });
        }
    }

    // Where the camera goes: the point is kept for the viewer, the camera
    // being the local player's (scripts call these inside a test of
    // `GetLocalPlayer`). PROVISIONAL: no spec yet; a pan moves at once.
    for declaration in [
        "native SetCameraPosition takes real x, real y returns nothing",
        "native PanCameraTo takes real x, real y returns nothing",
        "native PanCameraToTimed takes real x, real y, real duration returns nothing",
        "native PanCameraToWithZ takes real x, real y, real zOffsetDest returns nothing",
        "native PanCameraToTimedWithZ takes real x, real y, real zOffsetDest, real duration returns nothing",
    ] {
        native!(add, state, declaration, |vm, state, args| {
            let at = [real(&args[0]), real(&args[1])].map(f32::from_bits);
            let mut state = state.borrow_mut();
            let count = state.camera_target.map_or(0, |(_, n)| n) + 1;
            state.camera_target = Some((at, count));
            Ok(None)
        });
    }
    // Camera bounds, from which Blizzard.j derives the playable area.
    // PROVISIONAL: the bounds are the smallest and largest coordinates of
    // the four points given to `SetCameraBounds` (before that, of the
    // eight values in `war3map.w3i`), and every camera margin is 0, so
    // the playable area is the bounds the map's `main` passes.
    native!(
        add,
        state,
        "native SetCameraBounds takes real x1, real y1, real x2, real y2, real x3, real y3, real x4, real y4 returns nothing",
        |vm, state, args| {
            let values: Vec<u32> = args.iter().map(real).collect();
            state.borrow_mut().camera_bounds = bounds_of(&values);
            Ok(None)
        }
    );
    for (declaration, index) in [
        (
            "constant native GetCameraBoundMinX takes nothing returns real",
            0,
        ),
        (
            "constant native GetCameraBoundMinY takes nothing returns real",
            1,
        ),
        (
            "constant native GetCameraBoundMaxX takes nothing returns real",
            2,
        ),
        (
            "constant native GetCameraBoundMaxY takes nothing returns real",
            3,
        ),
    ] {
        native!(add, state, declaration, |vm, state, args| {
            Ok(Some(Value::Real(state.borrow().camera_bounds[index])))
        });
    }
    native!(
        add,
        state,
        "native GetCameraMargin takes integer whichMargin returns real",
        |vm, state, args| { Ok(Some(Value::Real(0))) }
    );

    // Game speed and pause (SPEC-0002).
    native!(
        add,
        state,
        "native SetGameSpeed takes gamespeed whichspeed returns nothing",
        |vm, state, args| {
            if let Some(index) = handle(&args[0]) {
                state.borrow_mut().clock.speed = Speed::from_index(index as i32);
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "constant native GetGameSpeed takes nothing returns gamespeed",
        |vm, state, args| { Ok(Some(converted(state.borrow().clock.speed.index()))) }
    );
    native!(
        add,
        state,
        "native PauseGame takes boolean flag returns nothing",
        |vm, state, args| {
            state.borrow_mut().clock.paused = args[0] == Value::Boolean(true);
            Ok(None)
        }
    );

    // Players and messages. Texts shown to the local player are recorded;
    // trigger strings in them are resolved (SPEC-0003).
    native!(
        add,
        state,
        "constant native Player takes integer number returns player",
        |vm, state, args| {
            // PROVISIONAL: ids outside the 16 player slots give null.
            let id = integer(&args[0]);
            Ok(Some(Value::Handle(
                (0..16)
                    .contains(&id)
                    .then(|| state.borrow_mut().player_handle(id)),
            )))
        }
    );
    native!(
        add,
        state,
        "constant native GetPlayerId takes player whichPlayer returns integer",
        |vm, state, args| {
            Ok(Some(Value::Integer(
                state.borrow().player_id(handle(&args[0])).unwrap_or(0),
            )))
        }
    );
    for declaration in [
        "native DisplayTimedTextToPlayer takes player toPlayer, real x, real y, real duration, string message returns nothing",
        "native DisplayTextToPlayer takes player toPlayer, real x, real y, string message returns nothing",
    ] {
        native!(add, state, declaration, |vm, state, args| {
            let mut state = state.borrow_mut();
            if state.player_id(handle(&args[0])) == Some(state.setup.local_player) {
                let text = string(args.last().expect("message"))
                    .unwrap_or("")
                    .to_owned();
                state.output.push(text);
            }
            Ok(None)
        });
    }
    native!(
        add,
        state,
        "native Preload takes string filename returns nothing",
        |vm, state, args| {
            let line = string(&args[0]).unwrap_or("").to_owned();
            state.borrow_mut().preload.push(line);
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native GetHandleId takes handle h returns integer",
        |vm, state, args| {
            Ok(Some(Value::Integer(
                handle(&args[0]).map_or(0, |h| h as i32),
            )))
        }
    );

    // Conversions (SPEC-0004, SPEC-0005).
    native!(
        add,
        state,
        "native I2S takes integer i returns string",
        |vm, state, args| { Ok(Some(Value::string(&integer(&args[0]).to_string()))) }
    );
    native!(
        add,
        state,
        "native I2R takes integer i returns real",
        |vm, state, args| { Ok(Some(Value::Real(ow3_math::i2r(integer(&args[0]))))) }
    );
    native!(
        add,
        state,
        "native R2I takes real r returns integer",
        |vm, state, args| { Ok(Some(Value::Integer(ow3_math::r2i(real(&args[0]))))) }
    );
    native!(
        add,
        state,
        "native S2R takes string s returns real",
        |vm, state, args| {
            Ok(Some(Value::Real(ow3_math::s2r(
                string(&args[0]).unwrap_or(""),
            ))))
        }
    );
    native!(
        add,
        state,
        "native S2I takes string s returns integer",
        |vm, state, args| { Ok(Some(Value::Integer(s2i(string(&args[0]).unwrap_or(""))))) }
    );
    // R2S and R2SW as SPEC-0004 describes them.
    native!(
        add,
        state,
        "native R2S takes real r returns string",
        |vm, state, args| { Ok(Some(Value::string(&ow3_math::r2sw(real(&args[0]), 0, 3)))) }
    );
    native!(
        add,
        state,
        "native R2SW takes real r, integer width, integer precision returns string",
        |vm, state, args| {
            let text = ow3_math::r2sw(real(&args[0]), integer(&args[1]), integer(&args[2]));
            Ok(Some(Value::string(&text)))
        }
    );
    native!(
        add,
        state,
        "native StringLength takes string s returns integer",
        |vm, state, args| {
            Ok(Some(Value::Integer(
                string(&args[0]).map_or(0, str::len) as i32
            )))
        }
    );
    // SPEC-0005: byte positions; an end before the start or past the end
    // reads to the end, and a start at or past the end gives "". A
    // negative start reads memory before the string in the game; it is
    // taken as 0. A cut inside a multi-byte character gives half of it in
    // the game; here such bytes become U+FFFD, since strings are UTF-8.
    native!(
        add,
        state,
        "native SubString takes string source, integer start, integer end returns string",
        |vm, state, args| {
            let bytes = string(&args[0]).unwrap_or("").as_bytes();
            let n = bytes.len();
            let start = integer(&args[1]).max(0) as usize;
            if start >= n {
                return Ok(Some(Value::string("")));
            }
            let end = integer(&args[2]);
            let end = if end < start as i32 {
                n
            } else {
                (end as usize).min(n)
            };
            Ok(Some(Value::string(&String::from_utf8_lossy(
                &bytes[start..end],
            ))))
        }
    );
    // SPEC-0005: only ASCII letters change.
    native!(
        add,
        state,
        "native StringCase takes string source, boolean upper returns string",
        |vm, state, args| {
            let Some(source) = string(&args[0]) else {
                return Ok(Some(Value::String(None)));
            };
            Ok(Some(Value::string(&if args[1] == Value::Boolean(true) {
                source.to_ascii_uppercase()
            } else {
                source.to_ascii_lowercase()
            })))
        }
    );

    native!(
        add,
        state,
        "native GetRandomInt takes integer lowBound, integer highBound returns integer",
        |vm, state, args| {
            let value = state
                .borrow_mut()
                .random
                .integer(integer(&args[0]), integer(&args[1]));
            Ok(Some(Value::Integer(value)))
        }
    );
    native!(
        add,
        state,
        "native GetRandomReal takes real lowBound, real highBound returns real",
        |vm, state, args| {
            let value = state
                .borrow_mut()
                .random
                .real(real(&args[0]), real(&args[1]));
            Ok(Some(Value::Real(value)))
        }
    );
    // StartMeleeAI creates an isolated player-bound script VM and runs its
    // `main` synchronously to the first Sleep. Its world natives share this
    // state and generator with the map and the other AI contexts (c-SEA-1,
    // hub #15).
    native!(
        add,
        state,
        "native StartMeleeAI takes player num, string script returns nothing",
        |vm, state, args| {
            let player = {
                let mut state = state.borrow_mut();
                let player = state.player_id(handle(&args[0]));
                let tick = state.table.now;
                state.table.take(tick, "StartMeleeAI");
                if let Some(player) = player {
                    town_markers(&mut state, player);
                }
                player
            };
            // Its `MeleeDifficulty` is the slot's (c-SEA-4: normal, 2).
            let difficulty = player
                .and_then(|p| {
                    state
                        .borrow()
                        .setup
                        .slots
                        .get(p as usize)
                        .map(|s| s.difficulty)
                })
                .unwrap_or(2);
            if let (Some(ai), Some(player), Some(script)) = (ai.as_ref(), player, string(&args[1]))
                && let Err(error) = ai.borrow_mut().start(state, player, difficulty, script)
            {
                return Err(vm.fail(error.0));
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native RecycleGuardPosition takes unit hUnit returns nothing",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            if let Some(h) = handle(&args[0]) {
                table::guard_position_recycled(&mut state, h);
            }
            Ok(None)
        }
    );
    // The light of the day (SPEC-0017).
    native!(
        add,
        state,
        "native SetDayNightModels takes string terrainDNCFile, string unitDNCFile returns nothing",
        |vm, state, args| {
            let terrain = string(&args[0]).unwrap_or_default().to_owned();
            let unit = string(&args[1]).unwrap_or_default().to_owned();
            state.borrow_mut().day_night_models = Some((terrain, unit));
            Ok(None)
        }
    );
    // The fog of the terrain (SPEC-0017, "Terrain fog").
    native!(
        add,
        state,
        "native SetTerrainFogEx takes integer style, real zstart, real zend, real density, real red, real green, real blue returns nothing",
        |vm, state, args| {
            let r = |i: usize| f32::from_bits(real(&args[i]));
            state.borrow_mut().terrain_fog = Some(TerrainFog {
                style: integer(&args[0]),
                start: r(1),
                end: r(2),
                density: r(3),
                color: [r(4), r(5), r(6)],
            });
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native SetRandomSeed takes integer seed returns nothing",
        |vm, state, args| {
            let (script, game) = Random::reseed(integer(&args[0]) as u32);
            let mut state = state.borrow_mut();
            state.random = script;
            state.game_random = game;
            Ok(None)
        }
    );

    // Math natives (SPEC-0011), bit for bit.
    type Unary = fn(u32) -> u32;
    let unary: [(&str, Unary); 9] = [
        (
            "native Deg2Rad takes real degrees returns real",
            ow3_math::natives::deg2rad,
        ),
        (
            "native Rad2Deg takes real radians returns real",
            ow3_math::natives::rad2deg,
        ),
        (
            "native Sin takes real radians returns real",
            ow3_math::natives::sin,
        ),
        (
            "native Cos takes real radians returns real",
            ow3_math::natives::cos,
        ),
        (
            "native Tan takes real radians returns real",
            ow3_math::natives::tan,
        ),
        (
            "native Asin takes real y returns real",
            ow3_math::natives::asin,
        ),
        (
            "native Acos takes real x returns real",
            ow3_math::natives::acos,
        ),
        (
            "native Atan takes real x returns real",
            ow3_math::natives::atan,
        ),
        (
            "native SquareRoot takes real x returns real",
            ow3_math::natives::square_root,
        ),
    ];
    for (declaration, f) in unary {
        native!(add, state, declaration, |vm, state, args| {
            Ok(Some(Value::Real(f(real(&args[0])))))
        });
    }
    native!(
        add,
        state,
        "native Atan2 takes real y, real x returns real",
        |vm, state, args| {
            Ok(Some(Value::Real(ow3_math::natives::atan2(
                real(&args[0]),
                real(&args[1]),
            ))))
        }
    );
    native!(
        add,
        state,
        "native Pow takes real x, real power returns real",
        |vm, state, args| {
            Ok(Some(Value::Real(ow3_math::natives::pow(
                real(&args[0]),
                real(&args[1]),
            ))))
        }
    );

    enumerate::register(&mut add, state);
    players::register(&mut add, state);
    widgets::register(&mut add, state);
    regions::register(&mut add, state);
    blight::register(&mut add, state);
    heroes::register(&mut add, state);

    movement::register(&mut add, state);
    fog::register(&mut add, state);
    boards::register(&mut add, state);

    // PROVISIONAL: natives that make an object the simulation does not
    // model yet (sounds, dialogs, quests, boards, effects and the like)
    // return a new handle instead of null, so that scripts that test the
    // result against null behave as in the game.
    let constructor = |name: &str| {
        name.contains("Create")
            || name.starts_with("Add")
            || name.starts_with("Init")
            || name.starts_with("DialogAdd")
    };
    for function in &program.functions {
        if !function.native
            || !matches!(function.returns, Some(Type::Handle(_)))
            || !constructor(&function.name)
            || natives.contains(&function.name)
        {
            continue;
        }
        let parameters: Vec<String> = function
            .parameters
            .iter()
            .enumerate()
            .map(|(i, &t)| format!("{} a{i}", program.type_name(t)))
            .collect();
        let declaration = format!(
            "native {} takes {} returns {}",
            function.name,
            if parameters.is_empty() {
                "nothing".to_owned()
            } else {
                parameters.join(", ")
            },
            program.type_name(function.returns.expect("checked")),
        );
        let state = state.clone();
        // Counted as the other natives, for the table's log.
        let name: &'static str = Box::leak(function.name.clone().into_boxed_str());
        natives.register(
            &declaration,
            Rc::new(move |_: &mut Vm, _: &[Value]| {
                let mut s = state.borrow_mut();
                s.table.call += 1;
                s.table.call_name = name;
                if s.table.log.is_some() {
                    s.table.call_log.push(name);
                }
                // Its object of the table (c-SCC-1's init, hub #15).
                let objects = table::native_objects(name);
                if objects > 0 {
                    let tick = s.table.now;
                    s.table.take_n(tick, objects, name);
                }
                Ok(Some(Value::Handle(Some(s.create(Object::Opaque)))))
            }),
        );
    }
}

/// `S2I` (SPEC-0005): leading spaces, an optional sign, decimal digits up to
/// the first other character, saturating at the 32-bit limits.
pub fn s2i(text: &str) -> i32 {
    let text = text.trim_start_matches(' ');
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let mut value: i64 = 0;
    for byte in digits.bytes().take_while(u8::is_ascii_digit) {
        value = (value * 10 + i64::from(byte - b'0')).min(i64::from(i32::MAX) + 1);
    }
    let value = if negative { -value } else { value };
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Smallest and largest x and y of points given as `x1, y1, x2, y2, ...`
/// (bit patterns of reals): min x, min y, max x, max y.
fn bounds_of(values: &[u32]) -> [u32; 4] {
    let pick = |axis: usize, smaller: bool| {
        values
            .iter()
            .skip(axis)
            .step_by(2)
            .copied()
            .reduce(|a, b| {
                let b_wins = if smaller {
                    f32::from_bits(b) < f32::from_bits(a)
                } else {
                    f32::from_bits(b) > f32::from_bits(a)
                };
                if b_wins { b } else { a }
            })
            .unwrap_or(0)
    };
    [pick(0, true), pick(1, true), pick(0, false), pick(1, false)]
}

/// Why a map did not start.
#[derive(Debug)]
pub struct StartError(pub String);

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StartError {}

/// The name of an order id, as `OrderId2String` gives it (SPEC-0019).
pub use revive::ORDER_REVIVE;

pub fn order_name(id: i32) -> Option<&'static str> {
    movement::order_name(id)
}

/// The type records every player has from the start (SPEC-0024, "Game sum
/// G"): `hrtt`, `otbk` and `uske`.
pub(super) fn start_records() -> Vec<(i32, [u32; 7])> {
    let id = |c: &[u8; 4]| i32::from_be_bytes(*c);
    vec![
        (id(b"hrtt"), [0, 0, 0, 0, 0, 0, 8]),
        (id(b"otbk"), [0, 0, 0, 0, 0, 0, 8]),
        (id(b"uske"), [25, 0, 0, 0, 0, 0, 8]),
    ]
}

/// Worker `h` in reach of the finished `building` starts to repair it.
fn repair_started(state: &mut State, h: u32, building: u32) {
    table::repair_begun(state, h);
    repair::work_started(state, h, building);
}

/// Helpers on buildings under construction (c-SBZ-1, hub #13): each
/// worker that starts to help makes its objects; a building with its
/// builder at work grows faster by Repair's DataD for each helper, from
/// the helper's start: its life goes on from where it stands at the new
/// rate and its completion is timed again. When its builder leaves it
/// stops growing until a helper takes over, then grows at its plain rate.
///
/// PROVISIONAL: read on one farm and one barracks.
fn power_building(state: &mut State) {
    let clock = state.move_clock;
    for (h, building) in std::mem::take(&mut state.helpers_started) {
        let others = movement::workers_of(state, building)
            .into_iter()
            .any(|w| w != h);
        if movement::finished(state, building) {
            repair_started(state, h, building);
        } else if others {
            table::helper_started(state, h, building);
        }
    }
    let bonus = state
        .data
        .abilities
        .get(&i32::from_be_bytes(*b"Ahrp"))
        .and_then(|a| a.per_level.first())
        .map_or(0, |l| l.data_d);
    let mut changed = Vec::new();
    let mut takeovers = Vec::new();
    let mut retimed = Vec::new();
    for &h in &state.units.clone() {
        let workers = movement::workers_of(state, h);
        let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
            continue;
        };
        let Some(c) = u.construction.as_mut() else {
            continue;
        };
        let now = state.timers.time();
        for &w in &workers {
            if w != c.builder && c.helpers.iter().all(|x| x.0 != w) {
                c.helpers.push((w, now));
            }
        }
        c.helpers.retain(|x| workers.contains(&x.0));
        // Its first builder left: no growth and no payments until a helper
        // takes over at its next 1.0 s timer (hub #13).
        // A builder inside its building (a peon, a wisp) works there
        // (c-SEA-1: the Altar of Storms, peon 11299 inside from 1.5 to its
        // finish at 61.499996).
        // So does a Human AI builder standing at it (`Construction::ai_standing`).
        let builder_works =
            workers.contains(&c.builder) || c.inside == Some(c.builder) || c.ai_standing;
        if c.gone.is_none() && !c.alone && c.tb.is_some() && !builder_works {
            c.gone = Some(now);
        }
        if let Some(gone) = c.gone
            && c.taking.is_none()
            && !builder_works
        {
            let next = f32::from_bits(add(clock, crate::timers::TICK));
            let fire = |since: u32| {
                let mut t = add(since, 0x3F80_0000);
                while f32::from_bits(t) <= f32::from_bits(gone) {
                    t = add(t, 0x3F80_0000);
                }
                t
            };
            let first = c
                .helpers
                .iter()
                .map(|&(w, since)| (w, fire(since)))
                .filter(|&(_, t)| f32::from_bits(t) < next)
                .min_by(|a, b| f32::from_bits(a.1).total_cmp(&f32::from_bits(b.1)));
            if let Some((w, _)) = first {
                takeovers.push((h, w));
            }
        }
        let helpers = if workers.contains(&c.builder) {
            workers.len().saturating_sub(1)
        } else {
            0
        };
        // Its builder gone, it stops growing until a helper takes over
        // (c-SBZ-1: life 422.45 from 19.4977 s, the plain rate again from
        // the takeover at 19.757685).
        let factor = if c.taking.is_some() {
            0x3F80_0000
        } else if c.gone.is_some() {
            0
        } else {
            add(0x3F80_0000, mul(bonus, ow3_math::i2r(helpers as i32)))
        };
        if helpers != c.paying && c.tb.is_some() {
            c.paying = helpers;
            changed.push(h);
        }
        if factor == c.factor || c.tb.is_none() {
            continue;
        }
        c.base = c.grown(clock);
        c.tb = Some(clock);
        c.turns = 0;
        c.factor = factor;
        c.rate = mul(c.base_rate, factor);
        retimed.push((h, c.end(clock)));
    }
    // A helper takes over: its new work order now, the rest one update
    // later (c-SBZ-1: 19.757685 and 19.767683).
    let tick = state.ticks;
    for (h, w) in takeovers {
        let order = table::takeover_started(state);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(c) = u.construction.as_mut()
        {
            c.taking = Some((w, tick + 2, order));
            c.base = c.grown(clock);
            c.tb = Some(clock);
            c.turns = 0;
            c.factor = 0x3F80_0000;
            c.rate = c.base_rate;
            retimed.push((h, c.end(clock)));
        }
    }
    for (h, end) in retimed {
        training::cancel_timer(state, training::EngineTimer::Construction(h));
        if let Some(end) = end {
            training::start_timer(state, end, training::EngineTimer::Construction(h));
        }
    }
    let done: Vec<(u32, u32, u32)> = state
        .units
        .iter()
        .filter_map(|&h| {
            let c = state.unit(Some(h))?.construction.as_ref()?;
            let (w, at, order) = c.taking?;
            (at == tick && c.builder != w).then_some((h, w, order))
        })
        .collect();
    for (h, w, order) in done {
        table::takeover_done(state, w, h, order);
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(c) = u.construction.as_mut()
        {
            c.builder = w;
            c.helpers.retain(|x| x.0 != w);
            c.paying = 0;
        }
    }
    helpers_pay(state, &changed);
}

/// The helpers' payments (c-SBZ-1, hub #13): a building under construction
/// has a gold and a lumber timer, each taking 1 unit of its owner when it
/// fires and starting again at `T / (P x DataC) / (f x h)` (`T` its build
/// time, `P` its price of that resource, `f` its speed, `h` the helpers).
/// At a change of the helpers (`changed`) a resource whose timer is not
/// running or has more than 1.0 s left is paid at once and its timer
/// started again; one with 1.0 s or less runs out first. Without helpers
/// the timers stop.
///
/// The timers count from the end of the tick, the next tick's clock
/// (c-SBZ-1: every gold and lumber change of the log matched).
fn helpers_pay(state: &mut State, changed: &[u32]) {
    let now = add(state.move_clock, crate::timers::TICK);
    let next = f32::from_bits(add(state.move_clock, crate::timers::TICK));
    let share = state
        .data
        .abilities
        .get(&i32::from_be_bytes(*b"Ahrp"))
        .and_then(|a| a.per_level.first())
        .map_or(0, |l| l.data[2]);
    let mut paid: Vec<(i32, usize)> = Vec::new();
    for &h in &state.units.clone() {
        let Some(Object::Unit(u)) = state.objects.get(&h) else {
            continue;
        };
        let Some(c) = u.construction.as_ref() else {
            continue;
        };
        let owner = u.owner;
        let (time, price) = state.data.units.get(&u.type_id).map_or((0, [0, 0]), |t| {
            (t.build_time, [t.gold_cost, t.lumber_cost])
        });
        let (paying, factor, mut pay) = (c.paying, c.factor, c.pay);
        let interval = |k: usize| {
            let per = mul(ow3_math::i2r(price[k]), share);
            let speed = mul(factor, ow3_math::i2r(paying as i32));
            div(div(time, per), speed)
        };
        let change = changed.contains(&h);
        for k in 0..2 {
            if paying == 0 || price[k] == 0 {
                pay[k] = None;
                continue;
            }
            if change && pay[k].is_none_or(|e| f32::from_bits(sub(e, now)) > 1.0) {
                paid.push((owner, k));
                pay[k] = Some(add(now, interval(k)));
            }
            while let Some(e) = pay[k]
                && f32::from_bits(e) < next
            {
                paid.push((owner, k));
                pay[k] = Some(add(e, interval(k)));
            }
        }
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
            && let Some(c) = u.construction.as_mut()
        {
            c.pay = pay;
        }
    }
    // Only while the player has it.
    for (owner, k) in paid {
        let key = (owner, if k == 0 { 1 } else { 2 });
        let have = state.setup.player_states.entry(key).or_default();
        if *have >= 1 {
            *have -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The measured regeneration of SPEC-0013: `(tick, footman life,
    /// paladin life, paladin mana)`.
    fn samples() -> Vec<[u32; 4]> {
        include_str!("../../../specs/SPEC-0013-regen-samples.tsv")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let mut f = l.split('\t');
                let tick = f.next().unwrap().parse().unwrap();
                let mut hex = || u32::from_str_radix(f.next().unwrap().trim(), 16).unwrap();
                [tick, hex(), hex(), hex()]
            })
            .collect()
    }

    /// The world clock of tick `k` (SPEC-0018), from game start.
    fn clock(k: u32) -> u32 {
        (1..k).fold(0, |c, _| add(c, crate::timers::TICK))
    }

    /// The test maps act from about 1 s on (tick 201).
    const START: u32 = 201;

    #[test]
    fn footman_regeneration_matches_samples() {
        // SetUnitState(u, UNIT_STATE_LIFE, 100), 0.25 per second.
        let mut life = Regenerating::full(0x43D2_0000, 0x3E80_0000);
        life.set(0x42C8_0000);
        assert_eq!(life.value(), 0x42C8_0000);
        let samples = samples();
        assert_eq!(samples.len(), 60);
        for [n, footman, _, _] in samples {
            life.advance(clock(START + n - 1), clock(START + n));
            assert_eq!(life.value(), footman, "tick {n}");
        }
    }

    /// A paladin (strength 22, intelligence 17) set to life 100 and mana
    /// 10 as it is created: its regeneration starts 0.0001 s late.
    #[test]
    fn paladin_regeneration_matches_samples() {
        let per_point = 0x3D4C_CCCD;
        let mut life = Regenerating::full(0x4422_8000, add(0x3E80_0000, mul(i2r(22), per_point)));
        let mut mana = Regenerating::full(0x437F_0000, mul(i2r(17), per_point));
        life.delayed = true;
        mana.delayed = true;
        life.set(0x42C8_0000);
        mana.set(0x4120_0000);
        let mut mana_misses = 0;
        for [n, _, paladin_life, paladin_mana] in samples() {
            let (now, next) = (clock(START + n - 1), clock(START + n));
            life.advance(now, next);
            mana.advance(now, next);
            assert_eq!(life.value(), paladin_life, "tick {n}");
            // PROVISIONAL: one unit of the last place off at a few ticks.
            let off = mana.value().abs_diff(paladin_mana);
            assert!(off <= 1, "tick {n}");
            mana_misses += usize::from(off != 0);
        }
        assert!(mana_misses <= 3);
    }

    #[test]
    fn regenerating_limits() {
        let mut mana = Regenerating::full(0x4320_0000, 0x3F80_0000);
        mana.set(0xC2C8_0000);
        assert_eq!(mana.value(), 0);
        mana.set(0x4400_0000);
        assert_eq!(mana.value(), 0x4320_0000);
        mana.set(0x431F_0000);
        for k in 0..1_000 {
            mana.advance(clock(START + k), clock(START + k + 1));
        }
        assert_eq!(mana.value(), 0x4320_0000);
    }
}

/// Whether worker `h` builds a construction with its own work (a Human
/// builder, not one hidden inside it or an Undead one that leaves it).
fn builds(state: &State, h: u32) -> bool {
    state.units.iter().any(|&b| {
        state
            .unit(Some(b))
            .and_then(|u| u.construction.as_ref())
            .is_some_and(|c| c.builder == h && !c.alone && c.inside.is_none())
    })
}

/// The late captain records due in this tick (`State::late_due`).
fn late_records_freed(state: &mut State, before: bool) {
    if before {
        table::home_orders_left(state);
    }
    let tick = state.table.now;
    // The walks of builders that started take their place among the walks the
    // visits free, the newest first (c-SEA-4: peon 42457's 83893, 83892 before
    // murloc 36720's 83860, 83859 at 189.380219); with none freed there they go
    // after the visits (acolyte 33563's 68818, 68817 at 140.062775).
    if let Some(newest) = table::newest_visited_walk(state) {
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.ai_build_followups)
            .into_iter()
            .partition(|(at, _)| *at <= state.ticks);
        state.ai_build_followups = later;
        for e in due.into_iter().flat_map(|(_, entries)| entries) {
            if newest > state.table.creation_of(e) {
                state.table.cluster_due.push(e);
            } else {
                state.table.free(tick, e, "AI build: retained plan");
            }
        }
    }
    if !before {
        for e in std::mem::take(&mut state.table.late_held) {
            state.table.free(tick, e, "AI captain: late record");
        }
    }
    let due = std::mem::take(&mut state.late_due);
    if due.is_empty() {
        return;
    }
    // A walk freed at its cluster's update waits for the newer walks the
    // visits free (`table::cluster_walks_flushed`).
    let newest = if before && movement::cluster_arrives_at_once(state) {
        Some(u32::MAX)
    } else {
        table::newest_visited_walk(state).max(burrow::newest_boarding_walk(state))
    };
    // One held keeps those after it in their order (c-SEA-4: 77226, 75783 after
    // the pairs at 170.030457).
    let mut held = false;
    for e in due {
        if let Some(i) = state.table.late_batched.iter().position(|&w| w == e) {
            state.table.late_batched.remove(i);
            state.table.defer(e, "captain: late record");
            continue;
        }
        // With no walk freed at the visits, those after them wait too
        // (c-SEA-4: 91536, 91535 at 217.611511, after peasant 33135's order).
        if let Some(i) = state.table.cluster_walks.iter().position(|&w| w == e) {
            state.table.cluster_walks.remove(i);
            held |= before && newest.is_none();
            if held || newest.is_some_and(|n| n > state.table.creation_of(e)) {
                state.table.cluster_due.push(e);
                continue;
            }
        }
        if held {
            state.table.late_held.push(e);
            continue;
        }
        state.table.free(tick, e, "AI captain: late record");
    }
}

/// The gold, lumber and time (seconds) of player `player`'s next level of
/// research `id` (`UpgradeData.slk`: the base plus the increment for each
/// level done).
fn upgrade_cost(state: &State, player: i32, id: i32) -> (i32, i32, i32) {
    let level = state
        .upgrade_levels
        .get(&(player, id))
        .copied()
        .unwrap_or(0);
    state.data.upgrades.get(&id).map_or((0, 0, 0), |u| {
        (
            u.gold_base + level * u.gold_mod,
            u.lumber_base + level * u.lumber_mod,
            u.time_base + level * u.time_mod,
        )
    })
}

/// Whether building `b` trains or researches for a melee AI now.
fn ai_producer_busy(state: &State, b: u32) -> bool {
    state.engine_timers.values().any(|t| {
        matches!(t, training::EngineTimer::AiWorker { hall, .. } if *hall == b)
            || matches!(t, training::EngineTimer::AiResearch { building, .. } if *building == b)
    })
}

/// A melee AI's `SetUpgrade`: the next level of research `id` starts at
/// the first of the player's finished buildings that makes it and is
/// idle, paid at once, with six records as a trained unit's (the second,
/// first, sixth and fifth freed, the third and fourth kept) and its type
/// record one in progress (c-SEA-4: Ruac at the Crypt at 155.430817,
/// 73810 .. 73815).
fn start_ai_research(state: &mut State, player: i32, id: i32) -> bool {
    let Some(upgrade) = state.data.upgrades.get(&id).cloned() else {
        return false;
    };
    let level = state
        .upgrade_levels
        .get(&(player, id))
        .copied()
        .unwrap_or(0);
    if level >= upgrade.max_level {
        return false;
    }
    let building = state.units.iter().copied().find(|&b| {
        state.unit(Some(b)).is_some_and(|u| {
            u.owner == player
                && u.alive
                && u.construction.is_none()
                && state
                    .data
                    .units
                    .get(&u.type_id)
                    .is_some_and(|t| t.research_list.contains(&id))
        }) && !ai_producer_busy(state, b)
    });
    let Some(building) = building else {
        return false;
    };
    let (gold, lumber, time) = upgrade_cost(state, player, id);
    let have = |state: &State, k: i32| {
        state
            .setup
            .player_states
            .get(&(player, k))
            .copied()
            .unwrap_or(0)
    };
    if have(state, 1) < gold || have(state, 2) < lumber {
        return false;
    }
    *state.setup.player_states.entry((player, 1)).or_default() -= gold;
    *state.setup.player_states.entry((player, 2)).or_default() -= lumber;
    let tick = state.table.now;
    let made = state.table.take_n(tick, 6, "SetUpgrade");
    for i in [1, 0, 5, 4] {
        state.table.defer_at(tick, made[i], "SetUpgrade");
    }
    widgets::type_record(state, player, id, |q| q[2] += 1);
    let expiry = ow3_math::add(state.move_clock, (time as f32).to_bits());
    training::start_timer(
        state,
        expiry,
        training::EngineTimer::AiResearch {
            owner: player,
            building,
            id,
            records: [made[2], made[3]],
        },
    );
    true
}

/// `GetCreepCamp(min, max, flyers)` of player `player`'s AI (SPEC-0030,
/// "The melee AI's creep targets"): through the creep groups in their
/// order, the nearest one by a high-level path from the attack captain's
/// present place (c-SEA-4: (4966.69, 6440.77) at 232.266037, its group out;
/// its home while it stands there) whose level is within `min` .. `max`, else the nearest below `min`; one too strong caps the
/// distance of those taken at its own + 200. Its first living member.
/// A flying member counts twice and one netted to the ground does not fly; a
/// group hidden whole is skipped.
/// PROVISIONAL: the search is made for a size class 1; of the hidden only
/// those hiding at night are known, and detection is not looked at.
fn ai_creep_camp(state: &mut State, player: i32, min: i32, max: i32, air: bool) -> Option<u32> {
    let at = state
        .ai_captains
        .get(&(player + table::ATTACK_CAPTAIN))
        .copied()?;
    let world = [state.world_bounds[0], state.world_bounds[1]];
    let cells = |p: [u32; 2]| {
        movement::relative(p, world).map(|c| ow3_math::mul(c, (1.0f32 / 32.0).to_bits()))
    };
    let at = state
        .captain_agents
        .get(&(player + table::ATTACK_CAPTAIN))
        .map_or(at, |a| {
            movement::absolute(a.place_at(state.move_clock), world)
        });
    let from = cells(at);
    let clock = state.move_clock;
    let flies = |state: &State, h: u32| {
        state.unit(Some(h)).is_some_and(|u| {
            !u.entries.in_net(f32::from_bits(clock))
                && state.data.units.get(&u.type_id).is_some_and(|t| t.flying)
        })
    };
    let groups = state.creep_groups.clone();
    let Some(grid) = state.grid.as_ref() else {
        return None;
    };
    let (mut limit, mut cap) = (5000u32, 999_999u32);
    let (mut best, mut weak): (Option<(u32, u32)>, Option<(u32, u32)>) = (None, None);
    for group in groups {
        let living: Vec<u32> = group
            .iter()
            .copied()
            .filter(|&h| state.unit(Some(h)).is_some_and(|u| u.alive))
            .collect();
        let Some(&first) = living.first() else {
            continue;
        };
        if living.iter().all(|&h| widgets::hides_at_night(state, h)) {
            continue;
        }
        let Some(goal) = state.unit(Some(first)).map(|u| cells([u.x, u.y])) else {
            continue;
        };
        let found = crate::path::high_level_path_cost(grid, from, goal, 1, limit);
        let Some((iterations, distance)) = found else {
            continue;
        };
        limit = limit.min(iterations + 100);
        if distance > cap {
            continue;
        }
        let level: i32 = living
            .iter()
            .filter_map(|&h| {
                let t = state.data.units.get(&state.unit(Some(h))?.type_id)?;
                Some(if flies(state, h) {
                    2 * t.level
                } else {
                    t.level
                })
            })
            .sum();
        let flying = living.iter().any(|&h| flies(state, h));
        if std::env::var("OW3_CAMP").is_ok() {
            eprintln!(
                "CAMP first {first} n {} level {level} distance {distance} limit {limit} cap {cap}",
                living.len()
            );
        }
        if level > max || (!air && flying) {
            cap = cap.min(distance + 200);
            if best.is_some_and(|(_, d)| d > cap) {
                best = None;
            }
            if weak.is_some_and(|(_, d)| d > cap) {
                weak = None;
            }
            continue;
        }
        let slot = if level < min { &mut weak } else { &mut best };
        if slot.is_none_or(|(_, d)| distance < d) {
            *slot = Some((first, distance));
        }
    }
    best.or(weak).map(|(h, _)| h)
}

/// `AttackMoveKill(target)` of player `player`'s AI (SPEC-0030, "The
/// melee AI's creep targets"): the attack captain takes the unit as its
/// target and its place as its point, and its group is ordered there at
/// once; the same target again changes nothing (c-SEA-4: the Human attack
/// on mud golem 36720 at 157.765961).
/// PROVISIONAL: the members' records are those of the captain's group order.
fn ai_attack_move_kill(state: &mut State, player: i32, target: Option<u32>) {
    let key = player + table::ATTACK_CAPTAIN;
    if state.ai_attack_targets.get(&key) == Some(&target) {
        return;
    }
    state.ai_attack_targets.insert(key, target);
    // Nor a target its captain has taken already (c-SEA-4: the Undead AI on
    // troll 40642 at 183.432590, its captain on it since 183.108261: no group
    // order).
    // PROVISIONAL: read on this one.
    if target.is_some() && state.table.attack_targets.get(&key).copied() == target {
        return;
    }
    let Some(point) = target.and_then(|t| state.unit(Some(t))).map(|u| [u.x, u.y]) else {
        return;
    };
    if let Some(t) = target {
        state.ai_attack_held.insert(key, t);
    }
    if table::captain_called_on_target(state, key) {
        if let Some(t) = target {
            follow::agent_to_unit(state, key, t, point);
        }
        return;
    }
    state.ai_attack_points.insert(key, point);
    attack_group_ordered(state, key, point, None);
}

/// The attack captains' own timers of 1.0 s that expire before queue time
/// `bound`, or in the tick with none (SPEC-0027, "The captain's own agent"):
/// a captain still on the unit of its `AttackMoveKill` forgets it when it is
/// dead or hides, and gives the group order again to the unit's place (c-SEA-4:
/// the Orc captain on nmrm 36371 at 211.998184 and 214.996948, at night).
/// Fog does not count (c-SEA-4: the Human captain keeps nmrm 36720, in fog by
/// day, at 158.0).
/// PROVISIONAL: detection by the captain's player is not looked at.
fn captain_targets_checked(state: &mut State, bound: Option<u32>) {
    // One on the script's unit as its own target has nothing to test (c-SEA-4: the
    // Undead captain, no order at 195.0).
    let own = &state.table.attack_targets;
    state.ai_attack_held.retain(|k, t| own.get(k) != Some(t));
    let end = f32::from_bits(state.step_end);
    let second = end.floor();
    if bound.is_some_and(|b| second >= f32::from_bits(b))
        || state.captain_targets_at == second.to_bits()
    {
        return;
    }
    state.captain_targets_at = second.to_bits();
    // The blight checks of the same time are the older timers (c-SEA-4: ghoul 42830's
    // 119422 before the Undead order of q 298.000000).
    widgets::blight_checks_before(state, Some(second.to_bits() + 1));
    table::captain_groups_weighed(state, second.to_bits());
    base::passed(state, second);
    let held: Vec<(i32, u32)> = state.ai_attack_held.iter().map(|(&k, &t)| (k, t)).collect();
    for (key, target) in held {
        // Nor while its AI knows an enemy at its base (c-SEA-4: the Orc captain
        // keeps nmrm 36371 at 244.999557 .. 248.996246, not at 249.999161).
        if state.captains_retreating.contains(&key)
            || base::keeps_enemy(state, key - table::ATTACK_CAPTAIN)
        {
            continue;
        }
        let alive = state.unit(Some(target)).is_some_and(|u| u.alive);
        if alive && !widgets::hides_at_night(state, target) {
            continue;
        }
        state.ai_attack_targets.remove(&key);
        state.ai_attack_held.remove(&key);
        // On a target of its own it gives its group a step on that one (c-SEA-4: the
        // Undead captain on burrow 41919 at 254.998764, nmrm 36014 asleep, 104577 ..
        // 104586).
        if table::captain_called_on_target(state, key) {
            continue;
        }
        let from = state.table.late_frees.len();
        let point = state.ai_attack_points.get(&key).copied();
        if let Some(point) = point {
            attack_group_ordered(state, key, point, None);
        }
        // Before the updates of the tick, its frees come with them.
        if bound.is_some() {
            let due = state.table.late_frees.split_off(from);
            state.late_due.extend(due.into_iter().map(|(_, e)| e));
        }
    }
    table::captain_targets_timed(state, second.to_bits());
    base::defense_timers(state);
    table::captain_idle_called(state, second.to_bits());
    table::captain_idle_called_home(state, second.to_bits());
}

/// Attack captain `key` orders its group to `point`, with no unit to attack; its
/// whole group with a target taken at queue time `on_target`.
fn attack_group_ordered(state: &mut State, key: i32, point: [u32; 2], on_target: Option<u32>) {
    // The keys of the defense captains are those of their players.
    let player = key % table::ATTACK_CAPTAIN;
    // The agent of a group not ready is left where it is while the AI knows an
    // enemy at its base (SPEC-0027, "The group order on the captain unit";
    // c-SEA-4: the Orc orders of 242.873489, 244.266083 and 245.873489, 101149 ..
    // 101152 the first).
    let placed = !base::keeps_enemy(state, player);
    let from = state.table.late_frees.len();
    let speed = attack_agent_speed(state, key, point);
    if let Some(&home) = state.ai_captains.get(&key) {
        follow::agent_order(state, key, player, home, point, speed);
    }
    // Its moves go at the order's world time (c-SEA-4: ghoul 33702's walk cut
    // at 162.431261, 0.01996 s after its update), also before the tick's step.
    let now = on_target.unwrap_or_else(|| movement::order_clock(state));
    let members: Vec<u32> = state
        .table
        .captain_members
        .get(&key)
        .into_iter()
        .flatten()
        .copied()
        .filter(|&h| state.unit(Some(h)).is_some_and(|u| u.alive))
        .collect();
    // Not those still on their way to the captain from AddAssault (c-SEA-4:
    // the four ghouls sent at 162.431259, the attack order of that tick
    // giving the Crypt Lord and ghouls 33702, 42460 alone).
    // A group ready, all its members counted, is ordered whole.
    let gathered = !members.is_empty()
        && (on_target.is_some()
            || members
                .iter()
                .all(|h| state.table.captain_counted.contains(h)));
    let busy: Vec<u32> = members
        .iter()
        .copied()
        .filter(|&h| key < table::ATTACK_CAPTAIN && movement::attacks_now(state, h))
        .collect();
    let ordered: Vec<u32> = members
        .iter()
        .copied()
        .filter(|h| {
            gathered
                || state
                    .captain_walkers
                    .get(h)
                    .is_none_or(|&r| r == movement::GROUP_CAPTAIN_REACH)
        })
        // Nor, of a defense group, one that attacks: it keeps what it does and takes a
        // record (SPEC-0027, "An attacking member keeps what it does"; c-SEA-4:
        // headhunter 40122's 114756 at 284.116791).
        .filter(|h| !busy.contains(h))
        // Nor, in a group not ready, those on such an order already (SPEC-0027,
        // "When a member gets the order in full"; c-SEA-4: the Orc group from
        // 235.998276 on).
        .filter(|h| {
            gathered
                || state
                    .unit(Some(*h))
                    .and_then(|u| u.movement)
                    .is_none_or(|m| !state.captain_group_walks.contains(&m.given))
        })
        .collect();
    // A group not ready goes to its captain in full, out of its formation
    // (c-SEA-4: the Orc group at 235.264801, a headhunter joining).
    if !gathered {
        state.table.captain_formations.remove(&key);
    }
    for &h in &ordered {
        state.table.ai_captain_moves.retain(|&(_, m)| m != h);
        state.table.ai_captain_moves.push((now, h));
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            u.entries.group_point = Some(point);
        }
    }
    // A group not gathered at its captain: the agent is put by the member
    // nearest the members' mean place, on the first free spot round it, and
    // starts its walk again from there; its first walk goes at the next update
    // (c-SEA-4: the Undead agent put at (9008, 4752) by ghoul 43414 at
    // 162.431259, 75751 .. 75753, its 75703, 75704 freed at 162.441238; the
    // Human one of 157.765961, its group gathered, stays). The members'
    // group goal is then that place (c-SEA-4: the Crypt Lord, 33702 and
    // 42460 laid out round (9008, 4752) at 162.441238).
    let spot = (!gathered && placed)
        .then(|| agent_spot(state, &members))
        .flatten();
    // Only then does the agent lead the group's walk (c-SEA-4: no cap on
    // the Human Blood Mage at 300 in 160.8 .. 161.3, its group gathered at
    // 157.765961).
    if spot.is_some() {
        state.agent_leads.insert(key);
    } else if placed || gathered {
        state.agent_leads.remove(&key);
    }
    if key < table::ATTACK_CAPTAIN {
        state.captain_goal_override.insert(key, point);
    }
    if let Some(spot) = spot {
        state.captain_goal_override.insert(key, spot);
        // Its leader is chosen against the agent's place before it moves
        // (SPEC-0025, "Formation angle and leader").
        let min = [state.world_bounds[0], state.world_bounds[1]];
        state.cluster_lead_goal = state
            .captain_agents
            .get(&key)
            .map(|a| movement::absolute(a.origin, min));
    }
    // The old orders' parts go 0.0001 s later, after the attack group's and
    // the agent's takes (c-SEA-4: 75624 .. 75693, then 75708 .. 75742 at
    // 162.431351, after 75751 .. 75753).
    for e in table::ai_captain_reorders(state, now) {
        state.table.defer(e, "AI captain: order");
    }
    // A member alone on the order of a group not gathered walks on the captain's
    // agent itself, within 0.49 cells (SPEC-0027, "The group order on the
    // captain unit"; c-SEA-4: the Crypt Lord from 201.440140, ghoul 42830 on
    // its Cannibalize meanwhile).
    // Several members keep the places of their group (c-SEA-4: 162.441238), their
    // searches ending where they touch the agent (footmen 42667, 41519 and 43219
    // at 223.788666).
    let free: Vec<u32> = ordered
        .iter()
        .copied()
        .filter(|&h| state.unit(Some(h)).is_some_and(|u| u.casting.is_none()))
        .collect();
    if let (true, &[h]) = (spot.is_some(), free.as_slice()) {
        state
            .captain_walkers
            .insert(h, movement::GROUP_CAPTAIN_REACH);
    } else if spot.is_some() {
        let given: Vec<u64> = free
            .iter()
            .filter_map(|&h| state.unit(Some(h)).and_then(|u| u.movement))
            .map(|m| m.given)
            .filter(|g| state.group_orders.contains(g))
            .collect();
        state.captain_group_walks.extend(given);
    }
    state.captain_goal_override.remove(&key);
    state.cluster_lead_goal = None;
    shops::group_ordered(state, &ordered);
    // With no member to order, the agent's first walk and the cluster group
    // are made all the same (c-SEA-4: the Orc 90684 .. 90687 at 211.264709).
    if ordered.is_empty() && !members.is_empty() {
        table::captain_group_walk(state, key);
    }
    for h in busy {
        table::busy_member_record(state, h);
    }
    let tick = state.table.now;
    let Some(spot) = spot else {
        return;
    };
    state.table.captain_formations.remove(&key);
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let clock = state.move_clock;
    let given = state.orders_given;
    if let Some(agent) = state.captain_agents.get_mut(&key) {
        agent.origin = movement::relative(spot, min);
        agent.since = clock;
        // Its walk is made after its members' (c-SEA-4: stepping before their
        // cluster at 223.788666).
        agent.given = given;
    }
    let helper = state.table.take(tick, "AI captain: agent walk");
    let pair = state.table.take_n(tick, 2, "AI captain: agent walk");
    state.table.free(tick, helper, "AI captain: agent walk");
    let old = state
        .table
        .attack_pairs
        .insert(key, pair)
        .unwrap_or_default();
    let next = movement::next_update_tick(state);
    for &e in old.iter().rev() {
        state.table.late_frees.push((next, e));
        state.table.cluster_walks.push(e);
    }
    // The newest go first (c-SEA-4: 90779, 90778, 90777, 90690, 90689 at
    // 211.998184).
    let mut frees = state.table.late_frees.split_off(from);
    frees.sort_by_key(|&(_, e)| std::cmp::Reverse(state.table.creation_of(e)));
    state.table.late_frees.extend(frees);
}

/// Where an attack captain's agent is put for a group not gathered: the
/// first free spot round the member nearest the members' mean place
/// (c-SEA-4: (8845.01, 4848.56) of the seven Undead members, ghoul 43414
/// at 162.0 from it).
fn agent_spot(state: &State, members: &[u32]) -> Option<[u32; 2]> {
    let places: Vec<[u32; 2]> = members
        .iter()
        .filter_map(|&h| state.unit(Some(h)).map(|u| [u.x, u.y]))
        .collect();
    if places.is_empty() {
        return None;
    }
    let count = i2r(places.len() as i32);
    let mut sum = [0u32; 2];
    for p in &places {
        sum = [add(sum[0], p[0]), add(sum[1], p[1])];
    }
    let centre = [div(sum[0], count), div(sum[1], count)];
    let squared = |h: &u32| {
        state.unit(Some(*h)).map_or(f32::MAX, |u| {
            let (dx, dy) = (sub(centre[0], u.x), sub(centre[1], u.y));
            f32::from_bits(add(mul(dx, dx), mul(dy, dy)))
        })
    };
    let mut nearest: Option<(u32, f32)> = None;
    for h in members {
        let d = squared(h);
        if nearest.is_none_or(|(_, n)| d < n) {
            nearest = Some((*h, d));
        }
    }
    let (near, _) = nearest?;
    let at = state.unit(Some(near)).map(|u| [u.x, u.y])?;
    Some(widgets::agent_place(state, at))
}

/// The speed of attack captain `key`'s own agent walking to `point` at a
/// group order: the members' lowest move speed, scaled by (68 + n) / 92
/// for n members when not all of them are counted at the captain and the
/// point is not its home (SPEC-0027; c-SEA-4: the Undead 270 x 75 / 92 =
/// 220.11 at 162.431259 with 3 of 7 counted, 270 at 163.000; the Human 270
/// at 157.765961, all counted); not on an attack target (270 at
/// 217.500000 with 4 of 7 counted), nor for a
/// defense captain (c-SEA-4: the Orc one at 270 from 254.873489).
pub(super) fn attack_agent_speed(state: &State, key: i32, point: [u32; 2]) -> u32 {
    let members = state.table.captain_members.get(&key);
    let lowest = members
        .into_iter()
        .flatten()
        .filter_map(|&h| state.unit(Some(h)))
        .filter_map(|u| state.data.units.get(&u.type_id))
        .map(|t| t.speed)
        .min_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)))
        .unwrap_or(0);
    let n = members.map_or(0, |m| m.len());
    let ready = members.map_or(0, |m| {
        m.iter()
            .filter(|h| state.table.captain_counted.contains(h))
            .count()
    });
    let home = state.ai_captains.get(&key).copied().unwrap_or(point);
    let away = (f32::from_bits(sub(point[0], home[0]))).abs() > 0.001
        || (f32::from_bits(sub(point[1], home[1]))).abs() > 0.001;
    let targeted = state
        .table
        .attack_targets
        .get(&key)
        .is_some_and(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
    if key >= table::ATTACK_CAPTAIN && ready < n && away && !targeted {
        div(mul(lowest, i2r(68 + n as i32)), i2r(92))
    } else {
        lowest
    }
}
