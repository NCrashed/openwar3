//! Creeps guarding their place (SPEC-0030): the units of the neutral
//! hostile player.
//!
//! A creep's home is the point where it was created. A creep that
//! acquires a target calls the idle creeps within `CreepCallForHelp` of it
//! to the fight. Each creep in a fight has its own guard check, at once
//! and then every 2 s: the first that finds it outside its zone
//! (`GuardDistance` plus its collision size round its home) starts a timer
//! of `GuardReturnTime`, at the end of which it walks home with a `move`
//! order that attacks do not interrupt, and fights again once home.
//! Creeps of a type with `canSleep` sleep from dusk to dawn: they do not
//! acquire, and a hit wakes the creep hit and every sleeping creep within
//! about 832 of it in the same tick.
//!
//! PROVISIONAL: the guard checks go on while the creep is away from home
//! after its fight (a creep that changes its target does not start them
//! again, open question 2); woken creeps do not wake others (question 4);
//! only idle creeps fall asleep at dusk.

use ow3_math::{add, mul, sub};

use super::movement;
use super::{Object, State};

/// `Player(12)`, the neutral hostile player.
pub const CREEPS: i32 = 12;

/// The period of the guard checks (2.0 s).
const CHECK_PERIOD: u32 = 0x4000_0000;
/// The radius in which a hit wakes sleeping creeps (831.5 woke, 833 did
/// not; SPEC-0030).
const WAKE_RADIUS: f32 = 832.0;

/// What a creep keeps beyond other units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Creep {
    /// The queue time of its next guard check, while they go on.
    pub(super) checks_next: Option<u32>,
    /// The queue time its return timer expires.
    pub(super) return_time: Option<u32>,
    /// The order in which the creeps' timers were started: timers with
    /// equal expiries fire in that order (c-RXD-1: 7, 8, 6, 9).
    pub(super) started: u64,
    /// It walks home and does not fight.
    pub(super) returning: bool,
    /// Its move order home has not ended (it may be answering a call):
    /// its acquisition check looks for no target (SPEC-0030).
    pub(super) homebound: bool,
    /// It answered a call on its way home: the walk home lies below the
    /// attack in its order queue, after a move to the target (SPEC-0030).
    pub(super) queued_home: bool,
    /// Woken by a building: its zone checks keep the wake's phase until it
    /// is home again (c-SCA-1, hub #14).
    pub(super) wake_phase: bool,
    /// The attacker it last fled from and the queue time until which it
    /// gets no answer to its hits (10 s from the flight; c-SCA-1, hub #14).
    pub(super) fled_from: Option<(u32, u32)>,
    /// Where its last walk home ended: it walks back there when it loses
    /// its target.
    pub(super) guard: Option<[u32; 2]>,
    /// It sleeps.
    pub(super) sleeping: bool,
    /// The world clock of its next wake check (every 2.0 s from its
    /// creation; hub #14).
    pub(super) wake_check: Option<u32>,
}

impl Creep {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        super::wrap::back_opt(&mut self.checks_next, by);
        super::wrap::back_opt(&mut self.return_time, by);
        super::wrap::back_opt(&mut self.wake_check, by);
        if let Some((_, until)) = &mut self.fled_from {
            super::wrap::back(until, by);
        }
    }
}

/// Whether unit `h` is a creep.
fn is_creep(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| u.owner == CREEPS)
}

/// Whether unit `h` sleeps (`UnitIsSleeping`).
pub(super) fn sleeping(state: &State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| u.creep.sleeping)
}

/// A new unit of `owner` and type `type_id`: a creep of a sleeping type
/// sleeps at night.
pub(super) fn born(state: &State, owner: i32, type_id: i32) -> Creep {
    let sleeps = owner == CREEPS
        && state.night
        && state.data.units.get(&type_id).is_some_and(|t| t.can_sleep);
    Creep {
        sleeping: sleeps,
        wake_check: (owner == CREEPS).then(|| {
            add(
                add(state.move_clock, crate::timers::MIN_TIMEOUT),
                WAKE_EVERY,
            )
        }),
        ..Creep::default()
    }
}

/// 2.0 s, the step of a creep's wake check.
const WAKE_EVERY: u32 = 0x4000_0000;
/// How far a wake check looks for enemy structures (hub #14).
const WAKE_RANGE: f32 = 1500.0;
/// The least level, or else the least acquisition range, of a creep that looks
/// for structures (SPEC-0030).
const WAKE_LEVEL: i32 = 7;
const WAKE_ACQUIRE: f32 = 300.0;

