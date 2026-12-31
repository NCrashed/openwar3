//! How a ground unit follows its path round obstacles (SPEC-0020,
//! "Following the path", and SPEC-0021).
//!
//! At its first update after an order the unit searches the high-level
//! list of waypoints to the order point. It then walks to segment goals
//! about 10 blocks apart along that list, each by a local path of cells
//! that it shortcuts where it can see far enough, and stands one update
//! at the end of each local path, when the cells one step ahead are
//! blocked, and while a search is held back after a long one.
//!
//! Other units occupy the footprints at the cells of their positions at
//! their last updates (SPEC-0021). Searches and shortcuts see the units
//! that stand, the look-ahead check all of them. A unit blocked by a
//! moving one waits 5 updates, or makes it wait 20 when it is slower and
//! of the same size class. Local searches share a budget of iterations.
//!
//! PROVISIONAL: a unit whose block is not free walks straight to the order
//! point; a local path that cannot leave its start counts as walked;
//! repeated blocks (SPEC-0020 open question 3) are not modelled; the
//! budget window is 2 ticks (SPEC-0021 open question 1) and a queued path
//! searches at its unit's next update; a moving unit that follows no path
//! is never made to wait.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ow3_math::{add, mul, sub};

use super::{Object, State};
use crate::path::{self, Cells, Grid, WithUnits};
use crate::random::Random;

/// 1/32, 32 and 0.49, the arrival radius in cells.
const CELL: u32 = 0x3D00_0000;
const WORLD: u32 = 0x4200_0000;
const ARRIVAL: u32 = 0x3EFA_E148;
/// Leg lengths of a segment, in blocks (10.0).
/// A builder's reach in cells: 100 / 32.
const BUILD_REACH: u32 = 0x4048_0000;
const SEGMENT: f32 = 10.0;
/// The distance in blocks at which a segment ends at its waypoint (0.49).
const SEGMENT_END: u32 = 0x3EFA_E148;
/// The iteration limit of a local search.
const LOCAL_LIMIT: u32 = 700;
/// The iteration limit of the local search of a critter's wander move
/// (SPEC-0020, "Local search").
const WANDER_LOCAL_LIMIT: u32 = 32;
/// When the iterations of the window reach this many, the searching unit
/// cannot search again for `HOLD` ticks.
const LONG_SEARCH: u32 = 64;
const HOLD: u64 = 60;
/// Iterations of local searches per window (SPEC-0021).
const BUDGET: u32 = 1100;
/// The longest time between two updates of a walker, in ticks.
const QUEUED: u64 = 7;
/// Iterations of the first high-level searches of the gathering walks' new
/// paths (SPEC-0021, "High-level budgets": the 2000 / 300 table).
const HIGH_BUDGET: u32 = 300;
/// The budget and the limit of the high-level table of critters' wander
/// moves (SPEC-0021, "High-level budgets"; SPEC-0020, "Local search").
const WANDER_HIGH_BUDGET: u32 = 900;
const WANDER_HIGH_LIMIT: u32 = 400;
/// The square of 2 x 2 cells of point `p`, in cells.
fn square(p: [u32; 2]) -> [i32; 2] {
    p.map(|c| (f32::from_bits(c) * 0.5).floor() as i32)
}

/// Updates a unit waits for a moving one, and makes a slower one wait.
const WAIT: u32 = 5;
const MADE_TO_WAIT: u32 = 20;
/// A blocked unit this near its goal (squared, in cells: 12 cells) and
/// alone stands one update before it searches again (SPEC-0025).
const NEAR_GOAL: f32 = 144.0;

fn real(bits: u32) -> f32 {
    f32::from_bits(bits)
}

/// The path a unit follows.
#[derive(Clone, Debug, PartialEq)]
pub struct Follow {
    /// The high-level waypoints in blocks, from the start, and whether
    /// the last one is the order point.
    waypoints: Vec<[u32; 2]>,
    reached: bool,
    /// The waypoint last taken as a segment goal (0: the start).
    current: usize,
    /// The segment goal in cells, and whether it is the order point.
    goal: [u32; 2],
    final_goal: bool,
    /// The waypoint a cast walk came within its reach of (`segment_reached`):
    /// its reach tests use the order goal from then on (SPEC-0050).
    way_passed: Option<[u32; 2]>,
    /// The local path in cells, whether it ends short of its goal, and the
    /// point walked to.
    local: Vec<[u32; 2]>,
    partial: bool,
    /// A search again found no way closer: the order ends at the next
    /// update.
    stuck: bool,
    target: usize,
    /// What the next update must do first.
    next: Next,
    /// The first tick at which the unit may search again.
    hold_until: u64,
    /// The order point in cells the waypoints were searched to.
    order: [u32; 2],
    /// Updates the unit still stands waiting for another unit.
    wait: u32,
    /// The wait was made by another unit (`made_wait20`, SPEC-0021).
    made: bool,
    /// The patience counter of a blocked unit (SPEC-0025): 0 while its
    /// way is free.
    patience: u32,
    /// The unit touched its target at the end of its path: it counts as
    /// within its order's reach at the next arrival test (SPEC-0025,
    /// "Blocked units").
    touching: bool,
    /// The cluster's list (the 5000 search, in blocks, from the start) and
    /// the index of its current waypoint W; the unit's own list goes to W
    /// (SPEC-0020, "Two searches"; SPEC-0025).
    cluster: Vec<[u32; 2]>,
    w: usize,
    /// W in cells when it is not the order point.
    stop_at: Option<[u32; 2]>,
    /// The place the last renewal found in the square of the one kept, with the
    /// kept one: a wait turns the unit to it (c-SEA-4: ghoul 33702 to
    /// (8496, 6320) from 209.358673, its path to (8502.63, 6310.93) kept).
    turn_to: Option<([u32; 2], [u32; 2])>,
    /// Its chase group was made anew (`fn new_group`): while its search is
    /// held it does not walk the old path.
    new_group: bool,
    /// The unit arrived at W: at its next update W moves on and it
    /// searches its own list to the new W.
    advance: bool,
    /// The unit stopped near W and turned to it: it stands one more update
    /// before W moves on (c-SEA-1: wisp 10114 at 63.683 and 63.713).
    at_w: bool,
    /// A chase whose path ended: it arrives at its next update.
    end_blocked: bool,
    /// A worker at the end of its path to a mine, turning to it: its stop
    /// was logged.
    turning_in: bool,
    /// A worker come out of its mine at its own update, none waiting: its
    /// first search starts from where it went in, in cells (hub #15).
    from_entry: Option<[u32; 2]>,
    /// Its first local leg after a moving melee-AI reassignment is taken
    /// without the ordinary unit-to-unit wait check.
    ai_reassigned: bool,
    /// It walks to build (`decide`).
    build_walk: bool,
    /// Its place is new and its own list to it not made yet: that search
    /// comes with the local one (`decide`).
    own_list: bool,
    /// How a chase that reached a waypoint of its path goes on (`Way`).
    way: Way,
}

/// A chase at a waypoint of its path while its next search is held
/// (SPEC-0019, "Waypoints of the chase path").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Way {
    /// It tests its waypoints.
    #[default]
    Tested,
    /// It reached one: it stands turned to its goal until it may search.
    Held,
    /// It reached one at its first update, before any search: its next
    /// high-level search goes to a waypoint that was never set.
    Unset,
    /// So it did at this tick; the local search along it is still held.
    Astray(u64),
    /// It walks along that path until this tick, then searches to its goal.
    Back(u64),
    /// The last waypoint is behind it: it walks to its goal.
    Last,
}

/// The point a high-level search takes for a waypoint never set, in cells:
/// far outside the map at the lower left (SPEC-0019).
/// PROVISIONAL: read on one walk (c-SEA-4: the Blood Mage at 201.500015).
const UNSET_WAYPOINT: u32 = 0xC7FA_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// Follow the local path.
    Walk,
    /// Search a local path to the segment goal.
    Search,
    /// Take the next segment goal, then search.
    Segment,
}

/// What a unit does at an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steer {
    /// Turn and move towards this point (relative to the world corner).
    Walk([u32; 2]),
    /// No motion, the heading turning towards this point.
    Stand([u32; 2]),
    /// No motion and no turn (a new path refused, SPEC-0021).
    Hold,
    /// No motion and no turn, its path kept (a partial path's end).
    Keep,
    /// At the order point.
    Arrived,
}

/// The iterations local searches used in the current window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Budget {
    window: u64,
    /// By the field of the searching unit's path (`move_kind`, its owner):
    /// each has its own table (c-SBJ-1: kobold 5's search of 13.679911
    /// not held by the heroes' long searches; analyst 11-15 02:05).
    pub(super) used: [u32; 16],
    /// The iterations of the gathering walks' high-level searches (the
    /// 2000 / 300 table), by the same field as `used`: each player has its own table (c-SEA-1 at
    /// 0.12: the Orc peons search after a wisp's failed search).
    high: [u32; 16],
    /// Those of the high-level searches of critters' wander moves, which
    /// keep a table of their own (limit 400, budget 900; SPEC-0021,
    /// "High-level budgets").
    high_wander: u32,
    /// Those of the other walks' first high-level searches (the 5000 / 800
    /// table), the melee AI captains' own agents' too
    /// (`captain_search_waits`).
    window_high: [u32; 16],
    /// The walkers refused a local search, by the same field, in the order of their
    /// refusals, each with the tick it last asked at.
    queue: [Vec<(u32, u64)>; 16],
}

impl Budget {
    /// Whether walker `h` may make its local search at `tick`: with the table not used
    /// up and nobody in the queue before it (SPEC-0021, "The queue holds back new
    /// searches too"; c-SEA-4: ghoul 41748 refused at 298.577271 with the table at 0,
    /// ghoul 43414 of 298.547424 before it).
    /// A walker in the queue asks at every update; one that did not is out of it.
    /// PROVISIONAL: what takes a path out of the queue is not read.
    fn open_to(&self, kind: usize, h: u32, tick: u64) -> bool {
        let first = self.queue[kind].iter().find(|q| q.1 + QUEUED >= tick);
        self.used[kind] <= BUDGET && first.is_none_or(|q| q.0 == h)
    }

    /// Walker `h` asks for its local search: whether it makes it, else it is in the queue.
    fn asked(&mut self, kind: usize, h: u32, tick: u64) -> bool {
        let open = self.open_to(kind, h, tick);
        let queue = &mut self.queue[kind];
        queue.retain(|q| q.1 + QUEUED >= tick && !(open && q.0 == h));
        if !open {
            match queue.iter_mut().find(|q| q.0 == h) {
                Some(q) => q.1 = tick,
                None => queue.push((h, tick)),
            }
        }
        open
    }

    /// The local count starts again before every second update cycle, those
    /// with an odd number (SPEC-0021, "The window is two update cycles"), the
    /// high-level ones before every third and fourth ("Windows of the
    /// high-level tables"; c-SEA-4: 5000 / 800 at 193.341980, cycle 6445,
    /// 2000 / 300 there too; c-RYP-1: 2000 / 300 at cycle 52).
    pub(super) fn cycle(&mut self, number: u64) {
        if number % 3 == 1 {
            self.high = [0; 16];
            self.high_wander = 0;
        }
        if number % 4 == 1 {
            self.window_high = [0; 16];
        }
        if number % 2 == 1 {
            self.window = number;
            self.used = [0; 16];
        }
    }
}

/// Whether the melee AI captain of member `h` waits with its own agent's
/// search: the first high-level searches of its player's paths in this
/// window are over 800 (c-SEA-4: the Human attack captain at 152.002944
/// and 152.032883 after a search of 5001, searched in the window of
/// 152.062820).
pub(super) fn captain_search_waits(state: &State, h: u32) -> bool {
    state.budget.window_high[usize::from(move_kind(state, h) & 0xF)] > CAPTAIN_BUDGET
}

/// The search of a group itself from `from` to `goal` (cells) for all its
/// `members`, limit 5000, counted in its player's window table (SPEC-0021,
/// "High-level budgets"; c-SEA-4: that of beetle 39552 and the Crypt Lord at
/// 253.397095, 5001, the captain's agent refused there and at 253.427032).
/// PROVISIONAL: a group whose own search finds the table used up is not refused.
pub(super) fn charge_group_search(
    state: &mut State,
    members: &[u32],
    from: [u32; 2],
    goal: [u32; 2],
    class: u8,
) {
    let (Some(&first), Some(grid)) = (members.first(), state.grid.as_ref()) else {
        return;
    };
    let cost = path::high_level_cost(grid, from, goal, class);
    state.budget.window_high[usize::from(move_kind(state, first) & 0xF)] += cost;
}

/// The budget of the 5000 / 800 table.
const CAPTAIN_BUDGET: u32 = 800;

pub(super) fn to_cells(p: [u32; 2]) -> [u32; 2] {
    p.map(|c| mul(c, CELL))
}

fn to_world(p: [u32; 2]) -> [u32; 2] {
    p.map(|c| mul(c, WORLD))
}

pub(super) fn close(a: [u32; 2], b: [u32; 2]) -> bool {
    let (dx, dy) = (sub(b[0], a[0]), sub(b[1], a[1]));
    real(add(mul(dx, dx), mul(dy, dy))) <= real(mul(ARRIVAL, ARRIVAL))
}

/// The squared speed of velocity `v` as SPEC-0021 compares it: in cells
/// per second, each step rounded to a float (c-SEA-4: peasants 43271 and
/// 41372 both 0x420D03FA at 168.563507, equal, so 43271 waits).
pub fn squared_speed(v: [u32; 2]) -> u32 {
    let (x, y) = (mul(v[0], CELL), mul(v[1], CELL));
    add(mul(x, x), mul(y, y))
}

/// Step 1 of SPEC-0020: from waypoint `current`, the first waypoint at
/// which the legs add up to 10 blocks, with its index. The goal is `None`
/// for the order point: when no waypoint is far enough (the index is then
/// `None` too) or when that waypoint is the last of the list, also of a
/// list that ends at the closest node of a failed search (c-RYP-1:
/// peasant 3 at 1141).
fn next_segment(waypoints: &[[u32; 2]], current: usize) -> (Option<usize>, Option<[u32; 2]>) {
    let mut sum = 0u32;
    for j in current + 1..waypoints.len() {
        sum = add(sum, path::length(waypoints[j - 1], waypoints[j]));
        if real(sum) >= SEGMENT {
            let last = j == waypoints.len() - 1;
            return (
                Some(j),
                (!last).then(|| path::blocks_to_cells(waypoints[j])),
            );
        }
    }
    (None, None)
}

/// A chase's own list to waypoint W of its group's `list`, when that list has a segment
/// goal of its own before W, with W and its index (SPEC-0020, "Two searches, and a
/// target's footprint"; c-SEA-4: headhunter 43593 at 284.146637, W (8272, 7760), its own
/// list by (7760, 7760) to (8016, 7760)). `None` when it walks to W all the same.
fn own_way(
    grid: &Grid,
    at: [u32; 2],
    list: &[[u32; 2]],
    class: u8,
) -> Option<(usize, [u32; 2], path::Found)> {
    let (j, w) = next_segment(list, 0);
    let (j, w) = (j?, w?);
    let own = path::high_level(grid, at, w, class)?;
    next_segment(&own.points, 0)
        .1
        .filter(|&g| own.reached && g != w)?;
    Some((j, w, own))
}

/// The segment goals of a path from `from` to `order` (cells) for a unit
/// of class `class`, in cells, ending at the order point: the waypoints a
/// cluster walks (SPEC-0025, "Following the cluster's path").
pub fn segment_goals(grid: &Grid, from: [u32; 2], order: [u32; 2], class: u8) -> Vec<[u32; 2]> {
    let mut goals = Vec::new();
    if let Some(found) = path::high_level(grid, from, order, class) {
        let mut current = 0;
        while let (Some(j), Some(goal)) = next_segment(&found.points, current) {
            goals.push(goal);
            current = j;
        }
    }
    goals.push(order);
    goals
}

impl Follow {
    /// Its walk ended at its waypoint: the next one starts at the next update.
    pub(super) fn at_waypoint(&self) -> bool {
        self.advance
    }

    /// Where a unit blocked on its way turns to, in world units: its place, the
    /// end of its own walk (SPEC-0020, step 3; c-SEA-4: ghoul 42460 at
    /// 209.448486 to (8499.445, 6422.891), 42830 at 222.256851 to (9520, 7152)):
    /// its cluster's waypoint with its offset, if one is kept, else the end
    /// of its own list on the way to a tree (42460 at 196.310806 and 197.179001
    /// to (671.5, 521.5) cells), the waypoint of a chase, which walks its
    /// cluster's list, or the order's place.
    fn blocked_turn(&self, walker: &Walker) -> [u32; 2] {
        if let Some(place) = self.stop_at {
            return to_world(place);
        }
        if self.final_goal || walker.chase.is_some() {
            return to_world(self.goal);
        }
        match self.waypoints.last() {
            Some(&end) if walker.tree.is_some() => to_world(path::blocks_to_cells(end)),
            _ => walker.order,
        }
    }

    /// Step 1: the first waypoint from the current one at which the legs
    /// add up to 10 blocks, else the order point.
    fn take_segment(&mut self, order: [u32; 2]) {
        let order = self.stop_at.unwrap_or(order);
        let (index, goal) = next_segment(&self.waypoints, self.current);
        if let Some(j) = index {
            self.current = j;
        }
        match goal {
            Some(goal) => {
                self.goal = goal;
                self.final_goal = false;
            }
            None => {
                self.goal = order;
                self.final_goal = true;
            }
        }
    }
}

/// Another unit as a unit on its way sees it.
#[derive(Clone, Copy, Debug)]
struct Other {
    moving: bool,
    squared_speed: u32,
    /// Its movement type, a key of `move_kind`.
    kind: u8,
    /// Its group cluster, if it has one.
    group: Option<usize>,
}

/// The cells other units occupy, seen from one unit.
struct Others {
    /// The cells of the units that stand.
    standing: HashSet<(i32, i32)>,
    /// The units on each occupied cell, in the order of creation.
    by_cell: HashMap<(i32, i32), Vec<u32>>,
    /// The cells of the melee AI's town markers (SPEC-0021): standing for
    /// the searches and in the way of the look-ahead.
    markers: HashSet<(i32, i32)>,
    units: HashMap<u32, Other>,
    /// The cells only a gathering walk's searches see, not its look-ahead
    /// or line test: those of acolytes on their haunted mine places.
    search_cells: HashSet<(i32, i32)>,
}

