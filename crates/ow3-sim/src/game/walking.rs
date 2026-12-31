//! The missile that walks: the crypt fiend's web (ability `Aspa`,
//! SPEC-0016, "A missile that walks"). It chases its target as a unit does,
//! over units and buildings, and a second one walks back to the fiend.

use super::State;
use super::follow::{close, to_cells};
use super::movement::{agent_motion, angle, grid64, relative};
use crate::path::{self, Cells};
use ow3_math::{add, mul, sub};

/// The base code of the ability.
const WEB: [u8; 4] = *b"Aspa";
/// Its turn per update and the turn below which it moves.
const TURN: f32 = 0.4;
const PROP_WINDOW: f32 = 1.2;
/// The turn within which it arrives.
const FACED: f32 = 0.2;
/// Its reach with no target's size.
const REACH: u32 = 0x4200_0000;
/// The ticks between the renewals of its goal, counted from its first
/// update, as a chase's.
const RENEW: u64 = 102;
/// The iterations of its local search at most.
const LIMIT: u32 = 700;
/// The ticks after which one that cannot arrive ends (10 s, not seen).
const LONGEST: u64 = 2000;

fn real(bits: u32) -> f32 {
    f32::from_bits(bits)
}

/// A map with nothing in the way.
struct Open((i32, i32));

impl Cells for Open {
    fn free(&self, x: i32, y: i32) -> bool {
        (0..self.0.0).contains(&x) && (0..self.0.1).contains(&y)
    }

    fn size(&self) -> (i32, i32) {
        self.0
    }
}

/// A walk of such a missile: places relative to the map's corner.
#[derive(Clone, Debug, Default)]
struct Walk {
    origin: [u32; 2],
    since: u32,
    velocity: [u32; 2],
    heading: u32,
    speed: u32,
    goal: [u32; 2],
    /// The size class of its target and the reach, in world units.
    class: u8,
    reach: u32,
    /// Its local path in cells and the point aimed at.
    local: Vec<[u32; 2]>,
    target: usize,
    /// The tick of its goal's next renewal (0: before its first update).
    renew_at: u64,
    /// Its path ended beside its target: it arrives once turned, at any distance.
    met: bool,
}

impl Walk {
    /// Its update at `clock`, its target now at `place` (none: gone, the
    /// goal stays). The cells of the target are those round `held`, where it had
    /// its last update (SPEC-0021, "Occupied cells"). Whether it has arrived, and the iterations of a search.
    fn step(
        &mut self,
        clock: u32,
        tick: u64,
        place: Option<[u32; 2]>,
        held: Option<[u32; 2]>,
        size: (i32, i32),
    ) -> (bool, u32) {
        let dt = super::wrap::passed_step(clock, self.since);
        for i in 0..2 {
            self.origin[i] = add(self.origin[i], mul(self.velocity[i], dt));
        }
        self.since = clock;
        if self.renew_at == 0 {
            self.renew_at = tick + RENEW;
        } else if tick >= self.renew_at {
            self.renew_at += RENEW;
            if let Some(place) = place.filter(|&p| grid64(p) != grid64(self.goal)) {
                self.goal = place;
                self.local.clear();
                self.met = false;
            }
        }
        let at = to_cells(self.origin);
        let goal = to_cells(self.goal);
        let d = [
            sub(self.goal[0], self.origin[0]),
            sub(self.goal[1], self.origin[1]),
        ];
        let turn = |heading| real(super::facing::angle_difference(angle(d[0], d[1]), heading));
        if real(add(mul(d[0], d[0]), mul(d[1], d[1]))) <= real(mul(self.reach, self.reach))
            || self.met
        {
            if turn(self.heading).abs() <= FACED {
                self.velocity = [0, 0];
                return (true, 0);
            }
            self.stand();
            return (false, 0);
        }
        let cells = path::occupied_cells(held.map_or(goal, to_cells), self.class);
        let mut iterations = 0;
        if self.local.is_empty() {
            let found = path::local_touching(&Open(size), at, goal, 0, LIMIT, &cells);
            iterations = found.iterations;
            let last = found.points.len().saturating_sub(1);
            self.target = if found.clear { last } else { last.min(1) };
            self.local = found.points;
        }
        // At the end of its path it arrives if its target has a cell round its own, else it
        // searches again at its next update (SPEC-0019; c-SEA-4: marked 81.7 from its goal at
        // 312.883753, not at 310.334181, the target gone). The target's cells ahead of it
        // do not stop it (308.594473).
        let last = self.local.len().saturating_sub(1);
        let near = |p: Option<&[u32; 2]>| p.is_none_or(|&p| close(at, p));
        let ends = self.target == last && near(self.local.get(last));
        if !ends && near(self.local.get(self.target)) {
            self.target += 1;
        }
        let aim = self.local.get(self.target).copied().unwrap_or(goal);
        if ends {
            self.stand();
            let cell = |p: [u32; 2]| p.map(|v| real(v).floor() as i32);
            let [x, y] = cell(at);
            self.met = cells
                .iter()
                .any(|&(cx, cy)| (cx - x).abs() <= 1 && (cy - y).abs() <= 1);
            if !self.met {
                self.local.clear();
            }
            return (false, iterations);
        }
        let world = |c: u32| mul(c, 0x4200_0000);
        (self.velocity, self.heading) = agent_motion(
            self.origin,
            self.velocity,
            self.heading,
            [world(aim[0]), world(aim[1])],
            self.speed,
            TURN.to_bits(),
            PROP_WINDOW.to_bits(),
        );
        (false, iterations)
    }