/// The creeps' wake checks due by the end of this tick (c-SCA-1, hub #14):
/// every 2.0 s from its creation a sleeping creep looks for an enemy
/// structure within 1500; the first found wakes it, and it is given an
/// attack-move to its place (851983: its order, record, ten parts, a walk and one
/// more object; the turtle at 6.999731 on the farm under construction).
///
/// Only a creep of level 7 or more, or with an acquisition range in use of 300
/// or more, looks at structures (SPEC-0030, "The structure check"; the trolls
/// of c-SEA-4 at 202.0, level 3 and range 200, do not), and only at those
/// within 1500 of its home as well.
///
/// PROVISIONAL: the tests of the target, of the structure's own attack and of
/// the path, the check of creeps awake, the call for help to its camp and when
/// the last object goes are not done.
pub(super) fn wake_checks(state: &mut State) {
    let end = f32::from_bits(add(state.move_clock, crate::timers::TICK));
    for i in 0..state.units.len() {
        let h = state.units[i];
        while let Some(u) = state.unit(Some(h)).filter(|u| u.alive) {
            let Some(at) = u.creep.wake_check.filter(|&t| f32::from_bits(t) < end) else {
                break;
            };
            let (sleeping, x, y) = (u.creep.sleeping, f32::from_bits(u.x), f32::from_bits(u.y));
            let home = u.home;
            let looks = state.data.units.get(&u.type_id).is_some_and(|t| {
                t.level >= WAKE_LEVEL
                    || f32::from_bits(u.acquire_range.unwrap_or(t.acquire)) >= WAKE_ACQUIRE
            });
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.creep.wake_check = Some(add(at, WAKE_EVERY));
            }
            if !sleeping || !looks {
                continue;
            }
            let found = state.units.iter().copied().find(|&o| {
                state.unit(Some(o)).is_some_and(|b| {
                    let near = |x: f32, y: f32| {
                        let (dx, dy) = (f32::from_bits(b.x) - x, f32::from_bits(b.y) - y);
                        dx * dx + dy * dy <= WAKE_RANGE * WAKE_RANGE
                    };
                    b.alive
                        && b.footprint.is_some()
                        && movement::hostile(state, h, o)
                        && near(x, y)
                        && near(f32::from_bits(home[0]), f32::from_bits(home[1]))
                })
            });
            let Some(building) = found else {
                continue;
            };
            if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                u.creep.sleeping = false;
                // Its acquisition check 0.01 s later takes the nearest enemy
                // (the peasant at 7.009730).
                u.next_acquire = add(at, 0.01f32.to_bits());
                // Its zone checks run every 2.0 s from the wake, hits and fights
                // leaving them in phase (c-SCA-1: 9.000099 .. 25.000099, hub #14).
                u.creep.checks_next = Some(add(at, CHECK_PERIOD));
                u.creep.wake_phase = true;
            }
            state.table_at(at);
            let place = state.unit(Some(building)).map_or([0, 0], |b| [b.x, b.y]);
            if movement::point_order(state, h, "attack", place) {
                super::table::flee_ordered(state, h);
                let tick = state.table.now;
                let part = state.table.take(tick, "creep: woken");
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.entries.engaged = true;
                    u.entries.wake_part = Some(part);
                    u.entries.targeted_order = true;
                }
            }
            state.table.now = state.ticks;
        }
    }
}

/// Dusk came (creeps that attack nothing fall asleep) or dawn (all wake), in
/// one tick, the newest unit first (SPEC-0030, "Who falls asleep"). With the
/// clock having `ran` into it each that falls asleep draws game generator 37
/// once (c-SEA-4: 180 at 200.199966). Those that fell asleep, in that order.
/// PROVISIONAL: no draw where a script set the hour.
pub(super) fn night_changed(state: &mut State, ran: bool) -> Vec<u32> {
    let night = state.night;
    let mut asleep = Vec::new();
    for i in (0..state.units.len()).rev() {
        let h = state.units[i];
        let can_sleep = match state.objects.get(&h) {
            Some(Object::Unit(u)) => {
                u.alive
                    && u.owner == CREEPS
                    && !u.creep.sleeping
                    && super::table::attack_target_of(state, h).is_none()
                    && state
                        .data
                        .units
                        .get(&u.type_id)
                        .is_some_and(|t| t.can_sleep)
            }
            _ => false,
        };
        if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
            if !night {
                u.creep.sleeping = false;
            } else if can_sleep {
                u.creep.sleeping = true;
                asleep.push(h);
            }
        }
    }
    if ran {
        for _ in &asleep {
            state.game_random[super::widgets::SLEEP_DRAW].step();
        }
    }
    asleep
}

/// Creep `h` enters a fight at queue time `at`: its guard checks start
/// again, the first at `at`, also when they already run (c-RXD-1: creep 8,
/// its checks from its acquisition of 6667, its return timer from 7869,
/// giving up at 8869), unless it is on its way home.
pub(super) fn enter_fight(state: &mut State, h: u32, at: u32) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && u.owner == CREEPS
        && !u.creep.returning
        && u.creep.return_time.is_none()
        // The checks of a creep woken by a building keep their phase (c-SCA-1:
        // the turtle, hub #14).
        // PROVISIONAL: read for that creep only; c-RXD-1's restart.
        && !u.creep.wake_phase
    {
        u.creep.checks_next = Some(at);
        state.creep_timers += 1;
        u.creep.started = state.creep_timers;
    }
}