/// The other ground units than `h` with the cells they occupy: a moving
/// unit at its position of its last update.
fn others(state: &State, h: u32) -> Others {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let mut others = Others {
        standing: HashSet::new(),
        by_cell: HashMap::new(),
        units: HashMap::new(),
        markers: HashSet::new(),
        search_cells: HashSet::new(),
    };
    // A unit in Wind Walk sees no one in its way either (SPEC-0040;
    // c-SAK-1: the Blademaster walked through kobold 9 at 847).
    if state
        .unit(Some(h))
        .is_some_and(|u| u.wind_walk.is_some_and(|w| w.on(state.ticks)))
    {
        return others;
    }
    // The melee AI's town markers stand for walks of the ground kind, by
    // the walk's order, also for a worker of the gathering cycle on a build
    // order (SPEC-0021, "Town markers of the melee AI"; c-SEA-1: cell (659,
    // 197) in wisp 10114's search of 61.104633; cell (666, 663) next to peon
    // 11299's start at 0.12, its first path point walked to).
    // A worker's harvest walk searches with the gathering kind only, a
    // wisp's with the ground kind (SPEC-0021).
    let gathering = !super::harvest::is_wisp(state, h)
        && state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .is_some_and(|m| {
                matches!(
                    m.order,
                    super::movement::Order::Gather { .. }
                        | super::movement::Order::Work { .. }
                        | super::movement::Order::Return { .. }
                )
            });
    // After its standby, with the ground kind too (c-SEA-1: the Orc mine
    // marker's cell (666, 663) in peon 11229's search of 117.263763).
    let gathering = gathering && !super::harvest::standby_walk(state, h);
    // Nor a computer's starting worker on its first walk from the map
    // start, which searches with the ground kind (c-SEA-2: peasant 12064's
    // search of 0.03, shut north by the Human mine marker).
    let gathering = gathering
        && (super::harvest::passes_through(state, h)
            || !super::harvest::starting_computer_harvest(state, h));
    let to_tree = gathering
        && super::harvest::target_of(state, h).is_some_and(|t| super::harvest::is_tree(state, t));
    // Nor an acolyte, which has no gathering cycle (c-SEA-4: 33563's search of
    // 276.108063 past the Undead mine marker, cell (663, 523)).
    // PROVISIONAL: other workers before their cycle are left with the gathering kind.
    let acolyte = state
        .unit(Some(h))
        .is_some_and(|u| u.type_id.to_be_bytes() == *b"uaco");
    if !gathering || acolyte {
        // A marker is a captain's own agent at its first place: it goes once
        // no agent is in its cell (c-SEA-4: cell (654, 542) open for ghoul
        // 42460's search of 163.010056, the Undead attack agent out since
        // 162.43; cell (663, 76) open for footman 38799's sight at 247.494370,
        // the Human defense agent gone from it).
        let held: Vec<(i32, i32)> = state
            .captain_agents
            .values()
            .map(|agent| path::cell_of(to_cells(agent.origin)))
            .collect();
        let markers = state
            .town_markers
            .iter()
            .copied()
            .filter(|c| held.is_empty() || held.contains(c));
        others.markers.extend(markers.clone());
        others.standing.extend(markers);
    }
    // Nor does such a worker see any unit (SPEC-0029), but for its searches
    // the workers waiting at a mine are in the way (c-RXI-1: worker 4's
    // search of 1279 touched two of them).
    // A worker of the cycle on a build order sees the others as anyone
    // (c-SEA-2: peasant 12272's search of 17.788015 closed by 10566 on
    // its farm).
    let building = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| matches!(m.order, super::movement::Order::Build { .. }));
    // Off its work on another order it sees them as anyone (c-SEA-4: ghoul
    // 33702 sent to its captain at 159.442474, its search closed by the
    // Crypt Lord's cells). So on an attack on a unit (c-SEA-4: ghoul 42460's
    // search of 170.000519 round the standing members of its group). So on
    // a cast (c-SEA-4: ghoul 42830's Cannibalize walk of 187.159836 round
    // troll 40642's cells).
    let off_work = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| {
            matches!(
                m.order,
                super::movement::Order::Point
                    | super::movement::Order::Attack { .. }
                    | super::movement::Order::Cast { .. }
                    // And on its way to repair (c-SEA-4: peon 42416's search of
                    // 259.215118 round 42626).
                    | super::movement::Order::Resume { .. }
                    | super::movement::Order::Repair { .. }
            )
        });
    // So does one that brings a load home after a building, in no cycle before it
    // (c-SEA-4: peon 43046, out of its Voodoo Lounge with 9 lumber, through the cells of
    // headhunter 38423 on its way to the War Mill, 284.241150 .. 284.778381).
    // PROVISIONAL: others still see it as anyone, not read.
    let bringing = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| matches!(m.order, super::movement::Order::Return { .. }));
    if (super::harvest::passes_through(state, h) || bringing) && !building && !off_work {
        // So are the workers working at a tree (c-RYP-1: peasant 2 at its
        // tree in peasant 5's search of 3537).
        // Waiting from the update after its arrival (c-SDE-1: unit 3,
        // arrived at 50.395519, not in unit 7's search of 50.428490 but
        // hiding its goal at 50.548485, hub #15).
        // So is a worker in its standby at its mine (c-SEA-1: peon 11229 at
        // (670.5, 665.5) in peon 2276's search of 116.814).
        // Only from the tick after its standby starts (c-SEA-4: peon 42348,
        // put by its mine at 13.888670 and on standby at 13.918665, first
        // blocks peon 42556 at 13.948660).
        let tick = state.ticks;
        let counted = |s: &(u32, u8, u64, u32, u32)| s.1 >= 1 && u64::from(s.3) < tick;
        let standby: Vec<u32> = state
            .mine_standby
            .iter()
            .filter(|s| counted(s))
            .map(|s| s.0)
            .collect();
        for o in super::harvest::waiting(state)
            .chain(super::harvest::at_work_on_trees(state))
            .chain(standby)
        {
            if o == h {
                continue;
            }
            if !super::harvest::standing_at_work(state, o)
                && !state.mine_standby.iter().any(|s| s.0 == o && counted(s))
            {
                continue;
            }
            let Some(u) = state.unit(Some(o)) else {
                continue;
            };
            let class =
                path::size_class(state.data.units.get(&u.type_id).map_or(0, |t| t.collision));
            let at = super::movement::relative([u.x, u.y], min);
            let cells = path::occupied_cells(to_cells(at), class);
            // Standing at their work, both also stop its look-ahead
            // (c-RYP-1: peasant 4 at 5449, blocked by peasant 1 at its
            // tree).
            if !super::harvest::initial_ai_waiting(state, o) {
                for &cell in &cells {
                    others.by_cell.entry(cell).or_default().push(o);
                }
                others.units.insert(
                    o,
                    Other {
                        moving: false,
                        squared_speed: 0,
                        kind: move_kind(state, o),
                        group: None,
                    },
                );
            }
            others.standing.extend(cells);
        }
        // So is a lumber worker from its arrival at its tree to its return
        // order, walking to its work spot as a moving unit (SPEC-0029;
        // c-SEA-4: peasant 41372 at 168.563507 in peasant 43271's
        // look-ahead, which waits). Standing there before its
        // first hit it closes its cells to the searches and the sight of a
        // point too (c-SEA-4: 41372 at 199.608948, (8336, -10320) not seen).
        for o in super::harvest::before_first_hit(state) {
            if o == h {
                continue;
            }
            let Some(u) = state.unit(Some(o)) else {
                continue;
            };
            let walk = u.movement.filter(|m| m.velocity != [0, 0]);
            let class =
                path::size_class(state.data.units.get(&u.type_id).map_or(0, |t| t.collision));
            let at = walk.map_or_else(
                || super::movement::relative([u.x, u.y], min),
                |m| super::movement::held_at(state, o, &m),
            );
            for cell in path::occupied_cells(to_cells(at), class) {
                if walk.is_none() {
                    others.standing.insert(cell);
                }
                others.by_cell.entry(cell).or_default().push(o);
            }
            others.units.insert(
                o,
                Other {
                    moving: walk.is_some(),
                    squared_speed: walk.map_or(0, |m| squared_speed(m.velocity)),
                    kind: move_kind(state, o),
                    group: None,
                },
            );
        }
        // So is a worker pushed off its mine standing out its 0.5 s, for the
        // searches (c-SEA-2: peon 11119 at (9232, 9008) in peon 10594's
        // search of 115.464752). PROVISIONAL: read on this one.
        for (&o, &until) in &state.pushed_off {
            if o == h || until <= state.ticks {
                continue;
            }
            let Some(u) = state.unit(Some(o)) else {
                continue;
            };
            let class =
                path::size_class(state.data.units.get(&u.type_id).map_or(0, |t| t.collision));
            let at = super::movement::relative([u.x, u.y], min);
            let cells = path::occupied_cells(to_cells(at), class);
            // And for the look-ahead: its cells are a unit's, not a cycle
            // worker's (SPEC-0029; c-SEA-2: peon 12181 at the queue place
            // blocking 11329 at 123.805168).
            for &cell in &cells {
                others.by_cell.entry(cell).or_default().push(o);
            }
            others.units.insert(
                o,
                Other {
                    moving: false,
                    squared_speed: 0,
                    kind: move_kind(state, o),
                    group: None,
                },
            );
            others.standing.extend(cells);
        }
        // Its searches, line tests and look-ahead to its tree again after its
        // arrival, of the ground kind too, see the acolytes on their haunted
        // mine places; its searches before do not (c-SEA-4: ghoul 43329's
        // search of 101.872223 round acolyte 42945, its walk from 100.1
        // straight into it).
        // Not on its way back with a load (c-SEA-4: ghoul 43329's search of
        // 159.442474 home past the acolyte at its haunted mine).
        let returning = state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .is_some_and(|m| matches!(m.order, super::movement::Order::Return { .. }));
        if to_tree && super::harvest::at_tree(state, h) && !returning {
            for &o in &state.units {
                if o == h
                    || !super::harvest::paid_working(state, o)
                    || super::harvest::is_wisp(state, o)
                {
                    continue;
                }
                if let Some(Object::Unit(u)) = state.objects.get(&o)
                    && u.alive
                    && !u.hidden
                {
                    let class = path::size_class(
                        state.data.units.get(&u.type_id).map_or(0, |t| t.collision),
                    );
                    let at = super::movement::relative([u.x, u.y], min);
                    let cells = path::occupied_cells(to_cells(at), class);
                    others.search_cells.extend(cells.iter().copied());
                    // (c-SEA-4: blocked by the acolyte at (9104, 4312) at 126.413734.)
                    for &cell in &cells {
                        others.by_cell.entry(cell).or_default().push(o);
                    }
                    others.units.insert(
                        o,
                        Other {
                            moving: false,
                            squared_speed: 0,
                            kind: move_kind(state, o),
                            group: None,
                        },
                    );
                }
            }
        }
        // And a worker walking to its mine after its standby, as for others
        // (c-SEA-1: peon 11229 blocking 10461's look-ahead at 117.533615,
        // 117.683533 and 117.833450, each a wait for a moving unit).
        for &o in &state.units {
            // So is one walking back after a push off its mine (c-SEA-2: peon
            // 11119 met by 1939's look-ahead at 116.634109).
            if o == h
                || !super::harvest::standby_walk(state, o) && !super::harvest::pushed_walk(state, o)
            {
                continue;
            }
            if let Some(Object::Unit(u)) = state.objects.get(&o)
                && u.alive
                && !u.hidden
            {
                see(state, &mut others, h, o, u, min);
            }
        }
        return others;
    }
    for &o in &state.units {
        if o == h {
            continue;
        }
        let Some(Object::Unit(u)) = state.objects.get(&o) else {
            continue;
        };
        // A unit in Wind Walk is in no one's way, from its cast on
        // (SPEC-0040; c-SAK-1: footman 4 walked past the standing
        // Blademaster at 433, before his fade ended).
        if u.wind_walk.is_some_and(|w| w.on(state.ticks)) {
            continue;
        }
        // A worker in the gathering cycle is seen by no one (SPEC-0029),
        // but when it stands at its work, or stands with no work after a
        // delivery (c-SEA-4: ghoul 43414, home for an assault, met by ghoul
        // 33702's look-ahead at 161.273666), or walks from its arrival at its
        // tree to its work spot (c-SEA-4: peon 42149 made to wait by headhunter
        // 43593 at 230.479752).
        if !u.alive
            || u.hidden
            || (super::harvest::passes_through(state, o)
                && super::harvest::target_of(state, o).is_some()
                // On its way to repair it has the entry of any unit (c-SEA-4: peons
                // 42416 and 42626 in each other's searches of 259.215118).
                && !u.movement.is_some_and(|m| {
                    matches!(
                        m.order,
                        super::movement::Order::Resume { .. } | super::movement::Order::Repair { .. }
                    )
                })
                && !super::harvest::standing_at_work(state, o)
                && !super::harvest::before_first_hit(state).any(|w| w == o))
            || super::harvest::gone_in_now(state, o)
            // Nor a worker on a build order (c-SEA-4: peasant 41372 met by
            // 33659's look-ahead at 90.143669, its entry without the gathering
            // kind).
            || to_tree
                && u.movement.is_some_and(|m| matches!(m.order, super::movement::Order::Build { .. }))
        {
            continue;
        }
        // For a gathering walk an acolyte on its place at a haunted mine has
        // no cell of the gathering kind (SPEC-0029; c-SEA-4: 42903 at (9104,
        // 4312) passed by ghoul 43414's line test at 81.203583).
        if to_tree && super::harvest::paid_working(state, o) && !super::harvest::is_wisp(state, o) {
            continue;
        }
        see(state, &mut others, h, o, u, min);
    }
    // The melee AI captains' own agents, one cell each, moving while they
    // walk (SPEC-0027, "The captain's own agent").
    if !to_tree {
        // A unit on an older move to its captain updates after the agent and
        // meets it where its step of this update put it (c-SEA-4: beetle
        // 39552, sent at 193.67, waiting from 201.859268 for the agent
        // ordered at 201.430161 and just come to (669, 546)); one ordered with
        // it updates before (footman 41519 at 158.120224).
        // PROVISIONAL: a turn or stop of the agent in that update is not seen.
        let given = own_captain_walk(state, h)
            .then(|| {
                state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .map(|m| m.given)
            })
            .flatten();
        for agent in state.captain_agents.values() {
            if agent.handle == h {
                continue;
            }
            let place = if given.is_some_and(|g| g <= agent.given) {
                agent.place_at(state.move_clock)
            } else {
                agent.origin
            };
            for cell in path::occupied_cells(to_cells(place), 0) {
                // Standing, it closes its cell for searches with the ground
                // kind (c-SEA-4: an AImove to a captain's point ending at the
                // nearest node), not for a worker's harvest walk (c-SEA-4:
                // peasant 43689's search of 84.686668 through the Human attack
                // agent's cell (644, 87)).
                // PROVISIONAL: the closing test itself is not read.
                if agent.velocity == [0, 0] && !gathering {
                    others.standing.insert(cell);
                }
                others.by_cell.entry(cell).or_default().push(agent.handle);
            }
            others.units.insert(
                agent.handle,
                Other {
                    moving: agent.velocity != [0, 0],
                    squared_speed: squared_speed(agent.velocity),
                    kind: (agent.owner & 0xF) as u8,
                    group: None,
                },
            );
        }
    }
    others
}

/// Unit `o` as the searches and look-aheads of `h` see it.
fn see(state: &State, others: &mut Others, h: u32, o: u32, u: &super::Unit, min: [u32; 2]) {
    let class = path::size_class(state.data.units.get(&u.type_id).map_or(0, |t| t.collision));
    // The look-ahead reads the velocity the other unit has at the
    // check. A unit alone that stopped at its update earlier in this
    // tick stands (c-RZH-1: footman 4 blocked by footman 6, blocked at
    // 5983 and at its target at 6049), but the stand of a new goal
    // after a swing comes after the updates (c-RXD-1: creep 7 waits
    // for creep 8 at 2803), and so do the stops of the members of a
    // group cluster, after their cluster's update (c-RTW-3: 954 waits
    // for 936 at 4855).
    let grouped = state.renewed_now.contains(&o) || super::movement::cluster_pending(state, o);
    let velocity = |m: &super::movement::Moving| match state.start_velocities.get(&o) {
        Some(&start) if m.velocity == [0, 0] && grouped => start,
        _ => m.velocity,
    };
    let (moving, stands, position, velocity) = match &u.movement {
        // A group member that started at its update earlier in this
        // tick, while its cluster has updates to come, still stands.
        Some(m)
            if m.velocity != [0, 0] && super::movement::seen_velocity(state, o, m) == [0, 0] =>
        {
            (false, true, super::movement::held_at(state, o, m), [0, 0])
        }
        // Its speed now, also when it moved at its update earlier in
        // this tick.
        Some(m) if m.velocity != [0, 0] => (
            true,
            false,
            super::movement::held_at(state, o, m),
            m.velocity,
        ),
        // One that stopped at its update earlier in this tick covers the cells it had
        // before it, as a walking one does, until the updates of its cluster are done
        // (SPEC-0021, "When the other unit's cells and velocity count"; c-SEA-4:
        // footman 41519 for the Blood Mage at 268.606720), moving for the searches too
        // (SPEC-0025, "All members decide first, then all move"). One alone that takes a
        // new goal after its swing stands for them (c-RTW-3 at 4039).
        Some(m) if velocity(m) != [0, 0] => {
            let here = super::movement::held_before(state, o)
                .unwrap_or_else(|| super::movement::relative([u.x, u.y], min));
            (
                true,
                !super::movement::cluster_pending(state, o),
                here,
                velocity(m),
            )
        }
        _ => (
            false,
            true,
            super::movement::relative([u.x, u.y], min),
            [0, 0],
        ),
    };
    // Marked group members are passed by as moving ones are, by their own group
    // (c-SEA-4: the Undead agent's search of 254.539719 meets ghoul 43414, turning
    // on the group's walk since 254.449905).
    let marked = state.marked.get(&o).is_some_and(|&(group, marked)| {
        marked && state.marked.get(&h).is_some_and(|&(own, _)| own == group)
    });
    for cell in path::occupied_cells(to_cells(position), class) {
        if stands && !marked {
            others.standing.insert(cell);
        }
        others.by_cell.entry(cell).or_default().push(o);
    }
    others.units.insert(
        o,
        Other {
            moving,
            squared_speed: squared_speed(velocity),
            kind: move_kind(state, o),
            group: super::movement::group_of(state, o),
        },
    );
}

/// What the units share while they decide their steps: the budget of
/// local searches, the paths of the others and the script generator.
struct Shared<'a> {
    budget: &'a mut Budget,
    paths: &'a mut BTreeMap<u32, Follow>,
    random: &'a mut Random,
    /// The cells of the buildings' red parts (`State::building_cells`).
    buildings: &'a BTreeMap<(i32, i32), u32>,
    events: Vec<PathEvent>,
    /// Only the search, no step.
    search_only: bool,
    /// The group cluster of the unit deciding, if it has one.
    group: Option<usize>,
    /// The movement type of the unit deciding (`move_kind`).
    kind: u8,
    /// A worker walking to its mine after its standby
    /// (`harvest::standby_walk`).
    standby: bool,
    /// The red cells of the building walked to, if any.
    building: Vec<(i32, i32)>,
    /// The red cells of the building attacked, if any.
    attacked: Vec<(i32, i32)>,
    /// The cells of the tree walked to, for the touch test at the end of
    /// a path; they do not end a local search (SPEC-0020: the tree's own
    /// layer that closes its cells comes first in its cells).
    tree: Vec<(i32, i32)>,
    /// The cell of the captain's agent a unit sent to its captain walks
    /// to: its local search ends touching it.
    captain: Vec<(i32, i32)>,
    /// It walks so as a member of a group (`State::captain_group_walks`).
    captain_group: bool,
    /// That group walks in formation, more than one of it near enough to each other.
    formation: bool,
    /// The cell of the item it walks to, where its local search ends.
    item: Vec<(i32, i32)>,
}

/// What a unit decided at an update, for comparing with the game's
/// (the `.events.tsv` of the replays).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathEventKind {
    /// The look-ahead check of the unit's update, at its position.
    Update,
    /// `a` waits 5 updates for `b`.
    Wait,
    /// `b` makes `a` wait 20 updates.
    MadeWait,
    /// `a` is blocked: it stands and searches again.
    Blocked,
}

/// A path decision at tick `tick`; `at` is the unit's position relative to
/// the world corner, as bit patterns of reals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathEvent {
    pub tick: u64,
    pub kind: PathEventKind,
    pub a: u32,
    pub b: Option<u32>,
    pub at: [u32; 2],
}

/// Unit `h`'s chase group was made anew (the new goal after a swing,
/// SPEC-0019): its local path goes with the old group, and while its next
/// search is held it stands and turns to its goal (c-RXD-1: creep 9 from
/// 8018 to 8066).
pub(super) fn new_group(state: &mut State, h: u32) {
    state.quiet_paths.remove(&h);
    if let Some(f) = state.paths.get_mut(&h) {
        f.new_group = true;
    }
}

