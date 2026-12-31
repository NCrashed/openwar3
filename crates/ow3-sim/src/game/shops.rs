//! Shops with shared vision (`Aall`) and their buyers, the items a computer player's
//! hero buys there, and the healing salve it uses (SPEC-0026, "shop sharing";
//! SPEC-0027, "Computer heroes buy at a shop", "Computer heroes use a healing salve").

use super::{Object, State, movement, table};
use ow3_math::add;

/// How far a shop finds its buyers, from centre to centre, and the time between looks.
const REACH: f32 = 600.0;
const EVERY: f32 = 2.0;
/// The slots of a hero's inventory.
const SLOTS: usize = 6;
const GOLD: i32 = 1;
const LUMBER: i32 = 2;
/// The items a computer player tries, in this order.
const LIST: [&[u8; 4]; 11] = [
    b"sreg", b"hslv", b"stwp", b"ofir", b"oli2", b"oven", b"ocor", b"rnec", b"phea", b"pman",
    b"plcl",
];
/// The base ability of the healing salve, and the order that uses the first slot.
const SALVE: i32 = i32::from_be_bytes(*b"AIrg");
/// The time from a request of a use to its order, and the least time between two
/// requests of a player.
/// PROVISIONAL: that of the middle AI difficulty; the lowest has 3.0 s, the highest none.
const REQUEST: f32 = 0.001;
const REQUESTS_APART: f32 = 1.0;

/// What the shops, their stock and the uses asked for keep.
#[derive(Clone, Debug, Default)]
pub struct Shops {
    /// The next looks of the shop sharing watchers: clock and shop.
    pub(super) looks: Vec<(u32, u32)>,
    /// The buyer of each shop and player.
    buyers: std::collections::BTreeMap<(u32, i32), u32>,
    /// The shops that shared their vision once: their record stays.
    shared: std::collections::BTreeSet<u32>,
    /// The items sold and not replaced yet: the clock of the new one, the shop, the item.
    pub(super) sold: Vec<(u32, u32, i32)>,
    /// The computer players whose AI has the option "heroes buy items".
    pub(super) buy_items: std::collections::BTreeSet<i32>,
    /// The time of each player's last accepted request.
    pub(super) requested: std::collections::BTreeMap<i32, u32>,
    /// The uses asked for: their time, the hero, the item.
    pub(super) uses: Vec<(u32, u32, u32)>,
}

fn real(v: u32) -> f32 {
    f32::from_bits(v)
}

fn computer(state: &State, player: i32) -> bool {
    player < super::creeps::CREEPS
        && state
            .setup
            .slots
            .get(player as usize)
            .is_some_and(|p| p.controller == super::players::CONTROL_COMPUTER)
}

/// The looks of the shop sharing watchers, every 2.0 s from the shop's completion
/// (SPEC-0026; c-SEA-4: the Ancient of Wonders finished at 170.242615, 77919 at
/// 172.242615 for the Priestess of the Moon; the Voodoo Lounge finished at 282.431488,
/// the Blademaster in range between two looks at 285.8, 115785 at 288.431488). The first
/// buyer costs the shop its shared-vision record. A buyer out of range at a look is one
/// no more, and the next look finds a new one.
/// PROVISIONAL: units with an inventory that are no heroes are not told apart.
pub(super) fn looks(state: &mut State) {
    let now = real(state.move_clock);
    let (due, later): (Vec<_>, Vec<_>) = state
        .shops
        .looks
        .iter()
        .partition(|&&(t, _)| real(t) <= now);
    if due.is_empty() {
        return;
    }
    state.shops.looks = later;
    let aall = i32::from_be_bytes(*b"Aall");
    for (at, shop) in due {
        let Some(b) = state.unit(Some(shop)).filter(|b| b.alive) else {
            continue;
        };
        let sharing = state.data.units.get(&b.type_id).is_some_and(|t| {
            t.abilities
                .iter()
                .any(|&a| state.data.abilities.get(&a).map_or(a, |d| d.code) == aall)
        });
        if !sharing {
            continue;
        }
        let (x, y, owner) = (real(b.x), real(b.y), b.owner);
        let near: Vec<(u32, i32)> = state
            .units
            .iter()
            .filter_map(|&h| state.unit(Some(h)).map(|u| (h, u)))
            .filter(|(_, u)| {
                let (dx, dy) = (real(u.x) - x, real(u.y) - y);
                let size = state
                    .data
                    .units
                    .get(&u.type_id)
                    .map_or(0.0, |t| real(t.collision));
                u.alive
                    && !u.hidden
                    && u.illusion.is_none()
                    && crate::data::is_hero(u.type_id)
                    && !movement::enemies(state, owner, u.owner)
                    && dx * dx + dy * dy < (REACH + size) * (REACH + size)
            })
            .map(|(h, u)| (h, u.owner))
            .collect();
        let gone: Vec<i32> = state
            .shops
            .buyers
            .iter()
            .filter(|&(&(s, _), h)| s == shop && !near.iter().any(|(n, _)| n == h))
            .map(|(&(_, player), _)| player)
            .collect();
        for &player in &gone {
            state.shops.buyers.remove(&(shop, player));
        }
        for (h, player) in near {
            if gone.contains(&player) || state.shops.buyers.contains_key(&(shop, player)) {
                continue;
            }
            state.shops.buyers.insert((shop, player), h);
            if state.shops.shared.insert(shop) {
                state
                    .table
                    .take(state.table.now, "shop sharing: shared vision");
            }
            if computer(state, player) && state.shops.buy_items.contains(&player) {
                buys(state, shop, h, player, at);
            }
        }
        state.shops.looks.push((add(at, EVERY.to_bits()), shop));
    }
}