/// `victim` was hit by `attacker`: a sleeping victim wakes, and with it,
/// in this tick, every sleeping creep within the wake radius, which join
/// the fight after it has answered the hit as an idle unit (`State::camp_woken`;
/// c-SEA-4: 35710, then 39916 and 40034 at 219.856842).
pub(super) fn wake_on_hit(state: &mut State, victim: u32) {
    let Some(v) = state.unit(Some(victim)) else {
        return;
    };
    if !v.creep.sleeping {
        return;
    }
    let (x, y) = (f32::from_bits(v.x), f32::from_bits(v.y));
    let others: Vec<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&h| h != victim)
        .filter(|&h| match state.objects.get(&h) {
            Some(Object::Unit(u)) => {
                let (dx, dy) = (f32::from_bits(u.x) - x, f32::from_bits(u.y) - y);
                u.alive
                    && u.owner == CREEPS
                    && u.creep.sleeping
                    && dx * dx + dy * dy <= WAKE_RADIUS * WAKE_RADIUS
            }
            _ => false,
        })
        .collect();
    woken(state, victim);
    state.camp_woken = others;
}

/// Creep `h` wakes: its spells' watches are made again.
pub(super) fn woken(state: &mut State, h: u32) {
    // Its acquisition check 0.01 s on, then every second with a target
    // (SPEC-0030, "What a woken camp does"; c-SEA-4: 39916 and 40034 woken at
    // 219.861588, their checks of 220.871582).
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    state.acquire_starts += 1;
    let seq = state.acquire_starts;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.creep.sleeping = false;
        u.next_acquire = add(now, 0.01f32.to_bits());
        u.acquire_seq = seq;
    }
    super::table::creep_woken(state, h);
    state.ensnare_seen.remove(&h);
    let next = add(state.move_clock, 0.5f32.to_bits());
    state.ensnare_runs.retain(|r| r.0 != h);
    state.ensnare_runs.push((h, next));
}

/// The idle creeps within `CreepCallForHelp` and their collision size of
/// creep `caller`, the caller among them, in the order of their creation,
/// and those in a fight that would leave their target for `enemy`.
fn camp(state: &State, caller: u32, enemy: u32) -> Vec<u32> {
    let Some(c) = state.unit(Some(caller)) else {
        return Vec::new();
    };
    let reach = f32::from_bits(state.combat.creep_call_for_help);
    let (x, y) = (f32::from_bits(c.x), f32::from_bits(c.y));
    state
        .units
        .iter()
        .copied()
        .filter(|&h| match state.objects.get(&h) {
            Some(Object::Unit(u)) => {
                let (dx, dy) = (f32::from_bits(u.x) - x, f32::from_bits(u.y) - y);
                u.alive
                    && u.owner == CREEPS
                    && !u.creep.sleeping
                    // Nor one stunned (c-SAK-1: kobold 10, stunned by the
                    // bolt of 740, took no target at 978).
                    && u.stunned_until.is_none_or(|t| state.ticks >= t)
                    // Creeps on their way home come too, also while their
                    // move order home lasts in a chase (c-RXD-1: creeps 6
                    // and 7 answered creep 8 at 6667).
                    && ((u.attack.is_none()
                        && (u.creep.returning
                            || u.creep.homebound
                            || u.movement.is_none_or(|m| !m.ordered())))
                        // One in a fight that rates the target better
                        // (c-SEA-4: murloc 36720 at 191.979813).
                        || movement::call_takes(state, h, enemy))
                    && may_answer(state, u)
                    // Within the call's radius plus its own collision size
                    // (c-SAK-1: ogre 13's call took kobolds 14 and 15,
                    // 618.5 away).
                    && {
                        let r = reach
                            + state
                                .data
                                .units
                                .get(&u.type_id)
                                .map_or(0.0, |t| f32::from_bits(t.collision));
                        dx * dx + dy * dy <= r * r
                    }
            }
            _ => false,
        })
        .collect()
}