/// A unit at an update, as `steer` needs it.
pub struct Walker {
    pub handle: u32,
    /// A unit that cannot attack running from its attacker (SPEC-0019).
    pub flee: bool,
    /// Its committed position and the order point, relative to the world
    /// corner.
    pub here: [u32; 2],
    pub order: [u32; 2],
    pub class: u8,
    /// Its squared speed at the start of the update.
    pub squared_speed: u32,
    /// The number of members of its group's cluster, 1 for a unit alone
    /// (SPEC-0025).
    pub cluster: usize,
    /// For an attacker, how it chases (SPEC-0019).
    pub chase: Option<Chase>,
    /// For a walk to a building, the building: the high-level search
    /// takes its footprint as free, and the last local search ends
    /// touching its red cells, which are not obstacles it met (SPEC-0029).
    pub building: Option<u32>,
    /// That building is a gold mine.
    pub mine: bool,
    /// Its walk heading (SPEC-0018), as a bit pattern of radians.
    pub heading: u32,
    /// For a walk to a tree, the tree: the high-level search takes its
    /// footprint as free (SPEC-0020, "Two searches, and a target's
    /// footprint").
    pub tree: Option<u32>,
    /// A wisp walking to its tree: it stops at the end of its path and
    /// is there at its next update.
    pub wisp: bool,
    /// A walk to cast at a unit: blocked short of its range it stands to
    /// its goal's renewal (SPEC-0050).
    pub cast: bool,
    /// For an order with a range (gathering), the reach in cells and the
    /// direction of the unit's step (its facing if it stands), and whether
    /// the place is the order point: arrival
    /// at its place (SPEC-0019, "Arrival at the member's place").
    pub arrive: Option<(u32, u32, bool)>,
    /// For a member of a cluster of more than one, its place as laid out
    /// now, in cells.
    pub place: Option<[u32; 2]>,
}

/// What a chase needs at an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chase {
    /// The target's position at its last update, relative to the world
    /// corner, and its size class: its footprint, which ends the search
    /// when touched (SPEC-0019).
    pub target: [u32; 2],
    pub target_class: u8,
    /// The attack range with both collision sizes, in cells.
    pub reach: u32,
    /// The target is a corpse: it has no cells to touch (SPEC-0051).
    pub corpse: bool,
}

/// What `walker` does at this update on its way to its order point;
/// `tick` is the current tick.
pub fn steer(state: &mut State, walker: &Walker, tick: u64) -> Steer {
    steer_or_search(state, walker, tick, false)
}

/// The search of `walker`'s path outside its updates, without the step
/// and its look-ahead check (SPEC-0019, "After the swing").
pub fn search(state: &mut State, walker: &Walker, tick: u64) {
    steer_or_search(state, walker, tick, true);
}

fn steer_or_search(state: &mut State, walker: &Walker, tick: u64, search_only: bool) -> Steer {
    // An amphibious unit searches its move kind's grid (hub #14: the
    // Giant Sea Turtle).
    let amphibious = state
        .unit(Some(walker.handle))
        .and_then(|u| state.data.units.get(&u.type_id))
        .is_some_and(|t| t.move_type == "amph")
        && state.amphibious.is_some();
    if amphibious {
        std::mem::swap(&mut state.grid, &mut state.amphibious);
    }
    let steer = steer_in_grid(state, walker, tick, search_only);
    if amphibious {
        std::mem::swap(&mut state.grid, &mut state.amphibious);
    }
    steer
}

