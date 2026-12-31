//! The start of the queue's time over at 300 s (SPEC-0002): every stored
//! time of the queue and of the clocks that go with it moves back by it.
//!
//! The tick in which the queue passes 300 s runs to its end on the old times;
//! the move comes after it (`Game::tick`).
//! PROVISIONAL: in the game it comes at 300.0, in the middle of that tick: the
//! expiries made in the tick's last part are rounded there on the new times.

use std::collections::BTreeMap;

use ow3_math::{add, mul, sub};

use super::{Construction, Object, Regenerating, State, Unit};

/// Moves the time `t` back by `by`. 0 (no time yet) stays, but in an option,
/// where it is the start of the game; so do the
/// marks that are no numbers (`u32::MAX`, infinity).
pub(super) fn back(t: &mut u32, by: u32) {
    if *t != 0 && f32::from_bits(*t).is_finite() {
        *t = sub(*t, by);
    }
}

/// The end time `t` of something moves back by `by`, one never set too: right
/// after the move the world clock of the tick's start lies below 0.
pub(super) fn end(t: &mut u32, by: u32) {
    if f32::from_bits(*t).is_finite() {
        *t = sub(*t, by);
    }
}

pub(super) fn back_opt(t: &mut Option<u32>, by: u32) {
    if let Some(t) = t.as_mut().filter(|t| f32::from_bits(**t).is_finite()) {
        *t = sub(*t, by);
    }
}

/// The time from `from` to `now` on the world clock, `turns` starts over between
/// them: the 300 s are added after the subtraction (SPEC-0002, "Wrap at 300 s";
/// c-SEA-4: every walking unit at 300.014913).
pub(super) fn passed(now: u32, from: u32, turns: u32) -> u32 {
    let d = sub(now, from);
    if turns == 0 {
        d
    } else {
        add(d, mul((turns as f32).to_bits(), 300.0f32.to_bits()))
    }
}

/// The same for a time stored at every movement update, which is never moved back:
/// one ahead by half of the 300 s is of before the start over.
pub(super) fn passed_step(now: u32, from: u32) -> u32 {
    let turns = u32::from(f32::from_bits(sub(now, from)) < -150.0);
    passed(now, from, turns)
}

/// `t` moved back, for the key of an ordered map: not below 0.
pub(super) fn key(t: u32, by: u32) -> u32 {
    let moved = sub(t, by);
    if f32::from_bits(moved) > 0.0 {
        moved
    } else {
        0
    }
}

/// A time that `step` is added to for the next one of its chain, moved back so
/// that the next one is the old next one moved back.
pub(super) fn chain(t: &mut u32, step: u32, by: u32) {
    *t = sub(sub(add(*t, step), by), step);
}

fn values(map: &mut BTreeMap<u32, u32>, by: u32) {
    map.values_mut().for_each(|t| back(t, by));
}

impl Regenerating {
    fn clocks_back(&mut self) {
        // The value keeps its time (SPEC-0002, "Wrap at 300 s").
        if self.stamp.is_some() {
            self.turns += 1;
        }
    }
}

impl Construction {
    fn clocks_back(&mut self, by: u32) {
        self.pay.iter_mut().for_each(|t| back_opt(t, by));
        self.helpers.iter_mut().for_each(|h| back(&mut h.1, by));
        back_opt(&mut self.gone, by);
        if self.tb.is_some() {
            self.turns += 1;
        }
    }
}

impl Unit {
    fn clocks_back(&mut self, by: u32) {
        self.life.clocks_back();
        self.mana.clocks_back();
        back(&mut self.next_acquire, by);
        end(&mut self.call_until, by);
        end(&mut self.cooldown_end, by);
        end(&mut self.backswing_end, by);
        back_opt(&mut self.idle_periodic, by);
        back_opt(&mut self.stun_back, by);
        back_opt(&mut self.aura_q, by);
        if let Some(a) = &mut self.avatar {
            back(&mut a[0], by);
            back(&mut a[3], by);
        }
        if let Some(a) = &mut self.attack {
            a.clocks_back(by);
        }
        if let Some(a) = &mut self.attack_move {
            a.clocks_back(by);
        }
        if let Some(m) = &mut self.movement {
            m.clocks_back(by);
        }
        if let Some(c) = &mut self.casting {
            back(&mut c.effect_q, by);
        }
        if let Some(w) = &mut self.wind_walk {
            w.clocks_back(by);
        }
        if let Some(h) = &mut self.harvest {
            h.clocks_back(by);
        }
        self.creep.clocks_back(by);
        if let Some(c) = &mut self.construction {
            c.clocks_back(by);
        }
        if let Some(q) = &mut self.queue {
            q.clocks_back(by);
        }
        self.entries.clocks_back(by);
    }
}