/// Creep `caller` acquired `target`: it enters the fight, and the other
/// living members of its group, in their order of joining, each make a
/// call of their own unless their 0.5 s call timer runs; the idle creeps
/// a call reaches, the member among them, take the target in the order
/// of the grid of SPEC-0019 ("Order of the responders"). Those that come
/// make no call of their own (SPEC-0030, "Creep groups"; c-SAK-1: kobold
/// 8 at 706, both camps in the game's order). Their reaction delays count from `from` on the timer queue
/// (the expiry of the caller's check), or from this tick. Gives the creeps
/// that came, in that order.
pub(super) fn call_for_help(
    state: &mut State,
    caller: u32,
    target: u32,
    from: Option<u32>,
) -> Vec<u32> {
    if !is_creep(state, caller) {
        return Vec::new();
    }
    // The caller's check, or this tick.
    let at = from.unwrap_or(state.move_clock);
    restart_returns(state, caller, at);
    enter_fight(state, caller, at);
    let mut came = Vec::new();
    // Those that came and those that only recorded the target, in order.
    let mut answered = Vec::new();
    let callers: Vec<u32> = group_of(state, caller)
        .into_iter()
        .filter(|&m| m != caller)
        .collect();
    let mut reached = Vec::new();
    let now_q = f32::from_bits(state.event_time.unwrap_or(at));
    for c in callers {
        let Some(cu) = state.unit(Some(c)).filter(|u| u.alive) else {
            continue;
        };
        if now_q < f32::from_bits(cu.call_until) {
            continue;
        }
        if let Some(Object::Unit(cu)) = state.objects.get_mut(&c) {
            cu.call_until = (now_q + movement::CREEP_CALL_COOLDOWN).to_bits();
        }
        let near: Vec<u32> = camp(state, c, target)
            .into_iter()
            .filter(|h| *h != caller && !came.contains(h))
            .collect();
        for h in movement::call_order(state, near) {
            reached.push(h);
            // A creep on its way home comes too (SPEC-0030; c-RXD-1: 6, 7
            // and 9 at 5919).
            set(state, h, |c| c.returning = false);
            // One already chasing takes the new target at once, as a
            // switch (c-RXD-1: creeps 6 and 7 at 6667, turning at 6673).
            // One standing in the backswing of the kill of its target takes
            // nothing from the call (SPEC-0030, "Losing the target in a
            // backswing"; c-RXD-1: creep 9 at 6667). Its acquired-target
            // event fires all the same (SPEC-0019, "During such a
            // backswing"; c-SAK-1: gnoll 17 at 4766).
            let now = state.move_clock;
            if state.unit(Some(h)).is_some_and(|u| {
                f32::from_bits(u.backswing_end) > f32::from_bits(now) && u.guard_return.is_some()
            }) {
                state.record_only.push(h);
                answered.push(h);
                continue;
            }
            // One already attacking that target goes on as it is (c-RXD-1:
            // creep 7 at 6787, on unit 1 since 6667).
            if movement::attack_target(state, h) == Some(target) {
                continue;
            }
            let switching = movement::attacking(state, h) || movement::call_takes(state, h, target);
            let joined = if switching {
                movement::switch_target(state, h, target)
            } else {
                movement::join_fight(state, h, target, from)
            };
            if joined {
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.entries.called = true;
                }
                // A switch while attacking keeps the guard checks running
                // (SPEC-0030, "What restarts the guard checks").
                if !switching {
                    enter_fight(state, h, at);
                }
                came.push(h);
                answered.push(h);
            }
        }
    }
    // The creeps the call reached may cast their spells, after they took
    // the target (SPEC-0047).
    for h in reached {
        consider_spell(state, h, caller, target, from);
    }
    answered
}

/// A call by `caller` reaches every creep of its camp: one whose return is
/// in progress and that stands within `MaxGuardDistance` of its home gets
/// its return timer restarted (SPEC-0030, "Calls restart the return
/// timer"; c-RXD-1: creeps 6 and 7 at 6667, 6763 and 6787, giving up at
/// 7788).
/// A call or a hit reached creep `h` at queue time `at`: a return in
/// progress restarts, within `MaxGuardDistance` of its home (SPEC-0030;
/// c-RZJ-1: ogre 14, restarted by the hits on it, the calls of creeps 9
/// and 10 when hit, and the area calls of Blizzard and of missiles).
pub(super) fn restart_return(state: &mut State, h: u32, at: u32) {
    let far = f32::from_bits(state.combat.max_guard_distance);
    let back = state.combat.guard_return_time;
    // Plus its collision size, as the walk back's distance test (SPEC-0030;
    // c-SAK-1: kobold 19 at 2105).
    let collision = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(0.0, |t| f32::from_bits(t.collision));
    let far = far + collision;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        let (hx, hy) = (
            f32::from_bits(u.x) - f32::from_bits(u.home[0]),
            f32::from_bits(u.y) - f32::from_bits(u.home[1]),
        );
        if u.alive
            && (u.creep.homebound || u.creep.return_time.is_some())
            && hx * hx + hy * hy <= far * far
        {
            u.creep.return_time = Some(add(at, back));
            // Started anew: equal expiries fire in the order of the starts
            // (c-SBV-1: footmen 6 and 7, restarted at 24.019953, sent home
            // in that order at 29.019953).
            state.creep_timers += 1;
            u.creep.started = state.creep_timers;
        }
    }
}