fn steer_in_grid(state: &mut State, walker: &Walker, tick: u64, search_only: bool) -> Steer {
    if state.grid.is_none() {
        return Steer::Walk(walker.order);
    }
    // A group made by the chase right after a swing, its target in reach,
    // is not handled: no search, no look-ahead (SPEC-0021; c-RZJ-1:
    // footman 2 from 7210, the elemental from 7244).
    if state.quiet_paths.contains(&walker.handle) {
        return Steer::Stand(walker.order);
    }
    let (at, order_cells) = (to_cells(walker.here), to_cells(walker.order));
    // The high-level search ignores units, and the footprint of the
    // building walked to (SPEC-0029).
    let footprint = walker
        .building
        .and_then(|b| state.unit(Some(b)))
        .and_then(|b| b.footprint.as_ref())
        .map(|f| (f.red().to_vec(), f.green().to_vec()));
    // After an arrival at W: W moves on along the cluster's list and the
    // unit searches its own list to it (SPEC-0025).
    if let (Some(grid), Some(f)) = (state.grid.as_mut(), state.paths.get_mut(&walker.handle))
        && f.advance
    {
        let (j, w) = next_segment(&f.cluster, f.w);
        if let Some(j) = j {
            f.w = j;
        }
        f.stop_at = w;
        let place = w.unwrap_or(order_cells);
        // The building walked to does not block it (SPEC-0029).
        if let Some((red, green)) = &footprint {
            grid.stamp(red, green, false);
        }
        let found = member_search(
            grid,
            at,
            place,
            order_cells,
            walker.class,
            walker.tree.is_some(),
        );
        if let Some((red, green)) = &footprint {
            grid.stamp(red, green, true);
        }
        let (waypoints, reached) =
            found.map_or_else(|| (Vec::new(), false), |f| (f.points, f.reached));
        f.waypoints = waypoints;
        f.reached = reached;
        f.current = 0;
        f.local.clear();
        f.next = Next::Search;
        f.touching = false;
        f.advance = false;
        f.take_segment(order_cells);
    }
    let fresh = !state.paths.contains_key(&walker.handle);
    let priority = state.ai_path_priority.remove(&walker.handle);
    // A new path finding the high-level budget used up is refused for
    // the update (SPEC-0021, "High-level budgets").
    let wander = state
        .critters
        .get(&walker.handle)
        .is_some_and(|&(_, walking)| walking);
    // A gathering walk's cluster search counts in the 2000 / 300 table, the
    // others' in the 5000 / 800 one (SPEC-0021; c-SEA-1 at 0.12: the builders
    // and the workers; c-SEA-4: footman 42667 and the Blood Mage refused in
    // turn from 193.641357 on).
    // PROVISIONAL: what chooses the table is not read.
    let gathering = state
        .unit(Some(walker.handle))
        .and_then(|u| u.movement)
        .is_some_and(|m| {
            matches!(
                m.order,
                super::movement::Order::Gather { .. }
                    | super::movement::Order::Work { .. }
                    | super::movement::Order::Return { .. }
            )
        });
    let player = usize::from(move_kind(state, walker.handle) & 0xF);
    // A member of a group makes no search in the 5000 / 800 table: the group made
    // one for all (`charge_group_search`; c-SEA-4: ghoul 42830 and two more
    // searching at 254.449905 with the table at 5001).
    let member = walker.cluster > 1 && walker.chase.is_none() && !gathering;
    let high_used = if wander {
        state.budget.high_wander > WANDER_HIGH_BUDGET
    } else if gathering {
        state.budget.high[player] > HIGH_BUDGET
    } else {
        !member && state.budget.window_high[player] > CAPTAIN_BUDGET
    };
    // Not one whose start and goal share a block or a node: that call
    // runs no search (SPEC-0021, "Searches that need no high-level
    // search"; c-SEA-4: ghoul 33702 at 178.038803, the table at 5001).
    let direct = || {
        state
            .grid
            .as_ref()
            .is_some_and(|g| path::high_level_direct(g, at, order_cells, walker.class))
    };
    if fresh && high_used && !priority && !direct() {
        return Steer::Hold;
    }
    let reassigned_fresh = state.ai_reassigned_fresh.remove(&walker.handle);
    // Out of its mine at its own update with none waiting, a worker's
    // walk back is searched in that update from where it went in, before
    // it was put out (c-SDE-1: unit 4 at 41.398857, hub #15).
    let from_entry = if fresh {
        state.mine_entries.remove(&walker.handle).map(to_cells)
    } else {
        None
    };
    let search_at = from_entry.unwrap_or(at);
    // The high-level search sees the static pathing map alone: no building
    // there, also the gold mine under an entangled or haunted one at the
    // target's place (SPEC-0020; c-SEA-1: wisp 11812's search of 0.12
    // costs 3). PROVISIONAL: only the buildings at the target's place are
    // lifted.
    // So is a building chased (c-SEA-4: ghouls 42894, 43414 and 42830 to burrow
    // 41919 at 261.975891, 2, 2 and 3 steps to its centre; its group's walk to the
    // same place runs out the limit).
    let chased = walker
        .chase
        .filter(|c| !c.corpse)
        .and_then(|_| state.unit(Some(walker.handle))?.movement)
        .and_then(|m| match m.order {
            super::movement::Order::Attack { target } => {
                state.unit(Some(target))?.footprint.as_ref().map(|_| target)
            }
            _ => None,
        });
    let stacked = walker.building.or(chased).filter(|_| fresh).and_then(|b| {
        let at = state.unit(Some(b)).map(|u| (u.x, u.y))?;
        let (mut red, mut green) = (Vec::new(), Vec::new());
        for &o in &state.units {
            if let Some(f) = state
                .unit(Some(o))
                .filter(|u| (u.x, u.y) == at)
                .and_then(|u| u.footprint.as_ref())
            {
                red.extend_from_slice(f.red());
                green.extend_from_slice(f.green());
            }
        }
        Some((red, green))
    });
    let lifted = stacked.as_ref();
    if let (Some((red, green)), Some(grid)) = (lifted, state.grid.as_mut()) {
        grid.stamp(red, green, false);
    }
    // The first search, with limit 5000, is counted in the budget; the
    // path comes from the second (SPEC-0020, "Two searches, and a
    // target's footprint"). For a tree the blocks around it are free.
    let class = walker.class;
    // A unit alone keeps its cluster's list and walks its own list to the
    // cluster's current waypoint (c-RXD-1: creep 7 at 4561).
    let alone = walker.chase.is_none() && walker.place.is_none() && walker.cluster <= 1;
    let mut plan: (Vec<[u32; 2]>, usize, Option<[u32; 2]>) = (Vec::new(), 0, None);
    let high = fresh.then(|| {
        let grid = state.grid.as_mut().unwrap();
        let (cost, found) = if alone {
            let tree = walker.tree.is_some();
            let (cost, cluster) = if tree {
                path::high_level_to_target(grid, search_at, order_cells, class)
            } else {
                let cost = if wander {
                    path::high_level_cost_limited(
                        grid,
                        search_at,
                        order_cells,
                        class,
                        WANDER_HIGH_LIMIT,
                    )
                } else {
                    path::high_level_cost(grid, search_at, order_cells, class)
                };
                // A wander has no list: its searches go to its point
                // (c-SEA-1: critter 9436 from 39.626438, every search to
                // the wander point; turtle 9516, its high-level path the
                // goal point only).
                let cluster = if wander {
                    None
                } else {
                    path::high_level_cluster(grid, search_at, order_cells, class)
                };
                (cost, cluster)
            };
            let list = cluster.map(|f| f.points).unwrap_or_default();
            let (j, w) = next_segment(&list, 0);
            let place = w.unwrap_or(order_cells);
            let found = member_search(grid, search_at, place, order_cells, class, tree);
            // A wander's high-level path is its point only (c-SEA-1:
            // turtle 9516; critter 9436, every search to the wander point).
            let found = if wander {
                let half = |p: [u32; 2]| p.map(|c| mul(c, 0x3F00_0000));
                Some(path::Found {
                    points: vec![half(search_at), half(order_cells)],
                    reached: true,
                    iterations: 0,
                    clear: false,
                })
            } else {
                found
            };
            plan = (list, j.unwrap_or(0), w);
            (cost, found)
        } else if walker.tree.is_some() {
            path::high_level_to_target(grid, search_at, order_cells, class)
        } else {
            let cost = path::high_level_cost(grid, search_at, order_cells, class);
            let found = path::high_level(grid, search_at, order_cells, class);
            let own = found
                .as_ref()
                .filter(|_| walker.chase.is_some() && !walker.cast)
                .and_then(|f| own_way(grid, search_at, &f.points, class));
            match own {
                Some((j, w, own)) => {
                    plan = (found.map(|f| f.points).unwrap_or_default(), j, Some(w));
                    (cost, Some(own))
                }
                None => (cost, found),
            }
        };
        if wander {
            state.budget.high_wander += cost;
        } else if gathering {
            state.budget.high[player] += cost;
        } else if !member {
            state.budget.window_high[player] += cost;
        }
        found
    });
    if let (Some((red, green)), Some(grid)) = (lifted, state.grid.as_mut()) {
        grid.stamp(red, green, true);
    }
    // A new path is a new walk (SPEC-0024, "Walks").
    if !state.paths.contains_key(&walker.handle) && !priority {
        super::table::path_searched(state, walker.handle);
    }
    let build_walk = state
        .unit(Some(walker.handle))
        .and_then(|u| u.movement)
        .is_some_and(|m| matches!(m.order, super::movement::Order::Build { .. }));
    let others = others(state, walker.handle);
    let grid = state.grid.as_ref().unwrap();
    let held = state.path_holds.remove(&walker.handle);
    let way_passed = state.ways_passed.remove(&walker.handle);
    let mut follow = state.paths.remove(&walker.handle).unwrap_or_else(|| {
        let (waypoints, reached) = high.flatten().map_or_else(
            || (Vec::new(), false),
            |found| (found.points, found.reached),
        );
        let mut follow = Follow {
            waypoints,
            reached,
            current: 0,
            goal: order_cells,
            final_goal: true,
            way_passed,
            local: Vec::new(),
            partial: false,
            stuck: false,
            target: 0,
            next: Next::Search,
            hold_until: held.unwrap_or(0),
            wait: 0,
            made: false,
            patience: 0,
            touching: false,
            order: order_cells,
            cluster: plan.0,
            w: plan.1,
            stop_at: plan.2,
            turn_to: None,
            advance: false,
            at_w: false,
            new_group: held.is_some(),
            end_blocked: false,
            turning_in: false,
            from_entry,
            // A new path after a melee-AI reassignment (`ai_reassigned_fresh`).
            ai_reassigned: reassigned_fresh,
            build_walk: false,
            own_list: false,
            way: Way::Tested,
        };
        follow.take_segment(order_cells);
        follow
    });
    let at_tree = super::harvest::at_tree(state, walker.handle);
    let standby_walk = super::harvest::standby_walk(state, walker.handle);
    let pushed_walk = super::harvest::pushed_walk(state, walker.handle);
    // The tree's cells that can be touched: not those also covered by a
    // tree created later, whose entries come first there and close the
    // cell (c-RYP-1: peasant 3's search of 4929).
    let tree_cells = walker
        .tree
        .and_then(|t| match state.objects.get(&t) {
            // A felled one has none left.
            Some(super::Object::Destructable(d)) if d.alive => {
                let later: HashSet<(i32, i32)> = state
                    .objects
                    .iter()
                    .filter(|&(&o, _)| o > t)
                    .filter_map(|(_, o)| match o {
                        super::Object::Destructable(e) if e.alive => Some(e.footprint.red()),
                        _ => None,
                    })
                    .flatten()
                    .copied()
                    .collect();
                Some(
                    d.footprint
                        .red()
                        .iter()
                        .copied()
                        .filter(|c| !later.contains(c))
                        .collect::<Vec<_>>(),
                )
            }
            _ => None,
        })
        .unwrap_or_default();
    // A unit sent to its captain ends its local search touching the
    // captain's own agent (SPEC-0027; c-SEA-4: ghoul 42460's search of
    // 159.442474 ending at (8720, 5104), 80 short of the agent).
    let captain_group = on_captain_group(state, walker.handle);
    let formation = captain_group && super::movement::in_captain_formation(state, walker.handle);
    let captain_cells = if captain_group || state.captain_walkers.contains_key(&walker.handle) {
        state
            .table
            .captain_members
            .iter()
            .find(|(_, members)| members.contains(&walker.handle))
            .and_then(|(key, _)| state.captain_agents.get(key))
            .map(|agent| path::occupied_cells(to_cells(agent.origin), 0))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    // A walk to an item ends its search touching the item's cell (c-SEA-4: the
    // Blood Mage's path of 202.517899 to (2775.5, -7766.5) ending at (2736,
    // -7824)).
    let item_cells = state
        .unit(Some(walker.handle))
        .and_then(|u| u.movement)
        .and_then(|m| match m.order {
            super::movement::Order::PickUp { .. } => Some(path::occupied_cells(order_cells, 0)),
            _ => None,
        })
        .unwrap_or_default();
    // A chase of a building touches its footprint, as a walk to it does (c-SEA-4:
    // beetle 43808's search of 253.397095 to burrow 41919 ending at (9360, 8048),
    // walked to straight).
    let attacked = walker
        .chase
        .filter(|c| !c.corpse)
        .and_then(|_| state.unit(Some(walker.handle))?.movement)
        .and_then(|m| match m.order {
            super::movement::Order::Attack { target } => {
                state.unit(Some(target))?.footprint.as_ref()
            }
            _ => None,
        })
        .map(|f| f.red().to_vec())
        .unwrap_or_default();
    let group = super::movement::group_of(state, walker.handle);
    let kind = move_kind(state, walker.handle);
    let mut shared = Shared {
        attacked,
        budget: &mut state.budget,
        paths: &mut state.paths,
        random: &mut state.random,
        buildings: &state.building_cells,
        events: Vec::new(),
        search_only,
        // A worker ends its local search touching its tree, except between
        // its first arrival there and the end of its first work (SPEC-0020,
        // "Trees in the local search"; c-RYP-1: peasant 0 at 313 and 3993,
        // peasant 5 at 1315).
        // Nor its mine after its standby (`harvest::standby_walk`), nor after a
        // push off it (SPEC-0022; c-SEA-2: peon 11119's search of 115.944489).
        building: footprint
            .map(|f| f.0)
            .filter(|_| !standby_walk && !pushed_walk)
            .unwrap_or_else(|| {
                if at_tree {
                    Vec::new()
                } else {
                    tree_cells.clone()
                }
            }),
        tree: tree_cells,
        captain: captain_cells,
        captain_group,
        formation,
        item: item_cells,
        group,
        kind,
        // After a push the end of its walk is its arrival too (c-SEA-2: peon
        // 11119 waiting at 118.972824 at the end of its walk east of mine 700).
        standby: standby_walk || pushed_walk,
    };
    let limit = if wander {
        WANDER_LOCAL_LIMIT
    } else {
        LOCAL_LIMIT
    };
    follow.build_walk = build_walk;
    let decided = decide(&mut follow, grid, &others, &mut shared, walker, tick, limit);
    let events = shared.events;
    for e in &events {
        if e.kind == PathEventKind::MadeWait
            && let Some(agent) = state.captain_agents.values_mut().find(|a| a.handle == e.a)
        {
            agent.wait = MADE_TO_WAIT;
        }
    }
    // An arrived unit searches a new path at its next update.
    // A worker at its gold mine gives its walk up as it goes in or starts
    // to wait (`harvest::start_waiting`; c-RXI-1: walks freed at 877).
    let at_mine = state.unit(Some(walker.handle)).and_then(|u| u.movement).is_some_and(|m| {
        matches!(m.order, super::movement::Order::Work { target } | super::movement::Order::Gather { target } | super::movement::Order::Return { building: target } if super::harvest::is_mine(state, target) || state.unit(Some(target)).is_some_and(|b| b.footprint.is_some()))
    });
    if decided != Steer::Hold || follow.advance {
        state.paths.insert(walker.handle, follow);
    } else if !at_mine {
        super::table::walk_dropped(state, walker.handle);
    }
    if let Some(trace) = &mut state.path_trace {
        trace.extend(events);
    }
    decided
}

fn decide(
    follow: &mut Follow,
    grid: &Grid,
    others: &Others,
    shared: &mut Shared,
    walker: &Walker,
    tick: u64,
    limit: u32,
) -> Steer {
    // A builder whose segment goal is a waypoint of its cluster's path, not
    // its site, ends that walk within its reach of 3.125 cells (100) of it:
    // it stands this update and searches anew at the next (SPEC-0020, "End
    // of a walk within its reach distance"; c-SEA-4: peasant 43689 at
    // 20.457567, 3.052 from W).
    if follow.build_walk
        && follow.final_goal
        && follow.stop_at.is_some()
        && super::movement::in_range(walker.here, to_world(follow.goal), BUILD_REACH)
    {
        // Not turned to it, it turns this update and searches an update
        // later (c-SEA-4: acolyte 33563 standing at 63.833 and 63.863, its
        // search at 63.893).
        let w = to_world(follow.goal);
        let (dx, dy) = (sub(w[0], walker.here[0]), sub(w[1], walker.here[1]));
        let off = super::facing::angle_difference(super::movement::angle(dx, dy), walker.heading);
        if real(off).abs() > 0.2 && !follow.at_w {
            follow.at_w = true;
            return Steer::Stand(w);
        }
        follow.at_w = false;
        follow.advance = true;
        return Steer::Hold;
    }
    if follow.at_w {
        follow.at_w = false;
        follow.advance = true;
        return Steer::Hold;
    }
    if follow.waypoints.is_empty() {
        return Steer::Walk(walker.order);
    }
    let (at, class) = (to_cells(walker.here), walker.class);
    // Its searches and line test see some units its look-ahead does not
    // (`Others`; c-SEA-4: ghoul 43329's line test of 102.022141 stopped
    // by acolyte 42945).
    let searched_cells: HashSet<(i32, i32)>;
    let searched = if others.search_cells.is_empty() {
        WithUnits {
            grid,
            occupied: &others.standing,
        }
    } else {
        searched_cells = others
            .standing
            .union(&others.search_cells)
            .copied()
            .collect();
        WithUnits {
            grid,
            occupied: &searched_cells,
        }
    };
    // A chase with a new goal has a new path, which waits for no one.
    if walker.chase.is_some() && to_cells(walker.order) != follow.order {
        follow.wait = 0;
    }
    // On a walk to its captain's agent a new goal gives the unit a new place:
    // the waypoint W of the new list, or the goal itself. In the same square of
    // 2 x 2 cells as the old one it is not changed: the unit keeps its path and
    // the old place (SPEC-0025, "When a member searches again"; c-SEA-4: ghoul
    // 33702 at 209.149109, footman 42667 at 198.561127). Else it asks for a
    // search to it, which the throttle may hold (SPEC-0027, "Waypoints on the
    // way"; c-SEA-4: the Blood Mage at 200.542007, from the captain's place to
    // (2768, -7728), searched at 200.781509).
    let order = to_cells(walker.order);
    if walker.chase.is_none()
        && !shared.captain.is_empty()
        && !shared.captain_group
        && order != follow.order
    {
        // The mark of reach was for the old goal.
        follow.touching = false;
        let (waypoints, reached) = path::high_level(grid, at, order, class).map_or_else(
            || (Vec::new(), false),
            |found| (found.points, found.reached),
        );
        let (j, w) = next_segment(&waypoints, 0);
        let old_place = follow.stop_at.unwrap_or(follow.order);
        follow.cluster = waypoints.clone();
        follow.w = j.unwrap_or(0);
        follow.order = order;
        if square(w.unwrap_or(order)) == square(old_place) {
            follow.stop_at = w.map(|_| old_place);
            follow.turn_to = w.map(|w| (old_place, w));
        } else {
            follow.stop_at = w;
            if let Some(w) = w {
                let found = path::high_level(grid, at, w, class);
                follow.reached = found.as_ref().is_some_and(|f| f.reached);
                follow.waypoints = found.map(|f| f.points).unwrap_or_default();
            } else {
                follow.way = Way::Tested;
                follow.waypoints = waypoints;
                follow.reached = reached;
            }
            follow.current = 0;
            follow.take_segment(order);
            follow.next = Next::Search;
            follow.own_list = true;
            if follow.waypoints.is_empty() {
                return Steer::Walk(walker.order);
            }
        }
    }
    // The first search allowed to a new place ends a wait of either kind.
    // Refused, the wait runs on, the unit turned to the new place, and after it
    // the old path goes on (SPEC-0021, "A new goal during a wait"; c-SEA-4:
    // ghoul 42460 off again at 205.312088, 33702 on its old path at 205.701279,
    // beetle 39552 at 203.271332).
    if walker.chase.is_none()
        && !shared.captain.is_empty()
        && !shared.captain_group
        && follow.wait > 0
        && follow.next == Next::Search
        && tick >= follow.hold_until
    {
        follow.wait = 0;
    }
    // A worker in reach of its tree arrives there during a wait too (c-SEA-4:
    // peon 42149, made to wait at 230.479752, at its work from 230.539627).
    // PROVISIONAL: read on this one; other walks' arrivals in a wait are open.
    if follow.wait > 0
        && walker.tree.is_some()
        && walker.arrive.is_some_and(|(reach, _, _)| {
            follow.touching || super::movement::within_reach(walker.here, walker.order, reach)
        })
    {
        follow.wait = 0;
    }
    if follow.wait > 0 {
        follow.wait -= 1;
        // A member of a group turns to its own place (SPEC-0021; c-SEA-4:
        // footman 42667 waiting from 162.141861, heading 2.8164 -> 2.9915
        // toward (6624, -8992), not its segment goal (6896, -8912)).
        if walker.cluster > 1 {
            return Steer::Stand(walker.order);
        }
        return Steer::Stand(member_place(follow, to_world(follow.goal)));
    }
    // A member of a formation onto its captain's unit within reach of its own
    // place has arrived: it stands and passes the test again at every update, with
    // no block and no search (SPEC-0027, "The walk to the captain unit"; c-SEA-4:
    // grunt 43590 from 236.896408, 11.98 from its place).
    if shared.captain_group && super::movement::within_reach(walker.here, walker.order, ARRIVAL) {
        if !turned_to(walker.here, walker.order, walker.heading) {
            return Steer::Stand(walker.order);
        }
        return Steer::Keep;
    }
    // A member that stands at the captain's agent has the mark: it turns to its
    // place, and turned to it passes the arrival test, its path kept (SPEC-0027,
    // "A member that stands beside the agent"; c-SEA-4: footman 42667 at
    // 223.818604, 223.848541 and 223.908417).
    if shared.captain_group && follow.touching {
        let (dx, dy) = (
            sub(walker.order[0], walker.here[0]),
            sub(walker.order[1], walker.here[1]),
        );
        let off = super::facing::angle_difference(super::movement::angle(dx, dy), walker.heading);
        if real(off).abs() > 0.2 {
            return Steer::Stand(walker.order);
        }
        follow.touching = false;
        return Steer::Keep;
    }
    // A chase with a new goal: a new chase path; the attacker's own path
    // stays when its waypoint does (SPEC-0019).
    if walker.chase.is_some() && order != follow.order {
        let (waypoints, reached) = path::high_level(grid, at, order, class).map_or_else(
            || (Vec::new(), false),
            |found| (found.points, found.reached),
        );
        // Past a waypoint its own list goes to its group's next one: it stays with that.
        let (j, w) = next_segment(&waypoints, 0);
        if !follow.cluster.is_empty() {
            follow.way = Way::Tested;
            follow.order = order;
            if w.is_some() && w == follow.stop_at {
                follow.cluster = waypoints;
                follow.w = j.unwrap_or(0);
                return decide(follow, grid, others, shared, walker, tick, limit);
            }
            follow.cluster.clear();
            follow.stop_at = None;
            // Its old place, to compare with below, is none.
            follow.final_goal = true;
        }
        let (old_goal, old_final) = (follow.goal, follow.final_goal);
        follow.way = Way::Tested;
        follow.waypoints = waypoints;
        follow.reached = reached;
        follow.current = 0;
        follow.order = order;
        follow.take_segment(order);
        if follow.final_goal || old_final || follow.goal != old_goal {
            follow.next = Next::Search;
            // To another waypoint it goes by its own list.
            if !walker.cast
                && let Some((j, w, own)) = own_way(grid, at, &follow.waypoints, class)
            {
                follow.cluster = std::mem::replace(&mut follow.waypoints, own.points);
                follow.reached = own.reached;
                follow.w = j;
                follow.stop_at = Some(w);
                follow.current = 0;
                follow.take_segment(order);
            }
        }
        if follow.waypoints.is_empty() {
            return Steer::Walk(walker.order);
        }
    }
    // A wisp whose walk goes to its tree now. At the end of a path that did not
    // get to a waypoint of its route it goes on as any worker (SPEC-0029, "Night
    // Elf: wisps on trees"; c-SEA-4: 43321 at (8487.58, -6543.98) from
    // 233.388702, waypoint (8496, -6608), its tree at (8192, -5824)).
    // So it does at the end of one that did: it walks a last leg to the tree from
    // there (43321 at 239.056915, from the waypoint (8048, -5840) to the tree at
    // (8064, -5824), put on it at 239.116791).
    let wisp_there = walker.wisp && follow.stop_at.is_none();
    // Arrival at its place: within the order's reach and turned to it;
    // it stands, keeps its heading, and searches again at its next update
    // (SPEC-0019; c-RYP-1 peasant 4 at 847).
    // The place is the target itself for a visible unit target (a gold
    // mine), else the current waypoint (SPEC-0019).
    if let Some((reach, direction, at_order)) = walker.arrive {
        // The place: W of the cluster's list, or the order point.
        let place = match follow.stop_at {
            Some(w) if !at_order => to_world(w),
            _ if at_order => walker.order,
            // A walk to a tree tests its reach against the tree itself, not
            // its segment's end (c-SEA-4: peon 42019 at 148.884430, 3.97 cells
            // from its local end, 7.6 from its tree, walks on).
            _ if walker.tree.is_some() => walker.order,
            _ => to_world(follow.goal),
        };
        let (dx, dy) = (sub(place[0], walker.here[0]), sub(place[1], walker.here[1]));
        let off = super::facing::angle_difference(super::movement::angle(dx, dy), direction);
        let in_reach = super::movement::within_reach(walker.here, place, reach);
        if in_reach || follow.touching {
            // Not yet turned to it: it stands and turns this update
            // (c-RYP-1: peasant 5 at 1009, arrived at 1015).
            // After its standby a worker turns to its mine with the turn of
            // the update (0.6) and arrives when that turn brings it within
            // 0.2 (c-SEA-1: peon 11229 at the end of its path at 119.422577,
            // turning at 119.452560 and 119.482544, waiting from 119.512527).
            // PROVISIONAL: read on this one walk.
            let within = if shared.standby { 0.8 } else { 0.2 };
            if real(off).abs() > within {
                return Steer::Stand(place);
            }
            // At its target, or touching its tree: the walk ends there
            // (SPEC-0029, "Arriving at the tree"); else a new search at the
            // next update.
            if wisp_there && follow.touching || follow.final_goal && follow.stop_at.is_none() {
                return Steer::Arrived;
            }
            if follow.stop_at.is_some() {
                // The walk of the AI's order ends at W (as below).
                follow.ai_reassigned = false;
                follow.advance = true;
                follow.local.clear();
            } else if !follow.final_goal {
                follow.next = Next::Segment;
            }
            return Steer::Hold;
        }
    }
    // A walk to cast at a unit has its own (`segment_reached`; c-SEA-4: murloc
    // 36758 at 188.122833).
    if let Some(chase) = walker.chase
        && !walker.cast
        && let Some(steer) = at_waypoint(follow, grid, walker, chase.reach, tick)
    {
        return steer;
    }
    // A waypoint of its group's path in range of the attack ends a chase's walk: the
    // attacker stands, first turned to it, and at its next update the group goes on to
    // the next waypoint and the attacker searches its own list there from its place.
    // The waypoints of that list end a segment only (SPEC-0020, "End of a walk within
    // its reach distance"; c-SEA-4: headhunter 38423, W (634.5, 634.5) at 276.7, its
    // own (642.5, 640.5) walked to its end at 279.799042, W (658.5, 642.5) at 279.978119).
    let chase_place = if follow.cluster.is_empty() {
        (!follow.final_goal).then_some(follow.goal)
    } else {
        follow.stop_at
    };
    if let Some(chase) = walker.chase
        && !walker.cast
        && follow.next == Next::Walk
        && follow.way == Way::Tested
        && (tick >= follow.hold_until || !follow.cluster.is_empty())
        && let Some(place) = chase_place.map(to_world)
        && super::movement::in_range(walker.here, place, chase.reach)
    {
        if !turned_to(walker.here, place, walker.heading) {
            return Steer::Stand(place);
        }
        if follow.cluster.is_empty() {
            follow.cluster = follow.waypoints.clone();
            follow.w = follow.current;
        }
        follow.local.clear();
        follow.advance = true;
        return Steer::Keep;
    }
    // A walk to cast takes the next waypoint at once, with the local search alone
    // (c-SEA-4: murloc 36758 at 188.392273).
    let mut passed = false;
    if let Some(chase) = walker.chase
        && follow.cluster.is_empty()
        && follow.next == Next::Walk
        && !follow.final_goal
        && follow.way == Way::Tested
        && super::movement::in_range(walker.here, to_world(follow.goal), chase.reach)
    {
        // Its search still held, it does not walk on along its old path
        // (c-SEA-4: the Blood Mage at 201.110825, searching at 201.320389).
        if tick < follow.hold_until && !walker.cast {
            follow.take_segment(order);
            follow.way = Way::Held;
            follow.next = Next::Search;
            follow.local.clear();
            return Steer::Keep;
        }
        follow.take_segment(order);
        follow.next = Next::Search;
        passed = true;
    }
    // The end of a segment at a waypoint: within 0.49 blocks of it the
    // next segment is searched at once, the unit walking on (SPEC-0020,
    // step 3; c-RXD-1: creep 7 at 5215).
    if follow.next == Next::Walk
        && !follow.final_goal
        && (walker.chase.is_none() || follow.way != Way::Tested || !follow.cluster.is_empty())
    {
        let half = |c: u32| mul(c, 0x3F00_0000);
        let (dx, dy) = (
            sub(half(at[0]), half(follow.goal[0])),
            sub(half(at[1]), half(follow.goal[1])),
        );
        if real(add(mul(dx, dx), mul(dy, dy))) <= real(mul(SEGMENT_END, SEGMENT_END)) {
            follow.next = Next::Segment;
        }
    }
    if follow.next == Next::Segment {
        follow.take_segment(order);
        follow.next = Next::Search;
    }
    // The unit's own list to its new place is made with the local search, from
    // where it is then (SPEC-0020, "Two searches"; c-SEA-4: ghoul 42460 at
    // 209.238922, its place new since 209.149109, to the waypoint (8496, 6384)).
    if follow.own_list
        && follow.next == Next::Search
        && tick >= follow.hold_until
        && shared
            .budget
            .open_to(usize::from(shared.kind & 0xF), walker.handle, tick)
    {
        follow.own_list = false;
        if let Some(found) = path::high_level(grid, at, follow.stop_at.unwrap_or(order), class) {
            follow.reached = found.reached;
            follow.waypoints = found.points;
            follow.current = 0;
            follow.take_segment(order);
        }
    }
    let segment_goal = to_world(follow.goal);
    // While its search is held the unit walks on along its old local path,
    // if it has one (c-RZJ-1: creep 15, goal renewed at 769, searched at
    // 787, turning and walking along the path of 727 in between).
    let held = tick < follow.hold_until && !follow.local.is_empty() && !follow.new_group;
    // A member of a group whose search is held turns to its place (SPEC-0020,
    // step 3; c-SEA-4: footman 42667 at 223.968292).
    let held_toward = if walker.cluster > 1 {
        walker.order
    } else {
        segment_goal
    };
    if follow.next == Next::Search && !held {
        if tick < follow.hold_until {
            // A cast walk turns to its order point meanwhile (c-SEA-4: murloc
            // 36758 at 188.152771, heading 2.005695).
            if walker.cast {
                return Steer::Stand(walker.order);
            }
            return Steer::Stand(held_toward);
        }
        if !shared
            .budget
            .asked(usize::from(shared.kind & 0xF), walker.handle, tick)
        {
            // Queued for a later window, without the hold.
            follow.hold_until = 0;
            return Steer::Stand(held_toward);
        }
        follow.new_group = false;
        follow.end_blocked = false;
        let entry = follow.from_entry.take();
        let at = entry.unwrap_or(at);
        let search_at = at;
        let found = match walker.chase {
            // A member's search ends at the agent before any goal, short of it
            // too (c-SEA-4: footman 43219 at 223.788666, to a point of its
            // high-level path).
            None if shared.captain_group && !shared.captain.is_empty() => path::local_touching(
                &searched,
                search_at,
                follow.goal,
                class,
                limit,
                &shared.captain,
            ),
            Some(_)
                if follow.final_goal && follow.stop_at.is_none() && !shared.attacked.is_empty() =>
            {
                path::local_to_building(
                    &searched,
                    search_at,
                    follow.goal,
                    class,
                    limit,
                    &shared.attacked,
                )
            }
            // A chase searches to its goal and ends where it touches its
            // target (SPEC-0019).
            Some(chase) if follow.final_goal && follow.stop_at.is_none() => path::local_touching(
                &searched,
                search_at,
                follow.goal,
                class,
                limit,
                // A corpse has none: the search runs out its limit and walks
                // to its closest node (c-SEA-4: ghoul 42830's Cannibalize
                // search of 187.159836, to cell (726, 571)).
                &if chase.corpse {
                    Vec::new()
                } else {
                    path::occupied_cells(to_cells(chase.target), chase.target_class)
                },
            ),
            // A walk to a building: the same, touching its footprint
            // (SPEC-0029).
            None if follow.final_goal && !shared.building.is_empty() => path::local_to_building(
                &searched,
                search_at,
                follow.goal,
                class,
                limit,
                &shared.building,
            ),
            None if follow.final_goal && !shared.captain.is_empty() => path::local_touching(
                &searched,
                search_at,
                follow.goal,
                class,
                limit,
                &shared.captain,
            ),
            _ if follow.final_goal && !shared.item.is_empty() => path::local_touching(
                &searched,
                search_at,
                follow.goal,
                class,
                limit,
                &shared.item,
            ),
            _ => path::local(&searched, search_at, follow.goal, class, limit),
        };
        // A search that hits the limit costs one more.
        shared.budget.used[usize::from(shared.kind & 0xF)] += if found.iterations >= limit {
            limit + 1
        } else {
            found.iterations
        };
        if shared.budget.used[usize::from(shared.kind & 0xF)] >= LONG_SEARCH {
            follow.hold_until = tick + HOLD;
        }
        follow.local = found.points;
        follow.partial = !found.reached;
        // A search that met nothing in the way walks straight to the end.
        // One from its mine's entry walks to the path's next point, from
        // where it came out (c-SDE-1: unit 4 from (112, -208) towards
        // (48, -176) at 41.398857, hub #15).
        follow.target = if found.clear && entry.is_none() {
            follow.local.len() - 1
        } else {
            1.min(follow.local.len() - 1)
        };
        follow.next = Next::Walk;
        if passed {
            return Steer::Stand(segment_goal);
        }
    }
    // Only the search, outside an update (a chase after its swing).
    if shared.search_only {
        return Steer::Stand(segment_goal);
    }
    // Arrival at the point walked to.
    let last = follow.local.len() - 1;
    if follow.target == last && (last == 0 || close(at, follow.local[last])) {
        let reached = follow.local[last];
        if shared.captain_group && !shared.captain.is_empty() {
            // At the end of its path at the agent: the mark. Else it is blocked,
            // and stays so while its search is held (c-SEA-4: footman 42667 at
            // 223.788666 and 223.938354).
            if touches(&shared.captain, at, class) {
                follow.touching = true;
                return Steer::Stand(walker.order);
            }
            if !close(follow.local[last], follow.goal) {
                if shared.formation && walker.squared_speed == 0 {
                    follow.patience = 0;
                }
                let fresh = follow.patience == 0;
                count_block(follow, shared, walker, order, at);
                if fresh && follow.patience > 1 {
                    follow.patience -= 1;
                }
                follow.local.clear();
                follow.next = Next::Search;
                return Steer::Stand(walker.order);
            }
        }
        // A wisp walking to its tree stops at the end of its path and is
        // there at its next update (c-SEA-4: wisp 33184 at 62.064106 and
        // 62.094, wisp 43103 at 1.019999 and 1.049999).
        if wisp_there {
            follow.touching = true;
            return Steer::Stand(follow.stop_at.map_or(walker.order, to_world));
        }
        if follow.partial {
            // A search again that cannot get the unit any closer to the
            // order point (its closest node is where it stands) ends the
            // order.
            //
            // PROVISIONAL: SPEC-0020 says only that the unit searches
            // again; in c-RVL-1 a footman whose order point another one
            // stood on stopped and its order ended two updates later.
            // A worker walking to a building keeps searching: it goes in
            // or delivers only touching it (SPEC-0029).
            // A path of only its own position is a block of the order's
            // walk, with the patience counter; at P = 1 the unit gives up
            // with the mark of reach and arrives once turned to the point
            // (SPEC-0025, "Blocked units"; c-RZH-1: footman 4 and the hero
            // at 7028, their orders ending at 7034 and 7040).
            if last == 0
                && follow.final_goal
                && walker.building.is_none()
                && walker.tree.is_none()
                && walker.chase.is_none()
                && follow.stop_at.is_none()
            {
                shared.events.push(PathEvent {
                    tick,
                    kind: PathEventKind::Blocked,
                    a: walker.handle,
                    b: None,
                    at: walker.here,
                });
                if follow.patience == 1 {
                    follow.touching = true;
                    return Steer::Stand(walker.order);
                }
                let fresh = follow.patience == 0;
                count_block(follow, shared, walker, order, at);
                if fresh && follow.patience > 1 {
                    follow.patience -= 1;
                }
                follow.local.clear();
                follow.next = Next::Search;
                return Steer::Stand(segment_goal);
            }
            if last == 0 && follow.final_goal && walker.building.is_none() && walker.tree.is_none()
            {
                if follow.stuck {
                    // Short of W the unit goes on with the next one.
                    if follow.stop_at.is_some() {
                        follow.advance = true;
                        follow.stuck = false;
                        follow.local.clear();
                        return Steer::Hold;
                    }
                    // A walk to cast at a unit stands to its goal's renewal
                    // (c-SEA-4: troll 40642's Ensnare walk, stopped at
                    // 185.388519, kept to the cast start at 185.538208).
                    if walker.cast {
                        return Steer::Stand(segment_goal);
                    }
                    return Steer::Arrived;
                }
                follow.stuck = true;
                return Steer::Stand(segment_goal);
            }
            // The end of a path that did not get there: blocked, with the
            // patience counter, and a new search at the next update
            // (SPEC-0025, "Blocked units"; c-RXD-1: creep 9 at 5719).
            // After its standby a worker at the end of its path has
            // arrived (`harvest::standby_walk`): it turns to its mine.
            if shared.standby && follow.final_goal {
                follow.touching = true;
                return Steer::Stand(walker.order);
            }
            if follow.final_goal {
                shared.events.push(PathEvent {
                    tick,
                    kind: PathEventKind::Blocked,
                    a: walker.handle,
                    b: None,
                    at: walker.here,
                });
                // At P = 1 a walk to a tree gives up: the mark of reach,
                // standing and turning to the tree (SPEC-0025, case 2;
                // c-RYP-1: peasant 4 at 1231).
                if follow.patience == 1 && walker.tree.is_some() {
                    follow.touching = true;
                    // A wisp turns to the waypoint.
                    let place = follow.stop_at.filter(|_| walker.wisp);
                    return Steer::Stand(place.map_or(walker.order, to_world));
                }
                // So does a walk back to a drop-off (SPEC-0029, "A return walk that is
                // boxed in"; c-SEA-4: peon 43345 at 197.658005).
                if follow.patience == 1
                    && walker.building.is_some()
                    && walker.arrive.is_some()
                    && !walker.mine
                {
                    follow.touching = true;
                    return Steer::Stand(walker.order);
                }
                // So does one to a tree whose walk's first search found no node closer
                // than its start: it stands at that one-point path's end with
                // the mark (c-SEA-4: peasant 33135's search of 161.423355,
                // its reach passing at 161.453293 at 4.23 cells).
                if follow.patience == 0 && last == 0 && walker.tree.is_some() {
                    follow.touching = true;
                    return Steer::Stand(walker.order);
                }
                // Set and lowered in the same update (P = 2 -> 1 for a
                // unit alone near its goal: peasant 4 at 1225).
                let fresh = follow.patience == 0;
                count_block(follow, shared, walker, order, at);
                if fresh && follow.patience > 1 {
                    follow.patience -= 1;
                }
                follow.local.clear();
                follow.next = Next::Search;
                return Steer::Stand(if walker.tree.is_some() {
                    walker.order
                } else {
                    segment_goal
                });
            }
            // A partial path ended short of its segment goal: the next search
            // goes to the next segment goal, not this one again (c-SEA-4: peon
            // 43261 at 179.690369, to its place (639.5, 669.5)).
            // A worker stands there without a turn; the turn comes with the
            // search (c-SEA-4: peon 43261, heading 2.1464 kept at 179.660431).
            // PROVISIONAL: read on this worker; others turn as before.
            if !follow.final_goal {
                follow.take_segment(order);
                follow.next = Next::Search;
                // The path is gone: a held search finds it standing, turning to its place
                // (c-SEA-4: huntress 41796 at 298.214142 .. 298.368347, no block).
                follow.local.clear();
                if walker.tree.is_some() {
                    return Steer::Keep;
                }
                return Steer::Stand(segment_goal);
            }
            follow.next = Next::Search;
            return Steer::Stand(segment_goal);
        }
        if follow.final_goal {
            // The end of its own list at W: it arrived there.
            if let Some(w) = follow.stop_at {
                // The walk of the AI's order ends here: its next searches
                // see its player's waiting workers (c-SEA-1: peon 10461 at W
                // at 50.485, its search of 50.515 refused by peon 11159).
                follow.ai_reassigned = false;
                follow.local.clear();
                // Not yet turned to W, it stops and turns this update and W
                // moves on at the next (c-SEA-1: wisp 10114, 0.28 off at
                // 63.683, dropped at 63.713; peon 10461 facing W at 50.485).
                // PROVISIONAL: the 0.2 of the arrival's turn is taken.
                // A wisp on its way to a tree always does (c-SEA-4: 33184, 0.198
                // off at 62.064106, turned and there at 62.094090).
                let w = to_world(w);
                let (dx, dy) = (sub(w[0], walker.here[0]), sub(w[1], walker.here[1]));
                let off =
                    super::facing::angle_difference(super::movement::angle(dx, dy), walker.heading);
                if real(off).abs() > 0.2 || walker.wisp {
                    follow.at_w = true;
                    return Steer::Stand(w);
                }
                follow.advance = true;
                return Steer::Hold;
            }
            // A walk to the captain at the end of its path, out of its reach:
            // touching the captain's agent it gets the mark of reach and turns
            // to its goal, else it is blocked (SPEC-0025, "Blocked units";
            // c-SEA-4: beetle 39552 at 201.380264 and 201.440140).
            if walker.chase.is_none() && !shared.captain.is_empty() {
                if touches(&shared.captain, at, class) {
                    follow.touching = true;
                    return Steer::Stand(walker.order);
                }
                let fresh = follow.patience == 0;
                count_block(follow, shared, walker, order, at);
                if fresh && follow.patience > 1 {
                    follow.patience -= 1;
                }
                follow.local.clear();
                follow.next = Next::Search;
                return Steer::Stand(walker.order);
            }
            // A member at the end of its path to an old place, its place
            // now elsewhere, counts as blocked (SPEC-0025, "Blocked units";
            // c-RTW-3: 900 at 5545).
            if let Some(place) = walker.place
                && !close(at, place)
            {
                // Set and lowered in the same update.
                let fresh = follow.patience == 0;
                count_block(follow, shared, walker, order, at);
                if fresh && follow.patience > 1 {
                    follow.patience -= 1;
                }
                shared.events.push(PathEvent {
                    tick,
                    kind: PathEventKind::Blocked,
                    a: walker.handle,
                    b: None,
                    at: walker.here,
                });
                follow.next = Next::Search;
                follow.local.clear();
                return Steer::Stand(segment_goal);
            }
            // A walk to a tree that ends out of reach but touching the
            // tree: no patience, it stands and turns to the tree, counted
            // as within reach (c-RYP-1: peasant 5 at 1297).
            if let Some((reach, _, _)) = walker.arrive
                && walker.tree.is_some()
                && !follow.touching
                && !super::movement::within_reach(walker.here, walker.order, reach)
                && touches(&shared.tree, at, class)
            {
                follow.touching = true;
                shared.events.push(PathEvent {
                    tick,
                    kind: PathEventKind::Blocked,
                    a: walker.handle,
                    b: None,
                    at: walker.here,
                });
                return Steer::Stand(walker.order);
            }
            // Out of reach and not touching: blocked, with the patience
            // counter; at P = 1 it gives up and gets the mark of reach
            // (SPEC-0025, "Blocked units", case 2; c-RYP-1: peasant 4 at
            // 1225 and 1231).
            if let Some((reach, _, _)) = walker.arrive
                && walker.tree.is_some()
                && !follow.touching
                && !super::movement::within_reach(walker.here, walker.order, reach)
            {
                if follow.patience == 1 {
                    follow.touching = true;
                } else {
                    let fresh = follow.patience == 0;
                    count_block(follow, shared, walker, order, at);
                    if fresh && follow.patience > 1 {
                        follow.patience -= 1;
                    }
                    follow.local.clear();
                    follow.next = Next::Search;
                }
                shared.events.push(PathEvent {
                    tick,
                    kind: PathEventKind::Blocked,
                    a: walker.handle,
                    b: None,
                    at: walker.here,
                });
                return Steer::Stand(walker.order);
            }
            // A flee at the end of its path still outside its limit of the goal
            // goes on: it stands and tries a new local path at each update
            // until one is found (c-SBJ-1: the Dreadlord at its last waypoint at
            // 13.829909, a path found at 13.949908; analyst 11-14 22:30).
            if walker.flee && !super::movement::in_range(walker.here, walker.order, 0) {
                follow.local.clear();
                follow.next = Next::Search;
                return Steer::Stand(walker.order);
            }
            // A chase at the end of its path: the member step reports it
            // blocked and it stands; the group arrives at its next update
            // (c-SAK-1: footman 2 blocked at 919, swinging at 925).
            // A walk with no path (its local path only its own position) has no
            // stop: it arrives at its first update when turned (c-SBI-1: the
            // ogre's chase of 2.099999, arrived at 2.129998).
            let no_path = follow.local.len() <= 1 && follow.local.first().is_none_or(|&p| p == at);
            if walker.chase.is_some() && !follow.end_blocked && !no_path {
                follow.end_blocked = true;
                shared.events.push(PathEvent {
                    tick,
                    kind: PathEventKind::Blocked,
                    a: walker.handle,
                    b: None,
                    at: walker.here,
                });
                return Steer::Stand(segment_goal);
            }
            // Then it arrives once its walk heading is within 0.2 of its goal
            // point, turning at its update until then (SPEC-0019; c-SBJ-1: the
            // ogre 0.7584 off at its stop of 1.799998, 0.2584 at 1.829998,
            // arrived at 1.859998; c-SAK-1: footman 2, 0.6882 at 919, arrived at
            // 925).
            if walker.chase.is_some() {
                let to = walker.order;
                let (dx, dy) = (sub(to[0], walker.here[0]), sub(to[1], walker.here[1]));
                let off =
                    super::facing::angle_difference(super::movement::angle(dx, dy), walker.heading);
                if real(off).abs() > 0.2 {
                    return Steer::Stand(to);
                }
            }
            // A walk to a building stands at the end of its path, where it
            // touched the building, before it goes in (SPEC-0029).
            if !shared.building.is_empty() && !follow.turning_in {
                shared.events.push(PathEvent {
                    tick,
                    kind: PathEventKind::Blocked,
                    a: walker.handle,
                    b: None,
                    at: walker.here,
                });
            }
            // At the end of its path to a mine a worker turns its walk heading
            // to the mine's point, 0.6 rad an update, and arrives at the next
            // update with 0.2 or less left: one more update for a turn over
            // 0.8 (c-RXD-1: peasant 1048687 stopped 0.971 off at 21.747351,
            // arrived at 21.807341; c-RXI-1: worker 0, 0.6596 off at 5.339851,
            // arrived at the next update). PROVISIONAL: the tolerance 0.2 lies
            // in the range read, 0.0596 .. 0.371.
            // So too a worker at the end of its path back to its hall (c-SEA-4:
            // peasant 41372 stopped 1.110 off at 129.200363, arrived at
            // 129.230301, 9.47 cells from the hall's point).
            let back = walker.building.is_some() && !walker.mine && walker.arrive.is_some();
            if (walker.mine || back)
                && follow.stop_at.is_none()
                && let Some((_, direction, _)) = walker.arrive
            {
                let (dx, dy) = (
                    sub(walker.order[0], walker.here[0]),
                    sub(walker.order[1], walker.here[1]),
                );
                let off =
                    super::facing::angle_difference(super::movement::angle(dx, dy), direction);
                if real(off).abs() > 0.8 {
                    follow.turning_in = true;
                    return Steer::Stand(walker.order);
                }
            }
            return Steer::Arrived;
        }
        follow.next = Next::Segment;
        return Steer::Stand(to_world(reached));
    }
    if close(at, follow.local[follow.target]) {
        follow.target = farthest_seen(&searched, at, &follow.local, follow.target, class);
    }
    let target = follow.local[follow.target];
    // With path to walk its patience starts anew, whatever the check then finds
    // (SPEC-0025, "When `P` is cleared"; c-SEA-4: archer 42659 blocked at
    // 296.567627 and 296.746704, a draw at each).
    follow.patience = 0;
    // The look-ahead check sees every unit.
    shared.events.push(PathEvent {
        tick,
        kind: PathEventKind::Update,
        a: walker.handle,
        b: None,
        at: walker.here,
    });
    let failing: Vec<(i32, i32)> = path::ahead_cells(at, target, class)
        .into_iter()
        .filter(|&(x, y)| {
            !grid.passable(x, y)
                || others.by_cell.contains_key(&(x, y))
                || others.markers.contains(&(x, y))
        })
        .collect();
    if failing.is_empty() {
        return Steer::Walk(to_world(target));
    }
    // A walk to a building blocked where it touches the building arrives
    // there: the mark of reach, and it stands this update (c-SEA-1: peon
    // 10461 pushed next to its mine at 90.263603, its look-ahead meeting
    // the pusher, waiting from 90.293587). PROVISIONAL: read on this one.
    if follow.final_goal
        && walker.building.is_some()
        && !shared.building.is_empty()
        && touches(&shared.building, at, class)
    {
        follow.touching = true;
        follow.local.clear();
        return Steer::Arrived;
    }
    // A walk to a gold mine whose look-ahead meets the mine's own cells has
    // reached it: it stands, keeps its path and turns to the mine, arriving
    // when turned (c-SEA-2: peon 1939 at 144.563416, waiting from
    // 144.653229). PROVISIONAL: read on this one.
    if follow.final_goal && mine_entry_met(walker, &failing, &shared.buildings) {
        follow.touching = true;
        return Steer::Stand(walker.order);
    }
    // Moving units in the way: wait for them, or make the slower ones of
    // the same class wait.
    let mut examined = BTreeSet::new();
    for cell in &failing {
        for &b in others.by_cell.get(cell).map_or(&[][..], Vec::as_slice) {
            if !examined.insert(b) {
                continue;
            }
            let other = others.units[&b];
            if !other.moving || shared.paths.get(&b).is_some_and(|f| f.wait > 0) {
                continue;
            }
            let faster = real(other.squared_speed) >= real(walker.squared_speed);
            // A unit of the same group cluster is waited for, whatever
            // its speed (SPEC-0021).
            let same_group = other.group.is_some() && other.group == shared.group;
            let event = |kind, a, b| PathEvent {
                tick,
                kind,
                a,
                b: Some(b),
                at: walker.here,
            };
            match shared.paths.get_mut(&b) {
                Some(path) if !same_group && !faster && other.kind == shared.kind => {
                    path.wait = MADE_TO_WAIT;
                    path.made = true;
                    shared
                        .events
                        .push(event(PathEventKind::MadeWait, b, walker.handle));
                }
                // So is a captain's own agent slower than the walker (SPEC-0027;
                // c-SEA-4: footman 41519 at 158.120224, 428e60e5 against its
                // 428e60e2), its wait set after the decision; one at least as fast
                // is waited for (beetle 39552 at 209 for the agent at 220,
                // 201.859268; grunt 43590 at 220.605286, both 428e60e3), also by
                // a standing unit (the Crypt Lord blocked at 169.102386, waiting
                // for the walking Undead agent from 169.132324).
                None if b >= AGENT_BASE && !faster => {
                    shared
                        .events
                        .push(event(PathEventKind::MadeWait, b, walker.handle));
                }
                _ => {
                    follow.wait = WAIT - 1;
                    follow.made = false;
                    shared
                        .events
                        .push(event(PathEventKind::Wait, walker.handle, b));
                    return Steer::Stand(to_world(target));
                }
            }
        }
    }
    // Blocked with no unit to wait for: the patience counter
    // (SPEC-0021, SPEC-0025 "Blocked units") counts such blocks in a row.
    // Either way the unit stands, drops its local path and searches a new
    // one at its next update (SPEC-0020).
    //
    // Whatever closes the cells ahead counts, the static pathing map alone
    // too (SPEC-0025, "Blocked units"; c-SEA-4: footman 42667 at
    // 163.733551, cell (603, 103) not walkable and empty, drawing). A
    // building's red part is an entry of the cell occupancy (SPEC-0022;
    // c-SEA-1: acolyte 10076 at 35.218861), and so is a town marker
    // (SPEC-0021).
    //
    // PROVISIONAL: what a unit does at a block with a counter of 1 is not
    // known (SPEC-0025, open question 5); here the same, with the counter
    // staying 1.
    // An attacker blocked where it touches its target gets the mark of
    // reach, without the patience counter (SPEC-0025, "Blocked units";
    // c-RZH-1: creep 9 at 907 next to the standing footman 5, swinging at
    // 913).
    let touching_target = walker.chase.is_some_and(|chase| {
        touches(
            &path::occupied_cells(to_cells(chase.target), chase.target_class),
            at,
            class,
        )
    });
    // So has a member of a formation blocked where it touches the captain's
    // agent it walks to; its path stays (SPEC-0027, "The group order on the
    // captain unit"; c-SEA-4: the Blademaster at 241.277298, no draw).
    if shared.captain_group && touches(&shared.captain, at, class) {
        follow.touching = true;
        shared.events.push(PathEvent {
            tick,
            kind: PathEventKind::Blocked,
            a: walker.handle,
            b: None,
            at: walker.here,
        });
        return Steer::Stand(walker.order);
    }
    if touching_target {
        follow.touching = true;
    } else {
        // It counts for a worker the AI has reassigned too (c-SEA-2: Orc
        // peon at 98.964 blocked by its town's building, drawing).
        count_block(follow, shared, walker, order, at);
        if follow.patience > 1 {
            follow.patience -= 1;
        }
    }
    shared.events.push(PathEvent {
        tick,
        kind: PathEventKind::Blocked,
        a: walker.handle,
        b: None,
        at: walker.here,
    });
    follow.next = Next::Search;
    follow.local.clear();
    // A member of a group turns to its own point (c-SEA-4: footman 43219
    // blocked at 158.479523, heading 2.7465 -> 2.6463 toward (7665.16,
    // -8945.79)).
    if walker.cluster > 1 {
        Steer::Stand(walker.order)
    } else {
        Steer::Stand(follow.blocked_turn(walker))
    }
}

/// A chase that reached a waypoint of its path with its search held, and what
/// it does at this update; `None` when it searches or walks on as usual
/// (SPEC-0019, "Waypoints of the chase path").
fn at_waypoint(
    follow: &mut Follow,
    grid: &Grid,
    walker: &Walker,
    reach: u32,
    tick: u64,
) -> Option<Steer> {
    let order = follow.order;
    let at = to_cells(walker.here);
    let search_to = |follow: &mut Follow, to: [u32; 2]| {
        let found = path::high_level(grid, at, to, walker.class);
        follow.reached = found.as_ref().is_some_and(|f| f.reached);
        follow.waypoints = found.map(|f| f.points).unwrap_or_default();
        follow.current = 0;
        follow.take_segment(to);
        follow.next = Next::Search;
        follow.local.clear();
    };
    let held = tick < follow.hold_until;
    match follow.way {
        // The first update of a new walk, the search of the one before still
        // held: a waypoint in reach and faced counts as reached
        // (c-SEA-4: the Blood Mage at 201.470078, 0.187 off).
        // PROVISIONAL: without a held search it searches at once.
        Way::Tested if held && follow.new_group && !follow.final_goal => {
            let place = to_world(follow.goal);
            let (dx, dy) = (sub(place[0], walker.here[0]), sub(place[1], walker.here[1]));
            let off =
                super::facing::angle_difference(super::movement::angle(dx, dy), walker.heading);
            if real(off).abs() > 0.2 || !super::movement::in_range(walker.here, place, reach) {
                return None;
            }
            follow.way = Way::Unset;
            Some(Steer::Keep)
        }
        // Allowed again, both searches go to the goal from where it stands;
        // to another waypoint first only the local one.
        Way::Held => {
            if held {
                return Some(Steer::Stand(walker.order));
            }
            if follow.final_goal {
                search_to(follow, order);
                follow.way = Way::Last;
            } else {
                follow.way = Way::Tested;
            }
            None
        }
        Way::Unset => {
            // The local search allowed, both go to the goal, as after `Held`.
            if !held {
                search_to(follow, order);
                follow.way = Way::Last;
                return None;
            }
            search_to(follow, [UNSET_WAYPOINT; 2]);
            follow.way = Way::Astray(tick);
            Some(Steer::Stand(walker.order))
        }
        Way::Astray(since) => {
            if held {
                return Some(Steer::Stand(walker.order));
            }
            // Its local search is made in this update; the next pair waits
            // for the later of the two times.
            follow.way = Way::Back((since + HOLD).max(tick + HOLD));
            None
        }
        Way::Back(until) if tick >= until => {
            search_to(follow, order);
            follow.way = Way::Last;
            None
        }
        _ => None,
    }
}

/// The place a member turns to while it goes on waiting: its cluster's
/// waypoint W, if it has one; at the update that starts the wait it turns
/// to its local path point instead, as it was about to step there. Read in
/// the game in two cases (c-RXR-1: unit 8 at 307 and 313; c-RXD-1: creep 7
/// at 4603 and 4609); the code path behind it was not read.
fn member_place(follow: &Follow, otherwise: [u32; 2]) -> [u32; 2] {
    let place = match follow.turn_to {
        Some((kept, new)) if follow.stop_at == Some(kept) => Some(new),
        _ => follow.stop_at,
    };
    place.map_or(otherwise, to_world)
}

/// Whether `heading` is within 0.2 of the direction from `here` to `place`.
pub(super) fn turned_to(here: [u32; 2], place: [u32; 2], heading: u32) -> bool {
    let (dx, dy) = (sub(place[0], here[0]), sub(place[1], here[1]));
    let off = super::facing::angle_difference(super::movement::angle(dx, dy), heading);
    real(off).abs() <= 0.2
}

/// Whether unit `h`'s walk gave up at its last block, the mark of reach
/// given at the end of its patience (SPEC-0025, "Blocked units").
pub(super) fn boxed_in(state: &State, h: u32) -> bool {
    state
        .paths
        .get(&h)
        .is_some_and(|f| f.touching && f.patience == 1 && f.final_goal)
}

/// Whether unit `h`'s walk has the mark of reach from touching its target
/// (SPEC-0025, "Blocked units").
pub(super) fn touching(state: &State, h: u32) -> bool {
    state.paths.get(&h).is_some_and(|f| f.touching)
}

/// The 4-bit field of unit `h`'s path compared at blocks: units with
/// different values are never made to wait for each other (SPEC-0021,
/// "Blocked by a unit"). It is the owning player (c-SBJ-1: 0 for the
/// four heroes of player 0, foot and hover alike, 0xC for the creeps of
/// player 12; analyst 11-15 03:00).
/// PROVISIONAL: read in one map with one player and the creeps.
fn move_kind(state: &State, h: u32) -> u8 {
    state.unit(Some(h)).map_or(0xFF, |u| (u.owner & 0xF) as u8)
}

/// The contact test of an attack start (SPEC-0019): a cell round unit `h`'s
/// footprint holds `target`'s footprint (c-SBJ-1: the ogre swinging at the
/// Crypt Lord out of reach at 3.209999).
///
/// PROVISIONAL: positions at the units' last updates; the cells a unit
/// that moved still holds from its last footprint are not counted.
pub(super) fn contact(state: &State, h: u32, target: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let (Some(u), Some(t)) = (state.unit(Some(h)), state.unit(Some(target))) else {
        return false;
    };
    let class_of = |u: &super::Unit| {
        path::size_class(state.data.units.get(&u.type_id).map_or(0, |t| t.collision))
    };
    let cells = match &t.footprint {
        Some(f) => f.red().to_vec(),
        None => path::occupied_cells(
            to_cells(super::movement::relative([t.x, t.y], min)),
            class_of(t),
        ),
    };
    touches(
        &cells,
        to_cells(super::movement::relative([u.x, u.y], min)),
        class_of(u),
    )
}

/// Whether a unit of `class` at `at` (cells) touches `cells`: one of its
/// cells on one of them or next to it, also diagonally.
pub(super) fn touches(cells: &[(i32, i32)], at: [u32; 2], class: u8) -> bool {
    path::occupied_cells(at, class).iter().any(|&(x, y)| {
        cells
            .iter()
            .any(|&(a, b)| (a - x).abs() <= 1 && (b - y).abs() <= 1)
    })
}

/// The unit's own high-level search (limit 400) from `at` to `place`
/// (cells), for a walk to a tree with the blocks round the tree free.
fn member_search(
    grid: &mut Grid,
    at: [u32; 2],
    place: [u32; 2],
    order: [u32; 2],
    class: u8,
    tree: bool,
) -> Option<path::Found> {
    if tree {
        grid.with_free_around(order, |g| path::high_level(g, at, place, class))
    } else {
        path::high_level(grid, at, place, class)
    }
}

/// One more block of a unit's path in a row: the patience counter
/// (SPEC-0025, "Blocked units").
fn count_block(
    follow: &mut Follow,
    shared: &mut Shared,
    walker: &Walker,
    order: [u32; 2],
    at: [u32; 2],
) {
    if follow.patience == 0 {
        // Near the goal of its path: the end of its high-level list
        // (SPEC-0025; c-RYP-1: peasant 3 at 1435, list ending at its
        // closest node).
        let goal = follow
            .waypoints
            .last()
            .map_or(order, |&p| path::blocks_to_cells(p));
        let (dx, dy) = (sub(goal[0], at[0]), sub(goal[1], at[1]));
        let near = real(add(mul(dx, dx), mul(dy, dy))) <= NEAR_GOAL;
        // A member of a formation onto its captain's unit counts as one of a
        // cluster (c-SEA-4: grunt 38455's draws at 237.230713 and 237.410339,
        // 104.76 and 86.82 from its place).
        // One on that order alone does not (c-SEA-4: footman 38799 at 256.757782, no
        // draw, 38346 too far off for a formation).
        follow.patience = if near && walker.cluster <= 1 && !shared.formation {
            2
        } else {
            7 + ((shared.random.step() >> 22) & 1)
        };
    } else if follow.patience > 1 {
        follow.patience -= 1;
    }
}

/// The point after `target` and then the farthest one that can be seen
/// from `at`, trying them in order until one cannot be seen.
fn farthest_seen(
    cells: &impl Cells,
    at: [u32; 2],
    points: &[[u32; 2]],
    target: usize,
    class: u8,
) -> usize {
    let mut best = target + 1;
    for (i, &p) in points.iter().enumerate().skip(target + 2) {
        if !cells.sees(at, p, class) {
            break;
        }
        best = i;
    }
    best
}

/// Unit `h` starts a chase as a new group (SPEC-0019, "A held search"):
/// its path goes, and a search of its old path that is still held stays
/// held for the new one, the unit standing and turning to its goal until
/// then (c-RZJ-1: the Paladin at his cooldown end 7218, last search 7190,
/// searched at 7250).
pub(super) fn regroup(state: &mut State, h: u32) {
    state.quiet_paths.remove(&h);
    let tick = state.ticks;
    if let Some(f) = state.paths.remove(&h)
        && f.hold_until > tick
    {
        state.path_holds.insert(h, f.hold_until);
    }
    super::table::walk_dropped(state, h);
}

/// Unit `h`'s path goes for a new goal, a search of it that is still held
/// staying held for the next (c-SEA-4: the Crypt Lord's search of 169.132324,
/// its new place of 169.341888 searched only at 169.431702).
pub(super) fn renew_keeping_hold(state: &mut State, h: u32) {
    let tick = state.ticks;
    if let Some(f) = state.paths.get(&h)
        && f.hold_until > tick
    {
        state.path_holds.insert(h, f.hold_until);
    }
    state.drop_path(h);
}

/// Unit `h`'s new group comes from the chase right after a swing with its
/// target in reach: its path is not handled until its next group
/// (SPEC-0021).
pub(super) fn quiet(state: &mut State, h: u32) {
    state.quiet_paths.insert(h);
}

/// Worker `h` was put out of its mine after its update searched its walk
/// back from where it went in: it walks to that path's next point (hub
/// #15, c-SDE-1: unit 4 towards (48, -176) at 41.398857).
pub(super) fn came_out(state: &mut State, h: u32) {
    if let Some(f) = state.paths.get_mut(&h) {
        f.target = 1.min(f.local.len().saturating_sub(1));
    }
}

/// Unit `h`'s walk keeps its path to its new goal `order` (world): a slow
/// renewed at a later action changes the goal, not the lists (c-SBW-1:
/// kobold 5 from 4.83, hub #10).
pub(super) fn keep_path(state: &mut State, h: u32, order: [u32; 2]) {
    if let Some(f) = state.paths.get_mut(&h) {
        f.order = to_cells(order);
    }
}

/// Tree `tree` was felled: those on their way to it search a new local path
/// to the same point at their next update (SPEC-0029, "A tree felled while a
/// worker walks to it"; c-SEA-4: peasant 33135 at 208.550354).
pub(super) fn target_felled(state: &mut State, tree: u32) {
    let walking: Vec<u32> = state
        .moving
        .iter()
        .copied()
        .filter(|&h| {
            state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .is_some_and(|m| m.order == super::movement::Order::Gather { target: tree })
        })
        .collect();
    for h in walking {
        if let Some(f) = state.paths.get_mut(&h) {
            f.next = Next::Search;
        }
    }
}

/// A moving melee-AI worker keeps its high-level route when reassigned to
/// the same resource, but searches the next local leg after its replacement
/// update has made it stand (c-SEA-1, starting Orc peons, hub #15).
pub(super) fn reassign_local(state: &mut State, h: u32) {
    if let Some(f) = state.paths.get_mut(&h) {
        f.local.clear();
        f.next = Next::Search;
        f.wait = 0;
        f.made = false;
        f.hold_until = 0;
        f.ai_reassigned = true;
    }
}
/// Whether unit `h`'s last search found no point nearer to its goal than
/// where it stands: a partial path of its own place alone (c-SCA-1: the
/// turtle's chase of the archer above the cliff at 10.629217, hub #14).
pub(super) fn found_nothing_nearer(state: &State, h: u32) -> bool {
    state
        .paths
        .get(&h)
        .is_some_and(|f| f.partial && f.local.len() <= 1)
}

/// Whether unit `h`'s local path ends short of its goal (the closest node
/// of a failed search). So does one that ends at the captain's agent on the group
/// order on the captain unit (SPEC-0025, "Members that wait for their rank to
/// pass"; c-SEA-4: grunt 38455's of 256.275269, headhunter 43593 no longer held at
/// 256.305115).
pub(super) fn partial_path(state: &State, h: u32) -> bool {
    state.paths.get(&h).is_some_and(|f| {
        f.partial
            || on_captain_group(state, h) && f.local.last().is_some_and(|&end| !close(end, f.goal))
    })
}

/// Whether `walker`, walking to a gold mine, meets in `failing` a cell of
/// the mine's own footprint: the 8 x 8 cells around its order point (cells
/// x 670 .. 677, y 668 .. 675 for mine 700 at (674, 672); SPEC-0022).
fn mine_entry_met(
    walker: &Walker,
    failing: &[(i32, i32)],
    buildings: &BTreeMap<(i32, i32), u32>,
) -> bool {
    if !walker.mine {
        return false;
    }
    let cx = real(walker.order[0]) as i32 / 32;
    let cy = real(walker.order[1]) as i32 / 32;
    failing.iter().any(|&(x, y)| {
        buildings.contains_key(&(x, y))
            && (cx - 4..cx + 4).contains(&x)
            && (cy - 4..cy + 4).contains(&y)
    })
}

/// The handles of the captains' own agents start here; they are no units.
pub(super) const AGENT_BASE: u32 = 0xFFF0_0000;

/// A melee AI captain's own agent: a mover with no unit at the captain's
/// point (SPEC-0027, "The captain's own agent").
#[derive(Clone, Debug, Default)]
pub struct CaptainAgent {
    pub(super) handle: u32,
    pub(super) owner: i32,
    /// Its place (relative world) at its last update and that update's
    /// movement clock.
    pub(super) origin: [u32; 2],
    pub(super) since: u32,
    pub(super) velocity: [u32; 2],
    pub(super) heading: u32,
    pub(super) speed: u32,
    /// The point of its order (relative world), and whether the group's
    /// search and its own are still to come.
    goal: Option<[u32; 2]>,
    group_search: bool,
    searched: bool,
    /// Its local path in cells and the point aimed at.
    local: Vec<[u32; 2]>,
    target: usize,
    /// Turned to its aim: it takes its velocity at its next update.
    ready: bool,
    /// Updates it still stands, made to wait by a unit it blocked.
    pub(super) wait: u32,
    /// Ordered again on its way, its search is still to come.
    reordered: bool,
    /// Its own cluster path to its goal in cells, its current waypoint W,
    /// whether W moves on at its next update, and whether it is at the
    /// last.
    walk: Vec<[u32; 2]>,
    w: usize,
    advance: bool,
    done: bool,
    /// The span of its last update's step: its place is where that step
    /// ended, an update ahead of the order-time cut.
    step: u32,
    /// Its arrival near its target has been posted (`agent_arrivals`).
    arrived: bool,
    /// The goal of its local path (cells).
    segment: [u32; 2],
    /// Blocked at its last update: its next search is the local one alone.
    reblocked: bool,
    /// The tick its next local search may come at, as a unit's.
    hold_until: u64,
    /// It has waited and not walked since.
    waited: bool,
    /// The unit of the script's call it goes to while its captain is on a target of
    /// its own (SPEC-0027, "Which unit the agent goes to").
    goal_unit: Option<u32>,
    /// The reach of its walk to W, squared cells: 6.25 for a re-order on a
    /// new target, 7.25 for the walk of a group order (0: 6.25).
    reach: f32,
    /// The tick of the next renewal of its goal from its captain's target,
    /// taken at its first update at or after it (0: none; `RENEW_NEXT`:
    /// counted from its next update), and whether its walk is one of a
    /// renewal, whose arrival posts no event.
    renew_at: u64,
    renewed: bool,
    /// The tick `renew_at` was set to `RENEW_NEXT`: its next update is a
    /// later one (c-SEA-4: the Undead agent's update in the tick of its
    /// arrival event of 179.480804 does not count).
    renew_set: u64,
    /// The count of orders given at its last order or re-order: the units
    /// whose orders are older update after it.
    pub(super) given: u64,
    /// Its captain's last order is the way home (`agent_home`).
    pub(super) homeward: bool,
    /// The unit its walk keeps watch on (`agent_chases`).
    watches: Option<u32>,
}

impl CaptainAgent {
    /// Its place (relative world) at movement clock `clock`.
    pub(super) fn place_at(&self, clock: u32) -> [u32; 2] {
        let dt = super::wrap::passed_step(clock, self.since);
        [
            add(self.origin[0], mul(self.velocity[0], dt)),
            add(self.origin[1], mul(self.velocity[1], dt)),
        ]
    }

    /// The reach of its walk, squared cells.
    fn reach_squared(&self) -> f32 {
        if self.reach > 0.0 {
            self.reach
        } else {
            AGENT_REACH
        }
    }
}

/// The reach of a captain's agent to its waypoint W, squared cells (6.25
/// cells, 200 world units; c-SEA-4: the Undead agent arrived 6.20 cells
/// from (9776, 4912) at 164.751434, 6.18 from (10544, 5680) at 169.072449).
const AGENT_REACH: f32 = 6.25 * 6.25;
/// That of the walk of a group order (c-SEA-4: the Undead agent's walk of
/// 179.510742).
const AGENT_GROUP_REACH: f32 = 7.25 * 7.25;
/// That of its walk home: 15.625 cells, 500 world units (c-SEA-4: the Undead
/// agent 15.276 cells from (10224, 5616) at 189.709534, 15.744 the update
/// before).
/// PROVISIONAL: what sets it is not read; it equals the walk's speed.
const AGENT_HOME_REACH: f32 = 15.625 * 15.625;
/// The ticks between renewals of its goal, counted from its walk's first
/// update (c-SEA-4: the Undead agent's walk of 179.510742, renewals at
/// 181.042557 (307 ticks on, at its first update past 306) and 181.551498
/// (409)).
const AGENT_RENEW: u64 = 102;
/// `CaptainAgent::renew_at` counted from the agent's next update.
const RENEW_NEXT: u64 = u64::MAX;

/// The turn of a captain's agent per update.
const AGENT_TURN: f32 = 0.4;
/// The turn below which the agent moves in an update (its propWin,
/// SPEC-0018; SPEC-0027, "Turn, then go").
const AGENT_PROP_WINDOW: f32 = 0.1;

/// Captain `key` of player `owner` sends its agent from `from` to `goal`
/// (absolute world), walking at `speed`: the group's search and its own
/// come at its next update.
pub(super) fn agent_order(
    state: &mut State,
    key: i32,
    owner: i32,
    from: [u32; 2],
    goal: [u32; 2],
    speed: u32,
) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let heading = state.captain_headings.get(&key).copied().unwrap_or(0);
    let clock = state.move_clock;
    let given = state.orders_given;
    // At a missile's impact it is the clock of the impact's tick (c-SEA-4: the
    // Human defense agent at the net of 249.540115, 0.009979 s after its
    // update).
    let at = state.captain_second.unwrap_or(if state.impact_now {
        state.timers.time()
    } else {
        state.move_clock
    });
    let agent = state
        .captain_agents
        .entry(key)
        .or_insert_with(|| CaptainAgent {
            handle: AGENT_BASE + key as u32,
            owner,
            origin: super::movement::relative(from, min),
            since: clock,
            heading,
            ..CaptainAgent::default()
        });
    // A walking agent stops at the order time (c-SEA-4: the Undead agent at
    // 163.000076, 0.01996 s after its update, then searching at 163.010056).
    // At a whole second that is the second itself (c-SEA-4: the Human agent
    // at 181.0, 0.017319 s after its update of 180.982681).
    if agent.velocity != [0, 0] {
        let dt = super::wrap::passed_step(at, agent.since);
        agent.origin = [
            add(agent.origin[0], mul(agent.velocity[0], dt)),
            add(agent.origin[1], mul(agent.velocity[1], dt)),
        ];
        agent.since = at;
        agent.velocity = [0, 0];
    }
    // Its search to the new goal ends a wait of either kind, as a unit's does
    // (SPEC-0021, "A new goal during a wait"; c-SEA-4: the Orc attack agent, made
    // to wait at 256.936859, walking from 256.996552).
    agent.wait = 0;
    agent.goal = Some(super::movement::relative(goal, min));
    agent.goal_unit = None;
    agent.speed = speed;
    agent.given = given;
    agent.group_search = true;
    agent.searched = false;
    agent.reordered = false;
    agent.reblocked = false;
    agent.arrived = false;
    agent.local.clear();
    agent.ready = false;
    agent.walk.clear();
    agent.w = 0;
    agent.advance = false;
    agent.done = false;
    agent.reach = AGENT_REACH;
    agent.renew_at = RENEW_NEXT;
    agent.renewed = false;
    agent.homeward = false;
    agent.watches = None;
}