    /// It stands and turns to its goal.
    fn stand(&mut self) {
        let velocity = std::mem::take(&mut self.velocity);
        (_, self.heading) = agent_motion(
            self.origin,
            velocity,
            self.heading,
            self.goal,
            0,
            TURN.to_bits(),
            PROP_WINDOW.to_bits(),
        );
    }
}

/// The hit a missile carries: `amount` before armor. An evaded one has none.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub(super) attacker: u32,
    pub(super) target: u32,
    pub(super) amount: u32,
    pub(super) attack_type: i32,
}

/// A missile that walks.
#[derive(Clone, Debug)]
pub struct Walking {
    /// The fiend, and the unit the missile walks to.
    fiend: u32,
    target: u32,
    walk: Walk,
    /// On its way back.
    back: bool,
    hit: Option<Hit>,
    /// Its own records in the order they are freed, then its path and
    /// cluster.
    objects: Vec<u32>,
    path: Vec<u32>,
    /// The count of orders given at its launch, and its tick.
    given: u64,
    launched: u64,
    /// The tick of its last update.
    stepped: u64,
    arrived: bool,
}

/// The buff of the web on a unit, which holds the way back until its end.
#[derive(Clone, Debug)]
pub struct Webbed {
    fiend: u32,
    target: u32,
    /// The world clock of its end.
    until: u32,
    record: u32,
}

/// The missiles that walk and what they left.
#[derive(Clone, Debug, Default)]
pub struct Webs {
    missiles: Vec<Walking>,
    buffs: Vec<Webbed>,
    /// The arrivals of this update whose damage is still to be done.
    pub(super) hits: Vec<(Hit, Vec<u32>)>,
}

impl Webs {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        for b in &mut self.buffs {
            super::wrap::back(&mut b.until, by);
        }
    }
}

/// The level numbers of unit `h`'s web, if its type has one.
fn web(state: &State, h: u32) -> Option<crate::data::AbilityLevel> {
    let code = i32::from_be_bytes(WEB);
    let t = state.data.units.get(&state.unit(Some(h))?.type_id)?;
    t.abilities
        .iter()
        .filter_map(|a| state.data.abilities.get(a))
        .find(|a| a.code == code)
        .and_then(|a| a.per_level.first().copied())
}

/// Whether the missiles of unit `h` walk.
pub(super) fn walks(state: &State, h: u32) -> bool {
    web(state, h).is_some()
}

/// `fiend` launches its missile from `from` (world) with `hit`, or with none
/// at `target` who evaded it.
pub(super) fn launched(
    state: &mut State,
    fiend: u32,
    target: u32,
    from: [u32; 2],
    hit: Option<Hit>,
) {
    sent(state, fiend, target, from, hit, false);
}