impl State {
    /// Moves every stored time back by `by`, the length of the queue's time.
    pub(super) fn clocks_back(&mut self, by: u32) {
        // The world clock is the queue's time less a tick: the next tick ends
        // at the queue's time.
        self.move_clock = sub(self.timers.time(), crate::timers::TICK);
        chain(&mut self.update_time, super::movement::UPDATE_STEP, by);
        self.fog.clocks_back(by);
        self.table.clocks_back(by);
        for t in [
            &mut self.last_move_clock,
            &mut self.step_end,
            &mut self.captain_targets_at,
            &mut self.night_at,
            &mut self.ensnare_pause,
        ] {
            back(t, by);
        }
        for t in [
            &mut self.cooldowns_done,
            &mut self.event_time,
            &mut self.engine_clock,
            &mut self.swing_cap,
            &mut self.stepped_at,
        ] {
            back_opt(t, by);
        }
        // The order in which the units are moved does not matter.
        for object in self.objects.values_mut() {
            if let Object::Unit(u) = object {
                u.clocks_back(by);
            }
        }
        for m in &mut self.missiles {
            m.clocks_back(by);
        }
        self.webs.clocks_back(by);
        for (m, q) in &mut self.held_impacts {
            m.clocks_back(by);
            back(q, by);
        }
        for map in [
            &mut self.beetle_checks,
            &mut self.alerted,
            &mut self.cannibalize_checks,
            &mut self.poisoned,
            &mut self.defend_timers,
        ] {
            values(map, by);
        }
        for list in [
            &mut self.alarms,
            &mut self.fire_checks,
            &mut self.building_steps,
            &mut self.blight_checks,
            &mut self.hold_target_drops,
            &mut self.timed_life_q,
            &mut self.ai_build_checks,
            &mut self.shops.looks,
            &mut self.object_timers,
        ] {
            list.iter_mut().for_each(|e| back(&mut e.0, by));
        }
        self.shops.sold.iter_mut().for_each(|e| back(&mut e.0, by));
        self.shops.uses.iter_mut().for_each(|e| back(&mut e.0, by));
        self.shops.requested.values_mut().for_each(|t| back(t, by));
        for list in [
            &mut self.check_times,
            &mut self.ensnare_runs,
            &mut self.released,
        ] {
            list.iter_mut().for_each(|e| back(&mut e.1, by));
        }
        self.hold_fades.iter_mut().for_each(|e| back(&mut e.0, by));
        self.swing_switches
            .iter_mut()
            .for_each(|e| back(&mut e.2, by));
        self.ai_produce_followups
            .iter_mut()
            .for_each(|e| back(&mut e.0, by));
        self.ai_supply_orders
            .iter_mut()
            .for_each(|e| back(&mut e.0, by));
        self.ai_human_returns
            .iter_mut()
            .for_each(|e| back(&mut e.0, by));
        self.mine_standby
            .iter_mut()
            .for_each(|e| back(&mut e.3, by));
        self.creep_casts.iter_mut().for_each(|e| back(&mut e.3, by));
        self.critters.values_mut().for_each(|e| back(&mut e.0, by));
        self.poison_ticks
            .values_mut()
            .for_each(|e| back(&mut e.0, by));
        self.wisp_trees
            .values_mut()
            .for_each(|e| back(&mut e.1, by));
        self.ghoul_checks
            .values_mut()
            .for_each(|c| c.clocks_back(by));
        self.graveyards.values_mut().for_each(|g| g.clocks_back(by));
        self.ai_expansions
            .values_mut()
            .for_each(|c| c.clocks_back(by));
        self.burrows.values_mut().for_each(|b| b.clocks_back(by));
        self.repairs.clocks_back(by);
        self.eating.values_mut().for_each(|e| e.clocks_back(by));
        self.mines.values_mut().for_each(|m| m.clocks_back(by));
        self.paying.values_mut().for_each(|m| m.clocks_back(by));
        self.held_attack_moves
            .values_mut()
            .for_each(|a| a.clocks_back(by));
        for h in self.boarding.values_mut().filter_map(|b| b.1.as_mut()) {
            h.clocks_back(by);
        }
        self.entangling.iter_mut().for_each(|e| e.clocks_back(by));
        self.crossings.iter_mut().for_each(|c| c.clocks_back(by));
        super::cast::clocks_back(self, by);
        self.engine_timers = std::mem::take(&mut self.engine_timers)
            .into_iter()
            .map(|((at, n), timer)| ((key(at, by), n), timer))
            .collect();
    }
}