/// Captain `key`'s group order of queue time `at` on its way to an attack
/// target: the agent stops there, drops its walk and finds a new one from
/// its place at its next update (c-SEA-4: the Undead agent at 163.000076,
/// searching at 163.010056; the Human one at 224.0, its W (9008, -9296) after
/// (8752, -9296)).
pub(super) fn agent_reordered(state: &mut State, key: i32, at: u32) {
    let given = state.orders_given;
    let Some(agent) = state.captain_agents.get_mut(&key) else {
        return;
    };
    if agent.goal.is_none() {
        return;
    }
    agent.given = given;
    agent.goal_unit = None;
    if agent.done {
        return;
    }
    // It stops where it is (c-SEA-4: at 170.0 at (10596.498, 5698.975),
    // 0.029419 s after its update).
    let dt = super::wrap::passed_step(at, agent.since);
    agent.origin = [
        add(agent.origin[0], mul(agent.velocity[0], dt)),
        add(agent.origin[1], mul(agent.velocity[1], dt)),
    ];
    agent.since = at;
    // It turns to its W while its search waits when it had a walk to this goal
    // (c-SEA-4: the Undead agent, sent to a new goal twice at 253.387, does not).
    agent.reordered |= !agent.walk.is_empty();
    agent.velocity = [0, 0];
    agent.searched = false;
    // The new walk does not go on with a wait of the old one (c-SEA-4: the Night Elf
    // agent, made to wait at 307.844584, walking again at 308.024569).
    agent.wait = 0;
    agent.reblocked = false;
    agent.local.clear();
    agent.ready = false;
    agent.walk.clear();
    agent.w = 0;
    agent.advance = false;
}