fn sent(state: &mut State, fiend: u32, target: u32, from: [u32; 2], hit: Option<Hit>, back: bool) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let collision = |h: u32| {
        state
            .unit(Some(h))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(0, |t| t.collision)
    };
    let (size, speed) = (
        collision(target),
        state
            .unit(Some(fiend))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(0, |t| t.missile_speed),
    );
    let Some(to) = super::movement::position_of(state, target) else {
        return;
    };
    let walk = Walk {
        origin: relative(from, min),
        since: state.move_clock,
        speed,
        goal: relative(to, min),
        class: path::size_class(size),
        reach: add(REACH, size),
        ..Walk::default()
    };
    let objects = super::table::missile_launched(state);
    let path = super::table::missile_walk(state);
    let (given, launched) = (state.orders_given, state.ticks);
    state.webs.missiles.push(Walking {
        fiend,
        target,
        walk,
        back,
        hit,
        objects,
        path,
        given,
        launched,
        stepped: 0,
        arrived: false,
    });
}

/// The count of orders of the newest missile whose turn comes in this update before a
/// movement of count `given`.
pub(super) fn next(state: &State, given: Option<u64>) -> Option<u64> {
    if !state.update_now || state.grid.is_none() {
        return None;
    }
    let due = |m: &&Walking| m.stepped != state.ticks && given.is_none_or(|g| g <= m.given);
    state
        .webs
        .missiles
        .iter()
        .filter(due)
        .map(|m| m.given)
        .max()
}

/// The missiles whose turn comes in this update before a movement of count
/// `given` (none: all that are left), the newest first.
pub(super) fn step(state: &mut State, given: Option<u64>) {
    // Units are visited between the updates too.
    if state.webs.missiles.is_empty() || !state.update_now {
        return;
    }
    let tick = state.ticks;
    let Some(size) = state.grid.as_ref().map(Cells::size) else {
        return;
    };
    let mut list = std::mem::take(&mut state.webs.missiles);
    for i in (0..list.len()).rev() {
        let m = &mut list[i];
        if m.stepped == tick || given.is_some_and(|g| g > m.given) {
            continue;
        }
        m.stepped = tick;
        let min = [state.world_bounds[0], state.world_bounds[1]];
        let place = state
            .unit(Some(m.target))
            .filter(|u| u.alive && !u.hidden)
            .map(|u| relative([u.x, u.y], min));
        let held = place.map(|place| {
            let moving = state.unit(Some(m.target)).and_then(|u| u.movement);
            moving.map_or(place, |w| super::movement::held_at(state, m.target, &w))
        });
        let (there, iterations) = m.walk.step(state.move_clock, tick, place, held, size);
        if iterations > 0
            && let Some(owner) = state.unit(Some(m.fiend)).map(|u| u.owner)
        {
            state.budget.used[usize::from((owner & 0xF) as u8)] += iterations;
        }
        if !there && tick < m.launched + LONGEST {
            continue;
        }
        m.arrived = true;
        // Its walk goes at the next update, by its age among those freed there.
        for e in m.path.drain(..) {
            state.table.cluster_walks.push(e);
            state.table.late_frees.push((tick + 6, e));
        }
        let objects = std::mem::take(&mut m.objects);
        match m.hit.filter(|_| there && place.is_some()) {
            Some(hit) => state.webs.hits.push((hit, objects)),
            None => {
                records_go(state, objects);
                if m.back {
                    continue;
                }
                let (fiend, from) = (m.fiend, m.walk.goal);
                let from = [add(from[0], min[0]), add(from[1], min[1])];
                returns(state, fiend, from);
            }
        }
    }
    list.retain(|m| !m.arrived);
    // Those sent back in this update start at the next one.
    for m in &mut state.webs.missiles {
        m.stepped = tick;
    }
    list.append(&mut state.webs.missiles);
    state.webs.missiles = list;
}

/// The missile's own records go, after what its hit gave up (c-SEA-4: 120409 ..
/// 120405 after the captain's old records at 302.055010).
fn records_go(state: &mut State, objects: Vec<u32>) {
    for e in objects {
        state.table.defer(e, "missile");
    }
}

