//! The blight of the ground (SPEC-0026, "How blight grows").
//!
//! Blight is kept on terrain vertices, 128 apart: a blighted vertex blights
//! the four terrain tiles around it. A finished Undead building sets a
//! growing circle of them, a building of another race with a blight dispel
//! clears one, a step every 16 ticks. Blight stays when its building dies.
//!
//! PROVISIONAL: a building that dies before its last step stops there;
//! `SetBlight` sets the circle of its radius at once, read for the 768 of the
//! Undead melee start only.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use ow3_jass::semantics::Value;
use ow3_jass::vm::{NativeFn, Vm};

use super::{Object, State, handle, real};

/// The distance of terrain vertices.
const TILE: f32 = 128.0;
/// Ticks between two steps of a circle (0.08 s).
const STEP_TICKS: u64 = 16;
/// The growth of the radius per step.
const STEP_RADIUS: f32 = 64.0;

/// The half widths of the circle of size n (from 1), in vertices, for the
/// rows 0, 1, 2, ... above and below its centre.
const CIRCLES: [&[i32]; 8] = [
    &[0],
    &[2, 1, 0],
    &[3, 3, 2, 1],
    &[4, 4, 3, 3, 1],
    &[5, 5, 5, 4, 3, 2],
    &[6, 6, 6, 5, 4, 3, 2],
    &[7, 7, 7, 6, 6, 5, 4, 2],
    &[8, 8, 8, 7, 7, 6, 5, 4, 2],
];

/// The circle a building still makes.
#[derive(Clone, Copy, Debug)]
struct Growth {
    centre: (i32, i32),
    /// Sets blight, or clears it.
    sets: bool,
    /// The next step, from 1, its tick and the last one.
    step: u32,
    at: u64,
    last: u32,
}

/// The blighted vertices and the circles still under way.
#[derive(Clone, Debug, Default)]
pub struct Blight {
    vertices: BTreeSet<(i32, i32)>,
    growing: BTreeMap<u32, Growth>,
    /// The units looked at: finished buildings and all others.
    seen: BTreeSet<u32>,
}

impl Blight {
    /// Sets or clears the circle of step `step` round vertex `centre`.
    fn circle(&mut self, centre: (i32, i32), step: u32, sets: bool) {
        let n = (step.div_ceil(2) as usize).clamp(1, CIRCLES.len());
        for (row, &half) in (0i32..).zip(CIRCLES[n - 1]) {
            for j in BTreeSet::from([centre.1 - row, centre.1 + row]) {
                for i in centre.0 - half..=centre.0 + half {
                    if sets {
                        self.vertices.insert((i, j));
                    } else {
                        self.vertices.remove(&(i, j));
                    }
                }
            }
        }
    }

    /// Whether the terrain tile with the lower left vertex `tile` is
    /// blighted.
    fn tile(&self, (i, j): (i32, i32)) -> bool {
        [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)]
            .iter()
            .any(|v| self.vertices.contains(v))
    }
}

/// Point (`x`, `y`) in tiles from the corner of the world.
fn tiles(state: &State, x: u32, y: u32) -> (f32, f32) {
    let min = [state.world_bounds[0], state.world_bounds[1]].map(f32::from_bits);
    (
        (f32::from_bits(x) - min[0]) / TILE,
        (f32::from_bits(y) - min[1]) / TILE,
    )
}

/// The vertex nearest to (`x`, `y`), the upper one half way (c-SEA-4: the
/// Necropolis at (8768, 4800), its circle round (8832, 4864)).
fn vertex(state: &State, x: u32, y: u32) -> (i32, i32) {
    let (i, j) = tiles(state, x, y);
    ((i + 0.5).floor() as i32, (j + 0.5).floor() as i32)
}

/// Whether the ground at (`x`, `y`) is blighted.
pub(super) fn blighted(state: &State, x: u32, y: u32) -> bool {
    let (i, j) = tiles(state, x, y);
    state.blight.tile((i.floor() as i32, j.floor() as i32))
}

/// The circle a building of type `type_id` makes: whether it sets blight,
/// and its count of steps, 2 for each whole 128 of the ability's area (12 for
/// 768, 16 for 960).
fn circle_of(state: &State, type_id: i32) -> Option<(bool, u32)> {
    let t = state.data.units.get(&type_id).filter(|t| t.building)?;
    t.abilities.iter().find_map(|a| {
        let d = state.data.abilities.get(a)?;
        // The dispels are made from the same code as the growths (c-SEA-4: ghoul
        // 42830 at 225.998, off blight by the Orc burrow at (9312, 8160)).
        let clears = [*b"Abds", *b"Abdl"].contains(&a.to_be_bytes());
        let sets = !clears && d.code == i32::from_be_bytes(*b"Abli");
        let area = f32::from_bits(d.per_level.first()?.area);
        (sets || clears).then(|| (sets, 2 * (area / TILE).ceil() as u32))
    })
}