/// Captain `key`'s agent at its target gives its group order again: its
/// new walk reaches 7.25 cells and renews its goal from the target every
/// 17 updates from its first (c-SEA-4: the Undead agent from 179.510742,
/// renewals at 181.042557 (6.996, kept) and 181.551498 (8.171, a search)).
/// That walk is the newest and steps first (SPEC-0027, "Update order"; c-SEA-4: the Orc
/// agent's of 301.394912, at 302.054910 before the missile launched at 301.194912).
/// PROVISIONAL: where 7.25 comes from is not read.
pub(super) fn agent_group_walk(state: &mut State, key: i32) {
    let tick = state.ticks;
    if let Some(agent) = state.captain_agents.get_mut(&key) {
        state.orders_given += 1;
        agent.given = state.orders_given;
        agent.renew_set = tick;
        agent.reach = AGENT_GROUP_REACH;
        agent.renew_at = RENEW_NEXT;
    }
}

/// The new walk of captain `key`'s agent at its arrival goes to the place its target has by
/// now: within its reach it only turns there (SPEC-0027, "Arrival near the target"; c-SEA-4:
/// the Undead agent at 278.326630, to (9008, 8208), Blademaster 43647 gone on from
/// (9000.14, 8271.11)).
/// PROVISIONAL: the cost of its high-level search is not counted.
pub(super) fn agent_watch(state: &mut State, key: i32) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(place) = state
        .table
        .attack_targets
        .get(&key)
        .and_then(|&t| state.unit(Some(t)).filter(|u| u.alive))
        .map(|u| super::movement::relative([u.x, u.y], min))
    else {
        return;
    };
    let Some(agent) = state.captain_agents.get_mut(&key) else {
        return;
    };
    if agent.goal == Some(place) {
        return;
    }
    agent.goal = Some(place);
    agent.arrived = true;
    agent.ready = false;
    agent.searched = true;
    agent.reblocked = false;
    agent.local.clear();
    agent.walk = vec![to_cells(place)];
    agent.w = 0;
    agent.advance = false;
    agent.done = false;
}