/// Hero `h`, hidden by its Mirror Image, is no buyer any more (c-SEA-4: 43647, away at
/// 304.774806, is a new one at 306.431488).
/// PROVISIONAL: concluded from that case.
pub(super) fn buyer_hidden(state: &mut State, h: u32) {
    state.shops.buyers.retain(|_, b| *b != h);
}

/// The item of `h` that passes `test`.
fn carried(state: &State, h: u32, test: impl Fn(&super::Item) -> bool) -> Option<u32> {
    state.items.iter().copied().find(|i| {
        matches!(state.objects.get(i), Some(Object::Item(i))
            if i.carried_by == Some(h) && test(i))
    })
}

/// Whether unit `h` misses at least `least` life, or at least 50 with 200 left at most.
fn in_need(state: &State, h: u32, least: f32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        let life = real(u.life.value());
        let missing = real(u.life.max) - life;
        missing >= least || missing >= 50.0 && life <= 200.0
    })
}

/// The units in need within 600 of hero `h`, itself too: no image and without a target.
/// PROVISIONAL: friends are the units of its player and its allies.
fn needy(state: &State, h: u32, least: f32) -> usize {
    let Some(hero) = state.unit(Some(h)) else {
        return 0;
    };
    let (x, y, owner) = (real(hero.x), real(hero.y), hero.owner);
    state
        .units
        .iter()
        .filter(|&&o| {
            state.unit(Some(o)).is_some_and(|u| {
                let (dx, dy) = (real(u.x) - x, real(u.y) - y);
                u.alive
                    && !u.hidden
                    && u.illusion.is_none()
                    && !movement::enemies(state, owner, u.owner)
                    && !state.data.units.get(&u.type_id).is_none_or(|t| t.building)
                    && dx * dx + dy * dy <= REACH * REACH
            }) && table::attack_target_of(state, o).is_none()
                && in_need(state, o, least)
        })
        .count()
}

/// Whether `player` has what an item asks for: a finished building of that type or one it
/// upgrades to, or a town hall of the tier of `TWN2` and `TWN3`.
/// PROVISIONAL: other codes count as missing.
fn has_required(state: &State, player: i32, code: i32) -> bool {
    let types: Vec<i32> = state
        .units
        .iter()
        .filter_map(|&h| state.unit(Some(h)))
        .filter(|u| u.owner == player && u.alive && u.construction.is_none())
        .map(|u| u.type_id)
        .collect();
    let units = &state.data.units;
    if let [b'T', b'W', b'N', tier] = code.to_be_bytes() {
        let before = |t: i32| {
            units
                .iter()
                .find(|(_, d)| d.upgrade_to.contains(&t))
                .map(|(&b, _)| b)
        };
        return types
            .iter()
            .filter(|t| {
                units
                    .get(t)
                    .is_some_and(|d| d.classes.iter().any(|c| c == "townhall"))
            })
            .any(|&t| {
                let mut tiers = 1;
                let mut at = t;
                while let Some(b) = before(at).filter(|_| tiers < 4) {
                    tiers += 1;
                    at = b;
                }
                tiers >= i32::from(tier) - i32::from(b'0')
            });
    }
    let mut good = vec![code];
    let mut i = 0;
    while let Some(&t) = good.get(i) {
        for &next in units.get(&t).map_or(&[][..], |d| &d.upgrade_to) {
            if !good.contains(&next) {
                good.push(next);
            }
        }
        i += 1;
    }
    types.iter().any(|t| good.contains(t))
}