fn restart_returns(state: &mut State, caller: u32, at: u32) {
    let Some(c) = state.unit(Some(caller)) else {
        return;
    };
    let reach = f32::from_bits(state.combat.creep_call_for_help);
    let far = f32::from_bits(state.combat.max_guard_distance);
    let back = state.combat.guard_return_time;
    let (x, y) = (f32::from_bits(c.x), f32::from_bits(c.y));
    for h in state.units.clone() {
        let Some(Object::Unit(u)) = state.objects.get_mut(&h) else {
            continue;
        };
        let (dx, dy) = (f32::from_bits(u.x) - x, f32::from_bits(u.y) - y);
        let (hx, hy) = (
            f32::from_bits(u.x) - f32::from_bits(u.home[0]),
            f32::from_bits(u.y) - f32::from_bits(u.home[1]),
        );
        // The receivers only (SPEC-0030; c-SCA-1: the turtle's own
        // acquisition at 44.303867 left its timer of the hit at 43.35).
        if h != caller
            && u.alive
            && u.owner == CREEPS
            // The return is in progress from the start of its timer until
            // the walk home ends (SPEC-0030; c-RZJ-1: ogre 14, timer from
            // 1436, restarted by the calls after).
            && (u.creep.homebound || u.creep.return_time.is_some())
            && dx * dx + dy * dy <= reach * reach
            && hx * hx + hy * hy <= far * far
        {
            u.creep.return_time = Some(add(at, back));
        }
    }
}

/// The creeps of this tick: guard checks, return timers, creeps home.
pub(super) fn tick(state: &mut State) {
    wake_checks(state);
    let guard = f32::from_bits(state.combat.guard_distance);
    // Timers of the queue: they fire in the tick whose interval holds
    // their expiry (c-RXD-1: the return of tick 4557), equal ones in the
    // order they were started.
    let end = f32::from_bits(add(state.move_clock, crate::timers::TICK));
    let mut units = state.units.clone();
    units.sort_by_key(|&h| {
        state.unit(Some(h)).map_or((u32::MAX, 0), |u| {
            let next = u.creep.return_time.or(u.creep.checks_next);
            (next.unwrap_or(u32::MAX), u.creep.started)
        })
    });
    let mut ended = Vec::new();
    for h in units {
        let Some(Object::Unit(u)) = state.objects.get(&h) else {
            continue;
        };
        let creep = u.creep;
        // A player's unit only while it guards (`guard_start`).
        let guarding = creep.checks_next.is_some()
            || creep.return_time.is_some()
            || creep.returning
            || creep.homebound;
        if !u.alive || (u.owner != CREEPS && !guarding) {
            continue;
        }
        let ordered = u.movement.is_some_and(|m| m.ordered());
        // The move order home ends when the creep stands idle again.
        let idle = !ordered && u.attack.is_none();
        if creep.homebound && idle {
            ended.push(h);
        }
        // The move to its dead target done, the walk home below it comes
        // next. PROVISIONAL: not reached in c-SAK-1.
        if creep.queued_home && idle {
            go_home(state, h);
            continue;
        }
        if creep.returning {
            if !ordered {
                let here = [u.x, u.y];
                set(state, h, |c| {
                    c.returning = false;
                    c.guard = Some(here);
                    c.wake_phase = false;
                });
                // Home again: its acquisition check restarts 0.01 s later
                // (c-RXD-1: creep 8 home in 5917, check in 5919).
                // From the update cycle of its arrival.
                let at = add(state.update_time, movement::AFTER_DEATH);
                if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.next_acquire = at;
                }
            }
            continue;
        }
        if creep.return_time.is_some_and(|t| f32::from_bits(t) <= end) {
            go_home(state, h);
            continue;
        }
        // A guard check: outside the zone, the return timer starts.
        if let Some(e) = creep.checks_next
            && f32::from_bits(e) <= end
        {
            let collision = state
                .data
                .units
                .get(&u.type_id)
                .map_or(0.0, |t| f32::from_bits(t.collision));
            let zone = guard + collision;
            let (dx, dy) = (sub(u.x, u.home[0]), sub(u.y, u.home[1]));
            let away = f32::from_bits(add(mul(dx, dx), mul(dy, dy))) > zone * zone;
            let back = state.combat.guard_return_time;
            set(state, h, |c| {
                if away {
                    c.checks_next = None;
                    c.return_time = Some(add(e, back));
                } else {
                    c.checks_next = Some(add(e, CHECK_PERIOD));
                }
            });
        }
    }
    for h in ended {
        set(state, h, |c| c.homebound = false);
    }
}

fn set(state: &mut State, h: u32, change: impl FnOnce(&mut Creep)) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        change(&mut u.creep);
    }
}