/// The hit of a missile of `fiend` on `target` is done: the buff of the web,
/// or the way back at once from a target it killed.
pub(super) fn hit_done(state: &mut State, fiend: u32, target: u32, objects: Vec<u32>) {
    records_go(state, objects);
    let Some(at) = super::movement::position_of(state, target) else {
        return;
    };
    if !state.unit(Some(target)).is_some_and(|u| u.alive) {
        returns(state, fiend, at);
        return;
    }
    let lasts = web(state, fiend).map_or(0, |n| n.duration);
    let tick = state.table.now;
    let record = state.table.take(tick, "web: buff");
    state.webs.buffs.push(Webbed {
        fiend,
        target,
        until: add(state.move_clock, lasts),
        record,
    });
}

/// The missile goes back to `fiend` from `from`, unless it is dead or more than
/// twice its range away.
fn returns(state: &mut State, fiend: u32, from: [u32; 2]) {
    let Some(u) = state.unit(Some(fiend)).filter(|u| u.alive) else {
        return;
    };
    let (dx, dy) = (sub(u.x, from[0]), sub(u.y, from[1]));
    let far = mul(
        2.0f32.to_bits(),
        super::attack::range_for(state, fiend, None),
    );
    if real(add(mul(dx, dx), mul(dy, dy))) <= real(mul(far, far)) {
        sent(state, fiend, fiend, from, None, true);
    }
}

fn buff_ended(state: &mut State, buff: &Webbed) {
    if let Some(at) = super::movement::position_of(state, buff.target) {
        returns(state, buff.fiend, at);
    }
    state.table.defer(buff.record, "web: buff");
}

/// The webs that end in this tick.
pub(super) fn buffs_due(state: &mut State) {
    let next = add(state.move_clock, crate::timers::TICK);
    let (due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut state.webs.buffs)
        .into_iter()
        .partition(|b| real(b.until) <= real(next));
    state.webs.buffs = kept;
    for b in due {
        buff_ended(state, &b);
    }
}

/// The webs on unit `h` end early (c-SEA-4: by Mirror Image at 304.774806), or
/// with its death.
pub(super) fn buffs_removed(state: &mut State, h: u32) {
    let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut state.webs.buffs)
        .into_iter()
        .partition(|b| b.target == h);
    state.webs.buffs = kept;
    for b in gone {
        buff_ended(state, &b);
    }
}