/// Computer player `player`'s hero `h` becomes the buyer of `shop` at world clock `at` and
/// buys the first item of the list that passes, wherever it stands in the shop's reach
/// (SPEC-0027; c-SEA-4: 43647's salves at 306.431488, 122425 .. 122431, and 312.431488).
/// PROVISIONAL: of the items' own tests only the salve's was seen to pass; that an orb asks
/// for an attack that cannot hit air and the rod for a level below 3 is read only.
fn buys(state: &mut State, shop: u32, h: u32, player: i32, at: u32) {
    let Some((shop_type, hero)) = state
        .unit(Some(shop))
        .map(|s| s.type_id)
        .zip(state.unit(Some(h)))
    else {
        return;
    };
    let (mana, mana_missing) = {
        let mana = real(hero.mana.value());
        (mana, real(hero.mana.max) - mana)
    };
    let (level, place) = (hero.level, [hero.x, hero.y]);
    let hits_air = state
        .data
        .units
        .get(&hero.type_id)
        .and_then(|d| d.weapon.as_ref())
        .is_some_and(|w| w.targets.iter().any(|t| t == "air"));
    let full = state
        .items
        .iter()
        .filter(
            |i| matches!(state.objects.get(i), Some(Object::Item(i)) if i.carried_by == Some(h)),
        )
        .count()
        >= SLOTS;
    if full {
        return;
    }
    // The world clock starts again at 300 s.
    // PROVISIONAL: the stock's start is taken to count from the start of the game.
    let played = state.ticks as f32 * real(crate::timers::TICK);
    let idle = table::attack_target_of(state, h).is_none();
    let orbs = [b"ofir", b"oli2", b"oven", b"ocor"].map(|o| i32::from_be_bytes(*o));
    let orb = carried(state, h, |i| orbs.contains(&i.type_id)).is_some();
    let money = |which| {
        state
            .setup
            .player_states
            .get(&(player, which))
            .copied()
            .unwrap_or(0)
    };
    let item = LIST.into_iter().find(|&code| {
        let item = i32::from_be_bytes(*code);
        let sold_here = state
            .data
            .units
            .get(&shop_type)
            .is_some_and(|d| d.makes_items.contains(&item));
        let Some(offer) = state.data.item_offers.get(&item).filter(|_| sold_here) else {
            return false;
        };
        let gone = state
            .shops
            .sold
            .iter()
            .filter(|&&(until, s, i)| s == shop && i == item && real(until) > real(at))
            .count();
        carried(state, h, |i| i.type_id == item).is_none()
            && offer
                .requires
                .iter()
                .all(|&r| has_required(state, player, r))
            && (gone as i32) < offer.stock
            && played >= real(offer.start)
            && money(GOLD) >= offer.gold
            && money(LUMBER) >= offer.lumber
            && match code {
                b"sreg" => idle && needy(state, h, 150.0) >= 3,
                b"hslv" => idle && needy(state, h, 300.0) >= 1,
                b"ofir" | b"oli2" | b"oven" | b"ocor" => !orb && !hits_air,
                b"rnec" => level < 3,
                b"pman" => mana_missing >= 100.0,
                b"plcl" => idle && mana <= 100.0 && mana_missing >= 100.0,
                _ => true,
            }
    });
    let Some(item) = item.map(|code| i32::from_be_bytes(*code)) else {
        return;
    };
    let Some(offer) = state.data.item_offers.get(&item).cloned() else {
        return;
    };
    let order = state.table.take(state.table.now, "shop: order");
    state.table.defer(order, "shop: order");
    for (which, cost) in [(GOLD, offer.gold), (LUMBER, offer.lumber)] {
        *state
            .setup
            .player_states
            .entry((player, which))
            .or_default() -= cost;
    }
    // One new item at a time.
    let last = state
        .shops
        .sold
        .iter()
        .filter(|&&(until, s, i)| s == shop && i == item && real(until) > real(at))
        .map(|&(until, _, _)| until)
        .max_by(|a, b| real(*a).total_cmp(&real(*b)))
        .unwrap_or(at);
    state.shops.sold.push((add(last, offer.regen), shop, item));
    super::widgets::item_given(state, h, item, place);
}