/// Captain `key`'s agent goes to `unit` of its script's call, at `place` (absolute
/// world), its captain keeping a target of its own (SPEC-0027, "Which unit the agent
/// goes to"; c-SEA-4: the Undead agent to nmrm 36014 from 254.429947 to 254.998764,
/// its captain on burrow 41919).
pub(super) fn agent_to_unit(state: &mut State, key: i32, unit: u32, place: [u32; 2]) {
    agent_goal(state, key, place);
    if let Some(agent) = state.captain_agents.get_mut(&key) {
        agent.goal_unit = Some(unit);
    }
}

/// Captain `key`'s agent, re-ordered, walks to `goal` (absolute world): a
/// new goal drops its walk, searched again from its place (SPEC-0027,
/// steps 3, 1a and 5; c-SEA-4: the Human agent to murloc 36818's place at
/// 180.5).
pub(super) fn agent_goal(state: &mut State, key: i32, goal: [u32; 2]) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let goal = super::movement::relative(goal, min);
    let Some(agent) = state.captain_agents.get_mut(&key) else {
        return;
    };
    if agent.goal == Some(goal) {
        return;
    }
    agent.goal = Some(goal);
    agent.group_search = true;
    agent.searched = false;
    // To a new goal it has no W to turn to while its search waits (c-SEA-4: the
    // Undead agent at 253.397095, standing, and at 254.449905, on its way).
    agent.reordered = false;
    agent.reblocked = false;
    agent.arrived = false;
    agent.reach = AGENT_REACH;
    agent.renew_at = RENEW_NEXT;
    agent.renewed = false;
    agent.local.clear();
    agent.walk.clear();
    agent.w = 0;
    agent.advance = false;
    agent.done = false;
}

/// Captain `key` of player `owner` gets its agent standing at `at`
/// (absolute world), if it has none yet.
pub(super) fn agent_stand(state: &mut State, key: i32, owner: i32, at: [u32; 2]) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let clock = state.move_clock;
    state
        .captain_agents
        .entry(key)
        .or_insert_with(|| CaptainAgent {
            handle: AGENT_BASE + key as u32,
            owner,
            origin: super::movement::relative(at, min),
            since: clock,
            ..CaptainAgent::default()
        });
}

/// The captains' agents whose reach test passes at this update: within
/// 6.25 cells of their last W at their place at the update's start, and
/// facing it within 0.2, of captains `keys` (SPEC-0027, "Arrival near the target"; c-SEA-4:
/// the Undead agent at 170.928589, 6.16 cells, and at 179.480804, 6.07
/// cells and turned to it). The arrival event comes in that update, at the
/// agent's place in the cluster pass: the key and the creation number of
/// the agent's walk.
pub(super) fn agent_arrivals_due(state: &mut State, keys: &[i32]) -> Vec<(i32, u32)> {
    let clock = state.move_clock;
    let mut due = Vec::new();
    for &key in keys {
        let creation = state
            .table
            .agent_walks
            .get(&key)
            .and_then(|w| w.first())
            .map_or(u32::MAX, |&e| state.table.creation_of(e));
        let Some(agent) = state.captain_agents.get_mut(&key) else {
            continue;
        };
        if agent.goal.is_none() || agent.done || agent.arrived || agent.wait > 0 {
            continue;
        }
        // Ordered with its goal in reach it has no walk yet and arrives at its
        // first update (c-SEA-4: the Human defense agent at 276.018524, its
        // 111667, 111666 of 276.0 gone at 276.048370).
        let ordered = agent
            .walk
            .is_empty()
            .then_some(agent.goal)
            .flatten()
            .map(to_cells);
        let Some(w) = ordered.or_else(|| agent.walk.get(agent.w).copied()) else {
            continue;
        };
        if agent.w + 1 < agent.walk.len() {
            continue;
        }
        // Its place at this update, moved on from its last one (SPEC-0027;
        // c-SEA-4: the Human agent at 181.671249, 6.140 cells).
        let dt = super::wrap::passed_step(clock, agent.since);
        let place = [
            add(agent.origin[0], mul(agent.velocity[0], dt)),
            add(agent.origin[1], mul(agent.velocity[1], dt)),
        ];
        let at = to_cells(place);
        let (dx, dy) = (sub(w[0], at[0]), sub(w[1], at[1]));
        if real(add(mul(dx, dx), mul(dy, dy))) > agent.reach_squared() {
            continue;
        }
        let w_world = to_world(w);
        let dir = super::movement::angle(sub(w_world[0], place[0]), sub(w_world[1], place[1]));
        let d = f32::from_bits(super::facing::angle_difference(dir, agent.heading));
        if d.abs() > 0.2 {
            continue;
        }
        agent.arrived = true;
        // A renewal's walk arrives quietly (c-SEA-4: the Undead agent at
        // 181.731125, no group order).
        if !std::mem::take(&mut agent.renewed) {
            due.push((key, creation));
        }
    }
    due
}

/// The walks the captains' agents gave up: the key and the creation number
/// of each.
pub(super) fn agent_walks_gone(state: &State) -> Vec<(i32, u32)> {
    let mut gone: Vec<(i32, u32)> = state
        .table
        .agent_walks_gone
        .iter()
        .filter_map(|(key, walk)| Some((*key, state.table.creation_of(*walk.first()?))))
        .collect();
    gone.sort_unstable_by_key(|&(_, creation)| std::cmp::Reverse(creation));
    gone
}

/// Captain `key`'s agent's given-up walk made as `creation` goes, its path
/// first.
pub(super) fn agent_walk_goes(state: &mut State, key: i32, creation: u32) {
    let tick = state.table.now;
    let at = state.table.agent_walks_gone.iter().position(|(k, walk)| {
        *k == key
            && walk
                .first()
                .is_some_and(|&e| state.table.creation_of(e) == creation)
    });
    if let Some(at) = at {
        let (_, walk) = state.table.agent_walks_gone.remove(at);
        for &e in walk.iter().rev() {
            state.table.free(tick, e, "captain: agent walk");
        }
    }
}

/// Whether unit `h` walks on an order of its own from its captain: to the
/// captain, or to the target it was offered (c-SEA-4: ghoul 42894, ordered at
/// 220.575348 before the group step, met the Undead agent's new place at
/// 220.789902).
fn own_captain_walk(state: &State, h: u32) -> bool {
    state.captain_walkers.contains_key(&h)
        || state.unit(Some(h)).is_some_and(|u| {
            u.entries.captain_attack
                && u.movement
                    .is_some_and(|m| !state.group_orders.contains(&m.given))
        })
}

/// Whether unit `h` is on a group order on the captain unit.
fn on_captain_group(state: &State, h: u32) -> bool {
    state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| state.captain_group_walks.contains(&m.given))
}

/// The captains whose agents step before the clusters of their groups, the
/// group on the order on the captain unit and the agent's walk newer.
pub(super) fn agents_before_groups(state: &State) -> Vec<i32> {
    state
        .captain_agents
        .iter()
        .filter(|(key, agent)| {
            let members = state.table.captain_members.get(key).into_iter().flatten();
            members.copied().any(|h| {
                on_captain_group(state, h)
                    && state
                        .unit(Some(h))
                        .and_then(|u| u.movement)
                        .is_some_and(|m| m.given <= agent.given)
            })
        })
        .map(|(&key, _)| key)
        .collect()
}

/// The captains whose agents update among the units in this tick, each with
/// the count of orders of its walk: before the first unit whose order is no newer
/// (SPEC-0027, "Update order"; c-SEA-4: the Undead agent before all its members
/// from 201.47, and with a walk of 254.998764 before those of 254.429947 at
/// 257.175629). A group order counts the agent's walk before its members' ones, so
/// it steps after them there, but before the older walks of others (SPEC-0021, "The
/// queue holds back new searches too"; c-SEA-4: the Orc agent before peon 43261 at
/// 295.697113).
pub(super) fn agents_among_units(state: &State) -> Vec<(u64, i32)> {
    let mut early: Vec<(u64, i32)> = state
        .captain_agents
        .iter()
        .map(|(&key, agent)| (agent.given, key))
        .collect();
    early.sort_by_key(|&(given, key)| (std::cmp::Reverse(given), key));
    early
}

/// The updates of the agents of captains `keys` (SPEC-0027, "The captain's own
/// agent").
pub(super) fn agents_update(state: &mut State, keys: &[i32]) {
    agent_walks_freed(state, keys, None);
    agents_step(state, keys);
}

/// The walks the captains `keys` gave up that still wait go, at their agents'
/// update or, for one that stepped among the units, after them (c-SEA-4: peon
/// 42626's delivery at 177.589737 before the Undead agent's 77559, though
/// its members were on newer orders than the peon).
/// With `only` just those whose first record is one of these creations.
pub(super) fn agent_walks_freed(
    state: &mut State,
    keys: &[i32],
    only: Option<&std::collections::BTreeSet<u32>>,
) {
    for &key in keys {
        // A walk its captain gave up goes at its update, path first (c-SEA-4:
        // 77559, 77558 at 177.589737).
        let tick = state.table.now;
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut state.table.agent_walks_gone)
            .into_iter()
            .partition(|(k, walk)| {
                *k == key
                    && only.is_none_or(|o| {
                        walk.first()
                            .is_none_or(|&e| o.contains(&state.table.creation_of(e)))
                    })
            });
        state.table.agent_walks_gone = kept;
        for (_, walk) in gone {
            for &e in walk.iter().rev() {
                state.table.free(tick, e, "captain: agent walk");
            }
        }
    }
}

/// The steps of the agents of captains `keys` alone.
pub(super) fn agents_step(state: &mut State, keys: &[i32]) {
    for &key in keys {
        let clock = state.move_clock;
        let Some(mut agent) = state.captain_agents.get(&key).cloned() else {
            continue;
        };
        // Its place by its velocity since its last update.
        let dt = super::wrap::passed_step(clock, agent.since);
        agent.step = dt;
        agent.origin = [
            add(agent.origin[0], mul(agent.velocity[0], dt)),
            add(agent.origin[1], mul(agent.velocity[1], dt)),
        ];
        agent.since = clock;
        agent_renewal(state, key, &mut agent);
        if let Some(goal) = agent.goal {
            agent_step(state, key, &mut agent, goal, true);
        }
        state.captain_headings.insert(key, agent.heading);
        state.captain_agents.insert(key, agent);
    }
}

/// The renewal of `agent`'s goal from its captain's target, every 102
/// ticks, whether it stands or walks: the target's place after its step, if
/// it is in another 64 square. Within its reach the agent only turns to it,
/// else it searches in this update (SPEC-0027, "Chasing its target"; c-SEA-4:
/// the Undead agent at 181.551498, the Human one at 194.180237 and
/// 196.220993).
fn agent_renewal(state: &State, key: i32, agent: &mut CaptainAgent) {
    let tick = state.ticks;
    // Not of a walk that ends with an arrival, of reach 200: it keeps its place
    // (c-SEA-4: the Undead agent to (9000.14, 8271.11) from 277.0, Blademaster 43647
    // gone on from there at 277.75).
    if agent.renew_at == 0 || agent.reach_squared() == AGENT_REACH {
        return;
    }
    if agent.renew_at == RENEW_NEXT {
        if tick <= agent.renew_set {
            return;
        }
        agent.renew_at = tick + AGENT_RENEW;
        return;
    }
    if tick < agent.renew_at {
        return;
    }
    agent.renew_at += AGENT_RENEW;
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(place) = state
        .table
        .attack_targets
        .get(&key)
        .copied()
        .map(|t| agent.goal_unit.unwrap_or(t))
        .and_then(|t| state.unit(Some(t)).filter(|u| u.alive))
        .map(|u| super::movement::relative([u.x, u.y], min))
    else {
        return;
    };
    if agent
        .goal
        .is_some_and(|g| super::movement::grid64(g) == super::movement::grid64(place))
    {
        return;
    }
    let (at, to) = (to_cells(agent.origin), to_cells(place));
    let (dx, dy) = (sub(to[0], at[0]), sub(to[1], at[1]));
    let near = real(add(mul(dx, dx), mul(dy, dy))) <= agent.reach_squared();
    agent.goal = Some(place);
    agent.renewed = true;
    agent.ready = false;
    agent.searched = near;
    agent.reblocked = false;
    agent.arrived = near;
    agent.local.clear();
    agent.walk.clear();
    if near {
        agent.walk.push(to);
    }
    agent.w = 0;
    agent.advance = false;
    agent.done = false;
}

/// The heading of `agent`, moving at `velocity` so far, after an update that
/// only turns it to `target`.
fn agent_turn(agent: &CaptainAgent, velocity: [u32; 2], target: [u32; 2]) -> u32 {
    let (_, heading) = super::movement::agent_motion(
        agent.origin,
        velocity,
        agent.heading,
        target,
        0,
        AGENT_TURN.to_bits(),
        AGENT_PROP_WINDOW.to_bits(),
    );
    heading
}