/// Creep `h` gives up its chase and walks home with a `move` order.
fn go_home(state: &mut State, h: u32) {
    let Some((home, at)) = state.unit(Some(h)).map(|u| (u.home, u.creep.return_time)) else {
        return;
    };
    // A flight's kept object goes (c-SCA-1: 1638 at 29.996065, hub #14).
    // PROVISIONAL: its place among the return's frees is not read.
    let part = match state.objects.get_mut(&h) {
        Some(super::Object::Unit(u)) => u.entries.flight_part.take(),
        _ => None,
    };
    if let Some(p) = part {
        state.table.defer(p, "creep flight: kept");
    }
    // The walk home restarts its acquisition check 0.01 s after the
    // return timer (c-RXD-1: creep 6, return at 4557, check at 4559, then
    // every 0.5 s).
    if let Some(t) = at
        && let Some(super::Object::Unit(u)) = state.objects.get_mut(&h)
    {
        u.next_acquire = add(t, movement::AFTER_DEATH);
    }
    // The give-up stops it with a commit first.
    if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
        u.checks_off = false;
    }
    movement::stop_commit(state, h);
    let walks = movement::move_home(state, h, home);
    set(state, h, |c| {
        c.queued_home = false;
        c.return_time = None;
        c.returning = walks;
        c.homebound = walks;
    });
}

/// A creep idle after a stun at queue time `now`: its guard checks start
/// again, and outside its zone its return timer starts (SPEC-0037; c-RZH-1: creep 8 at
/// 1946).
pub(super) fn after_stun(state: &mut State, h: u32, now: u32) {
    let back = state.combat.guard_return_time;
    let guard = f32::from_bits(state.combat.guard_distance);
    let collision = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(0.0, |t| f32::from_bits(t.collision));
    let zone = guard + collision;
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && u.owner == CREEPS
    {
        let (dx, dy) = (sub(u.x, u.home[0]), sub(u.y, u.home[1]));
        let away = f32::from_bits(add(mul(dx, dx), mul(dy, dy))) > zone * zone;
        // Only outside the zone, as at a guard check (c-SBJ-1: kobolds 7
        // and 8 after Impale at 9.92, inside: no return timer; analyst
        // 11-15 06:35).
        if away {
            u.creep.return_time = Some(add(now, back));
        }
        u.creep.checks_next = Some(add(now, CHECK_PERIOD));
    }
}

/// The timer from a creep spell's decision to its order, 0.001 s
/// (SPEC-0047).
const CREEP_SPELL_DELAY: u32 = 0x3A83_126F;

/// How long a creep's spell decision holds the spell, 0.5 s (SPEC-0047).
const DECISION_HOLD: u32 = 0x3F00_0000;

/// Creep spells (SPEC-0047): at a hit on creep `h` or a call for help
/// that reaches it, with `victim` the creep hit or calling and `attacker`
/// the enemy, a creep with Shockwave casts it on the attacker when the
/// spell is ready, no other creep of its player is casting, and at least
/// 3 enemies (2 when the victim is the creep itself, below 400 life)
/// stand nearer the attacker than the spell's area plus their collision,
/// the attacker counted.
///
/// PROVISIONAL: the per-player limit is taken as "no other unit of the
/// player casting" (SPEC-0047, open question 1); the cast range is not
/// checked.
pub(super) fn consider_spell(
    state: &mut State,
    h: u32,
    victim: u32,
    attacker: u32,
    call_q: Option<u32>,
) {
    if !is_creep(state, h) {
        return;
    }
    // A paused creep decides nothing (c-SBL-1: the paused ogre lord, hit to
    // 1.46 life at 10.979 with the hero and the footman near, cast nothing).
    let Some(u) = state.unit(Some(h)).filter(|u| u.alive && !u.paused) else {
        return;
    };
    let owner = u.owner;
    let life = f32::from_bits(u.life.value());
    let shockwave = i32::from_be_bytes(*b"AOsh");
    let Some(ability) = state.data.units.get(&u.type_id).and_then(|t| {
        t.abilities.iter().copied().find(|a| {
            state
                .data
                .abilities
                .get(a)
                .is_some_and(|d| d.code == shockwave)
        })
    }) else {
        return;
    };
    if !super::cast::creep_ready(state, h, ability, 1) {
        return;
    }
    // A decision past readiness puts the spell on a 0.5 s cooldown, cast
    // or not (SPEC-0047, "The decision"; c-RZJ-1: 6029 decided, 6117
    // refused).
    let hold = state.ticks + super::attack::ticks(DECISION_HOLD);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.ready.retain(|&(a, _)| a != ability);
        u.ready.push((ability, hold));
    }
    let busy = state.units.iter().any(|&o| {
        o != h
            && state
                .unit(Some(o))
                .is_some_and(|o| o.alive && o.owner == owner && o.casting.is_some())
    });
    if busy {
        return;
    }
    let Some(at) = state.unit(Some(attacker)).map(|a| [a.x, a.y]) else {
        return;
    };
    let area = state
        .data
        .abilities
        .get(&ability)
        .and_then(|a| a.per_level.first())
        .map_or(0, |n| n.area);
    let count = state
        .units
        .iter()
        .filter(|&&o| {
            let Some(e) = state.unit(Some(o)) else {
                return false;
            };
            // Invulnerable units do not count (SPEC-0047; c-RZJ-1: the
            // shielded Paladin at 6029).
            if !e.alive
                || e.hidden
                || !movement::enemies(state, owner, e.owner)
                || super::cast::invulnerable(state, o)
            {
                return false;
            }
            let collision = state.data.units.get(&e.type_id).map_or(0, |t| t.collision);
            let (dx, dy) = (sub(e.x, at[0]), sub(e.y, at[1]));
            let reach = add(area, collision);
            f32::from_bits(add(mul(dx, dx), mul(dy, dy))) < f32::from_bits(mul(reach, reach))
        })
        .count();
    let threshold = if victim == h && life < 400.0 { 2 } else { 3 };
    if count >= threshold {
        // Ordered by a 0.001 s timer of the creep's computer player from
        // the call's queue time (c-RZJ-1: 3.176711 -> 3.177711).
        let call_q =
            call_q.unwrap_or_else(|| state.event_time.unwrap_or_else(|| state.timers.time()));
        let order_q = add(call_q, CREEP_SPELL_DELAY);
        state.creep_casts.push((h, ability, attacker, order_q));
    }
}