/// The group order of a captain has gone to its `members`, now on 851983 or 851988: the salve of a hero among them
/// asks for a use on a member in need (SPEC-0027; c-SEA-4: 43647 on itself at 307.739591).
/// PROVISIONAL: only the hero itself is looked at, the one case seen; the tests at hits, at
/// calls for help and every 2.0 s are not built, none led to a use.
pub(super) fn group_ordered(state: &mut State, members: &[u32]) {
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    for &h in members {
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        let player = u.owner;
        let healed = u
            .entries
            .item_effect
            .is_some_and(|(_, end)| real(end) > real(now));
        if !u.alive
            || u.hidden
            || u.casting.is_some()
            || u.illusion.is_some()
            || healed
            || !crate::data::is_hero(u.type_id)
            || !computer(state, player)
        {
            continue;
        }
        let Some(item) = salve_of(state, h) else {
            continue;
        };
        if table::attack_target_of(state, h).is_some() || !in_need(state, h, 400.0) {
            continue;
        }
        let early = state
            .shops
            .requested
            .get(&player)
            .is_some_and(|&last| real(now) - real(last) < REQUESTS_APART);
        if early {
            continue;
        }
        state.shops.requested.insert(player, now);
        state
            .shops
            .uses
            .push((add(now, REQUEST.to_bits()), h, item));
    }
}

/// The healing salve hero `h` carries.
fn salve_of(state: &State, h: u32) -> Option<u32> {
    carried(state, h, |i| {
        i.charges > 0
            && state
                .data
                .item_abilities
                .get(&i.type_id)
                .into_iter()
                .flatten()
                .any(|a| state.data.abilities.get(a).is_some_and(|d| d.code == SALVE))
    })
}

/// The uses asked for, up to the end of this tick: the salve on its hero, complete at
/// once, a stop behind it, and the captain's attack again (SPEC-0027; c-SEA-4: 43647 at
/// 307.744591, and in the event of the request at 308.984407).
pub(super) fn uses_due(state: &mut State) {
    // Behind the tick's step its queue runs on to the next tick's clock.
    let end = if state.stepped == state.ticks {
        real(add(state.move_clock, crate::timers::TICK))
    } else {
        real(movement::order_tick_end(state))
    };
    if state.shops.uses.is_empty() {
        return;
    }
    let (due, later): (Vec<_>, Vec<_>) = state
        .shops
        .uses
        .iter()
        .partition(|&&(q, _, _)| real(q) <= end);
    state.shops.uses = later;
    for (q, h, item) in due {
        let ready = state
            .unit(Some(h))
            .is_some_and(|u| u.alive && !u.hidden && u.casting.is_none());
        let duration = match state.objects.get(&item) {
            Some(Object::Item(i)) if i.carried_by == Some(h) && i.charges > 0 => state
                .data
                .item_abilities
                .get(&i.type_id)
                .into_iter()
                .flatten()
                .filter_map(|a| state.data.abilities.get(a))
                .find(|d| d.code == SALVE)
                .map(|d| d.per_level.first().map_or(0, |l| l.duration)),
            _ => None,
        };
        let Some(duration) = duration.filter(|_| ready) else {
            continue;
        };
        let before = state.event_time.replace(q);
        movement::freeze_now(state, h);
        movement::attack_given_up(state, h);
        let rest = table::ai_item_used(state, h);
        table::item_effect(state, h, item, duration);
        let gone = super::widgets::charge_used(state, item);
        table::item_used_end(state, rest, gone);
        table::captain_attack_after_item(state, h, q);
        state.event_time = before;
    }
}