/// The steps of the circles due in this tick, those of buildings finished in
/// it among them.
pub(super) fn step(state: &mut State) {
    let tick = state.ticks;
    let mut finished = Vec::new();
    for &h in &state.units {
        if state.blight.seen.contains(&h) {
            continue;
        }
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        if u.construction.is_none() {
            finished.push((
                h,
                u.alive.then(|| circle_of(state, u.type_id)).flatten(),
                [u.x, u.y],
            ));
        }
    }
    for (h, circle, [x, y]) in finished {
        let centre = vertex(state, x, y);
        state.blight.seen.insert(h);
        if let Some((sets, last)) = circle {
            let growth = Growth {
                centre,
                sets,
                step: 1,
                at: tick,
                last,
            };
            state.blight.growing.insert(h, growth);
        }
    }
    let due: Vec<(u32, Growth)> = state
        .blight
        .growing
        .iter()
        .filter(|(_, g)| g.at <= tick)
        .map(|(&h, &g)| (h, g))
        .collect();
    for (h, g) in due {
        let alive = matches!(state.objects.get(&h), Some(Object::Unit(u)) if u.alive);
        if !alive || g.step > g.last {
            state.blight.growing.remove(&h);
            continue;
        }
        state.blight.circle(g.centre, g.step, g.sets);
        if let Some(g) = state.blight.growing.get_mut(&h) {
            g.step += 1;
            g.at = tick + STEP_TICKS;
        }
    }
}

/// `SetBlight`: the circle of `radius` round (`x`, `y`) at once.
fn set(state: &mut State, x: u32, y: u32, radius: u32, sets: bool) {
    let centre = vertex(state, x, y);
    let steps = (f32::from_bits(radius) / STEP_RADIUS).max(1.0) as u32;
    state.blight.circle(centre, steps, sets);
}

#[allow(unused_braces)]
pub(super) fn register(add: &mut impl FnMut(&str, NativeFn), state: &Rc<RefCell<State>>) {
    native!(
        add,
        state,
        "native SetBlight takes player whichPlayer, real x, real y, real radius, boolean addBlight returns nothing",
        |vm, state, args| {
            let sets = args[4] == Value::Boolean(true);
            let (x, y, radius) = (real(&args[1]), real(&args[2]), real(&args[3]));
            set(&mut state.borrow_mut(), x, y, radius, sets);
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native SetBlightLoc takes player whichPlayer, location whichLocation, real radius, boolean addBlight returns nothing",
        |vm, state, args| {
            let mut state = state.borrow_mut();
            let place = handle(&args[1]).and_then(|h| match state.objects.get(&h) {
                Some(&Object::Location { x, y }) => Some((x, y)),
                _ => None,
            });
            if let Some((x, y)) = place {
                let sets = args[3] == Value::Boolean(true);
                set(&mut state, x, y, real(&args[2]), sets);
            }
            Ok(None)
        }
    );
    native!(
        add,
        state,
        "native IsPointBlighted takes real x, real y returns boolean",
        |vm, state, args| {
            let on = blighted(&state.borrow(), real(&args[0]), real(&args[1]));
            Ok(Some(Value::Boolean(on)))
        }
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Undead base of c-SEA-4 at 2.5: the Necropolis, the haunted mine
    /// and the script's circle blight 5888 cells (SPEC-0026).
    #[test]
    fn the_undead_start_blights_as_in_the_game() {
        let mut blight = Blight::default();
        blight.circle((165, 134), 16, true);
        blight.circle((167, 128), 16, true);
        blight.circle((166, 130), 12, true);
        let tiles = (100..230)
            .flat_map(|i| (90..180).map(move |j| (i, j)))
            .filter(|&t| blight.tile(t))
            .count();
        assert_eq!(tiles * 16, 5888);
    }

    #[test]
    fn a_dispel_clears_the_same_circle() {
        let mut blight = Blight::default();
        blight.circle((10, 10), 12, true);
        assert!(blight.tile((4, 10)));
        blight.circle((10, 10), 12, false);
        assert!(blight.vertices.is_empty());
    }
}