fn agent_step(state: &mut State, key: i32, agent: &mut CaptainAgent, goal: [u32; 2], again: bool) {
    let at = to_cells(agent.origin);
    let kind = usize::from((agent.owner & 0xF) as u8);
    if agent.done {
        agent.velocity = [0, 0];
        return;
    }
    // After an arrival W moves on, and it searches to the next one
    // (SPEC-0025, "After an arrival"; c-SEA-4: the Undead agent at
    // 164.781372 and 169.102386).
    if std::mem::take(&mut agent.advance) {
        agent.w += 1;
        if agent.w >= agent.walk.len() {
            agent.done = true;
            agent.velocity = [0, 0];
            return;
        }
        agent.searched = false;
    }
    if !agent.searched {
        // The group's search first, in its player's window table. Refused with the
        // table used up before it; its own cost holds no search of this update
        // (c-SEA-4: the Undead agent at 253.456970, 5001 and its other searches).
        let refused = state.budget.window_high[kind] > CAPTAIN_BUDGET;
        if !refused
            && std::mem::take(&mut agent.group_search)
            && let Some(grid) = state.grid.as_ref()
        {
            let cost = path::high_level_cost(grid, at, to_cells(goal), 0);
            state.budget.window_high[kind] += cost;
        }
        // After a block only the local search runs again, not held by the
        // high-level window (c-SEA-4: the Undead agent at 178.038803). Nor is
        // the search to the next W of a walk it has (SPEC-0027, "While the
        // group walks home"; c-SEA-4: the Human agent at 207.018539).
        let reblocked = std::mem::take(&mut agent.reblocked);
        // Ordered again on its way, it has its W at once and turns to it while
        // its search waits for the window (c-SEA-4: the Human agent turned at
        // 224.028168, searching at 224.088043).
        if agent.reordered
            && let Some(grid) = state.grid.as_ref()
        {
            if agent.walk.is_empty() {
                agent.walk = segment_goals(grid, at, to_cells(goal), 0);
                if agent.walk.is_empty() {
                    agent.walk.push(to_cells(goal));
                }
            }
            if refused {
                let velocity = std::mem::take(&mut agent.velocity);
                let w = to_world(agent.walk[0]);
                agent.heading = agent_turn(agent, velocity, w);
                return;
            }
            agent.reordered = false;
        }
        if !reblocked && agent.walk.is_empty() && refused {
            return;
        }
        let others = others(state, agent.handle);
        let Some(grid) = state.grid.as_ref() else {
            return;
        };
        // It walks its own cluster path, W after W, each by a high-level
        // search to W and a local one to that search's segment goal
        // (c-SEA-4: the Undead agent's W (9776, 4912), (10544, 5680),
        // (10847, 6049) of the order of 163.0).
        if agent.walk.is_empty() {
            agent.walk = segment_goals(grid, at, to_cells(goal), 0);
            if agent.walk.is_empty() {
                agent.walk.push(to_cells(goal));
            }
        }
        let w = agent.walk[agent.w.min(agent.walk.len() - 1)];
        let segment = if reblocked {
            agent.segment
        } else {
            let waypoints = path::high_level(grid, at, w, 0)
                .map(|f| f.points)
                .unwrap_or_default();
            next_segment(&waypoints, 0).1.unwrap_or(w)
        };
        agent.segment = segment;
        // Held after a long search as a unit is, it stands and turns to W
        // (SPEC-0021; c-SEA-4: the Orc agent searching at 211.998184, ordered
        // again at 212.0, its next search at 212.297562; the Human one at
        // 207.018539, to (5936, -8144)). So it does with its player's local
        // table used up (c-SEA-4: the Undead agent after its seven members'
        // searches of 217.516708, its own at 217.581573).
        // One that stands at its goal asks for no search (c-SEA-4: the Orc defense agent
        // at its home at 295.637421).
        if state.ticks < agent.hold_until
            || !close(at, to_cells(goal)) && !state.budget.asked(kind, agent.handle, state.ticks)
        {
            agent.reblocked = reblocked;
            let velocity = std::mem::take(&mut agent.velocity);
            agent.heading = agent_turn(agent, velocity, to_world(w));
            agent.ready = false;
            return;
        }
        let searched = WithUnits {
            grid,
            occupied: &others.standing,
        };
        // To its captain's target it ends touching the target's cells, as a
        // chase (c-SEA-4: the Undead agent's search of 181.551498 ending at
        // (727, 573), diagonal to troll 40672's (728, 572)).
        // PROVISIONAL: read on this search; taken for a renewal's walk only
        // (the walks to creep 35748 of 170.0 end otherwise).
        let touched = (agent.renewed && segment == w && w == to_cells(goal))
            .then(|| state.table.attack_targets.get(&key).copied())
            .flatten()
            .and_then(|t| state.unit(Some(t)).filter(|u| u.alive))
            .map(|u| {
                let class = crate::path::size_class(
                    state.data.units.get(&u.type_id).map_or(0, |d| d.collision),
                );
                let min = [state.world_bounds[0], state.world_bounds[1]];
                path::occupied_cells(to_cells(super::movement::relative([u.x, u.y], min)), class)
            });
        let found = match &touched {
            Some(cells) => path::local_touching(&searched, at, segment, 0, LOCAL_LIMIT, cells),
            None => path::local(&searched, at, segment, 0, LOCAL_LIMIT),
        };
        state.budget.used[kind] += if found.iterations >= LOCAL_LIMIT {
            LOCAL_LIMIT + 1
        } else {
            found.iterations
        };
        if state.budget.used[kind] >= LONG_SEARCH {
            agent.hold_until = state.ticks + HOLD;
        }
        agent.target = if found.clear {
            found.points.len().saturating_sub(1)
        } else {
            1.min(found.points.len().saturating_sub(1))
        };
        agent.local = found.points;
        agent.searched = true;
    }
    // Within 6.25 cells of W it stands and turns to W; turned to within
    // 0.2 it has arrived (c-SEA-4: the Undead agent at 164.751434).

    if let Some(&w) = agent.walk.get(agent.w) {
        let (dx, dy) = (sub(w[0], at[0]), sub(w[1], at[1]));
        if real(add(mul(dx, dx), mul(dy, dy))) <= agent.reach_squared() {
            // To its goal itself at the last W (c-SEA-4: the Human agent at
            // 194.180237, heading 403417ed).
            let w_world = to_world(w);
            // A rounding step away counts as there, its direction 0 (c-SEA-4: the
            // Human agent ordered at 261.000000 to (9036.332, -9230.8857) from
            // (9036.332, -9230.8855), there at 261.015839, its heading 0).
            // PROVISIONAL: the limit, a hundredth of a unit, is not read.
            let near = real(add(mul(dx, dx), mul(dy, dy))) < 1e-7;
            let dir = if near {
                0
            } else {
                super::movement::angle(
                    sub(w_world[0], agent.origin[0]),
                    sub(w_world[1], agent.origin[1]),
                )
            };
            let d = f32::from_bits(super::facing::angle_difference(dir, agent.heading));
            let velocity = std::mem::take(&mut agent.velocity);
            // Its arrival event came before this step (`agent_arrivals_due`).
            if d.abs() <= 0.2 {
                agent.advance = true;
                agent.ready = true;
                return;
            }
            agent.heading = agent_turn(agent, velocity, w_world);
            agent.ready = false;
            return;
        }
        // Within 0.49 blocks of its segment goal short of W: a new search
        // to W (SPEC-0020, step 3; c-SEA-4: the Undead agent at 167.540634,
        // 0.92 cells from (10288, 5168)).
        let half = |c: u32| mul(c, 0x3F00_0000);
        let (sx, sy) = (
            sub(half(at[0]), half(agent.segment[0])),
            sub(half(at[1]), half(agent.segment[1])),
        );
        if again
            && agent.segment != w
            && real(add(mul(sx, sx), mul(sy, sy))) <= real(mul(SEGMENT_END, SEGMENT_END))
        {
            agent.velocity = [0, 0];
            agent.searched = false;
            agent_step(state, key, agent, goal, false);
            return;
        }
    }
    let Some(&aim) = agent.local.get(agent.target) else {
        return;
    };
    let aim = if close(at, aim) {
        let others = others(state, agent.handle);
        let Some(grid) = state.grid.as_ref() else {
            return;
        };
        let searched = WithUnits {
            grid,
            occupied: &others.standing,
        };
        agent.target =
            farthest_seen(&searched, at, &agent.local, agent.target, 0).min(agent.local.len() - 1);
        agent.local[agent.target]
    } else {
        aim
    };
    let aim = to_world(aim);
    // While it waits it turns towards its goal, at its look-ahead towards
    // its next corner (c-SEA-4: the Undead agent 177.589737 .. 177.889114,
    // 0.5062 to 40672's place, 0.7127 to the corner).
    let waiting = agent.wait > 0;
    let heading_before = agent.heading;
    // Its goal here is its W point (c-SEA-4: the Human agent waiting at
    // 159.35 .. 159.65 with no turn, its W straight ahead).
    let w_goal = agent.walk.get(agent.w).map_or(goal, |&w| to_world(w));
    let toward = if waiting { w_goal } else { aim };
    let dir = super::movement::angle(
        sub(toward[0], agent.origin[0]),
        sub(toward[1], agent.origin[1]),
    );
    let d = f32::from_bits(super::facing::angle_difference(dir, agent.heading));
    let turned = d.abs() <= AGENT_TURN;
    let velocity_before = agent.velocity;
    let speed = agent_speed_behind(state, agent, goal, at);
    let (velocity, heading) = super::movement::agent_motion(
        agent.origin,
        velocity_before,
        heading_before,
        toward,
        speed,
        AGENT_TURN.to_bits(),
        AGENT_PROP_WINDOW.to_bits(),
    );
    agent.heading = heading;
    if waiting {
        agent.wait -= 1;
        agent.velocity = [0, 0];
        agent.ready = false;
        agent.waited = true;
        return;
    }
    // Walking or standing, it moves in this update when its aim lies within 0.1
    // of its heading at the update's start, else it stands and turns (the
    // propWin rule of SPEC-0018 with the agent's 0.1; c-SEA-4: the Undead
    // agent walking at once at 163.010056, 0.0416 off; turning first at
    // 164.781372, 0.1896 off), also right after a wait (c-SEA-4: the Human
    // agent at 159.652, its heading kept through the wait).
    // So does a walking one at a corner (SPEC-0027, "Turn, then go"; c-SEA-4:
    // 0.27 at 159.202972 and 0.16 at 161.842483 standing, 0.088 at 158.090286
    // walking on; the Undead agent standing at 162.531052 on 0.2066).
    let walk = d.abs() < AGENT_PROP_WINDOW;
    // Its look-ahead: a moving unit in its way makes it wait (SPEC-0021;
    // c-SEA-4: the Blood Mage at 159.352661, a wait of 4). A standing one
    // looks ahead also when it does not walk yet (c-SEA-4: the Undead agent
    // at 177.739426, turned to its goal, waiting again). So does one
    // that turns at a corner (c-SEA-4: the Undead agent blocked at
    // 178.971863 by ghoul 42830).
    {
        let others = others(state, agent.handle);
        let ahead = to_cells(aim);
        // It meets them as a unit does (SPEC-0021, "Blocked by a unit"): it
        // waits for a moving one at least as fast or of another owner, a
        // slower one waits for it, and one standing blocks it (c-SEA-4: the
        // Undead agent at 178.008865, ghoul 33702 standing in (720, 569);
        // at 189.050903, the ghoul walking and made to wait 20 updates).
        // PROVISIONAL: a cell that lists a unit's entry of its footprint before
        // first hides it (c-SEA-4: 33702 in (693, 541) at 166.163498); that is
        // not built.
        let own_speed = squared_speed(agent.velocity);
        let mut examined = BTreeSet::new();
        let mut waits = false;
        let mut blocked = false;
        let mut made = Vec::new();
        'cells: for cell in path::ahead_cells(at, ahead, 0) {
            // A cell the pathing map closes blocks it as it does a unit
            // (SPEC-0020, "Look-ahead check"; c-SEA-4: the Human agent at
            // 200.147827, the corner cell (461, 143) of its diagonal step).
            if state
                .grid
                .as_ref()
                .is_some_and(|g| !g.passable(cell.0, cell.1))
            {
                blocked = true;
            }
            for &o in others.by_cell.get(&cell).map_or(&[][..], Vec::as_slice) {
                let Some(other) = others.units.get(&o) else {
                    continue;
                };
                if !examined.insert(o) {
                    continue;
                }
                blocked = true;
                if !other.moving || state.paths.get(&o).is_some_and(|f| f.wait > 0) {
                    continue;
                }
                // The last bits decide (c-SEA-4: at 233.538391 the Human
                // agent, 428e60e5, made footman 42456, at most 428e60e3, wait
                // and went round it, both at 270).
                if real(other.squared_speed) >= real(own_speed) || usize::from(other.kind) != kind {
                    waits = true;
                    break 'cells;
                }
                made.push(o);
            }
        }
        for o in made {
            if let Some(path) = state.paths.get_mut(&o) {
                path.wait = MADE_TO_WAIT;
                path.made = true;
            }
        }
        if waits {
            agent.wait = WAIT - 1;
            agent.velocity = [0, 0];
            agent.ready = false;
            return;
        }
        // Blocked, it turns towards its W and searches again at its next update
        // (SPEC-0020; c-SEA-4: heading 0.4865 to 40672's place, the search of
        // 178.038803; at 189.050903 to (703.5, 559.5), a W short of its goal).
        // It counts its patience as a unit does (c-SEA-4: draws at 189.050903
        // and 189.230530, none in its blocks near its W before).
        if blocked {
            let toward = if agent.w + 1 < agent.walk.len() {
                w_goal
            } else {
                goal
            };
            // The counter starts anew, as a unit's (SPEC-0025, "When `P` is cleared").
            let w = agent.walk.get(agent.w).copied().unwrap_or(ahead);
            let (dx, dy) = (sub(w[0], at[0]), sub(w[1], at[1]));
            // Farther than that from its goal the setting takes a draw.
            if real(add(mul(dx, dx), mul(dy, dy))) > NEAR_GOAL {
                state.random.step();
            }
            agent.heading = heading_before;
            agent.heading = agent_turn(agent, velocity_before, toward);
            agent.velocity = [0, 0];
            agent.ready = false;
            agent.searched = false;
            agent.reblocked = true;
            agent.local.clear();
            return;
        }
    }
    if walk {
        agent.waited = false;
        agent.velocity = velocity;
    } else {
        agent.velocity = [0, 0];
    }
    agent.ready = turned;
    let _ = key;
}

/// The speed of `agent` at `at` (cells) on its walk to `goal`: one that keeps watch on
/// a slower unit walks at 0.95 of that unit's speed within its reach plus 4 cells of
/// the goal (SPEC-0027, "Slower behind a slow target"; c-SEA-4: the Undead one at
/// 180.5 behind peon 41863 at 271.636108).
/// PROVISIONAL: a target that stands does not slow it.
fn agent_speed_behind(state: &State, agent: &CaptainAgent, goal: [u32; 2], at: [u32; 2]) -> u32 {
    let ahead = agent
        .watches
        .filter(|&t| {
            state
                .unit(Some(t))
                .and_then(|u| u.movement)
                .is_some_and(|m| m.velocity != [0, 0])
        })
        .map(|t| super::movement::unit_speed(state, t));
    let Some(ahead) = ahead.filter(|&s| real(s) < real(agent.speed)) else {
        return agent.speed;
    };
    let g = to_cells(goal);
    let (dx, dy) = (real(sub(g[0], at[0])), real(sub(g[1], at[1])));
    let limit = f32::from_bits(ow3_math::natives::sqrt(agent.reach_squared().to_bits())) + 4.0;
    if dx * dx + dy * dy <= limit * limit {
        mul(0.95f32.to_bits(), ahead)
    } else {
        agent.speed
    }
}

impl CaptainAgent {
    /// Walking after its last update (SPEC-0025, "Group speed"; c-SEA-4: the
    /// ghouls at 270 at 202.278397 and 202.308334, the Undead agent standing to
    /// turn).
    pub(super) fn on_its_way(&self) -> bool {
        self.velocity != [0, 0]
    }
}

/// Whether captain `key`'s agent is on a walk to its group's home.
pub(super) fn agent_homeward(state: &State, key: i32) -> bool {
    state.captain_agents.get(&key).is_some_and(|a| a.homeward)
}

/// Whether captain `key`'s agent is within its walk's reach of its goal and has turned
/// to it (c-SEA-4: the Human one at 259.500000 ordered to the place it stands
/// at, there at 259.757324 after its turn).
pub(super) fn agent_at_goal(state: &State, key: i32) -> bool {
    state.captain_agents.get(&key).is_some_and(|agent| {
        if agent.goal.is_none() || agent.done {
            return true;
        }
        let at = to_cells(agent.origin);
        agent.w + 1 >= agent.walk.len()
            && agent.advance
            && agent.walk.last().is_some_and(|&w| {
                let (dx, dy) = (sub(w[0], at[0]), sub(w[1], at[1]));
                real(add(mul(dx, dx), mul(dy, dy))) <= agent.reach_squared()
            })
    })
}

/// The walk just given to captain `key`'s agent is its group's way home:
/// its own reach, no event at the arrival.
pub(super) fn agent_home(state: &mut State, key: i32) {
    agent_quiet(state, key);
    if let Some(agent) = state.captain_agents.get_mut(&key) {
        agent.reach = AGENT_HOME_REACH;
        agent.homeward = true;
    }
}

/// Captain `key`'s agent is put at `home`, its walk there reaching 500; it turns to
/// it while its search waits for the window (c-SEA-4: the Human one at 255.228287).
pub(super) fn agent_put_home(state: &mut State, key: i32, home: [u32; 2]) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    if let Some(agent) = state.captain_agents.get_mut(&key) {
        agent.origin = super::movement::relative(home, min);
        agent.reach = AGENT_HOME_REACH;
        agent.reordered = true;
    }
}

/// Captain `key`'s agent, sent to `target` itself, reaches it within 200 plus
/// its collision (SPEC-0027, "Chasing its target"; c-SEA-4: 231 of murloc
/// 36720, the Human agent stopping at 196.580246).
pub(super) fn agent_chases(state: &mut State, key: i32, target: u32) {
    let collision = state
        .unit(Some(target))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(0.0, |t| f32::from_bits(t.collision));
    let cells = (200.0 + collision) / 32.0;
    if let Some(agent) = state.captain_agents.get_mut(&key) {
        agent.reach = cells * cells;
        agent.watches = Some(target);
    }
}

/// The goal of captain `key`'s agent is the very place it stands at: there is no
/// direction to it, so it turns to 0 and has arrived then (c-SEA-4: the Human
/// one from 3.1541 to 0 at 259.732452, there at 259.757324).
pub(super) fn agent_goal_here(state: &mut State, key: i32) {
    if let Some(agent) = state.captain_agents.get_mut(&key) {
        agent.goal = Some(agent.origin);
    }
}

/// Captain `key`'s agent keeps the goal of its walk: no renewal comes.
pub(super) fn agent_follows_nothing(state: &mut State, key: i32) {
    if let Some(agent) = state.captain_agents.get_mut(&key) {
        agent.renew_at = 0;
    }
}

/// Captain `key`'s agent's walk arrives with no event (`agent_arrivals_due`).
pub(super) fn agent_quiet(state: &mut State, key: i32) {
    if let Some(agent) = state.captain_agents.get_mut(&key) {
        agent.renewed = true;
    }
}

/// Unit `h`'s walk is made again where it stands: its local path is
/// dropped and searched again, its old path's hold on searches kept
/// (c-SEA-4: ghoul 42894's walk at its backswing end of 183.252960,
/// standing and turning to 183.382690, searching at 183.412628).
pub(super) fn search_again(state: &mut State, h: u32) {
    if let Some(f) = state.paths.get_mut(&h) {
        f.local.clear();
        f.next = Next::Search;
    }
}

/// Unit `h`'s next search is held no longer.
pub(super) fn hold_cleared(state: &mut State, h: u32) {
    state.path_holds.remove(&h);
    if let Some(f) = state.paths.get_mut(&h) {
        f.hold_until = 0;
    }
}

/// A search of unit `h`'s path still held stays held for its next path
/// (`renew_keeping_hold`), the path itself kept here.
pub(super) fn keep_hold(state: &mut State, h: u32) {
    let tick = state.ticks;
    if let Some(f) = state.paths.get(&h)
        && f.hold_until > tick
    {
        state.path_holds.insert(h, f.hold_until);
    }
}

/// Unit `h`'s segment goal (relative world units) while its walk is on a
/// segment that ends at a waypoint.
pub(super) fn segment_goal(state: &State, h: u32) -> Option<[u32; 2]> {
    let f = state.paths.get(&h)?;
    // Against the order goal while its search is held, and once the waypoint
    // was reached (c-SEA-4: murloc 36758 from 188.152771, walking to the same
    // waypoint again from 188.332397).
    (!f.final_goal && f.next == Next::Walk && f.way_passed != Some(f.goal))
        .then(|| to_world(f.goal))
}

/// Unit `h` came within its reach of its segment's waypoint: it asks for a
/// new path from where it stands, a search of the old one still held staying
/// held (SPEC-0020, "End of a walk within its reach distance" and "Search
/// throttle"; c-SEA-4: murloc 36758 at 188.122833, searched at 188.028030,
/// standing to 188.332397). Its walk stays.
pub(super) fn segment_reached(state: &mut State, h: u32) {
    keep_hold(state, h);
    if let Some(f) = state.paths.remove(&h) {
        state.ways_passed.insert(h, f.goal);
    }
    if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
        u.entries.walk_ready = true;
    }
}

/// Unit `h`, within reach of its captain's agent, waits for no one any more
/// (c-SEA-4: ghoul 42460 standing from 201.500015 to its search of 202.517899).
pub(super) fn wait_dropped(state: &mut State, h: u32) {
    if let Some(f) = state.paths.get_mut(&h) {
        f.wait = 0;
    }
}

/// Unit `h` arrived by its mark of reach at its captain's agent: the mark goes,
/// so its next update blocks it once the agent has walked on (SPEC-0027, "The
/// group order on the captain unit"; c-SEA-4: the Crypt Lord marked at
/// 204.379028, arrived at 204.558655, blocked at 204.588593; beetle 39552 marked
/// at 201.380264, blocked at 201.440140).
pub(super) fn mark_spent(state: &mut State, h: u32) {
    if let Some(f) = state.paths.get_mut(&h) {
        f.touching = false;
    }
}