/// The most creeps that join one group (SPEC-0030, "Groups").
const GROUP_SIZE: usize = 12;
/// How near the first living member of a group a creep must be to join it:
/// 26 path cells, CreepCampPathingCellDistance, the 676 of SPEC-0030 being
/// its square; the distance must be below it (c-SAK-1: kobold 14, 800 from
/// kobold 8, joined its group; kobold 15, 854, started another).
const GROUP_REACH: f32 = 26.0 * 32.0;

/// New unit `h` joins a group if it is a creep (SPEC-0030, "Groups"): the
/// nearest group that has had fewer than 12 joiners and whose first living
/// member is within 676 of it, else a new group of its own.
pub(super) fn join_group(state: &mut State, h: u32) {
    let Some(u) = state.unit(Some(h)).filter(|u| u.owner == CREEPS) else {
        return;
    };
    let (x, y) = (f32::from_bits(u.x), f32::from_bits(u.y));
    let mut best: Option<(f32, usize)> = None;
    for (i, group) in state.creep_groups.iter().enumerate() {
        if group.len() >= GROUP_SIZE {
            continue;
        }
        let Some(first) = group
            .iter()
            .find_map(|&m| state.unit(Some(m)).filter(|m| m.alive))
        else {
            continue;
        };
        let (dx, dy) = (f32::from_bits(first.x) - x, f32::from_bits(first.y) - y);
        let distance = dx * dx + dy * dy;
        if distance < GROUP_REACH * GROUP_REACH && best.is_none_or(|(d, _)| distance < d) {
            best = Some((distance, i));
        }
    }
    match best {
        Some((_, i)) => state.creep_groups[i].push(h),
        None => state.creep_groups.push(vec![h]),
    }
}

/// The members of creep `h`'s group, in the order they joined, the dead
/// included.
pub(super) fn group_of(state: &State, h: u32) -> Vec<u32> {
    state
        .creep_groups
        .iter()
        .find(|g| g.contains(&h))
        .cloned()
        .unwrap_or_default()
}

/// Whether creep `u` may answer a call: one whose return is in progress
/// answers only within MaxGuardDistance plus its collision of its home,
/// and not when walking back at 0.6 of its life or less (SPEC-0030;
/// c-SAK-1: gnoll 16, 1089 from home, refused at 2587; ogre 18 answered
/// at 2915). Its return timer running counts as a return in progress
/// (c-SAK-1: ogre 18, 1130 from home on its move to footman 7's point,
/// refused kobold 19's call at 4817).
pub(super) fn may_answer(state: &State, u: &super::Unit) -> bool {
    if !(u.creep.returning || u.creep.homebound || u.creep.return_time.is_some()) {
        return true;
    }
    let home = u.home;
    let collision = state
        .data
        .units
        .get(&u.type_id)
        .map_or(0.0, |t| f32::from_bits(t.collision));
    // From its path agent's position, its last commit (c-SAK-1: kobold
    // 19 at 3557, 1034.5 from home there).
    let at = match u.movement {
        Some(m) => movement::absolute(m.origin, [state.world_bounds[0], state.world_bounds[1]]),
        _ => [u.x, u.y],
    };
    let far = f32::from_bits(state.combat.max_guard_distance) + collision;
    let (hx, hy) = (
        f32::from_bits(at[0]) - f32::from_bits(home[0]),
        f32::from_bits(at[1]) - f32::from_bits(home[1]),
    );
    let weak =
        u.creep.returning && f32::from_bits(u.life.value()) <= 0.6 * f32::from_bits(u.life.max);
    !weak && hx * hx + hy * hy < far * far
}