/// The missiles as a viewer sees them: the fiend, the place, the goal.
pub(super) fn views(state: &State) -> Vec<(u32, [u32; 2], [u32; 2])> {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let world = |p: [u32; 2]| [add(p[0], min[0]), add(p[1], min[1])];
    state
        .webs
        .missiles
        .iter()
        .map(|m| {
            let dt = super::wrap::passed_step(state.move_clock, m.walk.since);
            let at = [0, 1].map(|i| add(m.walk.origin[i], mul(m.walk.velocity[i], dt)));
            (m.fiend, world(at), world(m.walk.goal))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first missile of crypt fiend 39515 at Blademaster 43647 (c-SEA-4,
    /// 301.194912): place, velocity and heading after chosen updates.
    #[test]
    fn walks_as_in_the_game() {
        let rel = |v: f32| (v + 12288.0).to_bits();
        let mut walk = Walk {
            origin: [rel(8335.0), rel(7128.75)],
            since: 1.194912f32.to_bits(),
            speed: 500.0f32.to_bits(),
            goal: [rel(8239.6055), rel(7564.7910)],
            class: path::size_class(32.0f32.to_bits()),
            reach: 64.0f32.to_bits(),
            ..Walk::default()
        };
        let rows = [
            (1, [0x4421_1e00, 0x4417_b180], 0x3ecc_cccd),
            (3, [0x4421_1e00, 0x4417_b180], 0x3f99_9999),
            (4, [0x4421_28de, 0x4417_cd76], 0x3fcc_ccac),
            (5, [0x4421_27fd, 0x4417_eb72], 0x3fe1_e137),
            (7, [0x4421_1c6d, 0x4418_2652], 0x3fe1_e104),
            (27, [0x4420_a8d1, 0x441a_7312], 0x3fe1_dd13),
            (28, [0x4420_a30a, 0x441a_9082], 0x4001_f051),
        ];
        let mut arrived = 0;
        for i in 1..40u32 {
            let clock = (1.184912f64 + 0.03 * f64::from(i)) as f32;
            let (there, iterations) =
                walk.step(clock.to_bits(), u64::from(6 * i), None, None, (768, 768));
            if i == 1 {
                assert_eq!(iterations, 35);
            }
            if let Some((_, place, heading)) = rows.iter().find(|r| r.0 == i) {
                let near = |a: u32, b: u32| (real(a) - real(b)).abs() < 2e-4;
                let at = to_cells(walk.origin);
                assert!(
                    near(at[0], place[0]) && near(at[1], place[1]) && near(walk.heading, *heading),
                    "update {i}: {:?} {}",
                    at.map(real),
                    real(walk.heading)
                );
            }
            if there {
                arrived = i;
                break;
            }
        }
        assert_eq!(arrived, 29);
    }

    /// The second one (305.934722), its goal renewed at its 18th update.
    #[test]
    fn renews_its_goal() {
        let rel = |v: f32| (v + 12288.0).to_bits();
        let mut walk = Walk {
            origin: [rel(8287.75), rel(7117.25)],
            since: 5.934722f32.to_bits(),
            speed: 500.0f32.to_bits(),
            goal: [rel(8202.9941), rel(7472.0)],
            class: path::size_class(32.0f32.to_bits()),
            reach: 64.0f32.to_bits(),
            ..Walk::default()
        };
        let place = [rel(8230.3730), rel(7494.0684)];
        let mut searches = Vec::new();
        let mut arrived = 0;
        for i in 1..40u32 {
            let held = (i >= 18).then_some(place);
            let clock = (5.924722f64 + 0.029998 * f64::from(i)) as f32;
            let (there, n) = walk.step(
                clock.to_bits(),
                u64::from(6 * i),
                Some(place),
                held,
                (768, 768),
            );
            if n > 0 {
                searches.push((i, n));
            }
            if there {
                arrived = i;
                break;
            }
        }
        assert_eq!(searches, [(1, 18), (18, 4)]);
        assert_eq!(arrived, 25);
        let world = walk.origin.map(|v| real(v) - 12288.0);
        assert!((world[0] - 8241.869).abs() < 0.01 && (world[1] - 7426.494).abs() < 0.01);
    }

    /// The third one (307.934577): at its 18th update the hero still holds the cells of
    /// its last update, so the new path ends one cell further and does not stop it.
    #[test]
    fn ends_at_the_cells_its_target_holds() {
        let rel = |v: f32| (v + 12288.0).to_bits();
        let mut walk = Walk {
            origin: [rel(8305.5), rel(7124.5)],
            since: 7.934577f32.to_bits(),
            speed: 500.0f32.to_bits(),
            goal: [rel(8530.7188), rel(7612.2188)],
            class: path::size_class(32.0f32.to_bits()),
            reach: 64.0f32.to_bits(),
            ..Walk::default()
        };
        let place = [rel(8529.3828), rel(7450.2188)];
        let held = [rel(8529.457), rel(7459.2188)];
        let mut arrived = 0;
        for i in 1..40u32 {
            let at = (i >= 18).then_some(held);
            let clock = (7.934577f64 + 0.029995 * f64::from(i)) as f32;
            let tick = u64::from(6 * i);
            if walk
                .step(clock.to_bits(), tick, Some(place), at, (768, 768))
                .0
            {
                arrived = i;
                break;
            }
            if i == 18 {
                assert_eq!(walk.local.last().map(|p| p.map(real)), Some([649.5, 615.5]));
            }
        }
        assert_eq!(arrived, 25);
        let world = walk.origin.map(|v| real(v) - 12288.0);
        assert!((world[0] - 8488.637).abs() < 0.05 && (world[1] - 7402.699).abs() < 0.05);
    }
}