/// Player's unit `h` took a target from idle at queue time `at` (by a
/// call or a check): it guards the place it stood like a creep, its guard
/// check 2.0 s later, its walk home at the end of the return timer (hub
/// #9, SPEC-0030 "give up"; c-SBV-1: footman 6 answering at 6.799975,
/// out of his zone at 20.649929, sent home at 29.019953).
///
/// PROVISIONAL: read for footmen answering calls.
pub(super) fn guard_start(state: &mut State, h: u32, at: u32) {
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h)
        && u.owner != CREEPS
        && u.creep.return_time.is_none()
        && !u.creep.returning
    {
        u.creep.checks_next = Some(add(at, CHECK_PERIOD));
        state.creep_timers += 1;
        u.creep.started = state.creep_timers;
    }
}

/// The reach of the Ensnare range event (SPEC-0050, "When the creep
/// considers the spell"), from the unit's edge. PROVISIONAL: read between
/// 659.10 and about 790 from the centre (c-SEA-4: ghoul 43329 handed at
/// 710.1 at 185.0); taken as the cast range 500 plus `DataB` 200 and the
/// unit's collision size.
const ENSNARE_REACH: f32 = 700.0;

/// The range events of the creeps' Ensnare, every half second: each creep
/// with it is handed the units new within its reach since the last run,
/// and for the first one that passes, being neutral, its spell ready, the
/// creep attacking and the unit no ally, it is ordered to ensnare it
/// (SPEC-0050; c-SEA-4: troll 40642 on ghoul 42460 at 171.502396).
///
/// The watch of a creep that woke runs every 0.5 s from its waking (c-SEA-4:
/// 35710, 39916, 40034 due at 220.356842); the others at each `whole` half
/// second. An accepted request starts a pause of 1.0 s in which the neutral
/// player refuses all others, which are lost.
/// PROVISIONAL: the pause is that of normal difficulty.
pub(super) fn ensnare_checks(state: &mut State, whole: bool, clock: u32) {
    let mut due: Vec<u32> = Vec::new();
    for run in &mut state.ensnare_runs {
        if f32::from_bits(run.1) <= f32::from_bits(clock) {
            run.1 = add(run.1, 0.5f32.to_bits());
            due.push(run.0);
        }
    }
    if !whole && due.is_empty() {
        return;
    }
    let aens = i32::from_be_bytes(*b"Aens");
    let own = |h: &u32| state.ensnare_runs.iter().any(|r| r.0 == *h);
    let casters: Vec<(u32, i32)> = state
        .units
        .iter()
        .filter(|h| whole && !own(h))
        .chain(&due)
        .filter_map(|&h| {
            let u = state
                .unit(Some(h))
                .filter(|u| u.alive && !u.hidden && !u.creep.sleeping)?;
            let ability = state
                .data
                .units
                .get(&u.type_id)?
                .abilities
                .iter()
                .copied()
                .find(|a| state.data.abilities.get(a).is_some_and(|d| d.code == aens))?;
            Some((h, ability))
        })
        .collect();
    for (h, ability) in casters {
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        let (x, y, owner) = (f32::from_bits(u.x), f32::from_bits(u.y), u.owner);
        // Attacking: its attack has a target, also standing to shoot (c-SEA-4:
        // troll 40642 on ghoul 43329, no walk).
        let attacking = u.attack.is_some()
            || u.movement
                .is_some_and(|m| matches!(m.order, movement::Order::Attack { .. }));
        let near: Vec<u32> = state
            .units
            .iter()
            .copied()
            .filter(|&o| {
                o != h
                    && state.unit(Some(o)).is_some_and(|e| {
                        let (dx, dy) = (f32::from_bits(e.x) - x, f32::from_bits(e.y) - y);
                        let reach = ENSNARE_REACH
                            + state
                                .data
                                .units
                                .get(&e.type_id)
                                .map_or(0.0, |t| f32::from_bits(t.collision));
                        e.alive && !e.hidden && dx * dx + dy * dy < reach * reach
                    })
            })
            .collect();
        let seen = state
            .ensnare_seen
            .insert(h, near.iter().copied().collect())
            .unwrap_or_default();
        // In the order of a call for help backwards: the highest row first, in it
        // the highest column (c-SEA-4: 42460 before 42894 at 171.5).
        for o in movement::call_order(state, near)
            .into_iter()
            .rev()
            .filter(|o| !seen.contains(o))
        {
            if owner < CREEPS || !attacking || !super::cast::creep_ready(state, h, ability, 1) {
                break;
            }
            let other = state.unit(Some(o)).map_or(owner, |e| e.owner);
            if !movement::enemies(state, owner, other) {
                continue;
            }
            // Refused, its other units too: no other creep's either.
            if f32::from_bits(clock) < f32::from_bits(state.ensnare_pause) {
                break;
            }
            state.ensnare_pause = add(clock, 1.0f32.to_bits());
            super::cast::creep_ensnare(state, h, ability, o);
            break;
        }
    }
}
