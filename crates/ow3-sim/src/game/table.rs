//! The engine's table of internal objects (SPEC-0024, "Object table"): the
//! entries objects hold, the free list (the last freed entry is taken
//! first) and the creation numbers. The turn checksums read the next
//! entry (`C`) and the next creation number (`D`) of this table.

/// One taking or freeing of an entry, for the comparison with the game's
/// lists (`<replay>.objects.tsv`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableEvent {
    pub tick: u64,
    /// True for a taking, false for a freeing.
    pub new: bool,
    pub entry: u32,
    /// The creation number of the object taking or leaving the entry.
    pub creation: u32,
    /// The mechanic, as the analyst's lists label it.
    pub tag: &'static str,
    /// The number of the script's native calls made before it.
    pub call: u32,
    /// The name of that native.
    pub call_name: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct ObjectTable {
    /// The number of entries the table has.
    size: u32,
    /// Free entries; the last one is taken next.
    free: Vec<u32>,
    /// The next creation number.
    next: u32,
    /// The next entry and creation number before the first object counted
    /// in the next tick (`Game::table_next`).
    pub boundary: Option<(u32, u32)>,
    /// Attack orders of units let go from a pause, carried out at that tick
    /// (`unpause_starts`).
    pub unpause_starts: Vec<(u64, u32)>,
    /// Objects made by a queue timer (`take_at_q`) and freed later, by key.
    made: std::collections::BTreeMap<u32, u32>,
    /// The next key of such an object.
    made_next: u32,
    /// The objects holding entries: entry -> creation number (`u32::MAX`
    /// in the log for an object made before the table was set).
    live: std::collections::BTreeMap<u32, u32>,
    /// Entries freed by a 0.0001 s timer of the world clock, in the order
    /// they were given up.
    deferred: Vec<(u64, u32, &'static str)>,
    /// The tick the game counts what happens now in: the tick, or the
    /// next one after the tick's queue time reached its end (SPEC-0018:
    /// the game's tick of a queue time is that of the world clock).
    pub now: u64,
    /// The parts of the time of day (its rate and the watches of the hours
    /// where something happens), replaced when the time is set.
    pub day: Vec<u32>,
    /// Each unit's watches of the last change of the hour (in `day` too),
    /// freed in its removal's group A before its R (c-SCC-1: the nrvi's
    /// 10571, hub #15).
    pub day_of: std::collections::BTreeMap<u32, (Vec<u32>, Vec<u32>)>,
    /// Each unit's first part of the last change of the hour, freed 3.0 s on
    /// if the unit still has it (`day_rates_due`): its queue time, unit and
    /// entry.
    pub day_rates: Vec<(u32, u32, u32)>,
    /// The other parts of the hour of units removed, freed 0.0001 s after
    /// the removals' tails (c-SCC-1: 10573 .. at 0.0002, hub #15).
    pub removal_late: Vec<u32>,
    /// The walks freed after the updates of this tick (`walks_freed`).
    pub walks_due: Vec<Vec<u32>>,
    /// The key of the movement each walk object belongs to: the walk is
    /// freed at that movement's visit in the update batch (SPEC-0018,
    /// "Order within the batch").
    pub walk_key: std::collections::BTreeMap<u32, u64>,
    /// Walks made before their unit's movement was stored, by unit.
    /// The key the unit's movement had then: the walk takes the first
    /// newer one.
    pub walk_pending: std::collections::BTreeMap<u32, (Vec<u32>, Option<u64>)>,
    /// The pathing parts of each destructable, freed when it dies.
    pub destructable_paths: std::collections::BTreeMap<u32, Vec<u32>>,
    /// The map file's destructables have taken their objects.
    pub map_destructables_done: bool,
    /// Units moved off a building's site whose records the build order takes
    /// (`movement::clear_site`), and those records once taken.
    pub site_moves: Vec<u32>,
    pub site_moved: Vec<(u32, Vec<u32>)>,
    pub site_move_cleanup: Vec<u32>,
    /// The four records of each wisp in a tree (`wisp_sat`).
    pub wisp_tree_records: std::collections::BTreeMap<u32, Vec<u32>>,
    /// Start wisps whose AI wood order made their walk (`ai_wisp_wood_tail`).
    pub wood_walk_ready: std::collections::BTreeMap<u32, (Vec<u32>, Vec<(u64, u32)>, Vec<u32>)>,
    /// A gold mine had a worker inside (its object taken).
    pub mine_used: std::collections::BTreeSet<u32>,
    /// The idle workers of the computer whose new worker's harvest order is
    /// being given (`computer_harvest_ordered`), or none.
    pub computer_harvest: Option<usize>,
    /// Extra order-state entries made by `HarvestGold` or `HarvestWood`
    /// before the walk of each worker (c-SEA-1, hub #15).
    pub ai_harvest_extra: usize,
    /// One fewer order-start entry for an acolyte assigned to a Haunted
    /// Gold Mine by the melee AI (c-SEA-1, hub #15).
    pub ai_harvest_fewer: usize,
    /// The next harvest order comes from the melee AI and releases the old
    /// order's arrival parts before the rest of that order.
    pub ai_harvest_reassigning: bool,
    /// The harvest order of an AI builder released by its finished
    /// building (`construction_finished`).
    pub ai_builder_released: bool,
    /// A wisp an AI building finished with a tree for it, to get its wood
    /// order once out (`game::finish_construction`).
    pub wisp_wood: Option<u32>,
    /// The next AI harvest order is a new wood worker's that found no place
    /// for it: one more record, 852660, after the first part
    /// (`harvest_ordered`).
    pub ai_harvest_no_place: bool,
    /// The first worker assigned after `ClearHarvestAI` has its temporary
    /// order state cleaned between the two cleanup groups of the accepted
    /// building plan (c-SEA-1, hub #15).
    pub ai_harvest_cleanup_armed: bool,
    pub ai_harvest_cleanup: Vec<u32>,
    /// The worker whose order left those records.
    pub ai_harvest_cleanup_worker: Option<u32>,
    /// The next `ai_produce` transition is the Undead build order of a
    /// builder other than that worker, and keeps them (c-SEA-2: acolyte
    /// 11648 at 3.43, building the Crypt, with a Human peasant's records).
    pub ai_produce_keeps_cleanup: bool,
    /// The builder's old records go before those of the units moved off
    /// the site (`ai_produce`; c-SEA-4: the Orc barracks of 81.263550).
    pub ai_produce_builder_first: bool,
    /// The next harvest order is a worker's going back to its gathering
    /// after a move off a building's site (`harvest_ordered`).
    pub site_resuming: bool,
    /// The worker whose repeated assignment left those records.
    pub ai_harvest_cleanup_owner: Option<u32>,
    /// Non-transient completion records of AI-produced workers, by player,
    /// retained until that worker accepts its building plan.
    pub ai_worker_completion_retained: std::collections::BTreeMap<i32, Vec<u32>>,
    /// Two retained records created by an initial paid-worker assignment and
    /// released in the mixed cleanup following a terminal-wait arrival. The
    /// worker identifies where the records remain retained; it does not imply
    /// ownership of the later cleanup batch (c-SEA-1, turns 11-13, hub #15).
    pub retained_harvest_cleanup: Option<(u32, Vec<u32>)>,
    /// Records retained by the recycled-guard transition and released in
    /// the later mixed post-AI cleanup batch. Their origin is known; this
    /// storage does not assign ownership of that batch (c-SEA-1, turn 13).
    pub recycled_guard_cleanup: Vec<u32>,
    pub recycled_guard_late: Option<u32>,
    pub recycled_guard_unit: Option<u32>,
    pub recycled_guard_walk: Vec<u32>,
    /// Units ordered to their AI's captain: the queue time of their next
    /// order there (`ai_captain_reorders`).
    pub ai_captain_moves: Vec<(u32, u32)>,
    /// The clock of the last captains' check, and their units found in range
    /// and counted (`ai_captain_checks`).
    pub captain_clock: u32,
    pub captain_in_range: std::collections::BTreeSet<u32>,
    /// The captains some member of which came into the inner range at this whole second.
    pub captains_entered: std::collections::BTreeSet<i32>,
    /// The members found by the inner (false) and the outer check of each captain, in
    /// the order of its reports (`captain_listed`).
    pub captain_lists: std::collections::BTreeMap<(i32, bool), Vec<u32>>,
    /// The squares of 256 each unit touches, with the count at which it came to each
    /// (`squares_kept`), and that count.
    pub unit_squares: std::collections::BTreeMap<u32, UnitSquares>,
    pub square_entries: u64,
    pub captain_counted: std::collections::BTreeSet<u32>,
    /// The search record a worker pushed off its mine holds to its wait
    /// there (`harvest::pushed_off_walks`).
    pub pushed_held: std::collections::BTreeMap<u32, u32>,
    /// The first member and the kept object of a captain's group order to
    /// more members, by player (`ai_captain_arrived`).
    pub captain_group_late: std::collections::BTreeMap<i32, (u32, u32)>,
    /// The tick that order was given at and the creation number its walks end before.
    pub captain_group_at: std::collections::BTreeMap<i32, (u64, u32)>,
    /// The members of that order's ready request: its group is theirs.
    pub captain_group_ready: std::collections::BTreeMap<i32, Vec<u32>>,
    /// The movement groups of the captains' steps still to go, the newest last.
    pub step_groups: Vec<u32>,
    /// Old group records of captains' group orders whose walks all went,
    /// freed at the update sweep after the given number of updates.
    pub group_sweeps: Vec<(u32, u32)>,
    /// Whether a member of that group has arrived (`ai_captain_arrived`).
    pub captain_group_arrived: std::collections::BTreeMap<i32, bool>,
    /// The members of that group yet to arrive, and the walks of those that
    /// have (`captain_walks_freed`).
    pub captain_group_left: std::collections::BTreeMap<i32, usize>,
    pub captain_group_walks: std::collections::BTreeMap<i32, Vec<u32>>,
    /// The unit each of those walks belongs to.
    pub captain_group_walkers: std::collections::BTreeMap<u32, u32>,
    pub captain_members: std::collections::BTreeMap<i32, Vec<u32>>,
    pub captain_range: std::collections::BTreeMap<i32, u32>,
    /// The two records made after the second initial wisp enters an
    /// entangled mine, replaced at each payment of that mine (SPEC-0029,
    /// items 8 and 9).
    pub late_entangled_records: Vec<u32>,
    pub late_entangled_mine: Option<u32>,
    /// Arrival-order cleanup of a common starting-worker group. Unit updates
    /// may visit that group in the reverse order of their startup placement.
    pub starting_harvest_left: usize,
    pub starting_harvest_cleanup: Vec<(usize, Vec<u32>)>,
    /// The rooting computer town hall's production-plan object, by hall.
    pub ai_production: std::collections::BTreeMap<u32, u32>,
    /// The two records of the haunted mine, replaced at each of its
    /// payments (`mine_paid`), and that mine.
    pub ai_paid_records: Vec<u32>,
    pub ai_paid_records_mine: Option<u32>,
    /// Starting ghouls whose guard positions were recycled: the tick of
    /// the delayed return, the unit, the old order objects and its walk.
    pub recycled_guards: Vec<(u64, u32, Vec<u32>, Vec<u32>)>,
    /// The 0.0001 s frees given up by the tick's held impacts and hits
    /// ahead of its cooldowns, freed ahead of a later timer of the tick
    /// (`flush_early`).
    early: Vec<u32>,
    /// The spell order being taken starts its cast at once.
    pub cast_at_once: bool,
    /// An acquisition answering a call or a hit is being made (`acquired`).
    pub answering: bool,
    /// A Wind Walk's fade is being handled (`walk_dropped`).
    pub at_fade: bool,
    /// The unit whose death is being handled, and the objects of its
    /// attackers going on with their attack-moves (`attack_move_resumed`).
    pub dying: Option<u32>,
    /// The summon dying as its time ran out (`unit_died`).
    pub expiring: Option<u32>,
    /// The two records of its AI the summon just made took (`computer_tail`).
    pub summon_tail: Vec<u32>,
    /// The unit being made is a building whose construction starts
    /// (`unit_made`, `construction_started`).
    pub constructing: bool,
    /// That construction start is an accepted melee-AI Undead plan, whose
    /// self-building work layout is shorter than an attended build.
    pub ai_constructing: bool,
    /// The accepted Undead plan is a retained supply plan whose cleanup is
    /// split between its construction start and the next movement update.
    pub ai_supply_constructing: bool,
    /// An accepted Orc or Night Elf melee-AI building plan is starting.
    /// Unlike the Undead plan it keeps the construction event and its
    /// compact progress state, without making a worker work order.
    pub ai_other_constructing: bool,
    /// The Human builder of the building being started was moved off its
    /// ground (`movement::start_construction`).
    pub human_moved_off: bool,
    /// Its turn to the building, in ticks (`movement::moved_delay`).
    pub human_work_delay: u64,
    /// The Human buildings whose builders walked off: the tick of the work
    /// step, the building, the record freed with it and the builder.
    pub human_work_steps: Vec<(u64, u32, u32, u32)>,
    /// An accepted plan whose wisp is consumed by the construction is
    /// starting. Its construction layout includes a retained work order in
    /// addition to the compact layouts of the earlier AI building plans.
    pub ai_wisp_constructing: bool,
    /// A wisp starts a Hunter's Hall (`construction_rest`).
    pub ai_hall_constructing: bool,
    /// A computer unit's kept tail, until `unit_made` stores it.
    computer_kept: Vec<u32>,
    /// A computer's wisp starts an Ancient (`construction_rest`).
    pub ai_ancient_constructing: bool,
    ai_ancient_tail: Vec<u32>,
    /// A unit is being made by the end of its training (`unit_made`).
    pub training_made: bool,
    /// A unit is being summoned for a computer player: its unit AI keeps
    /// its two, the rest come with its captain (`summon_taken_up`).
    pub summon_made: bool,
    /// Summoned units joining their captain's attack at the next whole
    /// second (`captain_member_joins`).
    pub summon_joins: Vec<(i32, u32)>,
    /// Parts retained between that building's unit layout and construction
    /// layout: a computer-tail part, then the start and event objects.
    ai_construction_tail: Option<u32>,
    /// Two records of an Undead item shop let go last at its construction's start.
    ai_shop_parts: Vec<u32>,
    ai_construction_start: Option<[u32; 2]>,
    ai_wisp_construction_tail: Vec<u32>,
    ai_supply_construction_tail: Vec<u32>,
    pub(super) ai_supply_records: Vec<u32>,
    /// Work on finished buildings that ends at a tick: the building and
    /// its workers (`work_ended`).
    pub work_ends: Vec<(u64, u32, Vec<u32>)>,
    pub resumed: Vec<u32>,
    /// The walks of group orders (`group_move_ordered`) and the members
    /// still on them.
    pub group_walks: Vec<(Vec<u32>, Vec<u32>)>,
    /// Each gold mine's rate part while its timer runs (`mine_queue_timer`).
    pub mine_queues: std::collections::BTreeMap<u32, u32>,
    /// The last frees of a death, after the experience it gives
    /// (`death_rest`): deferred ones and those at a queue time.
    rest: Vec<(u32, &'static str)>,
    /// The death queue object that goes after the death's events
    /// (`death_after`).
    rest_after: Vec<u32>,
    /// Units whose order of the game ended at its point in the updates
    /// (`game_order_arrived`).
    pub homes: Vec<u32>,
    /// Mirror Image (`mirror_copy`, `mirror_missile`): the objects kept by
    /// each copy of the hero, in the order they go, and those of the
    /// missile to each copy's place.
    copies: std::collections::BTreeMap<u32, Vec<u32>>,
    /// The missile objects of units killed by the hit that stunned them.
    dead_missiles: std::collections::BTreeMap<u32, Vec<u32>>,
    /// The parts of the copies' states freed after their enter events
    /// (`copies_freed`).
    copy_parts: Vec<u32>,
    missiles: std::collections::BTreeMap<u32, Vec<u32>>,
    rest_q: Vec<(u32, u32)>,
    rest_w: Vec<(u32, u32)>,
    /// Objects freed in a later tick's batch (`free_at`).
    timed: Vec<(u64, u32, &'static str)>,
    timed_q: Vec<(u32, u32, &'static str)>,
    /// Human AI buildings' dispel records, freed in the 0.0001 s run of the
    /// first tick whose world time reaches the mark.
    pub dispel_marks: Vec<(u32, Vec<u32>)>,
    /// Objects freed at the start of a tick (`ai_captain_arrived`).
    pub late_frees: Vec<(u64, u32)>,
    /// The kept parts of the re-orders at a target's death
    /// (`captain_target_died`), freed from the last at the next one.
    pub reorder_parts: std::collections::BTreeSet<u32>,
    /// The 0.0001 s frees of this tick come after the events of the next one's whole
    /// second (`Game::tick`): `flush` puts them into `held`.
    pub hold: bool,
    pub held: Vec<(u32, &'static str)>,
    /// Those of `late_frees` freed 0.0001 s after the update of their tick.
    pub late_batched: Vec<u32>,
    /// Those of `late_frees` freed at their clusters' updates in the pathing
    /// pass: after the newer walks visited there (`cluster_walks_flushed`).
    pub cluster_walks: Vec<u32>,
    /// Those of `cluster_walks` due in a tick with no walk freed at the visits,
    /// freed after them (`game::late_records_freed`).
    pub late_held: Vec<u32>,
    /// Those of `cluster_walks` due in this tick and waiting for that place.
    pub cluster_due: Vec<u32>,
    /// The walk pair of an attack captain's agent on its way to its target,
    /// by captain (`ai_captain_reorders`, `game::ai_attack_move_kill`).
    pub attack_pairs: std::collections::BTreeMap<i32, Vec<u32>>,
    /// The 0.0001 s frees of the tick's held impacts (`attack::held_impacts`).
    pub impact_frees: Vec<u32>,
    /// The points of the attack captains' last group orders in formation.
    pub captain_formations: std::collections::BTreeMap<i32, [u32; 2]>,
    /// The members of an attack captain's last small range re-order, in
    /// group order.
    pub attack_members: std::collections::BTreeMap<i32, Vec<u32>>,
    /// The enemy of an attack captain's last small range re-order.
    pub attack_targets: std::collections::BTreeMap<i32, u32>,
    /// The second enemy a small range check of an attack captain handed it,
    /// kept as its next target (SPEC-0027, "The next target").
    pub attack_next: std::collections::BTreeMap<i32, u32>,
    /// The enemies each attack captain has come to step 5 with: offered once
    /// (SPEC-0027, "What the captain does with each enemy a check hands it").
    pub attack_offered: std::collections::BTreeSet<(i32, u32)>,
    /// A point spell ordered by a computer player's hero AI (`spell_point_ordered`).
    pub ai_spell_order: bool,
    /// A weapon hit is answered: its captain's step waits for the damage.
    pub call_step_waits: bool,
    /// That step: the captain's key, the attacker and the time.
    pub call_step: Option<(i32, u32, u32)>,
    /// The answers to a weapon hit's call left for after it, before that step.
    pub call_left: Option<super::movement::CallLeft>,
    /// The victim of a hit takes its attacker ahead of its call.
    pub victim_first: bool,
    /// A move away being ordered: unit, order target, order, kept and
    /// transient records (`flee_ordered`).
    pub flee_pending: Option<(u32, u32, u32, Vec<u32>, Vec<u32>)>,
    /// The unit last ordered to move away from its attacker, with the tick.
    fled_at: Option<(u32, u64)>,
    /// The hit buffs of Shockwaves: caster, unit, object.
    pub shock_buffs: Vec<(u32, u32, u32)>,
    /// Objects freed by a timer of the world clock (`free_at_clock`).
    timed_w: Vec<(u32, u32, &'static str)>,
    /// Units whose order ends at the end of the tick.
    pub ends_late: Vec<u32>,
    /// The tails of the units removed in this tick (`unit_removed`), freed
    /// after the tick's other 0.0001 s frees.
    removal_tails: Vec<(u64, Vec<u32>)>,
    /// The takings and freeings, when kept.
    pub log: Option<Vec<TableEvent>>,
    /// How far the clocks have moved back since the start of the game (`wrap`).
    pub clock_moved: u32,
    /// The world clock at the start of each tick, kept with the log.
    pub clocks: Option<Vec<(u64, u32)>>,
    /// The number of the script's native calls made so far.
    pub call: u32,
    /// The name of the last one.
    pub call_name: &'static str,
    /// The natives whose first call made its one-time objects (`first_call`).
    pub first_calls: std::collections::BTreeSet<&'static str>,
    /// The second object of each game-state event registration of the
    /// loading, by registration, and one of the first timer's, freed 0.0001 s
    /// after the first such event fires (`players::game_state_events`).
    pub play_frees: (Vec<u32>, Vec<u32>),
    /// The object of the group or location being made, and each one's by its
    /// handle
    /// (freed 0.0001 s after `DestroyGroup` or `RemoveLocation`; c-SCC-1:
    /// 10710, 10830, hub #15).
    pub group_made: Option<u32>,
    pub group_objects: std::collections::BTreeMap<u32, u32>,
    /// The objects of a trigger and of its unit event registrations, freed
    /// when it is destroyed (`DestroyTrigger`).
    pub trigger_objects: std::collections::BTreeMap<u32, Vec<u32>>,
    /// The walk of each captain's agent (cluster, path), and those given up,
    /// freed at the agent's next update.
    pub agent_walks: std::collections::BTreeMap<i32, Vec<u32>>,
    pub agent_walks_gone: Vec<(i32, Vec<u32>)>,
    /// The walks given up at a captain's target's death in this tick, with the
    /// tick (`captain_target_died`).
    pub death_walks: (u64, Vec<u32>),
    /// The attack captains whose target or next target is gone: their next small
    /// check hands everything (`captain_small_checks`).
    pub captain_hands_all: std::collections::BTreeSet<i32>,
    /// The runs of the attack captains' own timers on their targets
    /// (`captain_targets_timed`).
    pub captain_runs: std::collections::BTreeMap<i32, i32>,
    /// The captains and the units they hold as target or next target, each with
    /// the count of orders before it took it, and that count at the last tick
    /// (`captain_watches_noted`).
    pub captain_watches: std::collections::BTreeMap<(i32, u32), u64>,
    /// The captains' home orders under way, and the members on one of a defense
    /// captain, with their captain (`defense_home_moves`).
    pub home_orders: Vec<HomeOrder>,
    /// The walks of a captain's full orders to a formation, by creation number.
    pub formed_walks: std::collections::BTreeSet<u32>,
    pub defense_moves: std::collections::BTreeMap<u32, i32>,
    pub orders_noted: u64,
    pub trigger_regs: std::collections::BTreeMap<u32, Vec<u32>>,
    /// The objects of `TriggerExecute` in the loading, freed after the
    /// loading's 0.0001 s frees, ahead of the removals' tails (c-SCC-1: 10045,
    /// hub #15).
    pub executed: Vec<u32>,
    /// Each started timer's object of its first start, by its handle.
    pub timer_starts: std::collections::BTreeMap<u32, u32>,
    /// Every native call by name, while the log is kept.
    pub call_log: Vec<&'static str>,
}

impl ObjectTable {
    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        use super::wrap::back;
        self.clock_moved = ow3_math::add(self.clock_moved, by);
        back(&mut self.captain_clock, by);
        self.day_rates.iter_mut().for_each(|e| back(&mut e.0, by));
        self.ai_captain_moves
            .iter_mut()
            .for_each(|e| back(&mut e.0, by));
        self.rest_q.iter_mut().for_each(|e| back(&mut e.0, by));
        self.rest_w.iter_mut().for_each(|e| back(&mut e.0, by));
        self.timed_q.iter_mut().for_each(|e| back(&mut e.0, by));
        self.timed_w.iter_mut().for_each(|e| back(&mut e.0, by));
        self.dispel_marks
            .iter_mut()
            .for_each(|e| back(&mut e.0, by));
    }
}

impl ObjectTable {
    /// A table of `size` entries whose free list is `free` (taken from the
    /// end) and whose next creation number is `next`.
    pub fn new(size: u32, free: Vec<u32>, next: u32) -> ObjectTable {
        ObjectTable {
            size,
            free,
            next,
            boundary: None,
            unpause_starts: Vec::new(),
            made: Default::default(),
            made_next: 0,
            live: Default::default(),
            deferred: Vec::new(),
            now: 0,
            day: Vec::new(),
            day_of: std::collections::BTreeMap::new(),
            day_rates: Vec::new(),
            removal_late: Vec::new(),
            walks_due: Vec::new(),
            walk_key: std::collections::BTreeMap::new(),
            walk_pending: std::collections::BTreeMap::new(),
            mine_used: std::collections::BTreeSet::new(),
            computer_harvest: None,
            ai_harvest_extra: 0,
            ai_harvest_fewer: 0,
            ai_harvest_reassigning: false,
            ai_builder_released: false,
            wisp_wood: None,
            ai_harvest_no_place: false,
            ai_harvest_cleanup_armed: false,
            ai_harvest_cleanup: Vec::new(),
            ai_harvest_cleanup_worker: None,
            ai_produce_keeps_cleanup: false,
            ai_produce_builder_first: false,
            site_resuming: false,
            ai_harvest_cleanup_owner: None,
            ai_worker_completion_retained: std::collections::BTreeMap::new(),
            retained_harvest_cleanup: None,
            recycled_guard_cleanup: Vec::new(),
            recycled_guard_late: None,
            recycled_guard_unit: None,
            recycled_guard_walk: Vec::new(),
            ai_captain_moves: Vec::new(),
            captain_clock: 0,
            captain_in_range: Default::default(),
            captains_entered: Default::default(),
            captain_lists: Default::default(),
            unit_squares: Default::default(),
            square_entries: 0,
            captain_counted: Default::default(),
            captain_members: Default::default(),
            captain_group_late: Default::default(),
            captain_group_at: Default::default(),
            captain_group_ready: Default::default(),
            step_groups: Vec::new(),
            captain_group_arrived: Default::default(),
            captain_group_left: Default::default(),
            captain_group_walks: Default::default(),
            captain_group_walkers: Default::default(),
            pushed_held: Default::default(),
            captain_range: Default::default(),
            late_entangled_records: Vec::new(),
            late_entangled_mine: None,
            starting_harvest_left: 0,
            starting_harvest_cleanup: Vec::new(),
            ai_production: Default::default(),
            ai_paid_records: Vec::new(),
            ai_paid_records_mine: None,
            recycled_guards: Vec::new(),
            destructable_paths: std::collections::BTreeMap::new(),
            map_destructables_done: false,
            site_moves: Vec::new(),
            site_moved: Vec::new(),
            site_move_cleanup: Vec::new(),
            wisp_tree_records: std::collections::BTreeMap::new(),
            wood_walk_ready: Default::default(),
            early: Vec::new(),
            cast_at_once: false,
            at_fade: false,
            answering: false,
            dying: None,
            expiring: None,
            summon_tail: Vec::new(),
            constructing: false,
            ai_constructing: false,
            ai_supply_constructing: false,
            ai_other_constructing: false,
            human_moved_off: false,
            human_work_delay: 0,
            human_work_steps: Vec::new(),
            ai_wisp_constructing: false,
            ai_hall_constructing: false,
            computer_kept: Vec::new(),
            ai_ancient_constructing: false,
            ai_ancient_tail: Vec::new(),
            training_made: false,
            summon_made: false,
            summon_joins: Vec::new(),
            ai_construction_tail: None,
            ai_shop_parts: Vec::new(),
            ai_construction_start: None,
            ai_wisp_construction_tail: Vec::new(),
            ai_supply_construction_tail: Vec::new(),
            ai_supply_records: Vec::new(),
            work_ends: Vec::new(),
            resumed: Vec::new(),
            group_walks: Vec::new(),
            mine_queues: std::collections::BTreeMap::new(),
            rest: Vec::new(),
            rest_after: Vec::new(),
            rest_q: Vec::new(),
            rest_w: Vec::new(),
            homes: Vec::new(),
            copies: Default::default(),
            dead_missiles: Default::default(),
            copy_parts: Vec::new(),
            missiles: Default::default(),
            timed: Vec::new(),
            timed_q: Vec::new(),
            dispel_marks: Vec::new(),
            late_frees: Vec::new(),
            hold: false,
            held: Vec::new(),
            late_batched: Vec::new(),
            late_held: Vec::new(),
            reorder_parts: std::collections::BTreeSet::new(),
            cluster_walks: Vec::new(),
            cluster_due: Vec::new(),
            group_sweeps: Vec::new(),
            attack_pairs: Default::default(),
            impact_frees: Vec::new(),
            captain_formations: Default::default(),
            attack_members: Default::default(),
            attack_targets: Default::default(),
            attack_next: Default::default(),
            attack_offered: Default::default(),
            ai_spell_order: false,
            call_step_waits: false,
            call_step: None,
            call_left: None,
            victim_first: false,
            flee_pending: None,
            fled_at: None,
            shock_buffs: Vec::new(),
            timed_w: Vec::new(),
            ends_late: Vec::new(),
            removal_tails: Vec::new(),
            log: None,
            clock_moved: 0,
            clocks: None,
            call: 0,
            call_name: "",
            first_calls: std::collections::BTreeSet::new(),
            play_frees: (Vec::new(), Vec::new()),
            group_made: None,
            group_objects: std::collections::BTreeMap::new(),
            trigger_objects: std::collections::BTreeMap::new(),
            agent_walks: std::collections::BTreeMap::new(),
            agent_walks_gone: Vec::new(),
            death_walks: Default::default(),
            captain_hands_all: Default::default(),
            captain_runs: Default::default(),
            captain_watches: Default::default(),
            home_orders: Vec::new(),
            formed_walks: Default::default(),
            defense_moves: Default::default(),
            orders_noted: 0,
            trigger_regs: std::collections::BTreeMap::new(),
            executed: Vec::new(),
            timer_starts: std::collections::BTreeMap::new(),
            call_log: Vec::new(),
        }
    }

    /// The next entry (`C` of SPEC-0024): the head of the free list, or
    /// the size of the table when it is empty.
    pub fn next_entry(&self) -> u32 {
        self.free.last().copied().unwrap_or(self.size)
    }

    /// The creation number of the object holding `entry`.
    pub fn creation_of(&self, entry: u32) -> u32 {
        self.live.get(&entry).copied().unwrap_or(u32::MAX)
    }

    /// The next creation number (`D` of SPEC-0024).
    /// The live entries made with creation numbers in `from .. to`.
    pub fn entries_created(&self, from: u32, to: u32) -> Vec<u32> {
        self.live
            .iter()
            .filter(|&(_, &c)| (from..to).contains(&c))
            .map(|(&e, _)| e)
            .collect()
    }

    pub fn next_creation(&self) -> u32 {
        self.next
    }

    /// The first `n` entries of the free list, the next taken first.
    pub fn free_head(&self, n: usize) -> Vec<u32> {
        self.free.iter().rev().take(n).copied().collect()
    }

    /// A new object takes an entry; gives the entry.
    pub fn take(&mut self, tick: u64, tag: &'static str) -> u32 {
        let entry = self.free.pop().unwrap_or_else(|| {
            self.size += 1;
            self.size - 1
        });
        let creation = self.next;
        self.next += 1;
        self.live.insert(entry, creation);
        if let Some(log) = self.log.as_mut() {
            log.push(TableEvent {
                tick,
                new: true,
                entry,
                creation,
                tag,
                call: self.call,
                call_name: self.call_name,
            });
        }
        entry
    }

    /// The object holding `entry` is freed; the entry goes on the free list.
    pub fn free(&mut self, tick: u64, entry: u32, tag: &'static str) {
        let creation = self.live.remove(&entry).unwrap_or(u32::MAX);
        self.free.push(entry);
        if let Some(log) = self.log.as_mut() {
            log.push(TableEvent {
                tick,
                new: false,
                entry,
                creation,
                tag,
                call: self.call,
                call_name: self.call_name,
            });
        }
    }

    /// `n` new objects take entries, in order; gives the entries.
    pub fn take_n(&mut self, tick: u64, n: usize, tag: &'static str) -> Vec<u32> {
        (0..n).map(|_| self.take(tick, tag)).collect()
    }

    /// The object holding `entry` is freed by a 0.0001 s timer of the
    /// world clock (`flush`).
    /// The creation number of the object holding `entry`.
    pub fn creation(&self, entry: u32) -> Option<u32> {
        self.live.get(&entry).copied()
    }

    pub fn defer(&mut self, entry: u32, tag: &'static str) {
        self.deferred.push((self.now, entry, tag));
    }

    /// Frees an object in a specified tick's 0.0001 s batch.
    pub fn defer_at(&mut self, tick: u64, entry: u32, tag: &'static str) {
        self.deferred.push((tick, entry, tag));
    }

    /// The object holding `entry` is freed by a timer of the queue expiring
    /// at `q` (`flush_q`).
    pub fn free_at_q(&mut self, q: u32, entry: u32, tag: &'static str) {
        self.timed_q.push((q, entry, tag));
    }

    /// An object made by a queue timer at `q`, kept: its key, which
    /// `free_at_q` takes as its entry for its free.
    pub fn take_at_q(&mut self, q: u32, tag: &'static str) -> u32 {
        let key = MADE_KEY | self.made_next;
        self.made_next += 1;
        self.timed_q.push((q, key | MADE_NOW, tag));
        key
    }

    /// An object made by a world-clock timer at `clock`, retained under a
    /// key for a later timer.
    pub fn take_at_clock(&mut self, clock: u32, tag: &'static str) -> u32 {
        let key = MADE_KEY | self.made_next;
        self.made_next += 1;
        self.timed_w.push((clock, key | MADE_NOW, tag));
        key
    }

    /// Schedules the table transition of a repeated single-worker AI
    /// production plan at its observed engine-update boundary.
    pub fn ai_produce_at_clock(&mut self, clock: u32) {
        self.timed_w.push((clock, AI_PRODUCE_AT, "SetProduce"));
    }

    /// The table transition of an AI build plan with units moved off its
    /// site, now (`movement::ai_build_order`).
    pub(super) fn ai_produce_now(&mut self, tick: u64) {
        self.ai_produce(tick);
    }

    /// The records of the units moved off a site (`movement::clear_site_of`):
    /// for each one kept and 16, the 14th freed at once.
    fn site_moves_made(&mut self, tick: u64) -> Vec<(u32, Vec<u32>)> {
        let mut moved = Vec::new();
        for h in std::mem::take(&mut self.site_moves) {
            let mut records = vec![self.take(tick, "site move")];
            records.extend(self.take_n(tick, 16, "site move"));
            self.free(tick, records[14], "site move");
            moved.push((h, records));
        }
        moved
    }

    /// A start check of an AI's building that found units on its site: the
    /// moved units' records, then the check's own, returned; the build order's
    /// record goes first at the end of the tick (c-SEA-4: 93636 .. 93653 at
    /// 221.927536, 91686 first at 221.927628).
    pub(super) fn site_check_failed(&mut self, tick: u64, build_order: Option<u32>) -> u32 {
        let moved = self.site_moves_made(tick);
        let record = self.take(tick, "AI build: start check");
        if let Some(order) = build_order {
            self.defer(order, "build order");
        }
        for (_, records) in &moved {
            self.defer(records[1], "site move");
        }
        for entry in std::mem::take(&mut self.site_move_cleanup) {
            self.defer(entry, "site move: old order");
        }
        for (_, records) in &moved {
            for &entry in records[8..14].iter().rev() {
                self.defer(entry, "site move");
            }
        }
        self.site_moved.extend(moved);
        record
    }

    fn ai_produce(&mut self, tick: u64) {
        // The builder's first two, then for each unit moved off the site
        // one kept and 16 (the 14th freed at once), then the rest (SPEC-0026,
        // "Units on the site are moved away"; c-SEA-4: ghoul 42830's 45013 ..
        // 45029 between the acolyte's 45012 and 45030).
        let mut made = self.take_n(tick, 2, "SetProduce");
        let moved = self.site_moves_made(tick);
        made.extend(self.take_n(tick, 15, "SetProduce"));
        self.free(tick, made[14], "SetProduce");
        let final_record = self.take(tick, "SetProduce");
        self.defer(made[1], "SetProduce");
        let builder_first = std::mem::take(&mut self.ai_produce_builder_first);
        if builder_first {
            for entry in std::mem::take(&mut self.ai_harvest_cleanup) {
                self.defer(entry, "AI build: old worker order");
            }
        }
        for (_, records) in &moved {
            self.defer(records[1], "site move");
        }
        // The order frees its builder's previous order records only.
        if !std::mem::take(&mut self.ai_produce_keeps_cleanup) {
            for entry in std::mem::take(&mut self.ai_harvest_cleanup) {
                self.defer(entry, "AI harvest: plan cleanup");
            }
            self.ai_harvest_cleanup_armed = false;
        }
        for entry in std::mem::take(&mut self.site_move_cleanup) {
            self.defer(entry, "site move: old order");
        }
        for (_, records) in &moved {
            for &entry in records[8..14].iter().rev() {
                self.defer(entry, "site move");
            }
        }
        for &entry in made[8..14].iter().rev() {
            self.defer(entry, "SetProduce");
        }
        self.site_moved.extend(moved);
        self.ai_supply_records = vec![
            made[7],
            made[16],
            made[15],
            made[6],
            made[5],
            made[4],
            made[3],
            made[2],
            made[0],
            final_record,
        ];
    }

    /// The later phase of a repeated single-worker melee-AI production
    /// plan. It replaces the return-order state of that player's worker,
    /// returning the nine parts retained until the worker leaves its mine,
    /// the two its arrival at the mine frees and its walk (path, cluster).
    fn ai_produce_followup(
        &mut self,
        tick: u64,
        cleanup: Vec<u32>,
    ) -> (Vec<u32>, Vec<u32>, Vec<u32>) {
        let made = self.take_n(tick, 19, "AI production: followup");
        self.free(tick, made[16], "AI production: followup");
        for entry in cleanup {
            self.defer(entry, "AI production: old return order");
        }
        for &entry in made[11..16].iter().rev() {
            self.defer(entry, "AI production: followup");
        }
        (
            made[..9].iter().rev().copied().collect(),
            vec![made[10], made[9]],
            vec![made[18], made[17]],
        )
    }

    /// Whether a timer's free of `entry` may join the 0.0001 s frees: not
    /// one making an object, nor the free of one not made yet.
    fn movable(&self, entry: u32) -> bool {
        entry != TAKE_AT
            && entry & MADE_NOW == 0
            && (entry & MADE_KEY == 0 || self.made.contains_key(&entry))
    }

    /// The queue's timers that expire before `limit`, a script timer of
    /// this tick: their frees join the tick's 0.0001 s frees now, ahead of
    /// those the script timer makes (c-RZJ-1: the Shockwave's wave at
    /// 9.499616, before the orders of the script's 9.5).
    /// `queue_before` with the timers at `limit` itself.
    pub fn queue_through(&mut self, limit: u32) {
        let now = self.now;
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timed_q)
            .into_iter()
            .partition(|&(q, e, _)| self.movable(e) && f32::from_bits(q) <= f32::from_bits(limit));
        self.timed_q = later;
        for (_, entry, tag) in due {
            let entry = self.made.remove(&entry).unwrap_or(entry);
            self.deferred.push((now, entry, tag));
        }
    }

    pub fn queue_before(&mut self, limit: u32) {
        let now = self.now;
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timed_q)
            .into_iter()
            .partition(|&(q, e, _)| self.movable(e) && f32::from_bits(q) < f32::from_bits(limit));
        self.timed_q = later;
        for (_, entry, tag) in due {
            let entry = self.made.remove(&entry).unwrap_or(entry);
            self.deferred.push((now, entry, tag));
        }
    }

    /// The missiles' timers that expired before queue time `limit` make
    /// their 0.0001 s frees then: ahead of those given up after it in the
    /// tick (SPEC-0024, "Missiles"; c-SEA-4: 78591 .. 78587 at 179.870087
    /// before peasant 33669's of the update at 179.873215).
    /// So do those of a corpse's death (118789 of ghoul 42894 at 299.293671).
    /// Their count, at the front of the frees.
    pub fn missiles_first(&mut self, limit: u32) -> usize {
        let now = self.now;
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timed_q)
            .into_iter()
            .partition(|&(q, e, tag)| {
                matches!(tag, "missile" | "death order queue")
                    && self.movable(e)
                    && f32::from_bits(q) < f32::from_bits(limit)
            });
        self.timed_q = later;
        let front: Vec<_> = due
            .into_iter()
            .map(|(_, entry, tag)| (now, self.made.remove(&entry).unwrap_or(entry), tag))
            .collect();
        let count = front.len();
        self.deferred.splice(0..0, front);
        count
    }

    /// The first `count` 0.0001 s frees count as early (`flush_early`).
    pub fn mark_early_first(&mut self, count: usize) {
        let first: Vec<u32> = self.deferred.iter().take(count).map(|d| d.1).collect();
        self.early.extend(first);
    }

    /// The queue's timers of this tick, up to `limit`, free their objects.
    pub fn flush_q(&mut self, tick: u64, limit: u32) {
        let (mut due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timed_q)
            .into_iter()
            .partition(|&(q, _, _)| f32::from_bits(q) <= f32::from_bits(limit));
        self.timed_q = later;
        // An object made at the timer, before its frees, freed in its place
        // among them (`TAKE_AT`), or kept (`take_at_q`).
        let mut frees = Vec::new();
        for d in &mut due {
            if d.1 == TAKE_AT {
                d.1 = self.take(tick, d.2);
            } else if d.1 & MADE_NOW != 0 {
                let e = self.take(tick, d.2);
                self.made.insert(d.1 & !MADE_NOW, e);
                continue;
            }
            frees.push(*d);
        }
        for (_, entry, tag) in frees {
            let entry = self.made.remove(&entry).unwrap_or(entry);
            self.free(tick, entry, tag);
        }
    }

    /// The object holding `entry` is freed by a timer of the world clock
    /// expiring at `clock` (`TAKE_AT` for an object made there).
    pub fn free_at_clock(&mut self, clock: u32, entry: u32, tag: &'static str) {
        self.timed_w.push((clock, entry, tag));
    }

    /// The old records of a payment before world clock `limit` go before what is taken
    /// there (c-SEA-4: the haunted mine's 108913, 108914 at 269.601929 before the
    /// entangled mine's payment at 269.603851).
    pub fn payments_first(&mut self, limit: u32) {
        let now = self.now;
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timed_w)
            .into_iter()
            .partition(|&(c, _, tag)| {
                tag == PAYMENT_PAIR && f32::from_bits(c) < f32::from_bits(limit)
            });
        self.timed_w = later;
        for (_, entry, tag) in due {
            self.free(now, entry, tag);
        }
    }

    /// The world clock's timers of the tick, up to `limit`, free their
    /// objects; the objects they make come first.
    pub fn flush_clock(&mut self, tick: u64, limit: u32) {
        let (mut due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timed_w)
            .into_iter()
            .partition(|&(c, _, _)| f32::from_bits(c) <= f32::from_bits(limit));
        self.timed_w = later;
        let mut frees = Vec::new();
        for d in &mut due {
            if d.1 == AI_PRODUCE_AT {
                self.ai_produce(tick);
                continue;
            } else if d.1 == TAKE_AT {
                d.1 = self.take(tick, d.2);
            } else if d.1 & MADE_NOW != 0 {
                let e = self.take(tick, d.2);
                self.made.insert(d.1 & !MADE_NOW, e);
                continue;
            }
            frees.push(*d);
        }
        for (_, entry, tag) in frees {
            let entry = self.made.remove(&entry).unwrap_or(entry);
            self.free(tick, entry, tag);
        }
    }

    /// The object holding `entry` is freed in the 0.0001 s batch of tick
    /// `tick`.
    pub fn free_at(&mut self, tick: u64, entry: u32, tag: &'static str) {
        self.timed.push((tick, entry, tag));
    }

    /// How many 0.0001 s frees are waiting.
    pub fn deferred_count(&self) -> usize {
        self.deferred.len()
    }

    /// The 0.0001 s frees given up since `from` go now: their time comes before
    /// the update of the tick (c-SEA-4: 230.000092 before 230.000748).
    pub fn flush_from(&mut self, tick: u64, from: usize) {
        for (_, entry, tag) in self.deferred.split_off(from) {
            self.free(tick, entry, tag);
        }
    }

    /// The 0.0001 s frees given up since `from` (`deferred_count`), taken out.
    pub fn deferred_since(&mut self, from: usize) -> Vec<(u64, u32, &'static str)> {
        self.deferred.split_off(from.min(self.deferred.len()))
    }

    /// The entries of the 0.0001 s frees given up since `from`.
    pub fn deferred_entries(&self, from: usize) -> Vec<u32> {
        self.deferred.iter().skip(from).map(|d| d.1).collect()
    }

    /// Frees taken out with `deferred_since` wait again.
    pub fn deferred_again(&mut self, frees: Vec<(u64, u32, &'static str)>) {
        self.deferred.extend(frees);
    }

    /// How many frees wait for a queue time.
    pub fn timed_count(&self) -> usize {
        self.timed_q.len()
    }

    /// Frees now the 0.0001 s frees given up since `from` that are due by
    /// tick `tick`, in their order.
    pub fn flush_due_since(&mut self, from: usize, tick: u64) {
        let tail = self.deferred.split_off(from.min(self.deferred.len()));
        for (t, entry, tag) in tail {
            if t <= tick {
                self.free(tick, entry, tag);
            } else {
                self.deferred.push((t, entry, tag));
            }
        }
    }

    /// The 0.0001 s frees given up since `from` go by a queue timer at `q`
    /// instead, after the tick's 0.0001 s frees.
    pub fn defer_to_q(&mut self, from: usize, q: u32) {
        let moved: Vec<_> = self.deferred.drain(from..).collect();
        for (_, entry, tag) in moved {
            self.timed_q.push((q, entry, tag));
        }
    }

    /// The 0.0001 s frees given up since `from` count as early (`flush_early`).
    pub fn mark_early(&mut self, from: usize) {
        let new: Vec<u32> = self.deferred.iter().skip(from).map(|d| d.1).collect();
        self.early.extend(new);
    }

    /// The early 0.0001 s frees of the tick, ahead of a timer later in it
    /// (`auras::tick`).
    pub fn flush_early(&mut self, tick: u64) {
        let early = std::mem::take(&mut self.early);
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.deferred)
            .into_iter()
            .partition(|&(t, e, _)| t <= tick && early.contains(&e));
        self.deferred = later;
        for (_, entry, tag) in due {
            // A retained AI-build reference can expire in a later flush
            // phase of the same tick as the object's ordinary lifetime.
            // Only the first lifetime owns the observed free (c-SEA-1,
            // turn 179, hub #15).
            if tag == "AI build: retained assignment state" && !self.live.contains_key(&entry) {
                continue;
            }
            self.free(tick, entry, tag);
        }
    }

    /// The 0.0001 s timers of the tick expire: their objects are freed in
    /// the order they were given up.
    /// Frees the records deferred since the list held `start` of them, as
    /// a timer started inside an engine timer frees them 0.0001 s later in
    /// the same tick (SPEC-0027, "Timers of the engine").
    pub fn flush_since(&mut self, start: usize, tick: u64) {
        if self.deferred.len() <= start {
            return;
        }
        let due = self.deferred.split_off(start);
        for (_, entry, tag) in due {
            self.free(tick, entry, tag);
        }
    }

    /// The deferred frees due by `tick`, freed now (before a payment of a
    /// mine later in the tick, `harvest::pay_mines`).
    pub fn flush_due(&mut self, tick: u64) {
        self.flush_due_but(tick, &[]);
    }

    /// `flush_due` without those of the entries `kept`.
    pub fn flush_due_but(&mut self, tick: u64, kept: &[u32]) {
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.deferred)
            .into_iter()
            .partition(|&(t, e, _)| t <= tick && !kept.contains(&e));
        self.deferred = later;
        for (_, entry, tag) in due {
            self.free(tick, entry, tag);
        }
    }

    pub fn flush(&mut self, tick: u64) {
        self.early.clear();
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.deferred)
            .into_iter()
            .partition(|&(t, _, _)| t <= tick);
        self.deferred = later;
        for (_, entry, tag) in due {
            if self.hold {
                self.held.push((entry, tag));
                continue;
            }
            if tag == "AI build: retained assignment state" && !self.live.contains_key(&entry) {
                continue;
            }
            self.free(tick, entry, tag);
        }
        // PROVISIONAL: taken as the end of the executed trigger's thread.
        if tick >= 1 {
            for entry in std::mem::take(&mut self.executed) {
                self.free(tick, entry, "TriggerExecute");
            }
        }
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.removal_tails)
            .into_iter()
            .partition(|&(t, _)| t <= tick);
        self.removal_tails = later;
        for (_, tail) in due {
            for entry in tail {
                self.free(tick, entry, "RemoveUnit");
            }
        }
        // Then, 0.0001 s later, their other parts of the hour (`removal_late`).
        for entry in std::mem::take(&mut self.removal_late) {
            self.deferred.push((tick, entry, "time of day"));
        }
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timed)
            .into_iter()
            .partition(|&(t, _, _)| t <= tick);
        self.timed = later;
        for (_, entry, tag) in due {
            self.free(tick, entry, tag);
        }
    }
}

/// Runs the later world-clock phases of repeated single-worker melee-AI
/// production plans. The retained eight-part return order identifies the
/// worker state replaced by this phase (c-SEA-1, turn 41, hub #15).
pub(super) fn ai_produce_followups_due(state: &mut super::State, limit: u32) {
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.ai_produce_followups)
        .into_iter()
        .partition(|&(at, _)| f32::from_bits(at) <= f32::from_bits(limit));
    state.ai_produce_followups = later;
    for (_, owner) in due {
        let worker = state.units.iter().copied().find(|&h| {
            state.objects.get(&h).is_some_and(|object| match object {
                super::Object::Unit(u) => {
                    u.owner == owner
                        && u.alive
                        // Only one walking to its mine with nothing (c-SEA-1 and
                        // c-SEA-2 at 3.99; c-SEA-4: none, the Orc peons there
                        // return with gold).
                        && super::harvest::carried(state, h).is_none()
                        && u
                            .movement
                            .is_some_and(|m| matches!(m.order, super::movement::Order::Gather { .. }))
                        && u.entries.order.len() == 8
                        && state.data.units.get(&u.type_id).is_some_and(|t| t.worker)
                }
                _ => false,
            })
        });
        if worker.is_none() {
            continue;
        }
        let cleanup = worker
            .and_then(|h| state.objects.get_mut(&h))
            .and_then(|object| match object {
                super::Object::Unit(u) => Some(std::mem::take(&mut u.entries.order)),
                _ => None,
            })
            .unwrap_or_default();
        let (retained, arrive, walk) = state.table.ai_produce_followup(state.table.now, cleanup);
        // Its arrival and its walk go as any gold worker's: at the wait
        // start or the going in, and at its movement's visit after (c-SEA-2:
        // peon 11119 waiting from 5.73 at the busy mine, 13592, 13591 then,
        // 13600, 13599 at 5.76).
        let given = worker
            .and_then(|h| state.unit(Some(h)))
            .and_then(|u| u.movement)
            .map(|m| m.given);
        if let Some(given) = given {
            for &e in &walk {
                state.table.walk_key.insert(e, given);
            }
        }
        let before = state.table.next_creation();
        if let Some(h) = worker
            && let Some(super::Object::Unit(u)) = state.objects.get_mut(&h)
        {
            u.entries.ai_harvest_cycle = retained;
            u.entries.ai_harvest_cycle_before = before;
            u.entries.harvest_arrive = arrive;
            u.entries.walk = walk;
        }
    }
}

/// The entries a unit holds that are freed later than 0.0001 s after its
/// making.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitEntries {
    /// The recycled guard's record kept to its next order (`ai_captain_arrived`).
    pub guard_kept: Option<u32>,
    /// Freed at its death, in this order.
    pub death: Vec<u32>,
    /// Its id: the entry and creation number of the first object of its
    /// making (SPEC-0024, `idsum`).
    pub id: Option<[u32; 2]>,
    /// A dead hero: the queue time it joins its player's list of dead heroes.
    pub dead_listed: Option<u32>,
    /// A dead unit not a hero: the first five of its death order's queue,
    /// and its corpse's end with the objects freed then, for a
    /// Resurrection (`resurrected`).
    pub dead_queue: Vec<u32>,
    /// The newest creation number among them: an entry with a later one has
    /// been freed and taken again by something else.
    pub dead_queue_made: u32,
    /// An Avatar's buff and watch, kept to its end.
    pub avatar: Vec<u32>,
    /// A worker's build order: its order and kept parts, freed at the
    /// construction's start, the sixth part first.
    pub build_order: Vec<u32>,
    /// A worker's work on a building: its order and kept parts.
    pub work: Vec<u32>,
    /// Records of an accepted melee-AI Undead building plan that stay with
    /// its acolyte until the one-second build order expires.
    pub ai_build_release: Vec<u32>,
    /// Parts of a later AI assignment retained by an already accepted build
    /// plan, grouped by the builder update that releases them.
    ai_build_update_cleanup: Vec<(u64, Vec<u32>)>,
    /// A building under construction: its progress pair, its dispel's
    /// five (from its completion) and the work's part kept to the end.
    pub construction: Vec<u32>,
    pub dispel: Vec<u32>,
    pub construction_work: Option<u32>,
    /// The last five records of an AI building's start, kept to its
    /// finish (`construction_finished`).
    pub undead_finish: Vec<u32>,
    /// Five records of an AI building made by a peon or wisp, its 16th to
    /// 20th (from 0; a supply building's 15th to 19th), freed 0.88 s after
    /// its finish (`construction_finished`).
    pub finish_effect: Vec<u32>,
    /// The records an AI unit's order to its captain leaves to its next
    /// harvest order: freed around that order's record, then its walk in
    /// the next tick and one more at the next update (`ai_captain_reorders`,
    /// `ai_wood_without_target`).
    pub captain_cleanup: Vec<u32>,
    /// Its captain record went with a pick-up order: the next one the
    /// captain gives is added, not swapped (`captain_agent_arrived`).
    pub captain_no_record: bool,
    /// The cooldown end whose expiry its attack start already handled with
    /// a chase (`attack::hits_before`), so its timer does not again.
    pub cooldown_chased: u32,
    pub captain_walk: Vec<u32>,
    /// Its member gave up that walk: it goes at its next update
    /// (`captain_walk_given_up`).
    pub captain_walk_gone: bool,
    /// The three tasks of its attack order of a small range re-order, kept
    /// with that order (`ensnared`).
    pub captain_tasks: Vec<u32>,
    /// Its attack is its captain's re-order on an enemy: its checks while
    /// attacking look for a better target (`movement::captain_attack_moved`).
    pub captain_attack: bool,
    /// On its captain's move by the AI (851988), with a target of its own check.
    pub on_ai_move: bool,
    /// That attack is to a point: its acquisition takes the captain's four
    /// records and a walk (`acquired`).
    pub captain_point: bool,
    /// That attack was given with its group's formation: it takes a target without a
    /// reaction delay (`movement::captain_order_checks`).
    pub formation_attack: bool,
    /// The order in force is its captain's attack on a living target: it answers
    /// a call for help with no reaction delay (c-SEA-4: ghoul 42830 at
    /// 261.975891; at a check of its own, 238.371170, it has one).
    pub target_attack: bool,
    /// Its order is a move away from its attacker (`ai_flee_walk`).
    pub flee_order: bool,
    /// Its captain's pick-up order: the order target, and what waits behind
    /// it (the order 851974; given again, the order target of the waiting one
    /// before it), freed at the pick-up (`captain_item_picked`).
    pub captain_item: Option<(u32, Vec<u32>)>,
    /// The records of an Ensnare buff on it (`ensnared`).
    pub ensnare: Vec<u32>,
    /// The detection and shared-vision records of its first Ensnare: they stay
    /// past the buff, and a later net makes none.
    pub ensnare_seen: Vec<u32>,
    /// The end of that buff (movement clock).
    pub ensnare_until: u32,
    /// The parts of its effect image kept past its end (`ensnare_images_kept`).
    pub ensnare_images: Vec<u32>,
    /// The record its Ensnare's end keeps (`ensnare_ended`).
    pub ensnare_kept: Option<u32>,
    /// The point of the attack-move it was given at that hit (`ensnared`).
    pub ensnare_point: Option<[u32; 2]>,
    /// The point of the captain's group attack order it was last given
    /// (`ai_attack_move_kill`; `table::captain_target_died`).
    pub group_point: Option<[u32; 2]>,
    /// The point of its last attack order in full from its captain.
    pub captain_order_point: Option<[u32; 2]>,
    /// Its attack-move's next check is the one its order started (0.01 s
    /// on), and whether the check running now is that one: an acquisition
    /// there draws no reaction delay (c-SEA-4: the Crypt Lord at
    /// 178.048782; ghoul 42460's later check of 183.622192 does).
    pub order_check: bool,
    /// The start number of that check's timer, to order the checks due at one time
    /// (c-SEA-4: headhunter 40122 after the attack group at 291.916595).
    pub order_check_seq: u64,
    pub order_check_now: bool,
    /// The movement of an AI move on which it keeps its own checks for enemies
    /// (`movement::move_checks_start`), by its `given`.
    pub move_checks: Option<u64>,
    /// Its walk goes at its next update (an acquisition that stopped it;
    /// c-SEA-4: ghoul 42460's 81297, 81296 at 183.622192).
    pub walk_stops: bool,
    /// The ability target record of its Ensnare order (`creep_ensnare_ordered`),
    /// while that order holds it.
    pub ability_target: Option<u32>,
    /// The next update a walk made in the cluster pass put off
    /// (`movement::first_step_cycle_later`).
    pub delayed_update: Option<u64>,
    /// The records of its joinings of an assault group, kept to the order
    /// that takes it out of the group (`harvest_ordered`; c-SEA-4: ghoul
    /// 42460's 74735 of 159.432495 to 190.098816).
    pub assault_kept: Vec<u32>,
    /// The record of its first order by the melee AI, kept from its making.
    pub made_kept: Option<u32>,
    pub captain_late: Option<u32>,
    /// The record of a home order that waits behind its Cannibalize.
    pub home_waiting: Option<u32>,
    /// The record of its captain's home order given again (`captain_home_repeated`).
    pub home_record: Option<u32>,
    /// A burning building's stage and its record (`burrow::fires_due`).
    pub fire: Option<(usize, u32)>,
    /// A building's own records from its finish, kept to its death.
    pub supply: Vec<u32>,
    /// The repair order on a building that died, waiting behind the return of its load.
    pub repair_waiting: Option<u32>,
    pub first_helper: Option<u32>,
    /// A builder turning to its building: the fifth part of its work order,
    /// let go when it faces it (`turned_to_work`).
    pub turn_part: Option<u32>,
    /// Engaged in a fight since it was last idle (hub #14): its acquisitions
    /// take the short layout.
    pub engaged: bool,
    /// Its acquisition made its chase walk: none at its reaction's end.
    pub walk_at_acquire: bool,
    /// The object a wake's attack-move left kept (`creeps::wake_checks`).
    pub wake_part: Option<u32>,
    /// Its next acquisition check finds nothing (after a guard give-up).
    pub skip_check: bool,
    /// The target its last guard check gave up: one it cannot act against.
    pub given_up_on: Option<u32>,
    /// Its group of the second pool (`second_pool_joined`).
    pub pool_group: Option<usize>,
    /// The object a creep's flight keeps until it goes home.
    pub flight_part: Option<u32>,
    /// Its current order has a target or a point (a wake's attack-move, a
    /// flight's move); a guard give-up makes a walk then (hub #14).
    pub targeted_order: bool,
    /// Objects of spell steps on it, freed by their timers or with it at
    /// its death after its order queue's (c-SBW-1: 1420 at 6.699852).
    pub step_objects: Vec<(u32, u32)>,
    /// Objects going at its death after those (an Earthquake's, 1203).
    pub after_queue: Vec<u32>,
    /// A building's objects of its making, all of them (for a cancel).
    pub made: Vec<u32>,
    /// A wisp's objects of its making, freed when an Ancient that used it up
    /// is finished (`construction_finished`).
    pub wisp_made: Vec<u32>,
    /// The rate record of its blight regeneration while that applies
    /// (`widgets::blight_checks_before`).
    pub blight_rate: Option<u32>,
    /// The alarm of its Cannibalize, freed at its death.
    pub meal_alarm: Option<u32>,
    /// A helper's order part freed when its help starts.
    pub repair_part: Option<u32>,
    /// The ability target of the repairs of this building (`repair_ordered_itself`).
    pub repair_target: Option<u32>,
    /// The rate parts of a building's life set anew by its helpers.
    pub construction_rates: Vec<u32>,
    pub dead_corpse: Option<(u32, Vec<u32>)>,
    /// A creep's ability parts freed at its death: before all its other
    /// objects (an aura's first), and with its buffs after the experience
    /// (an aura's buff, a costed ability's); its mana's part, in its core
    /// after the first (c-RZJ-1: the Ogre Lord at 37.137905: 1093 first,
    /// then 1094 and 1096, then 1087, 1089, 1088).
    pub death_first: Vec<u32>,
    /// A computer's summon: its ability's buff, freed at its death before its own
    /// (`summon_taken_up`).
    pub summon_buff: Option<u32>,
    pub death_late: Vec<u32>,
    pub death_mana: Option<u32>,
    /// The objects of its making kept to its corpse's end, in the order
    /// they go then (`unit_died`).
    pub corpse: Vec<u32>,
    /// The parts of its state a hero's level replaces (`level_changed`).
    pub level: Vec<u32>,
    /// It holds the objects of a creep camp (it was its first creep).
    pub camp: bool,
    /// The objects of its current order, freed in this order when the
    /// order ends.
    pub order: Vec<u32>,
    /// Its walk: the path and the cluster.
    pub walk: Vec<u32>,
    /// The objects of walks it gave up and the tick it gave them up,
    /// freed at its first update after that tick.
    pub stale: Vec<(u64, u32)>,
    /// The update at which those walks go if the unit stands by then.
    pub stale_update: Option<u64>,
    /// Its walk was made at its order; the first search of the order
    /// takes no new one.
    pub walk_ready: bool,
    /// It walks on its group's walk (`group_move_ordered`): its searches
    /// take none of their own.
    pub group_walk: bool,
    /// The object of its order that came back after a stun, and the tick
    /// the stun's timer frees it in.
    pub order_back: Option<(u32, u64)>,
    /// Its walk was made at its follow leg's end (`follow_leg_ended`).
    pub follow_walk: bool,
    /// It was harvesting when stunned (`stun_objects`).
    pub stun_harvest: bool,
    /// Its walk was made at a backswing's end for the chase of the next
    /// tick, whose order keeps it.
    pub early_walk: bool,
    /// The tick the early walk was made in.
    pub early_walk_at: u64,
    /// The queue time of that walk (the backswing's end).
    pub early_walk_q: u32,
    /// The goal after its swing was taken at the backswing's end; the
    /// chase takes no other.
    pub early_goal: bool,
    /// The key of the movement that starts at the backswing's end, taken
    /// by the chase order that stores it (SPEC-0018, "Order within the
    /// batch").
    pub reserved_given: Option<u64>,
    /// The backswing end at which it took the goal of a target it chases
    /// with no attack under way (`attack::after_swing_walks`).
    pub swing_goal_at: Option<u32>,
    /// Its walk is that of a goal taken in reach after a swing, which ends
    /// when it faces its target.
    pub quiet_walk: bool,
    /// Holding its position, its chase made one turning update: the next
    /// that would step ends the walk (c-SCA-1, the archer).
    pub hold_walked: bool,
    /// A gold mine's three w entries (`entangled`).
    pub mine_w: Vec<u32>,
    /// A creep's own objects in its removal's tail: group A (between its
    /// RemoveUnit's 4th and 3rd) and group B (between the 3rd and 2nd).
    pub removal: (Vec<u32>, Vec<u32>),
    /// The objects of its Wind Walk freed at the fade and at the end.
    pub fade: Vec<u32>,
    pub lasting: Vec<u32>,
    /// The object of its order freed when its cast starts.
    pub cast_start: Vec<u32>,
    /// The object of its order freed at its spell's impact.
    pub impact: Vec<u32>,
    /// A stun: its objects freed at its end, its order's objects freed
    /// when the order comes back, the ticks of both, and the object of
    /// its buff's end.
    pub stun_end: Vec<u32>,
    pub stun_order: Vec<u32>,
    pub stun_ticks: Option<(u64, u64)>,
    /// A stun of Impale: at its end a 0.00 hit from the caster comes before
    /// the stun's objects go, and there is no buff end (`impale_ends`).
    pub impale: bool,
    /// Its order is a script's attack order on a unit (`attack_target_ordered`).
    pub script_attack: bool,
    /// The objects of such an order lost with its target, due at the end of
    /// the backswing (`script_attack_lost`), with that queue time.
    pub order_ending: Vec<(u32, u32)>,
    /// A lasting item effect on it: its object and the queue time it ends
    /// (`item_effect`).
    pub item_effect: Option<(u32, u32)>,
    /// The object of a script's invulnerability (`invulnerable_set`).
    pub invulnerable: Option<u32>,
    pub buff_end: Option<u32>,
    /// The queue time of its stun's end.
    pub stun_end_q: u32,
    /// It had an order of the game when stunned.
    pub stun_game_order: bool,
    /// The objects of its acquisition freed at the end of its reaction
    /// delay and at its target's death.
    /// The objects of its last acquisition freed at the next.
    pub acquisition: Vec<u32>,
    pub reaction: Vec<u32>,
    pub target_death: Vec<(u32, u32)>,
    /// It attacks by an order of its own from an acquisition.
    pub own_attack: bool,
    /// The creation number at its last acquisition, for the order of the
    /// attackers at a target's death.
    pub taken_at: u32,
    /// Its last target was taken by answering a call.
    pub by_call: bool,
    /// Its last target was taken by a call of its camp or by answering a
    /// call, not by its own check.
    pub called: bool,
    /// At a death being handled: the objects it kept to it, and whether
    /// its order ends too.
    pub lost: Vec<u32>,
    pub lose_order: bool,
    pub lose_acquisition: bool,
    /// The objects kept to a target's death that wait for the end of the
    /// unit's backswing (`lost_at_backswing_end`).
    pub keep_lost: bool,
    pub lost_later: Vec<u32>,
    /// The object of a thunder clap's slow on the unit, and the queue
    /// time the slow ends.
    pub slow_buff: Option<u32>,
    pub slow_end_q: Option<u32>,
    /// Its timed fog modifier as an area spell's source, and the queue
    /// time it runs to.
    pub fog: Option<(u32, u32)>,
    /// The records of the poison on it, freed at its end (`poison_hit`).
    pub poison: Vec<u32>,
    /// A buff end order waiting behind its move.
    pub buff_end_waiting: Option<u32>,
    /// The object of a channel under way (Blizzard).
    pub channel: Option<u32>,
    /// The watch for full life and the heal of its Cannibalize
    /// (`cannibalize_corpse_removed`).
    pub eating: Vec<u32>,
    /// The object of a Blizzard wave's buff on it.
    pub blizzard_buff: Option<(u32, u32)>,
    /// The kept records of its move off an AI building's site, the newest
    /// first (SPEC-0026).
    pub site_move: Vec<u32>,
    /// The kept arrival records of its recycled guard position and the
    /// queue time from which its visit frees them.
    pub guard_retained: Option<(u32, Vec<u32>)>,
    /// The movement of its last AI move (order 851988), by its `given`.
    pub ai_move: Option<u64>,
    /// The place of that move to the captain's home.
    pub home_point: Option<[u32; 2]>,
    /// The same of its move to its captain's home (`captain_home_move`).
    pub home_move: Option<u64>,
    /// The parts of a harvest order freed when the walk to the mine ends.
    pub harvest_arrive: Vec<u32>,
    /// The old walk of a boxed-in return, between its end and the order that
    /// follows (`boxed_return_ended`).
    pub boxed_return: Vec<u32>,
    /// A melee-AI assignment's retained order layout, released when that
    /// worker first leaves the mine with its gold.
    pub ai_harvest_cycle: Vec<u32>,
    /// The next creation number when `ai_harvest_cycle` was kept: an entry
    /// held since by a newer object is no longer this worker's.
    pub ai_harvest_cycle_before: u32,
    /// A newly completed AI-paid worker has not yet accepted its first gold
    /// assignment.
    pub ai_paid_worker_unassigned: bool,
    /// A peon's place part: goes as it is put into a burrow, made anew as it
    /// comes out (SPEC-0055).
    pub(super) place_part: Option<u32>,
    /// The objects a computer's unit keeps of its tail (`computer_tail`):
    /// the first two and, for a unit not a worker, the last.
    /// The record of a computer player's building's first alarm check
    /// (SPEC-0026), kept until its remains go.
    pub alarm_part: Option<u32>,
    pub computer_kept: Vec<u32>,
    /// The two records of that first assignment released immediately after
    /// the ordinary update that stops the worker at its mine.
    pub ai_paid_arrival: Vec<u32>,
    /// Its automatic computer-worker harvest order remains the owner of the
    /// cycle's retained records until a melee-AI assignment replaces it.
    pub computer_harvest: bool,
    /// Its place in a common starting-worker arrival group, until that
    /// arrival's cleanup is emitted in placement order.
    pub starting_arrival_order: Option<usize>,
    /// A wisp's two unit records replaced when it enters an entangled mine.
    pub wisp_arrival: Vec<u32>,
    /// The objects of its queued orders, in their order.
    pub queued: std::collections::VecDeque<u32>,
    /// An object of its arrival at a tree, freed at its next update, and
    /// that update's tick.
    pub tree_arrival: Option<(u32, u64)>,
    /// The tick of the update at which its follow leg ends.
    pub follow_leg_end: Option<u64>,
    /// The object of its wait for another tree.
    pub tree_wait: Option<u32>,
    /// Its object while inside a gold mine.
    pub harvest_inside: Option<u32>,
    /// The objects of the aura buffs on it, by aura ability; `u32::MAX`
    /// for one whose object is the bearer's own (made with it).
    pub aura_buffs: Vec<(i32, u32)>,
    /// The object of its attack ability, made with the unit.
    pub attack_ability: Option<u32>,
    /// It walks back to its guard point after its target's death.
    pub guard_walk: bool,
    /// Its attack-move was taken up again after an attack
    /// (`attack_move_arrived`).
    pub resumed_move: bool,
    /// Its Mirror Image's effect object and the costs of the mana watches
    /// it gave up when hidden (`mirror_effect`).
    pub mirror_effect: Option<u32>,
    /// Hidden, it had a watch for items near it (`mirror_order_over`).
    pub hidden_items: bool,
    /// Until then a hit does not start the test for its spell (SPEC-0040, "When a
    /// computer player's hero casts it").
    pub spell_answer_until: u32,
    pub hidden_watches: Vec<i32>,
    /// Its order is one of the game (a creep's return home).
    pub game_order: bool,
    /// The order and the extra object of its order of the game.
    pub game_objects: Vec<u32>,
    /// Watches on its mana, one per ability with a cost: the cost, the
    /// entry, and whether the mana is at or above it.
    pub mana_watches: Vec<(i32, u32, bool)>,
    /// Their costs while it is on its Town Portal, without them.
    pub portal_costs: Vec<i32>,
    /// The next check of each watch below its cost, by its entry
    /// (`watches_checked`).
    pub watch_checks: Vec<(u32, u32)>,
    /// The world clock of the last re-base of its mana (a cost paid or a
    /// change of the rate), from which the watches count.
    pub watch_base: u32,
    /// The objects of an order it gave up in this tick, freed at its end.
    pub old_order: Vec<u32>,
    /// The object of its own attack's current target.
    pub current: Option<u32>,
}

impl UnitEntries {
    /// Whether an Ensnare still holds it at queue time `at`. Without one the time is
    /// 0, which is ahead of the clock right after the start over at 300 s (c-SEA-4:
    /// ghoul 38997 at 300.0).
    pub(super) fn in_net(&self, at: f32) -> bool {
        self.ensnare_until != 0 && f32::from_bits(self.ensnare_until) > at
    }

    /// Its times moved back by `by` (`wrap`).
    pub(super) fn clocks_back(&mut self, by: u32) {
        use super::wrap::{back, back_opt, end};
        for t in [
            &mut self.cooldown_chased,
            &mut self.stun_end_q,
            &mut self.spell_answer_until,
        ] {
            end(t, by);
        }
        for t in [
            &mut self.ensnare_until,
            &mut self.early_walk_q,
            &mut self.watch_base,
        ] {
            back(t, by);
        }
        for t in [
            &mut self.dead_listed,
            &mut self.swing_goal_at,
            &mut self.slow_end_q,
        ] {
            back_opt(t, by);
        }
        for e in [
            &mut self.item_effect,
            &mut self.fog,
            &mut self.blizzard_buff,
        ] {
            if let Some((_, until)) = e {
                back(until, by);
            }
        }
        if let Some((at, _)) = &mut self.guard_retained {
            back(at, by);
        }
        if let Some((at, _)) = &mut self.dead_corpse {
            back(at, by);
        }
        self.order_ending
            .iter_mut()
            .for_each(|e| back(&mut e.0, by));
        self.watch_checks
            .iter_mut()
            .for_each(|e| back(&mut e.1, by));
    }
}

/// The objects a unit made by `CreateUnit` takes (SPEC-0024, the analyst's
/// reading of c-SAK-1's map start), in the order of the game: their
/// number, the positions freed 0.0001 s later (in the order of the frees),
/// those freed at its death and those a hero's level replaces.
///
/// PROVISIONAL: counted for the types of c-SAK-1 only (Hmkg, Obla: hero;
/// hfoo: unit; nkob, ngno, nogr: creep) until the parts of a unit are
/// specified; a creep's last 5 are the objects of its guard order, and the
/// first creep of a group takes 1 more at 17 (c-SAK-1: kobolds 8 and 15).
struct Making {
    count: usize,
    deferred: &'static [usize],
    death: &'static [usize],
    level: &'static [usize],
    /// The rest, kept to the corpse's end, in the order they go then.
    corpse: &'static [usize],
}

const HERO: Making = Making {
    count: 24,
    deferred: &[17, 18, 23, 22],
    death: &[10, 11],
    level: &[19, 20],
    corpse: &[],
};
// A hero of the creeps: a hero's 24, a creep's guard parts (24, 25) and
// guard order (26 .. 34, freed 0.0001 s later), then one more, kept
// (c-SBG-1: paladin 2). PROVISIONAL: what goes at its death is not read.
const CREEP_HERO: Making = Making {
    count: 36,
    deferred: &[17, 18, 23, 22, 27, 32, 31, 30, 29, 28, 26, 34, 33],
    death: &[10, 11, 24, 25],
    level: &[19, 20],
    corpse: &[],
};
// PROVISIONAL: the corpse orders but a creep's are taken by the creep's
// pattern (c-SAK-1: kobold 9's corpse at 106.758).
const UNIT: Making = Making {
    count: 18,
    deferred: &[17, 16],
    death: &[10, 11],
    level: &[],
    corpse: &[15, 14, 13, 12, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0],
};
// A unit without an ability of its own (only the hidden inventory one,
// `Aihn`, `Aion`): the same without the ability's object 14 (c-RXR-1: the
// riflemen, 17 each; footmen, grunts and headhunters 18 with Defend,
// Pillage and Berserk).
const UNIT_PLAIN: Making = Making {
    count: 17,
    deferred: &[16, 15],
    death: &[10, 11],
    level: &[],
    corpse: &[14, 13, 12, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0],
};
// An Undead unit without an ability of its own and without an inventory:
// ten, its L, blight regeneration, Move, Attack and the pair (`read_body`;
// c-SEA-4: the beetle 39552 at 181.531540, 80518 .. 80533).
// PROVISIONAL: its corpse's order is taken as the plain unit's without 14.
const UNDEAD_PLAIN: Making = Making {
    count: 16,
    deferred: &[15, 14],
    death: &[10, 11],
    level: &[],
    corpse: &[13, 12, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0],
};
// A peasant (c-RXI-1, 22 objects): the footman's 0 .. 11, Build's ability
// and second part (12, 13), Move (14), Attack (15), Harvest (16), Call to
// Arms (17), Repair (18), a part of Harvest's (19), the start order's two
// (20, 21, freed 0.0001 s later).
// At its death Harvest's part goes first, then the footman's two (c-RXD-1:
// 33.315006). PROVISIONAL: the corpse's end is not read; taken as the
// footman's, the other extra parts with it.
const PEASANT: Making = Making {
    count: 22,
    deferred: &[21, 20],
    death: &[19, 10, 11],
    level: &[],
    corpse: &[18, 17, 16, 15, 14, 13, 12, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0],
};
// A gold mine (c-RXI-1, 23): the footman's 0 .. 9 and 11, three building
// parts (11 .. 13), the gold ability and its second part (14, 15), one
// more ability object (16), Invulnerable (17), on fire and alarm (18,
// 19), the start order's two (20, 21, freed 0.0001 s later) and one more
// kept (22).
/// A unit of player 15 without a weapon (c-SCI-1: the sea creature nsea,
/// 16, the last two freed 0.0001 s later; hub #15).
/// PROVISIONAL: when the rest go is not read.
const NEUTRAL_UNIT: Making = Making {
    count: 16,
    deferred: &[15, 14],
    death: &[],
    level: &[],
    corpse: &[],
};
const GOLD_MINE: Making = Making {
    count: 23,
    deferred: &[21, 20],
    death: &[],
    level: &[],
    corpse: &[],
};
/// A building with a Blight Dispel (c-SBT-1, hub #8: ten Human buildings;
/// c-RXI-1: the town hall; c-SBQ-1: the altar and the castle), laid out by
/// [`building_layout`]: none of its own objects go at its death here.
const BUILDING: Making = Making {
    count: 0,
    deferred: &[],
    death: &[],
    level: &[],
    corpse: &[],
};

/// The table objects of a building of type `type_id` with a Blight Dispel
/// (Abds or Abdl), if it has one: their count, where the dispel's five
/// start and how long after the making they go (c-SBT-1, hub #8).
///
/// - 14 as a unit's first, its attack (1), a queue with its second part
///   (2: it trains, researches, revives or sells), an upgrade with its
///   second part (2);
/// - the dispel's ability and four more (5), freed together when the
///   dispel has finished (`DISPEL_PARTS`);
/// - two more, then one for each of its other abilities, a rally (1: it
///   trains or revives; its point is an object of the second pool, not
///   here), three for selling items;
/// - its start order's two, freed 0.0001 s later.
///
/// The dispel's radius starts at DataA and grows by DataA every Dur, up
/// to the Area rounded up to whole 128s, so `2 x ceil(Area / 128) - 1`
/// steps when DataA is 64 (c-SBT-1: 11 steps of 0.08 s for Abds, Area
/// 768; 15 for Abdl, Area 960).
///
/// PROVISIONAL: the step rule fits two Areas, not read as a value; blight
/// on the map is not tested. The three of selling items are read on the
/// arcane vault only.
/// Whether type `t` roots (a Night Elf building with Aroo).
pub(super) fn roots_type(state: &super::State, t: &crate::data::UnitType) -> bool {
    t.abilities
        .iter()
        .any(|&a| ability_code(state, a) == *b"Aroo")
}

fn building_layout(state: &super::State, type_id: i32) -> Option<(usize, usize, f32)> {
    let t = state.data.units.get(&type_id)?;
    let head = 14
        + usize::from(t.weapon.is_some() || t.weapon2.is_some())
        + 2 * usize::from(t.queue)
        + 2 * usize::from(t.upgrades);
    let tail = |id: i32| {
        let others = t.abilities.iter().filter(|&&a| a != id).count();
        2 + others + usize::from(t.rally) + 3 * usize::from(t.sells_items)
    };
    // An Undead building growing blight (Abgl): the blight's three in the
    // place of the dispel's five, two more before them, all kept (c-SCC-1:
    // the necropolis, 20 .. 22, hub #15). A negative time: no dispel.
    // PROVISIONAL: what the two before are is not read.
    let blight = i32::from_be_bytes(*b"Abgl");
    let dispelling = t
        .abilities
        .iter()
        .any(|a| [*b"Abds", *b"Abdl"].contains(&a.to_be_bytes()));
    if !dispelling && t.abilities.contains(&blight) {
        return Some((head + 2 + 3 + tail(blight) + 2, head + 2, -1.0));
    }
    // A Night Elf building that roots (Aroo): no dispel; seven more before a
    // blight's three, three fewer after; the fourth of those seven an L
    // freed 0.0001 s later (-2.0) (c-SCC-1: the tree of life, 22 and 26 ..
    // 28, hub #15).
    // PROVISIONAL: fitted to the one tree of life read.
    if roots_type(state, t) {
        let id = t
            .abilities
            .iter()
            .copied()
            .find(|a| [*b"Abds", *b"Abdl"].contains(&a.to_be_bytes()))
            .unwrap_or(0);
        return Some((head + 7 + 3 + tail(id) - 3 + 2, head, -2.0));
    }
    let (&id, dispel) = t.abilities.iter().find_map(|a| {
        [*b"Abds", *b"Abdl"]
            .contains(&a.to_be_bytes())
            .then(|| Some((a, state.data.abilities.get(a)?)))
            .flatten()
    })?;
    let step = f32::from_bits(dispel.duration);
    let grow = f32::from_bits(dispel.data[0]);
    let area = f32::from_bits(dispel.area);
    let reach = (area / 128.0).ceil() * 128.0;
    let steps = if grow > 0.0 {
        (reach / grow) as usize - 1
    } else {
        0
    };
    let after = step * steps as f32;
    Some((head + 5 + tail(id) + 2, head, after))
}

/// The five of a building's dispel, from its first, in the order they go
/// (c-SBT-1, c-SBQ-1: 19, 20, 18, 17, 16 of the altar at 1.880098).
const DISPEL_PARTS: [usize; 5] = [3, 4, 2, 1, 0];
const CREEP: Making = Making {
    count: 28,
    deferred: &[16, 15, 20, 25, 24, 23, 22, 21, 19, 27, 26],
    death: &[10, 11, 17, 18],
    level: &[],
    corpse: &[14, 13, 12, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0],
};
const CAMP_CREEP: Making = Making {
    count: 29,
    deferred: &[16, 15, 21, 26, 25, 24, 23, 22, 20, 28, 27],
    death: &[10, 11, 18, 19],
    level: &[],
    corpse: &[17, 14, 13, 12, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0],
};

/// A summoned unit (SPEC-0044): a player's unit's 18 without its two
/// ability objects (14, 15), with its timed life (16, freed at its death)
/// (c-RZJ-1: the first Water Elemental, 1465 .. 1481).
const SUMMON: Making = Making {
    count: 17,
    deferred: &[15, 14],
    death: &[16, 10, 11],
    level: &[],
    corpse: &[13, 12, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0],
};

/// Unit `h` was summoned by `caster` (SPEC-0044): the spell effect's
/// event, then the unit's objects; the summon event's objects (1482,
/// 1483) follow with the event (c-RZJ-1 at 2.3).
///
/// PROVISIONAL: read for the Water Elemental only.
pub(super) fn summon_made(state: &mut super::State, caster: u32, h: u32, cost: i32) {
    spell_effect_event(state, caster);
    // The watches its cost crosses, before the unit (c-RZJ-1: 3580 and
    // 3581 at the second Water Elemental, 22.797174).
    mana_watches(state, caster, cost);
    let tick = state.table.now;
    let entries = state.table.take_n(tick, SUMMON.count, "summon: unit");
    for &k in SUMMON.deferred {
        state.table.defer(entries[k], "summon: unit");
    }
    if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
        u.entries = UnitEntries {
            death: SUMMON.death.iter().map(|&k| entries[k]).collect(),
            corpse: SUMMON.corpse.iter().map(|&k| entries[k]).collect(),
            attack_ability: Some(entries[13]),
            ..UnitEntries::default()
        };
    }
}

/// The beetle `h` its computer player's hero `caster` summoned (SPEC-0041,
/// "Carrion beetles"; c-SEA-4: 39552 at 181.531540, 80536 .. 80588), after
/// its unit records and its unit AI's two: the unit AI's first order
/// (seven), a captain record, the hero's attack captain's move (an order
/// and task, 13 parts, the walk), the ability's buff, the captain's unit
/// record, the unit AI's order again and a second move. All go at the end
/// of the tick but the second move's first seven parts, held to its next
/// order, and the first walk, freed at the beetle's next update.
pub(super) fn summon_taken_up(state: &mut super::State, caster: u32, h: u32) {
    let tick = state.table.now;
    let computer = state.unit(Some(h)).is_some_and(|u| {
        state
            .setup
            .slots
            .get(u.owner as usize)
            .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER)
    });
    if !computer {
        return;
    }
    let Some(key) = captain_key(state, caster) else {
        return;
    };
    // Its second move is a walk to the captain's unit: within its reach it only
    // turns to it (SPEC-0041, "The beetle's place and facing"; c-SEA-4: beetle
    // 43808 24.5 away, from 5.0992 to 5.9331 at 238.607849).
    if let Some(agent) = state.captain_agents.get(&key) {
        let min = [state.world_bounds[0], state.world_bounds[1]];
        let place = super::movement::absolute(agent.origin, min);
        super::movement::point_order(state, h, "move", place);
        if let Some(type_id) = state.unit(Some(h)).map(|u| u.type_id) {
            let reach = super::training::captain_reach_timed(state, type_id, false);
            state.captain_walkers.insert(h, reach);
        }
    }
    let first = state.table.take_n(tick, 7, "AI unit: order");
    let record = state.table.take(tick, "AI captain: record");
    let a_head = state.table.take_n(tick, 2, "AI captain: order");
    let a_parts = state.table.take_n(tick, 13, "AI captain: move");
    walk_made_at_order(state, h);
    let a_walk = entries(state, h)
        .map(|e| std::mem::take(&mut e.walk))
        .unwrap_or_default();
    let buff = state.table.take(tick, "beetles: buff");
    let unit = state.table.take(tick, "AI captain: unit");
    let tail = std::mem::take(&mut state.table.summon_tail);
    if let Some(e) = entries(state, h) {
        e.death_first = tail;
        e.death_first.push(unit);
        e.summon_buff = Some(buff);
    }
    // First in its captain's list, as any new member (c-SEA-4: beetle 39552
    // before 42830 and 43213, behind those of 198.431396, at 217.500000).
    state
        .table
        .captain_members
        .entry(key)
        .or_default()
        .insert(0, h);
    state.table.summon_joins.push((key, h));
    let second = state.table.take_n(tick, 7, "AI unit: order");
    let b_head = state.table.take_n(tick, 2, "AI captain: order");
    let b_parts = state.table.take_n(tick, 13, "AI captain: move");
    walk_made_at_order(state, h);
    for k in [1, 6, 5, 4, 3, 2, 0] {
        state.table.defer(first[k], "AI unit: order");
    }
    state.table.defer(a_head[1], "AI captain: order");
    state.table.defer(a_head[0], "AI captain: order");
    for &e in a_parts[7..].iter().rev() {
        state.table.defer(e, "AI captain: move");
    }
    state.table.defer(record, "AI captain: record");
    state.table.defer(second[1], "AI unit: order");
    for &e in a_parts[..7].iter().rev() {
        state.table.defer(e, "AI captain: move");
    }
    for k in [6, 5, 4, 3, 2, 0] {
        state.table.defer(second[k], "AI unit: order");
    }
    state.table.defer(b_head[1], "AI captain: order");
    state.table.defer(b_head[0], "AI captain: order");
    for &e in b_parts[7..].iter().rev() {
        state.table.defer(e, "AI captain: move");
    }
    if let Some(e) = entries(state, h) {
        e.order = b_parts[..7].iter().rev().copied().collect();
    }
    if let Some(e) = entries(state, h) {
        e.stale.extend(a_walk.into_iter().map(|w| (tick, w)));
    }
}

/// The count of a unit's creation objects as read ability by ability for
/// an Undead unit or a Night Elf worker (c-SCC-1: the ghoul 18, the acolyte
/// 23, the wisp 20, each with the pair after; hub #15): the common start of
/// ten, the unit's own L, Ablr for the Undead (blight regeneration), Amov
/// when it moves, Aatk with a weapon, each ability one more and an L for
/// those acting on a target or a corpse, a worker's build ability and its
/// s, an inventory one.
///
/// PROVISIONAL: other races' units keep their counts as read before.
fn read_body(state: &super::State, type_id: i32) -> Option<usize> {
    let t = state.data.units.get(&type_id)?;
    let race = t.race.to_ascii_lowercase();
    let is_worker = worker(state, t);
    if !(race == "undead" || (race == "nightelf" && is_worker)) {
        return None;
    }
    const L_ABILITIES: [[u8; 4]; 6] = [*b"Acan", *b"Arst", *b"Alam", *b"Auns", *b"Adtn", *b"Aren"];
    const INVENTORY: [[u8; 4]; 5] = [*b"AInv", *b"Aihn", *b"Aion", *b"Aien", *b"Aiun"];
    let mut n = 10 + 1;
    n += usize::from(race == "undead");
    n += usize::from(f32::from_bits(t.speed) > 0.0);
    n += usize::from(t.weapon.is_some() || t.weapon2.is_some());
    let mut inventory = false;
    for &a in &t.abilities {
        let id = a.to_be_bytes();
        if INVENTORY.contains(&id) {
            inventory = true;
            continue;
        }
        n += 1 + usize::from(L_ABILITIES.contains(&id));
        // Web takes an L and its limit watch, both kept (c-SEA-4: crypt fiend
        // 39515 at 265.429443, 108249 .. 108271).
        // PROVISIONAL: which of its abilities takes the two is not read.
        n += 2 * usize::from(id == *b"Aweb");
    }
    n += usize::from(inventory);
    n += 2 * usize::from(is_worker);
    // The pair freed 0.0001 s later.
    Some(n + 2)
}

/// The abilities of type `type_id` other than the hidden inventory ones.
///
/// PROVISIONAL: a unit with two of its own is taken as one with one.
fn own_abilities(state: &super::State, type_id: i32) -> usize {
    state.data.units.get(&type_id).map_or(1, |t| {
        t.abilities
            .iter()
            .filter(|&&a| ![*b"Aihn", *b"Aion", *b"Aien", *b"Aiun"].contains(&a.to_be_bytes()))
            .count()
    })
}

/// A hero of type `type_id`: how many fewer objects it has before its
/// attack ability, and how many its own abilities add.
fn hero_layout(state: &super::State, type_id: i32) -> (usize, usize) {
    let Some(t) = state.data.units.get(&type_id) else {
        return (0, 0);
    };
    let fewer = usize::from(t.race == "nightelf");
    let extra = t
        .abilities
        .iter()
        .map(|a| match &a.to_be_bytes() {
            b"AInv" | b"Aihn" | b"Aion" | b"Aien" | b"Aiun" => 0,
            _ => 1,
        })
        .sum();
    (fewer, extra)
}

/// Player 15, neutral passive.
const NEUTRAL_PASSIVE: i32 = 15;

/// Whether another gold mine stands within 1000 of gold mine `h`.
fn mine_near(state: &super::State, h: u32) -> bool {
    let mine = i32::from_be_bytes(*b"ngol");
    let Some(u) = state.unit(Some(h)) else {
        return false;
    };
    let (x, y) = (f32::from_bits(u.x), f32::from_bits(u.y));
    state.units.iter().any(|&o| {
        o != h
            && state.unit(Some(o)).is_some_and(|m| {
                let (dx, dy) = (f32::from_bits(m.x) - x, f32::from_bits(m.y) - y);
                m.alive && m.type_id == mine && dx * dx + dy * dy <= 1000.0 * 1000.0
            })
    })
}

/// A neutral building without a dispel (player 15's waygates, fountains,
/// mercenary camps, merchants): its own 14, its abilities' (`ability_objects`),
/// 2 more for one that sells units or items, and 4, the last two freed
/// 0.0001 s later (c-SCI-1, hub #15: nwgt 20, nfoh 21, nmr7 23, ngme 26).
///
/// PROVISIONAL: the places of the abilities' objects and when they go are
/// not read.
fn neutral_building_count(state: &super::State, type_id: i32) -> Option<usize> {
    let t = state.data.units.get(&type_id)?;
    if !t.building || type_id == i32::from_be_bytes(*b"ngol") {
        return None;
    }
    let abilities: usize = t.abilities.iter().map(|&a| ability_objects(state, a)).sum();
    let sells = t.sells_items
        || t.abilities
            .iter()
            .any(|&a| ability_code(state, a) == *b"Aneu");
    Some(14 + abilities + 2 * usize::from(sells) + 4)
}

/// The objects an ability of a unit takes at its making, by its code
/// (c-SCI-1's UnitAddAbility, hub #15).
fn ability_objects(state: &super::State, ability: i32) -> usize {
    // (Ane2, of the code Aneu, takes 2.)
    if ability == i32::from_be_bytes(*b"Ane2") {
        return 2;
    }
    match &ability_code(state, ability) {
        b"Aneu" | b"Agld" => 3,
        b"Apit" | b"Aoar" => 2,
        _ => 1,
    }
}

fn ability_code(state: &super::State, ability: i32) -> [u8; 4] {
    state
        .data
        .abilities
        .get(&ability)
        .map_or(ability, |d| d.code)
        .to_be_bytes()
}

/// The members a group of the second pool holds (c-SCR-1: 12).
const POOL_GROUP: u32 = 12;
/// How far from a group's first unit a unit joins it (c-SCR-1: 824.6 joined;
/// c-SAK-1: 854.4 did not).
/// PROVISIONAL: the limit lies between those two.
const POOL_REACH: f32 = 840.0;

/// Creep `h` takes its place in a group of the second pool: the nearest
/// group with room within `POOL_REACH` of its place (the older on a tie),
/// else a new group at its place. Whether it made a new group (and so the
/// entry and its object) (c-SCQ-1, c-SCR-1, hub #15).
fn second_pool_joined(state: &mut super::State, h: u32) -> bool {
    let Some(u) = state.unit(Some(h)) else {
        return false;
    };
    let (x, y) = (f32::from_bits(u.x), f32::from_bits(u.y));
    let mut best: Option<(usize, f32)> = None;
    for (i, g) in state.pool_groups.iter().enumerate() {
        if g.2 >= POOL_GROUP {
            continue;
        }
        let (dx, dy) = (g.0 - x, g.1 - y);
        let d = dx * dx + dy * dy;
        if d <= POOL_REACH * POOL_REACH && best.is_none_or(|(_, b)| d < b) {
            best = Some((i, d));
        }
    }
    let (group, made) = match best {
        Some((i, _)) => {
            state.pool_groups[i].2 += 1;
            (i, false)
        }
        None => {
            state.pool_groups.push((x, y, 1));
            (state.pool_groups.len() - 1, true)
        }
    };
    if let Some(e) = entries(state, h) {
        e.pool_group = Some(group);
    }
    made
}

/// Unit `h` leaves the game: its place in its group of the second pool is
/// free again (c-SCQ-1: a removal; a death keeps it).
fn second_pool_left(state: &mut super::State, h: u32) {
    let group = entries(state, h).and_then(|e| e.pool_group.take());
    if let Some(g) = group.and_then(|g| state.pool_groups.get_mut(g)) {
        g.2 = g.2.saturating_sub(1);
    }
}

/// The objects a unit or building of a computer player takes after its own
/// (c-SCV-1, hub #15): two kept (a town hall three), nine freed 0.0001 s
/// later, for a worker more freed then (its growth, below), and for a unit
/// not a worker a last kept one.
///
/// PROVISIONAL: when the kept ones go is not read.
fn computer_tail(state: &mut super::State, h: u32, owner: i32, type_id: i32, building: bool) {
    let computer = state
        .setup
        .slots
        .get(owner as usize)
        .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER)
        && owner < super::creeps::CREEPS;
    if !computer {
        return;
    }
    let Some(t) = state.data.units.get(&type_id) else {
        return;
    };
    let is_worker = !building && worker(state, t);
    let roots = roots_type(state, t);
    // Two kept, a town hall too (c-SCC-1: the necropolis, call 3099, hub
    // #15).
    let kept = 2;
    if state.table.summon_made {
        let tick = state.table.now;
        state.table.summon_tail = state.table.take_n(tick, kept, "computer unit");
        return;
    }
    // A worker sent to gather at once takes none: its order's runs follow
    // (`computer_harvest_ordered`; c-SCC-1, hub #15). One that stays idle
    // takes 3 more for each idle worker of its player, itself included
    // (c-SCX-1: acolyte 12, wisp 15, acolyte 18).
    if is_worker && super::harvest::computer_mine(state, h).is_some() {
        return;
    }
    // A wisp the AI sends to a tree at once: its 3-record order, a run of
    // 16 for the order to the tree, the nine, and the run again (c-SEA-4:
    // the five start wisps, 43122 .. 43189 for the first).
    if is_worker
        && !state.table.training_made
        && super::harvest::is_wisp(state, h)
        && let Some(tree) = super::harvest::nearest_tree(state, h)
    {
        ai_wisp_wood_tail(state, h, tree);
        return;
    }
    // So is one trained once its AI has a list of trees: the cursor moves
    // at its creation and again for its order, which names that tree
    // (SPEC-0029, open question 8; c-SEA-4: wisp 41816 at 14.1, places 2
    // and 3, 46407 .. 46452).
    if is_worker
        && state.table.training_made
        && super::harvest::is_wisp(state, h)
        && state.ai_tree_lists.contains_key(&owner)
    {
        // The pick at its creation names no tree for it.
        if super::ai_wood_tree(state, h).is_some() {
            state.ai_tree_holders.remove(&h);
        }
        if let Some(tree) = super::ai_wood_tree(state, h) {
            ai_wisp_wood_tail(state, h, tree);
            return;
        }
    }
    let growth = if is_worker {
        3 * super::harvest::idle_workers(state, owner)
    } else {
        0
    };
    // A rooting building takes the last one too (c-SCC-1: the tree of life's
    // 51, hub #15).
    let last = usize::from((!building && !is_worker) || (building && roots));
    let tick = state.table.now;
    // A trained unit that is no worker has seven where the others have
    // nine, freed in the same order without the last two (c-SEA-1: ghoul
    // 10641 at 79.429451, 21778 .. 21784).
    // PROVISIONAL: read on this one.
    let nine = if state.table.training_made && !building && !is_worker {
        7
    } else {
        9
    };
    // A computer player's trained hero learns the skill its AI chose
    // between the first two and the rest (SPEC-0035; c-SEA-1: the
    // Blademaster's Mirror Image 27180, 27181 at 124.265144).
    let skill = if state.table.training_made && !building && crate::data::is_hero(type_id) {
        state.ai_skills.get(&(owner, type_id, 1)).copied()
    } else {
        None
    };
    let mut tail = state.table.take_n(tick, kept, "computer unit");
    if let Some(skill) = skill {
        super::heroes::select_skill(state, h, skill);
    }
    tail.extend(
        state
            .table
            .take_n(tick, nine + growth + last, "computer unit"),
    );
    if state.table.ai_ancient_constructing {
        state.table.ai_ancient_tail = tail;
        return;
    }
    if state.table.ai_wisp_constructing {
        for &k in &[5, 4, 9] {
            if let Some(&entry) = tail.get(k) {
                state
                    .table
                    .defer(entry, "AI wisp construction: computer unit");
            }
        }
        state.table.ai_wisp_construction_tail = [10, 8, 1]
            .into_iter()
            .filter_map(|k| tail.get(k).copied())
            .collect();
        return;
    }
    if state.table.ai_constructing {
        if state.table.ai_supply_constructing {
            for &k in &[6, 5, 10] {
                if let Some(&entry) = tail.get(k) {
                    state
                        .table
                        .defer(entry, "AI supply construction: computer unit");
                }
            }
            state.table.ai_supply_construction_tail = [11, 9]
                .into_iter()
                .filter_map(|k| tail.get(k).copied())
                .collect();
            return;
        }
        // An accepted Undead building plan retains most of the ordinary
        // computer tail. Three records leave in the construction cleanup;
        // one more is interleaved with the start objects below (c-SEA-1,
        // turn 15, hub #15).
        for &k in &[7, 6, tail.len() - 1] {
            if let Some(&entry) = tail.get(k) {
                state.table.defer(entry, "AI construction: computer unit");
            }
        }
        state.table.ai_construction_tail = tail.get(10).copied();
        if !state.table.ai_shop_parts.is_empty() {
            state.table.ai_shop_parts.extend(tail.get(3).copied());
        }
        return;
    }
    if building && roots {
        if let Some(&entry) = tail.last() {
            state.table.ai_production.insert(h, entry);
        }
    }
    let mut computer_kept = tail[..kept].to_vec();
    if last == 1 {
        computer_kept.extend(tail.last().copied());
    }
    state.table.computer_kept = computer_kept;
    // An idle worker's growth comes before the nine, each three going 1, 2, 0
    // (c-SCC-1: the acolyte's 28, 29, 27); the nine go in the order 1, 6, 5,
    // 4, 3, 2, 0, 8, 7 (the great hall's 11011, 11016 .. 11012, 11010, 11018,
    // 11017; hub #15).
    // PROVISIONAL: the orders read on one building and one acolyte.
    let grown = &tail[kept..kept + growth];
    // (By threes: the second acolyte's 28, 29, 27, 31, 32, 30.)
    let ks: Vec<usize> = (0..growth / 3)
        .flat_map(|g| [3 * g + 1, 3 * g + 2, 3 * g])
        .collect();
    for k in ks {
        state.table.defer(grown[k], "computer unit");
    }
    let freed = &tail[kept + growth..kept + growth + nine];
    for k in [1, 6, 5, 4, 3, 2, 0, 8, 7]
        .into_iter()
        .filter(|&k| k < nine)
    {
        state.table.defer(freed[k], "computer unit");
    }
}

/// Whether type `t` is a worker: it gathers (Ahar, Aaha or Awha).
pub(super) fn worker(state: &super::State, t: &crate::data::UnitType) -> bool {
    t.abilities
        .iter()
        .any(|&a| [*b"Ahar", *b"Aaha", *b"Awha"].contains(&ability_code(state, a)))
}

/// Tree of life `tree` entangles gold mine `mine` (`entangleinstant`;
/// c-SCC-1: call 3190, hub #15), inside the order: ten freed 0.0001 s
/// later (the order's start and the ability's), the mine's three w freed
/// at once, then the entangled mine `egol`: its 29 (taking those three
/// first), five of them freed 0.88 s on, all others kept; the creation's
/// pair freed 0.0001 s later, a computer's tail, and one more kept.
///
/// PROVISIONAL: what the five and the ability's eight are is not read;
/// the 0.88 s is read once, from the map's start.
pub(super) fn entangled(state: &mut super::State, mine: u32, egol: u32) {
    let tick = state.table.now;
    // The order's ten go 1, 9 .. 6 now and 5 .. 2, 0 after the mine's tail
    // (c-SCC-1, hub #15).
    let start = state.table.take_n(tick, 10, "entangle: order start");
    for k in [1, 9, 8, 7, 6] {
        state.table.defer(start[k], "entangle: order start");
    }
    let w = entries(state, mine)
        .map(|e| std::mem::take(&mut e.mine_w))
        .unwrap_or_default();
    for e in w {
        state.table.free(tick, e, "gold mine: entangled");
    }
    let body = state.table.take_n(tick, 29, "entangled mine: unit");
    let end = ow3_math::add(state.timers.time(), 0.88f32.to_bits());
    // (In the order 17, 18, 16, 15, 14: c-SCC-1 at 0.880099.)
    for k in [17, 18, 16, 15, 14] {
        state.table.free_at_q(end, body[k], "entangled mine: unit");
    }
    let pair = state.table.take_n(tick, 2, "entangled mine: unit");
    state.table.defer(pair[1], "entangled mine: unit");
    state.table.defer(pair[0], "entangled mine: unit");
    let Some((owner, type_id)) = state.unit(Some(egol)).map(|u| (u.owner, u.type_id)) else {
        return;
    };
    computer_tail(state, egol, owner, type_id, true);
    for k in [5, 4, 3, 2, 0] {
        state.table.defer(start[k], "entangle: order start");
    }
    state.table.take(tick, "entangled mine: kept");
    let id = [body[0], state.table.creation_of(body[0])];
    if let Some(super::Object::Unit(u)) = state.objects.get_mut(&egol) {
        u.entries = UnitEntries {
            id: Some(id),
            ..UnitEntries::default()
        };
    }
}

/// A Haunted Gold Mine made by `CreateBlightedGoldmine` (c-SCC-1: call
/// 3105, hub #15): a gold mine's 22 first, its three of 11 .. 13 freed at
/// once, then the haunted mine's 49 (taking those three first), all kept,
/// the creation's pair freed 0.0001 s later, and a computer's tail.
///
/// PROVISIONAL: what its parts are (the five and the five groups of four
/// match the workers it holds) and when they go is not read.
pub(super) fn blighted_mine_made(state: &mut super::State, h: u32) {
    let Some((owner, type_id)) = state.unit(Some(h)).map(|u| (u.owner, u.type_id)) else {
        return;
    };
    let tick = state.table.now;
    let mine = state.table.take_n(tick, 22, "blighted mine: gold mine");
    // The gold mine's pair, the last first (c-SCC-1, hub #15).
    state.table.defer(mine[21], "blighted mine: gold mine");
    state.table.defer(mine[20], "blighted mine: gold mine");
    for &e in &mine[11..14] {
        state.table.free(tick, e, "blighted mine: gold mine");
    }
    let body = state.table.take_n(tick, 49, "blighted mine: unit");
    let pair = state.table.take_n(tick, 2, "blighted mine: unit");
    state.table.defer(pair[1], "blighted mine: unit");
    state.table.defer(pair[0], "blighted mine: unit");
    computer_tail(state, h, owner, type_id, true);
    let id = [body[0], state.table.creation_of(body[0])];
    if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
        u.entries = UnitEntries {
            id: Some(id),
            ..UnitEntries::default()
        };
    }
}

/// The destructables of the map file take their objects once, in the
/// file's order, after the slots are filled (or before the first unit of
/// the map is made): 7 each, as a
/// script's (`destructable_made`), all kept (SPEC-0022, "Records of a
/// destructable"; c-SEA-4: the 4471 trees of (12)IceCrown).
/// PROVISIONAL: the order of the 7 in the block is taken as a script's.
fn map_destructables_made(state: &mut super::State) {
    if std::mem::replace(&mut state.table.map_destructables_done, true) {
        return;
    }
    let tick = state.table.now;
    for h in state.map_destructables.clone() {
        let parts = state.table.take_n(tick, 7, "map destructable");
        state
            .table
            .destructable_paths
            .insert(h, parts[4..].to_vec());
    }
}

/// Unit `h` was made by `CreateUnit`: it takes its objects.
///
/// The first creep of a group (SPEC-0030, "Joining") holds the objects of
/// the group.
pub(super) fn unit_made(state: &mut super::State, h: u32) {
    use super::Object;
    map_destructables_made(state);
    let Some(u) = state.unit(Some(h)) else {
        return;
    };
    let (owner, type_id) = (u.owner, u.type_id);
    // The Orc Burrow has two additional one-shot threshold records in its
    // construction-start layout (c-SEA-1, turn 193, hub #15).
    let burrow = type_id == i32::from_be_bytes(*b"otrb");
    let building = (owner != super::creeps::CREEPS)
        .then(|| building_layout(state, type_id))
        .flatten()
        .map(|(count, at, after)| (count + 2 * usize::from(burrow), at, after));
    let neutral = (building.is_none() && owner == NEUTRAL_PASSIVE)
        .then(|| neutral_building_count(state, type_id))
        .flatten();
    // Every unit of Neutral Hostile but a building takes its place in a
    // group of the second pool; one that makes a new group holds its
    // entry's object (17; c-SAK-1, c-SCR-1, c-SCS-1: the players' units
    // take none, hub #15).
    let new_pool_group = owner == super::creeps::CREEPS
        && building.is_none()
        && neutral.is_none()
        && state.data.units.get(&type_id).is_some_and(|t| !t.building)
        && second_pool_joined(state, h);
    let making = if crate::data::is_hero(type_id) {
        if owner == super::creeps::CREEPS {
            &CREEP_HERO
        } else {
            &HERO
        }
    } else if owner == super::creeps::CREEPS {
        if new_pool_group { &CAMP_CREEP } else { &CREEP }
    // The peon too (c-SBI-1: 22, the start order's two deferred).
    } else if type_id == i32::from_be_bytes(*b"hpea") || type_id == i32::from_be_bytes(*b"opeo") {
        &PEASANT
    } else if type_id == i32::from_be_bytes(*b"ngol") {
        &GOLD_MINE
    } else if building.is_some() || neutral.is_some() {
        &BUILDING
    } else if owner == NEUTRAL_PASSIVE
        && state
            .data
            .units
            .get(&type_id)
            .is_some_and(|t| t.weapon.is_none() && !t.building)
    {
        &NEUTRAL_UNIT
    } else if own_abilities(state, type_id) == 0 {
        if read_body(state, type_id) == Some(UNDEAD_PLAIN.count) {
            &UNDEAD_PLAIN
        } else {
            &UNIT_PLAIN
        }
    } else {
        &UNIT
    };
    // A creep's own abilities (`abilList`) take their objects before the
    // creep's ability object (14), and one with mana a rate part at 12
    // (c-RZJ-1: the Ogre Lord, 34: its mana, Devotion Aura's ability,
    // aura and buff, Shockwave's ability and cost watch; c-RZH-1: unit
    // 10, nkot, the creep Bash's ability; c-SBL-1: the kobold taskmaster's
    // Command Aura).
    // PROVISIONAL: the aura's buff of Brilliance and a second costed
    // ability are not read on a creep.
    let creep = owner == super::creeps::CREEPS && !crate::data::is_hero(type_id);
    let (mana, abilities): (bool, Vec<i32>) = state
        .data
        .units
        .get(&type_id)
        .filter(|_| creep)
        .map_or((false, Vec::new()), |t| {
            (f32::from_bits(t.max_mana) > 0.0, t.abilities.clone())
        });
    // (freed at its death: 1 first, 2 with its buffs, 3 0.0001 s later;
    // cost of a watch)
    let mut parts: Vec<(u8, Option<i32>)> = Vec::new();
    // Each part's role in a removal's tail (`removal_groups`): 0 a plain object
    // (group B), 1 an aura's r, 2 an aura's held objects, 3 a watch (group
    // A), 4 a watch kept in B (Reincarnation's), 5 none (freed at creation).
    let mut roles: Vec<u8> = Vec::new();
    // The watches of Web and Ensnare (`let_go` below).
    let mut spell_watches: Vec<usize> = Vec::new();
    for a in abilities {
        let Some(d) = state.data.abilities.get(&a) else {
            continue;
        };
        let level = d.per_level.first();
        if [*b"AHab", *b"AHad", *b"AOae", *b"AOac"].contains(&d.code.to_be_bytes()) {
            parts.extend([(0, None), (1, None), (2, None)]);
        // Unholy Aura four, Vampiric Aura three: with an object of the second
        // pool's entry (c-SCI-1, hub #15).
        // PROVISIONAL: when they go is not read.
        } else if d.code.to_be_bytes() == *b"AUau" {
            parts.extend([(0, None), (1, None), (0, None), (2, None)]);
        } else if d.code.to_be_bytes() == *b"AUav" {
            parts.extend([(0, None), (1, None), (0, None)]);
        // Ensnare and Web, of no mana cost, as a spell: its object and a limit
        // watch (c-SCI-1: nitt, nmrr, nnwl, hub #15).
        // So does Reincarnation, its watch its cooldown's (c-SCO-1: nwna).
        } else if [*b"Aens", *b"Aweb", *b"ACrn", *b"AOre"].contains(&d.code.to_be_bytes()) {
            if [*b"Aens", *b"Aweb"].contains(&d.code.to_be_bytes()) {
                spell_watches.push(parts.len() + 1);
            }
            parts.extend([(0, None), (2, None)]);
        // Possession one (c-SCI-1: ngh1, hub #15).
        // PROVISIONAL: which of its two the game keeps is not read.
        } else if d.code.to_be_bytes() == *b"Apos" {
            parts.push((2, level.map(|l| l.cost)));
        // Spiked Carapace (the turtle's Thorns Aura, ANth) two (c-SCA-1,
        // hub #14; PROVISIONAL: when they go is not read).
        } else if d.code.to_be_bytes() == *b"AUts" {
            parts.extend([(0, None), (0, None)]);
        } else if level.is_some_and(|l| l.cost > 0) {
            parts.extend([(0, None), (2, level.map(|l| l.cost))]);
        } else {
            parts.push((0, None));
        }
        let code = d.code.to_be_bytes();
        let added = parts.len() - roles.len();
        let of: &[u8] = match &code {
            b"AHab" | b"AHad" | b"AOae" | b"AOac" => &[0, 1, 2],
            b"AUau" => &[0, 1, 2, 2],
            b"AUav" => &[0, 1, 2],
            b"ACrn" | b"AOre" => &[0, 4],
            b"AUts" => &[0, 0],
            _ if added == 2 => &[0, 3],
            b"Apos" => &[3],
            _ => &[0],
        };
        roles.extend((0..added).map(|k| of.get(k).copied().unwrap_or(0)));
    }
    // An autocast on from the start (`auto`) takes one more, freed 0.0001 s
    // later; a costed ability its cost watch also without a cooldown
    // (c-SBK-1: the kobold geomancer, Slow on, Abolish Magic of no
    // cooldown).
    if creep && state.data.units.get(&type_id).is_some_and(|t| t.auto != 0) {
        parts.push((3, None));
        roles.push(5);
    }
    // A hero's own abilities (`abilList`, but the inventory) take theirs
    // before its last two (c-SBK-1: Ultravision 1, Shadow Meld 1; c-SBH-1:
    // the Blood Mage's spheres 1, and 3 of the second pool), and a Night Elf hero has one fewer
    // before its attack ability (c-SBK-1: 12 before it, 13 in c-SBJ-1).
    // PROVISIONAL: what the missing object is, and the race as its rule,
    // are not read.
    let (fewer, extra) = if crate::data::is_hero(type_id) {
        hero_layout(state, type_id)
    } else {
        (0, 0)
    };
    let shift = usize::from(mana);
    // A unit with more abilities of its own than one: an object more for
    // each after the first, after its first (c-SCA-1: the archer, 21 with
    // Aco2, Ashm and Ault, hub #14).
    // PROVISIONAL: where the extra ones go at the corpse's end is not read.
    let more = if std::ptr::eq(making, &UNIT) {
        // (Shadowmeld two: PROVISIONAL, which of the three takes the
        // second is not read.)
        let shadowmeld = state
            .data
            .units
            .get(&type_id)
            .is_some_and(|t| t.abilities.contains(&i32::from_be_bytes(*b"Ashm")));
        // Not for one trained (c-SEA-4: the archer of 115.599678, 20).
        // PROVISIONAL: read on one trained archer.
        let shadowmeld = shadowmeld && !state.table.training_made;
        // A trained Undead unit has one more than one made at the map's start
        // (c-SEA-1: acolytes 10269 at 15.100 and 10076 at 32.433, 26
        // before the computer player's tail; ghoul 10641 at 79.429451, 22).
        // PROVISIONAL: what the extra object is was not read.
        let trained = state.table.training_made
            && state
                .data
                .units
                .get(&type_id)
                .is_some_and(|t| t.race == "undead");
        match read_body(state, type_id) {
            // A Graveyard: one for its third ability and four for each corpse
            // (`graveyard_corpses`).
            Some(total) => {
                let corpses = graveyard_corpses(state, type_id);
                let graveyard = if corpses > 0 {
                    own_abilities(state, type_id).saturating_sub(2) + 4 * corpses
                } else {
                    0
                };
                total.saturating_sub(UNIT.count) + usize::from(trained) + graveyard
            }
            None => {
                // A trained one has the area part of its weapon too (c-SEA-4: 115580 of
                // Huntress 41796 at 287.598450, whose glaive bounces).
                // PROVISIONAL: read for `mbounce` on a trained unit only.
                let area = state.table.training_made
                    && state
                        .data
                        .units
                        .get(&type_id)
                        .and_then(|t| t.weapon.as_ref())
                        .is_some_and(|w| w.area_part);
                own_abilities(state, type_id).saturating_sub(1)
                    + usize::from(shadowmeld)
                    + usize::from(area)
            }
        }
    } else if state.table.training_made
        && crate::data::is_hero(type_id)
        && state
            .data
            .units
            .get(&type_id)
            .is_some_and(|t| t.race == "undead")
    {
        // So has a trained Undead hero (c-SEA-4: the Crypt Lord at
        // 154.428558, 25 with its blight regeneration's ability, modifier
        // and threshold listener).
        // PROVISIONAL: read on this one.
        1
    } else {
        0
    };
    // An Undead item shop its AI builds has four more, two of them let go last at the
    // construction's start (c-SEA-4: the Tomb of Relics 39331, 110874 .. at 274.337189,
    // 110882 its own, 110890 of the computer player's tail).
    // PROVISIONAL: read on this one; what they are is not read.
    let shop = state.table.ai_constructing
        && state
            .data
            .units
            .get(&type_id)
            .is_some_and(|t| t.building && t.sells_items);
    let more = more + if shop { 4 } else { 0 };
    let at = |k: usize| {
        let k = if k >= 15 { k + more } else { k };
        let hero = if k >= 22 { k + extra } else { k };
        let hero = if k >= 13 { hero - fewer } else { hero };
        let k = if hero >= 12 { hero + shift } else { hero };
        if k >= 14 + shift { k + parts.len() } else { k }
    };
    let count =
        building.map_or(neutral.unwrap_or(making.count), |b| b.0) + shift + parts.len() + extra
            - fewer
            + more;
    // A gold mine made close to another takes one fewer, its last (c-SCI-1:
    // 500 away 22, 1100 away 23, hub #15).
    // PROVISIONAL: the distance limit (here 1000) is not read.
    let count = count - usize::from(std::ptr::eq(making, &GOLD_MINE) && mine_near(state, h));
    let tick = state.table.now;
    // One trained at night whose life regenerates only then has its night
    // regeneration as well, kept as those of the dusk are (c-SEA-4: archer
    // 39111 at 213.596451, wisp 42666 at 213.598969, one more each than by day).
    // It is the second, after the unit's place (SPEC-0024, "Units").
    let by_night = state.night
        && state.table.training_made
        && state
            .data
            .units
            .get(&type_id)
            .is_some_and(|t| !t.building && t.regen_type == crate::data::RegenType::Night);
    let mut entries = state
        .table
        .take_n(tick, count + usize::from(by_night), "map start: unit");
    if shop {
        state.table.ai_shop_parts = entries.get(17).copied().into_iter().collect();
    }
    if by_night {
        let rate = entries.remove(1);
        night_part_kept(state, h, rate);
    }
    // (The autocast's first: c-SBK-1, 928.)
    for (i, _) in parts.iter().enumerate().filter(|(_, p)| p.0 == 3) {
        state
            .table
            .defer(entries[14 + shift + i], "map start: autocast");
    }
    // A creep that can sleep re-checks its abilities as its sleep ability
    // is added, its mana set: each cost watch that turns true there (the
    // mana reaching the cost less 0.1) is let go 0.0001 s later, ahead of
    // the creation's (c-SCC-1: the nrvi's Frost Nova watch 1689, the nwna's
    // War Stomp 3270; the ngh1, without the sleep ability, keeps its
    // Possession watch; a watch of no cost starts true and stays; hub #15).
    // PROVISIONAL: read in the map's loading; >= is not read.
    let loading = state.ticks == 0;
    let sleeps = creep && state.data.units.get(&type_id).is_some_and(|t| t.can_sleep);
    let mana_now = state
        .unit(Some(h))
        .map_or(f32::MAX, |u| f32::from_bits(u.mana.value()));
    let let_go: Vec<usize> = parts
        .iter()
        .enumerate()
        .filter(|&(i, p)| {
            loading
                && sleeps
                && (spell_watches.contains(&i)
                    || p.1.is_some_and(|c| c > 0 && mana_now >= c as f32 - 0.1))
        })
        .map(|(i, _)| i)
        .collect();
    // The last first (c-SCC-1: the nwns's 3468, then 3466).
    for &i in let_go.iter().rev() {
        state
            .table
            .defer(entries[14 + shift + i], "unit state: limit watch");
    }
    if !state.table.ai_constructing
        && !state.table.ai_wisp_constructing
        && !state.table.ai_ancient_constructing
    {
        for &k in making.deferred {
            state.table.defer(entries[at(k)], "map start: unit");
        }
    }
    if neutral.is_some() {
        state.table.defer(entries[count - 1], "map start: unit");
        state.table.defer(entries[count - 2], "map start: unit");
    }
    let mut pending_dispel = Vec::new();
    if let Some((count, at, after)) = building {
        // A rooting building's L goes first (c-SCC-1: the tree of life's 22,
        // then its pair; `building_layout`).
        if after == -2.0 && !state.table.ai_ancient_constructing {
            state.table.defer(entries[at + 3], "map start: unit");
        }
        if !state.table.ai_wisp_constructing && !state.table.ai_ancient_constructing {
            state.table.defer(entries[count - 1], "map start: unit");
            state.table.defer(entries[count - 2], "map start: unit");
        }
        // A building under construction dispels from its completion
        // (`construction_finished`; c-SBZ-1: the farm, hub #13).
        if after == -2.0 && state.table.ai_ancient_constructing {
            // An Ancient started by a wisp frees its parts at its start
            // (`construction_rest`).
        } else if after == -2.0 {
            // A rooted building frees five of its parts 1.2 s on (c-SCC-1:
            // the tree of life's 27, 28, 26, 25, 24 at 1.200099).
            // PROVISIONAL: what they are is not read; read once.
            let end = ow3_math::add(state.timers.time(), 1.2f32.to_bits());
            for k in [27, 28, 26, 25, 24] {
                state
                    .table
                    .free_at_q(end, entries[k], "building: rooted parts");
            }
        } else if after < 0.0 {
            // Its blight's three are kept (`building_layout`).
        } else if std::mem::take(&mut state.table.constructing) {
            pending_dispel = DISPEL_PARTS.map(|k| entries[at + k]).to_vec();
        } else {
            let end = ow3_math::add(state.timers.time(), after.to_bits());
            for k in DISPEL_PARTS {
                state
                    .table
                    .free_at_q(end, entries[at + k], "building: dispel");
            }
        }
    }
    // A computer's tail after the building's pair (c-SCC-1: the great hall's
    // 11007, 11006, then its tail; hub #15).
    computer_tail(state, h, owner, type_id, building.is_some());
    if state.table.ai_other_constructing
        && state
            .data
            .units
            .get(&type_id)
            .is_some_and(|t| t.sells_items)
    {
        // So do two parts of an item shop (c-SEA-4: the Voodoo Lounge's 93842,
        // 93838 at 222.431580).
        // PROVISIONAL: read on this one.
        for k in [26, 22] {
            if let Some(&entry) = entries.get(k) {
                state.table.defer(entry, "map start: shop");
            }
        }
    }
    if burrow && state.table.ai_other_constructing {
        // They leave after the computer tail, in reverse layout order.
        state
            .table
            .defer(entries[25], "Orc Burrow: start threshold");
        state
            .table
            .defer(entries[23], "Orc Burrow: start threshold");
    }
    let death: Vec<u32> = making.death.iter().map(|&k| entries[at(k)]).collect();
    let death_mana = mana.then(|| entries[12]);
    let (mut death_first, mut death_late) = (Vec::new(), Vec::new());
    let mut watches = Vec::new();
    // A watch starts on the side of its cost the unit's mana is on (c-SCC-1:
    // the nwna and nwns at 0 make no watch at the start of play, hub #15).
    for (i, &(dies, cost)) in parts.iter().enumerate() {
        if let_go.contains(&i) {
            continue;
        }
        let e = entries[14 + shift + i];
        match dies {
            1 => death_first.push(e),
            2 => death_late.push(e),
            _ => {}
        }
        if let Some(c) = cost {
            watches.push((c, e, mana_now >= c as f32));
        }
    }
    let id = [entries[0], state.table.creation_of(entries[0])];
    let undead = state
        .data
        .units
        .get(&type_id)
        .is_some_and(|t| t.race.eq_ignore_ascii_case("undead") && !t.building);
    let trained_unit = state.table.training_made;
    let own_list: Vec<[u8; 4]> = state.data.units.get(&type_id).map_or(Vec::new(), |t| {
        t.abilities
            .iter()
            .map(|&a| ability_code(state, a))
            .collect()
    });
    let wisp = state.data.units.get(&type_id).is_some_and(|t| {
        t.abilities
            .iter()
            .any(|&a| ability_code(state, a) == *b"Awha")
    });
    // A computer's hero learns its first ability within its making (the
    // tail above): the parts of it stay (c-SEA-4: the Blood Mage's Flame
    // Strike watch 64940 of 118.763168, fired at 191.959854).
    let learned = if crate::data::is_hero(type_id) {
        entries_of_skills(state, h)
    } else {
        UnitEntries::default()
    };
    watches.extend(learned.mana_watches);
    death_first.extend(learned.death_first);
    death_late.extend(learned.death_late);
    if let Some(Object::Unit(u)) = state.objects.get_mut(&h) {
        u.entries = UnitEntries {
            id: Some(id),
            death,
            // (c-SEA-4: 57007 of peon 42019, made 56989 .. 57010, freed at
            // 243.707336.)
            place_part: super::burrow::is_peon(type_id).then(|| entries[count - 4]),
            computer_kept: std::mem::take(&mut state.table.computer_kept),
            walk_ready: state.table.wood_walk_ready.contains_key(&h),
            walk: state
                .table
                .wood_walk_ready
                .get(&h)
                .map(|w| w.0.clone())
                .unwrap_or_default(),
            stale: state
                .table
                .wood_walk_ready
                .get(&h)
                .map(|w| w.1.clone())
                .unwrap_or_default(),
            order: state
                .table
                .wood_walk_ready
                .remove(&h)
                .map(|w| w.2)
                .unwrap_or_default(),
            finish_effect: if building.is_some()
                && (state.table.ai_other_constructing
                    || state.table.ai_wisp_constructing
                    // (c-SEA-4: the Hunter's Hall's 75095 .. 75099 at
                    // 221.159225.)
                    || state.table.ai_hall_constructing
                    || state.table.ai_ancient_constructing)
            {
                // A supply building's are one record earlier (c-SEA-1: the Moon
                // Well's 14616 .. 14620 at 68.795403, the first Orc Burrow's
                // 14801 .. 14805 at 70.1, read by the free list at 76.416214).
                // PROVISIONAL: why is not read.
                let supply = state
                    .data
                    .units
                    .get(&type_id)
                    .is_some_and(|t| t.food_made > 0);
                // An Ancient's are its 18th to 22nd (c-SEA-1: the Ancient of
                // War's 16378 .. 16382 at 94.001549).
                let first = if state.table.ai_ancient_constructing {
                    18
                } else if supply {
                    15
                } else {
                    16
                };
                entries[first..first + 5].to_vec()
            } else {
                Vec::new()
            },
            death_first,
            death_late,
            death_mana,
            mana_watches: watches,
            watch_checks: learned.watch_checks,
            watch_base: learned.watch_base,
            // The two records observed leaving and returning around a wisp's
            // arrival at an entangled mine (c-SEA-1, hub #15).
            wisp_arrival: if wisp {
                vec![entries[17], entries[15]]
            } else {
                Vec::new()
            },
            corpse: {
                let mut corpse: Vec<u32> = making.corpse.iter().map(|&k| entries[at(k)]).collect();
                if let Some(i) = corpse
                    .iter()
                    .position(|&e| e == entries[14])
                    .filter(|_| more > 0)
                {
                    let extra: Vec<u32> = (15..15 + more).rev().map(|k| entries[k]).collect();
                    corpse.splice(i..i, extra);
                }
                corpse
            },
            level: making.level.iter().map(|&k| entries[at(k)]).collect(),
            camp: std::ptr::eq(making, &CAMP_CREEP),
            dispel: pending_dispel,
            wisp_made: if wisp { entries.clone() } else { Vec::new() },
            made: if std::ptr::eq(making, &BUILDING) {
                entries.clone()
            } else {
                Vec::new()
            },
            // A gold mine's three w, freed when it is entangled or blighted
            // (c-SCC-1: 779 .. 781 at call 3190, hub #15).
            removal: if creep && (std::ptr::eq(making, &CREEP) || std::ptr::eq(making, &CAMP_CREEP))
            {
                // A creep's tail at its removal (c-SCO-1, hub #15): group A
                // its auras' r, its kept pair, its auras' held objects (the
                // last first), its watches (the last spell first), its R, a
                // mana R and its L; group B its plain objects from the last
                // down (its abilities', its sleep ability's, its two basic
                // ones), then its first set as 8 7 6 5 4 9 2 3 1 0.
                // A camp creep's group object stays (c-SCC-1: the ngh1 of call 837).
                // PROVISIONAL: a type's last r is not made.
                let camp = std::ptr::eq(making, &CAMP_CREEP);
                let part = |i: usize| entries[14 + shift + i];
                let pick = |role: u8| -> Vec<u32> {
                    roles
                        .iter()
                        .enumerate()
                        .filter(|&(i, &r)| r == role && !let_go.contains(&i))
                        .map(|(i, _)| part(i))
                        .collect()
                };
                let pair = if camp { [18, 19] } else { [17, 18] };
                // A creep that cannot sleep has no sleep ability's object: what we
                // lay out there is its last watch, and a one-part watch
                // (Possession's) its ability's object (c-SCC-1: the ngh1's 15 a,
                // 16 L; hub #15).
                // PROVISIONAL: read on the ngh1.
                let sleeps = state.data.units.get(&type_id).is_some_and(|t| t.can_sleep);
                let one_part: Vec<u32> = if sleeps {
                    Vec::new()
                } else {
                    roles
                        .iter()
                        .enumerate()
                        .filter(|&(i, &r)| {
                            r == 3 && parts[i].0 == 2 && (i == 0 || roles[i - 1] != 0)
                        })
                        .map(|(i, _)| part(i))
                        .collect()
                };
                let mut a: Vec<u32> = pick(1);
                a.extend(pair.map(|k| entries[at(k)]));
                a.extend(pick(2).into_iter().rev());
                let mut watches: Vec<u32> = pick(3)
                    .into_iter()
                    .filter(|e| !one_part.contains(e))
                    .collect();
                if !sleeps && !one_part.is_empty() {
                    watches.push(entries[at(14)]);
                }
                a.extend(watches.into_iter().rev());
                a.push(entries[10]);
                if mana {
                    a.push(entries[12]);
                }
                a.push(entries[11]);
                let mut b: Vec<u32> = pick(0);
                b.extend(pick(4));
                b.extend(one_part.iter().copied());
                b.extend([12, 13].map(|k| entries[at(k)]));
                if sleeps || one_part.is_empty() {
                    b.push(entries[at(14)]);
                }
                b.sort_by_key(|e| std::cmp::Reverse(entries.iter().position(|x| x == e)));
                b.extend([8, 7, 6, 5, 4, 9, 2, 3, 1, 0].map(|k| entries[k]));
                (a, b)
            } else if std::ptr::eq(making, &GOLD_MINE) {
                // A gold mine's: A its 10, B its 19 .. 14 and its first set
                // (c-SCC-1: the Undead's mine at call 3104, hub #15).
                (
                    vec![entries[10]],
                    [19, 18, 17, 16, 15, 14, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0]
                        .map(|k| entries[k])
                        .to_vec(),
                )
            } else {
                (Vec::new(), Vec::new())
            },
            mine_w: if std::ptr::eq(making, &GOLD_MINE) {
                entries[11..14].to_vec()
            } else {
                Vec::new()
            },
            attack_ability: if std::ptr::eq(making, &PEASANT) {
                Some(entries[15])
            } else if std::ptr::eq(making, &GOLD_MINE) || type_id == i32::from_be_bytes(*b"htow") {
                None
            } else {
                Some(entries[at(13)])
            },
            ..UnitEntries::default()
        };
        // An Undead unit made on blight holds the rate of its blight
        // regeneration as its twelfth (SPEC-0013; c-SEA-4: ghoul 33702's 64626
        // of 117.428566, the Crypt Lord's 73497 of 154.428558).
        if u.blight_regen_active && undead && entries.len() > at(11) {
            u.entries.blight_rate = Some(entries[at(11)]);
        }
        // An Undead unit's blight regeneration comes before its life alarm: the ability stays
        // with the corpse, its running part is there for one trained on blight only
        // (SPEC-0024, "Frees at a death"; c-SEA-4: ghoul 42460, beetle 39552).
        // PROVISIONAL: read on trained ghouls and a beetle, units without mana.
        let plain = std::ptr::eq(making, &UNDEAD_PLAIN);
        if undead && !mana && (plain || (trained_unit && std::ptr::eq(making, &UNIT))) {
            let alarm = if plain { 11 } else { 12 };
            let cannibalize = own_list
                .iter()
                .position(|&code| code == *b"Acan")
                .filter(|_| !plain)
                .map(|i| alarm + 4 + i);
            u.entries.meal_alarm = cannibalize.map(|k| entries[k]);
            u.entries.death = vec![entries[alarm]];
            u.entries.corpse = (alarm + 1..entries.len() - 2)
                .rev()
                .filter(|&k| Some(k) != cannibalize)
                .chain([10, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0])
                .map(|k| entries[k])
                .collect();
        }
        // A creep's corpse ends with the same set, its abilities' objects in it and its camp's
        // object left (c-SEA-4: 36804, 36802 .. 36788 of murloc 36788 at 288.598785, 36736
        // .. 36720 of 36720 at 295.418640).
        if std::ptr::eq(making, &CREEP) || std::ptr::eq(making, &CAMP_CREEP) {
            u.entries.corpse = u.entries.removal.1.clone();
        }
    }
}

/// Hero `h` changed its level: the parts of its state that hold the level
/// are made anew and the old ones freed 0.0001 s later (c-SAK-1: the
/// `SetHeroXP` of the map start replaced the parts each hero was made
/// with, the level-up at 30.26 s those of `SetHeroXP`).
pub(super) fn level_changed(state: &mut super::State, h: u32) {
    watches_rescheduled(state, h);
    let tick = state.table.now;
    let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) else {
        return;
    };
    let old = std::mem::take(&mut u.entries.level);
    if old.is_empty() {
        return;
    }
    for e in old {
        state.table.defer(e, "hero level");
    }
    let new = state.table.take_n(tick, 2, "hero level");
    if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
        u.entries.level = new;
    }
}

/// The map's init ends (before the first tick): the time-of-day clock's
/// rate part and its watch, kept (c-SCC-1: 11988 R, 11989 L at call 3245,
/// hub #15).
///
/// PROVISIONAL: tied to the clock by the analyst's reading of its code
/// path; when they go is not read.
pub(super) fn play_started(state: &mut super::State) {
    let tick = state.table.now;
    let r = state.table.take(tick, "time of day: rate part");
    let l = state.table.take(tick, "time of day: watch");
    // They are the clock's parts, as a setting's (`time_of_day_set`).
    state.table.day.extend([r, l]);
}

/// The time of day is set from `old` to `new` hours (SPEC-0017): when that
/// crosses 6.0 or 18.0, after its triggers' events it gets 3 new watches and its old parts are freed 0.0001 s
/// later (c-SAK-1: SetTimeOfDay at the map start, the day standing
/// still, so no new rate part).
///
/// PROVISIONAL: read with the clock suspended right after; a running
/// clock may make a rate part as well.
pub(super) fn time_of_day_set(state: &mut super::State, tick: u64, old: u32, new: u32) {
    // Only a change across a watched hour (dawn or dusk) makes them; else
    // the last old part goes alone (hub #14: c-SCA-1, 0.05 -> 0.0, freed
    // only 819 0.0001 s later).
    // PROVISIONAL: the watched hours inferred from two cases; whether that
    // part goes with the setting or with SuspendTimeOfDay is not read.
    let crosses = [6.0f32, 18.0]
        .iter()
        .any(|&w| (f32::from_bits(old) < w) != (f32::from_bits(new) < w));
    if !crosses {
        if let Some(e) = state.table.day.pop() {
            state.table.defer(e, "time of day");
        }
        return;
    }
    // (The event objects are its triggers', taken before.) The clock's own
    // watches, three at night's end before the units and at its start one
    // before them and one after, and every unit's
    // parts one unit after another: a rate part, a nightcrawler's second
    // and its watch, and at night's end a watch for each spell with a
    // mana cost and an Ensnare's r (c-SCT-1, c-SCU-1, c-SCW-1, SPEC-0017).
    let to_day = (6.0..18.0).contains(&f32::from_bits(new));
    let mut new_parts = state
        .table
        .take_n(tick, if to_day { 3 } else { 1 }, "time of day");
    let units = state.units.clone();
    for h in units.into_iter().rev() {
        let Some(type_id) = state.unit(Some(h)).map(|u| u.type_id) else {
            continue;
        };
        let (night, watches, ensnare) = day_parts(state, type_id);
        let mut kinds: Vec<&'static str> = vec!["unit state: rate part"];
        if night {
            kinds.push("unit state: rate part");
        }
        if to_day {
            kinds.extend(std::iter::repeat_n("unit state: limit watch", watches));
            if ensnare {
                kinds.push("unit state: other");
            }
        }
        if night {
            kinds.push("unit state: limit watch");
        }
        let (mut own, mut rest) = (Vec::new(), Vec::new());
        let last = kinds.len() - 1;
        // At day a nightcrawler's Shadowmeld fades, 1 to 0 at 0.4 a second:
        // its second rate part and its watch go when that ends, 2.5 s on
        // (c-SCC-1: the 24 nmrm's pairs at 2.500100, hub #15).
        let fade = (night && to_day).then(|| ow3_math::add(state.timers.time(), 2.5f32.to_bits()));
        for (i, kind) in kinds.into_iter().enumerate() {
            let e = state.table.take(tick, kind);
            new_parts.push(e);
            if let Some(end) = fade
                && (i == 1 || i == last)
            {
                state.table.free_at_q(end, e, "shadowmeld: fade");
                continue;
            }
            if i == 0 {
                let end = ow3_math::add(state.timers.time(), 3.0f32.to_bits());
                state.table.day_rates.push((end, h, e));
            }
            if kind == "unit state: limit watch" {
                own.push(e);
            } else {
                rest.push(e);
            }
        }
        // Each watch of a spell with a cost is the unit's watch of that cost
        // from now: checked while the mana is below it (c-SEA-1: the nwna
        // 3324 and 3254, their mana set to 0, replace their War Stomp
        // watches 10535 and 10538 at 60.070202 as it reaches 90).
        if to_day {
            let mana = state
                .unit(Some(h))
                .map_or(f32::MAX, |u| f32::from_bits(u.mana.value()));
            let costs = day_watch_costs(state, type_id);
            // The records of the costed watches go to the costs from the
            // lowest (c-SEA-1: the nwns' Roar, 100, has the first, 10185,
            // Rejuvenation, 125, the second, though `abilList` is ACrj,
            // ACro). PROVISIONAL: read on this one creep type.
            let mut costed: Vec<(i32, u32)> = costs
                .iter()
                .zip(&own)
                .filter(|&(&cost, _)| cost > 0)
                .map(|(&cost, &watch)| (cost, watch))
                .collect();
            let mut records: Vec<u32> = costed.iter().map(|c| c.1).collect();
            records.sort_by_key(|&e| state.table.creation_of(e));
            costed.sort_by_key(|c| c.0);
            for (c, e) in costed.iter_mut().zip(records) {
                c.1 = e;
            }
            let mut below = Vec::new();
            if let Some(e) = entries(state, h) {
                for &(cost, watch) in &costed {
                    let above = mana >= cost as f32;
                    e.mana_watches.push((cost, watch, above));
                    if !above {
                        below.push(watch);
                    }
                }
            }
            for watch in below {
                watch_scheduled(state, h, watch);
            }
        }
        state.table.day_of.insert(h, (own, rest));
    }
    if !to_day {
        new_parts.push(state.table.take(tick, "time of day"));
    }
    for e in std::mem::replace(&mut state.table.day, new_parts) {
        state.table.defer(e, "time of day");
    }
}

/// A unit type's parts at a change of the hour: whether it has an ability
/// of the night (Shadowmeld), how many spells with a mana cost it has (each
/// a watch at night's end; Possession and Reincarnation none), and whether
/// it has Ensnare (c-SCW-1, hub #15).
/// PROVISIONAL: the attribution to these abilities is read from IceCrown's
/// types.
/// The running clock brings the night (SPEC-0017, "Day and night for the
/// units"; c-SEA-4 at 200.199966, 87410 .. 87871): the clock's two alarms of
/// the day give way to one, then each unit, the newest first, takes a change
/// of its sight (gone 3.0 s on), one of its night regeneration (kept), and an
/// idle one that hides at night two more (gone 2.5 s on). The watches of the
/// creeps `asleep` go 0.0001 s later, after the clock's.
/// PROVISIONAL: the hiding itself is not done, nor the records of a dawn.
pub(super) fn night_fell(state: &mut super::State, asleep: &[u32]) {
    let tick = state.table.now;
    let now = state.timers.time();
    let sight_end = ow3_math::add(now, 3.0f32.to_bits());
    let hide_end = ow3_math::add(now, 2.5f32.to_bits());
    let alarm = state.table.take(tick, "night: clock alarm");
    // The day's are the last two of the clock's three (c-SEA-4: 41346, 41347).
    let mut gone: Vec<u32> = Vec::new();
    if state.table.day.len() >= 3 {
        gone.extend(state.table.day.drain(1..3));
    }
    state.table.day.insert(0, alarm);
    for h in state.units.clone().into_iter().rev() {
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        let type_id = u.type_id;
        let done = u.alive && u.construction.is_none();
        let idle = done
            && u.attack.is_none()
            && u.casting.is_none()
            && u.movement.is_none_or(|m| !m.ordered());
        let regenerates = done
            && (type_id == super::widgets::MOON_WELL
                || state
                    .data
                    .units
                    .get(&type_id)
                    .is_some_and(|t| t.regen_type == crate::data::RegenType::Night));
        let hides = idle && day_parts(state, type_id).0;
        let sight = state.table.take(tick, "night: sight change");
        state.table.day_rates.push((sight_end, h, sight));
        let mut parts = vec![sight];
        if regenerates {
            parts.push(state.table.take(tick, "night: regeneration"));
        }
        if hides {
            for e in state.table.take_n(tick, 2, "night: hiding") {
                state.table.free_at_q(hide_end, e, "night: hiding");
            }
        }
        // The gold mine a haunted one holds is a unit of its own, made just
        // before it (c-SEA-4: 42747 in 42760, 87531 after 87530).
        if type_id == i32::from_be_bytes(*b"ugol") {
            let held = state.table.take(tick, "night: sight change");
            state.table.day_rates.push((sight_end, h, held));
            parts.push(held);
        }
        state.table.day.extend(parts.iter().copied());
        state.table.day_of.entry(h).or_default().1.extend(parts);
    }
    for &h in asleep {
        let Some((own, rest)) = state.table.day_of.get_mut(&h) else {
            continue;
        };
        // Its spells' mana watches and an Ensnare's range watch, not the
        // sight change just made (the last).
        let sight = rest.pop();
        let mut watches = std::mem::take(own);
        watches.append(rest);
        rest.extend(sight);
        watches.sort_by_key(|&e| state.table.creation_of(e));
        if let Some(e) = entries(state, h) {
            e.mana_watches.retain(|w| !watches.contains(&w.1));
            e.watch_checks.retain(|w| !watches.contains(&w.0));
        }
        state.table.day.retain(|e| !watches.contains(e));
        gone.extend(watches);
    }
    for e in gone {
        state.table.defer(e, "night: watch");
    }
}

/// Creep `h` wakes: the watches that went when it fell asleep are made again,
/// one on the mana of each spell and an Ensnare's on the units in range
/// (SPEC-0030, "What a woken camp does"; c-SEA-4: 93080, 93081 of 35710).
pub(super) fn creep_woken(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let Some((type_id, mana)) = state
        .unit(Some(h))
        .map(|u| (u.type_id, f32::from_bits(u.mana.value())))
    else {
        return;
    };
    if state
        .table
        .day_of
        .get(&h)
        .is_some_and(|(own, _)| !own.is_empty())
    {
        return;
    }
    let costs = day_watch_costs(state, type_id);
    let (_, count, ensnare) = day_parts(state, type_id);
    let own = state.table.take_n(tick, count, "unit state: limit watch");
    let rest = ensnare.then(|| state.table.take(tick, "unit state: other"));
    for (&cost, &watch) in costs.iter().zip(&own).filter(|c| *c.0 > 0) {
        let above = mana >= cost as f32;
        if let Some(e) = entries(state, h) {
            e.mana_watches.push((cost, watch, above));
        }
        if !above {
            watch_scheduled(state, h, watch);
        }
    }
    let day = state.table.day_of.entry(h).or_default();
    day.0 = own.clone();
    day.1.extend(rest);
    state.table.day.extend(own.into_iter().chain(rest));
}

/// The mana costs of unit type `type_id`'s spells that make a watch at
/// the change to day, in the order of `day_parts`.
fn day_watch_costs(state: &super::State, type_id: i32) -> Vec<i32> {
    let Some(t) = state.data.units.get(&type_id) else {
        return Vec::new();
    };
    let mut costs = Vec::new();
    for &a in &t.abilities {
        let code = ability_code(state, a);
        let cost = state
            .data
            .abilities
            .get(&a)
            .and_then(|d| d.per_level.first())
            .map_or(0, |l| l.cost);
        match &code {
            b"Ashm" | b"Apos" | b"ACrn" | b"AOre" => {}
            b"Aens" | b"Aweb" => costs.push(cost),
            _ if cost > 0 => costs.push(cost),
            _ => {}
        }
    }
    costs
}

fn day_parts(state: &super::State, type_id: i32) -> (bool, usize, bool) {
    let Some(t) = state.data.units.get(&type_id) else {
        return (false, 0, false);
    };
    let mut night = false;
    let mut watches = 0;
    let mut ensnare = false;
    for &a in &t.abilities {
        let code = ability_code(state, a);
        let cost = state
            .data
            .abilities
            .get(&a)
            .and_then(|d| d.per_level.first())
            .map_or(0, |l| l.cost);
        match &code {
            b"Ashm" => night = true,
            b"Aens" => {
                watches += 1;
                ensnare = true;
            }
            b"Aweb" => watches += 1,
            b"Apos" | b"ACrn" | b"AOre" => {}
            _ if cost > 0 => watches += 1,
            _ => {}
        }
    }
    (night, watches, ensnare)
}

/// The entries unit `h` has so far, taken from it: those of the abilities
/// it learned before the rest of its parts are stored.
fn entries_of_skills(state: &mut super::State, h: u32) -> UnitEntries {
    entries(state, h).map(std::mem::take).unwrap_or_default()
}

/// The entries of unit `h`, if it is one.
pub(super) fn entries(state: &mut super::State, h: u32) -> Option<&mut UnitEntries> {
    match state.objects.get_mut(&h) {
        Some(super::Object::Unit(u)) => Some(&mut u.entries),
        _ => None,
    }
}

/// The order of unit `h` ends: its objects are freed 0.0001 s later.
pub(super) fn order_ended(state: &mut super::State, h: u32) {
    order_ended_with(state, h, None);
}

/// `order_ended`; with `swing_end`, an attack whose swing is past its damage
/// point: the target's object goes now, the swing's at the end of its
/// backswing (c-SBS-1: the Archmage's 1406 at the ogre's invulnerability of
/// 7.97976, 1400 .. 1405 at 8.033432; hub #6).
pub(super) fn order_ended_with(state: &mut super::State, h: u32, swing_end: Option<u32>) {
    let old = entries(state, h).map(|e| {
        e.script_attack = false;
        // The objects of its attack on a target go first, then those of
        // its acquisition and of the order (c-SAK-1: the Mountain King's
        // new order at 2501).
        e.game_order = false;
        e.own_attack = false;
        e.group_walk = false;
        e.follow_walk = false;
        let mut old: Vec<u32> = Vec::new();
        // A reaction delay still running ends with it (c-SAK-1: 2701).
        old.extend(std::mem::take(&mut e.reaction));
        old.extend(e.current.take());
        old.extend(
            std::mem::take(&mut e.target_death)
                .into_iter()
                .map(|(_, o)| o),
        );
        old.extend(std::mem::take(&mut e.acquisition));
        old.extend(std::mem::take(&mut e.order));
        old.extend(std::mem::take(&mut e.site_move));
        old
    });
    // Those of an order lost with its target, still waiting for the
    // backswing's end, go with it (c-SBO-1: the Warden's 1430 .. 1426, 1424
    // at his new order of 10.5, in the backswing of his kill of 10.08).
    let ending = entries(state, h).map(|e| std::mem::take(&mut e.order_ending));
    let mut old = old;
    for (q, o) in ending.unwrap_or_default() {
        if let Some(k) = state
            .table
            .timed_q
            .iter()
            .position(|t| *t == (q, o, "attack: order end"))
        {
            state.table.timed_q.remove(k);
            if let Some(old) = old.as_mut() {
                old.push(o);
            }
        }
    }
    let old = old.unwrap_or_default();
    match (swing_end, old.split_first()) {
        (Some(q), Some((&first, rest))) => {
            state.table.defer(first, "order end");
            for &e in rest {
                state.table.free_at_q(q, e, "order end: swing");
            }
        }
        _ => {
            for e in old {
                state.table.defer(e, "order end");
            }
        }
    }
    // The last member of a group to end its order gives up the group's walk.
    if let Some(i) = state
        .table
        .group_walks
        .iter()
        .position(|(m, _)| m.contains(&h))
    {
        state.table.group_walks[i].0.retain(|&m| m != h);
        if state.table.group_walks[i].0.is_empty() {
            let (_, walk) = state.table.group_walks.remove(i);
            let own = entries(state, h).map(|e| std::mem::replace(&mut e.walk, walk));
            walk_dropped(state, h);
            if let (Some(e), Some(own)) = (entries(state, h), own) {
                e.walk = own;
            }
        }
    }
}

/// The objects of orders that came back after stuns whose timers end in
/// this tick go 0.0001 s later; `h`'s alone when given.
pub(super) fn order_back_freed(state: &mut super::State, h: Option<u32>) {
    let tick = state.ticks;
    let units: Vec<u32> = match h {
        Some(h) => vec![h],
        None => state.units.clone(),
    };
    for u in units {
        let due = entries(state, u).and_then(|e| {
            e.order_back.filter(|&(_, t)| t <= tick).map(|(o, _)| {
                e.order_back = None;
                o
            })
        });
        if let Some(o) = due {
            state.table.defer(o, "order back after a stun");
        }
    }
}

/// The order unit `h` gave up in this tick ends at the end of the tick:
/// its objects are freed 0.0001 s later.
pub(super) fn old_order_ended(state: &mut super::State, h: u32) {
    let old = entries(state, h).map(|e| std::mem::take(&mut e.old_order));
    for e in old.unwrap_or_default() {
        state.table.defer(e, "order end");
    }
}

/// Unit `h` takes an order of the game (c-SAK-1: a creep's return home at
/// 2565): the order and its record, the old order ends, 13 objects of the
/// move ability (the last 7 freed 0.0001 s later, from the last; the first
/// 6 when the order ends), a walk, and one more object; the order and that
/// object stay to the unit's death.
///
/// PROVISIONAL: read for a creep's return only.
pub(super) fn game_order(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    // Given before its stun's order has come back, it is the order that
    // comes back (`stuns_with`; c-SAK-1: the creep stunned by a bash, its
    // walk home back at 8952).
    if let Some(e) = entries(state, h)
        && e.stun_ticks.is_some()
    {
        e.stun_game_order = true;
        return;
    }
    let order = state.table.take(tick, "game order");
    let record = state.table.take(tick, "order record");
    // An order of the game before it goes: its extra object first, its
    // order after the old order's objects (c-SAK-1: 4017).
    let old = entries(state, h).map(|e| std::mem::take(&mut e.game_objects));
    let old = old.unwrap_or_default();
    if let Some(&extra) = old.get(1) {
        state.table.defer(extra, "game order: extra object");
    }
    state.table.defer(record, "order record");
    order_ended(state, h);
    if let Some(&k) = old.first() {
        state.table.defer(k, "game order");
    }
    // A player's unit sent home takes one fewer (c-SBV-1: footmen 6 and 7 at
    // 29.016130, 12; hub #9).
    // PROVISIONAL: which one it lacks is not read.
    let creep = state
        .unit(Some(h))
        .is_some_and(|u| u.owner == super::creeps::CREEPS);
    let n = if creep { 13 } else { 12 };
    let ability = state.table.take_n(tick, n, "move ability: order start");
    for &e in ability[6..].iter().rev() {
        state.table.defer(e, "move ability: order start");
    }
    walk_made_at_order(state, h);
    let extra = state.table.take(tick, "game order: extra object");
    if let Some(e) = entries(state, h) {
        e.order = ability[..6].iter().rev().copied().collect();
        e.game_order = true;
        e.game_objects = vec![order, extra];
    }
}

/// A unit the melee AI just trained is ordered to its captain (c-SEA-1:
/// ghoul 10641 at 79.429451, 21786 .. 21804): the AI's per-unit order and
/// its task, freed task first, 13 parts of the move, the last six freed,
/// the walk, and one more object kept.
///
/// PROVISIONAL: read on this one; when the kept ones go is not read.
pub(super) fn ai_captain_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "AI captain: order");
    let task = state.table.take(tick, "AI captain: task");
    let parts = state.table.take_n(tick, 13, "AI captain: move");
    let kept_parts = parts.len() - 6;
    // It is ordered again when its captain's range check finds it newly in
    // range at a whole second (`ai_captain_checks`).
    state.table.ai_captain_moves.push((u32::MAX, h));
    if let Some(owner) = state.unit(Some(h)).map(|u| u.owner) {
        state
            .table
            .captain_members
            .entry(owner)
            .or_default()
            .insert(0, h);
    }
    walk_made_at_order(state, h);
    // A hero that learned Searing Arrows has an order record more, freed
    // with the move's (c-SEA-1: the Priestess of the Moon's 27289, order
    // 852174 without a target, at 124.599960; the Blademaster's Mirror
    // Image none).
    // PROVISIONAL: read on this one; presumably its autocast.
    let arrows = state.unit(Some(h)).is_some_and(|u| {
        u.skills
            .iter()
            .any(|&(a, _)| &ability_code(state, a) == b"AHfa")
    });
    let autocast = arrows.then(|| state.table.take(tick, "AI captain: autocast order"));
    let made_kept = state.table.take(tick, "AI captain: kept");
    // The check of its Sentinel ability comes after it (c-SEA-4: 115618 of Huntress
    // 41796, every 0.5 s within 800).
    // PROVISIONAL: when it goes is not read.
    let sentinel = state.unit(Some(h)).is_some_and(|u| {
        state
            .data
            .units
            .get(&u.type_id)
            .is_some_and(|t| t.abilities.contains(&i32::from_be_bytes(*b"Aesn")))
    });
    if sentinel {
        state.table.take(tick, "AI captain: Sentinel check");
    }
    state.table.defer(task, "AI captain: task");
    state.table.defer(order, "AI captain: order");
    for &e in parts[kept_parts..].iter().rev() {
        state.table.defer(e, "AI captain: move");
    }
    if let Some(e) = autocast {
        state.table.defer(e, "AI captain: autocast order");
    }
    if let Some(e) = entries(state, h) {
        e.made_kept = Some(made_kept);
        e.order = parts[..kept_parts].iter().rev().copied().collect();
    }
}

/// The tag of the records a mine's payment replaces.
const PAYMENT_PAIR: &str = "paying mine: old payment pair";

/// The key of the attack captains among the captains' groups: the player's
/// own number plus this.
pub(super) const ATTACK_CAPTAIN: i32 = 1000;

/// The turn of a melee AI captain's own agent per check (c-SEA-4: 0.4 at
/// 107.034386 .. 107.154320).
const CAPTAIN_TURN: f32 = 0.4;

/// The captain whose group unit `h` is in: its player's attack captain
/// (`ATTACK_CAPTAIN` above its number) or its defense captain (the number).
pub(super) fn captain_key(state: &super::State, h: u32) -> Option<i32> {
    let owner = state.unit(Some(h))?.owner;
    let attack = state
        .table
        .captain_members
        .get(&(owner + ATTACK_CAPTAIN))
        .is_some_and(|m| m.contains(&h));
    Some(if attack {
        owner + ATTACK_CAPTAIN
    } else {
        owner
    })
}

/// Peon `h` goes into a burrow: its place part, given up.
pub(super) fn place_left(state: &mut super::State, h: u32) -> Option<u32> {
    entries(state, h).and_then(|e| e.place_part)
}

/// Peon `h` comes out of a burrow: its place part, made anew.
pub(super) fn place_taken(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let part = state.table.take(tick, "burrow: place part");
    if let Some(e) = entries(state, h) {
        let old = e.place_part.replace(part);
        // At its death it goes in the old one's turn.
        for entry in e.corpse.iter_mut().filter(|entry| Some(**entry) == old) {
            *entry = part;
        }
    }
}

/// Unit `h`'s order gives way to one with the kept records `kept`: the old
/// one's records, in the order they go.
pub(super) fn order_replaced(state: &mut super::State, h: u32, kept: Vec<u32>) -> Vec<u32> {
    entries(state, h)
        .map(|e| {
            let mut old: Vec<u32> = std::mem::take(&mut e.harvest_arrive)
                .into_iter()
                .rev()
                .collect();
            old.extend(std::mem::replace(&mut e.order, kept));
            old
        })
        .unwrap_or_default()
}

/// Unit `h` taken into its AI's assault group is ordered to the attack
/// captain (c-SEA-4: the Human Blood Mage and two footmen at 133.765869): a
/// record kept past its next order, the order's three, 13 parts and the
/// walk; the computer tail's last it kept (`ai_captain_arrived`), the
/// three in the order 1, 2, 0 and parts 12 .. 7 go 0.0001 s later, parts
/// 6 .. 0 with its next order.
/// PROVISIONAL: read on this one call; what the records are is not read.
pub(super) fn ai_assault_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    // Its old order's kept parts go after the captain's, the newest first,
    // its arrival's first (c-SEA-4: ghoul 42460's 73738 .. 73730 and ghoul
    // 33702's 74577 .. 74570 at 159.432587).
    let old_order: (Vec<u32>, Option<Vec<u32>>) = entries(state, h)
        .map(|e| {
            let mut old: Vec<u32> = std::mem::take(&mut e.harvest_arrive)
                .into_iter()
                .rev()
                .collect();
            let own = std::mem::take(&mut e.own_attack).then(|| {
                let deaths = std::mem::take(&mut e.target_death)
                    .into_iter()
                    .map(|(_, o)| o);
                e.current
                    .take()
                    .into_iter()
                    .chain(deaths)
                    .collect::<Vec<_>>()
            });
            old.extend(std::mem::take(&mut e.order));
            (old, own)
        })
        .unwrap_or_default();
    // An attack of its own goes from the last (c-SEA-4: ghoul 42830's 114486 .. 114480
    // at 289.429504).
    let (mut old_order, own) = old_order;
    if let Some(own) = own {
        old_order.extend(own);
        old_order.sort_by_key(|&e| std::cmp::Reverse(state.table.creation_of(e)));
    }
    let kept = state.table.take(tick, "AI assault: kept");
    // Its old captain's member record goes first (c-SEA-4: footman 43219's
    // 72636 of 151.763442 at 262.761932).
    let former = entries(state, h)
        .map(|e| {
            let former = std::mem::replace(&mut e.assault_kept, vec![kept]);
            // The first time the last of its computer tail stands for it (c-SEA-4:
            // footman 38346's 103479 at 262.761932).
            if former.is_empty() && e.computer_kept.len() > 2 {
                vec![e.computer_kept.remove(2)]
            } else {
                former
            }
        })
        .unwrap_or_default();
    // The own record of a home order goes before the rest (c-SEA-4: 107021, then
    // 107469 and 107014 .. 107007 of footman 43219).
    let mut old_order = old_order;
    let home = entries(state, h).and_then(|e| e.home_record.take());
    let home = (home.is_some() && home == old_order.first().copied()).then(|| old_order.remove(0));
    let head = state.table.take_n(tick, 3, "AI assault: order");
    let parts = state.table.take_n(tick, 13, "AI assault: move");
    walk_made_at_order(state, h);
    for e in former {
        state.table.defer(e, "AI assault: kept");
    }
    if let Some(kept) = entries(state, h).and_then(|e| e.guard_kept.take()) {
        state.table.defer(kept, "computer unit");
    }
    // One on its way to its defense captain gives up that order's records
    // around its first (c-SEA-4: archer 42659 at 141.599579, its order
    // 69223, then 70376, its search run 69214 .. 69210 and target 69208).
    let own = entries(state, h)
        .map(|e| std::mem::take(&mut e.captain_cleanup))
        .unwrap_or_default();
    // Those up to its order go first, also the computer tail before it
    // (c-SEA-4: footman 43219 at 151.763442, 72028 and its order 72453,
    // then 72638).
    let split = own.len().saturating_sub(6);
    for &e in &own[..split] {
        state.table.defer(e, "AI captain: given up");
    }
    if let Some(e) = home {
        state.table.defer(e, "AI assault: old order");
    }
    state.table.defer(head[1], "AI assault: order");
    // The tasks of a target taken in its captain's group (c-SEA-4: ghoul 42830's 117277 ..
    // 117275 at 292.428955).
    let tasks = entries(state, h)
        .map(|e| std::mem::take(&mut e.captain_tasks))
        .unwrap_or_default();
    for e in tasks.into_iter().rev() {
        state.table.defer(e, "AI captain: given up");
    }
    for &e in &own[split..] {
        state.table.defer(e, "AI captain: given up");
    }
    for e in old_order {
        state.table.defer(e, "AI assault: old order");
    }
    for e in [head[2], head[0]] {
        state.table.defer(e, "AI assault: order");
    }
    for &e in parts[7..].iter().rev() {
        state.table.defer(e, "AI assault: move");
    }
    if let Some(e) = entries(state, h) {
        e.order = parts[..7].iter().rev().copied().collect();
    }
    // Its walk to that captain goes at its visit in its next update, and
    // its defense group's kept object two updates on (c-SEA-4: archer
    // 42659's 69222, 69221 at 141.624527; the group's 69178 at 141.654465).
    // PROVISIONAL: read on this one.
    let walk = entries(state, h)
        .map(|e| std::mem::take(&mut e.captain_walk))
        .unwrap_or_default();
    // With the last member still on its way to it taken off, the group's walk,
    // kept since its other members arrived, goes at the next update and its
    // kept object an update later (c-SEA-4: archer 39111 at 217.596542, the
    // walk 91536, 91535 at 217.611511, 91506 at 217.641449).
    if walk.is_empty()
        && !own.is_empty()
        && let Some(o) = state.unit(Some(h)).map(|u| u.owner)
        && let Some(n) = state.table.captain_group_left.get(&o).copied()
    {
        if n > 1 {
            state.table.captain_group_left.insert(o, n - 1);
        } else {
            state.table.captain_group_left.remove(&o);
            let next = super::movement::next_update_tick(state);
            for e in state
                .table
                .captain_group_walks
                .remove(&o)
                .unwrap_or_default()
            {
                state.table.captain_group_walkers.remove(&e);
                state.table.late_frees.push((next, e));
                state.table.cluster_walks.push(e);
            }
            if let Some((_, kept)) = state.table.captain_group_late.remove(&o) {
                state.table.late_frees.push((next + 6, kept));
            }
        }
    }
    if !walk.is_empty() {
        let given = state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .map(|m| m.given);
        let next = state.unit(Some(h)).and_then(|u| u.movement).map_or_else(
            || super::movement::next_update_after(tick),
            |m| m.next_update,
        );
        // At the place of the movement it was made for (c-SEA-4: headhunter
        // 43593's 97673, 97672 at 235.279770, after peon 43277's 98247, 98246).
        if let Some(given) = given {
            for &w in &walk {
                state.table.walk_key.entry(w).or_insert(given);
            }
        }
        if let Some(e) = entries(state, h) {
            e.stale.extend(walk.into_iter().map(|w| (tick, w)));
            e.stale_update = Some(next);
        }
        let owner = state.unit(Some(h)).map(|u| u.owner);
        // A member ordered alone keeps its own (c-SEA-4: footman 43219's
        // 72436 at 151.823349).
        let alone = entries(state, h).and_then(|e| e.captain_late.take());
        if let Some(o) = owner
            && let Some((_, kept)) = state.table.captain_group_late.remove(&o)
        {
            state.table.late_frees.push((next + 6, kept));
        } else if let Some(kept) = alone {
            state.table.late_frees.push((next + 6, kept));
        }
    }
}

/// The units the melee AI ordered to their captain are ordered again to
/// the captain's place at the next whole second of the queue clock
/// (c-SEA-1: ghoul 10641, ordered at 79.429451, again at 80.004242 with
/// 21899 .. 21919, as the first ghoul's guard order at 1.0): an arrival of
/// three, the first freed at once, 17 more, the second freed at once, and
/// one kept; the 17's fourth, the old order's kept parts and the 17's
/// fifteenth to tenth 0.0001 s later; the old walk at the unit's visit, the
/// arrival's other two at the unit's next update.
///
/// PROVISIONAL: read on this one, the rule of whole seconds a guess; when
/// the kept ones go is not read.
///
/// The old orders' parts are given back to be freed by the caller.
pub(super) fn ai_captain_reorders(state: &mut super::State, next: u32) -> Vec<u32> {
    ai_captain_checks(state, next);
    let due: Vec<(u32, u32)> = state
        .table
        .ai_captain_moves
        .iter()
        .copied()
        .filter(|&(at, _)| f32::from_bits(at) <= f32::from_bits(next))
        .collect();
    if due.is_empty() {
        return Vec::new();
    }
    state
        .table
        .ai_captain_moves
        .retain(|&(at, _)| f32::from_bits(at) > f32::from_bits(next));
    let tick = state.table.now;
    // One group order per captain: its members in turn, the newest first
    // (SPEC-0027, "The captain's group order").
    let mut groups: Vec<(i32, Vec<(u32, u32)>)> = Vec::new();
    for (at, h) in due {
        let owner = captain_key(state, h).unwrap_or(-1);
        match groups.iter_mut().find(|(o, _)| *o == owner) {
            Some((_, g)) => g.push((at, h)),
            None => groups.push((owner, vec![(at, h)])),
        }
    }
    // The captains by their players (c-SEA-4: the Undead attack group of
    // 163.0, player 2, before Night Elf archer 40021's captain, player 3).
    // PROVISIONAL: the order of the range checks' timers is not read.
    groups.sort_by_key(|&(o, _)| o.rem_euclid(1000));
    // The frees of all of them after all their takes (c-SEA-1: the
    // Blademaster's and the Priestess's re-orders at 125.0, their frees at
    // 125.000099).
    let mut frees = Vec::new();
    for (key, mut group) in groups {
        // An attack group goes in the order its members joined, the last first
        // (c-SEA-4: footman 41519, footman 42667, the Blood Mage at 134.0).
        if key < ATTACK_CAPTAIN {
            group.sort_by_key(|&(_, h)| std::cmp::Reverse(h));
        }
        // A member already on this same move gets a fresh order record only,
        // after the others; its old one goes with the tick's frees (c-SEA-4:
        // ghoul 42460's 73690 at 155.0, 73356 freed, the Crypt Lord ordered
        // alone).
        // So does an attack group on its order in formation (c-SEA-4: the Orc
        // 91386 .. 91388 at 214.263474).
        // Its members walk to their own places there.
        let point = state
            .ai_captains
            .get(&key)
            .copied()
            .filter(|_| key < ATTACK_CAPTAIN);
        // A defense captain sent to an enemy at the base (`base::reported`).
        let sent = state
            .captain_goal_override
            .get(&key)
            .copied()
            .filter(|_| key < ATTACK_CAPTAIN);
        let formed = key >= ATTACK_CAPTAIN
            && state.table.captain_formations.contains_key(&key)
            && state.table.captain_formations.get(&key) == state.ai_attack_points.get(&key);
        let in_turn: Vec<u32> = group.iter().map(|&(_, h)| h).collect();
        let (same, fresh): (Vec<_>, Vec<_>) = group.into_iter().partition(|&(_, h)| {
            sent.or(point)
                .is_some_and(|p| super::movement::on_captain_move(state, h, p))
                || sent.is_some_and(|p| super::movement::on_group_order_near(state, h, p))
                || formed
                    && super::movement::on_group_move(state, h)
                    && !state.captain_walkers.contains_key(&h)
        });
        let group = fresh;
        let same: Vec<u32> = same.into_iter().map(|(_, h)| h).collect();
        let on_target = state
            .table
            .attack_targets
            .get(&key)
            .is_some_and(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
        // A captain that stands at its target makes its own walk last (SPEC-0027, "The
        // group step: walk first or members first"; c-SEA-4: 108938 .. 109003 at
        // 268.500000).
        let near = on_target && key >= ATTACK_CAPTAIN && captain_near(state, key);
        let ordered_at = group.first().map(|&(at, _)| at);
        // One on Cannibalize keeps the order waiting as one record, in the old
        // one's place, taken after the group's order record (c-SEA-4: ghoul
        // 42830's 88137 at 201.430161, 84861 freed first).
        // PROVISIONAL: all of them before the others, read on this one.
        // On a target of the captain it gets nothing (c-SEA-4: ghoul 42460 at 253.392105,
        // 254.429947 and 254.998764).
        // Nor does a hero on its Town Portal (c-SEA-4: the Blademaster at 268.500000).
        let (eaters, group): (Vec<_>, Vec<_>) = group.into_iter().partition(|&(_, h)| {
            state
                .unit(Some(h))
                .and_then(|u| u.casting)
                .is_some_and(|c| {
                    c.order_id == super::cast::CANNIBALIZE_ORDER
                        || on_target && c.order_id == super::portal::ORDER
                })
        });
        // That hero's walk of the order before goes with the others' (c-SEA-4: 105393 and
        // 105392 at 268.517181).
        for &(_, h) in eaters.iter().filter(|_| on_target) {
            let ports = state
                .unit(Some(h))
                .and_then(|u| u.casting)
                .is_some_and(|c| c.order_id == super::portal::ORDER);
            if !ports {
                continue;
            }
            let walk = entries(state, h)
                .map(|e| std::mem::take(&mut e.captain_walk))
                .unwrap_or_default();
            let next = super::movement::next_update_tick(state);
            for e in walk {
                state.table.late_frees.push((next, e));
                state.table.cluster_walks.push(e);
            }
        }
        // One that attacks keeps what it does and takes the one record, in its place
        // among the others (SPEC-0027, "An attacking member keeps what it does";
        // c-SEA-4: beetle 39552's 117258 at 292.200134, between ghoul 43329 and the
        // Crypt Lord). Each with the number of the members before it.
        let mut same = same;
        let mut busy: Vec<(usize, u32)> = Vec::new();
        let mut fresh = Vec::new();
        for (at, h) in group {
            if on_target && key >= ATTACK_CAPTAIN && attack_target_of(state, h).is_some() {
                busy.push((fresh.len(), h));
            } else {
                fresh.push((at, h));
            }
        }
        let group = fresh;
        if group.is_empty() {
            same.extend(busy.drain(..).map(|(_, h)| h));
        } else if key >= ATTACK_CAPTAIN {
            // So does one that keeps its place in the formation, next to one sent to the
            // captain unit, whose order is on no point (c-SEA-4: archer 40021 at
            // 308.000000, 123077 .. 123099).
            let place = |h: u32| in_turn.iter().position(|&m| m == h);
            for h in std::mem::take(&mut same) {
                let before = group.iter().filter(|&&(_, g)| place(g) < place(h)).count();
                busy.push((before, h));
            }
            busy.sort_by_key(|&(_, h)| place(h));
        }
        if (key >= ATTACK_CAPTAIN || sent.is_some()) && group.is_empty() && !same.is_empty() {
            captain_group_walk(state, key);
        }
        let n = group.len();
        let ordered: Vec<u32> = group.iter().map(|&(_, h)| h).collect();
        // On an attack target not all of an attack group is ready for, those
        // ready and the others make a walk request each (SPEC-0025,
        // "Clusters"; c-SEA-4: the Undead one at 217.500000, helpers 92220 and
        // 92221).
        let (ready, others): (Vec<u32>, Vec<u32>) = ordered
            .iter()
            .partition(|h| !on_target || state.table.captain_counted.contains(h));
        // The request of the group's first member is made first (c-SEA-4: beetle 43808's
        // record 103955, 103956 of beetle 39552 and the Crypt Lord, both counted, at
        // 253.392105).
        // PROVISIONAL: read on this one; at 217.500000 the first member is ready.
        let ready_first = ordered.first().is_none_or(|h| ready.contains(h));
        let ready_request = usize::from(!ready_first);
        let requests: Vec<Vec<u32>> = if ready_first {
            [ready, others]
        } else {
            [others, ready]
        }
        .into_iter()
        .filter(|r| !r.is_empty())
        .collect();
        // One request can split as well, by the paths between its members (c-SEA-4: the Night
        // Elf one of 296.000000, two walks 119041 .. 119044).
        // PROVISIONAL: for an attack group all of whose members are ready.
        let whole = key >= ATTACK_CAPTAIN
            && requests.len() == 1
            && n > 1
            && ordered
                .iter()
                .all(|h| state.table.captain_counted.contains(h));
        let split = requests.len() > 1
            || whole && super::movement::walk_clusters(state, &ordered, (90, 150)).len() > 1;
        let mut records: Vec<Option<u32>> = vec![None; requests.len()];
        let mut clusters: Vec<Vec<u32>> = Vec::new();
        let mut pairs: Vec<(u32, Vec<u32>)> = Vec::new();
        for (i, (at, h)) in group.into_iter().enumerate() {
            let first = i == 0;
            let request = requests.iter().position(|r| r.contains(&h)).unwrap_or(0);
            let last = requests[request].last() == Some(&h);
            // The first member: the arrival three (the first freed at once,
            // its entry taken again by one kept object), then the order
            // record, freed before the last member's order takes its entry.
            let mut arrival = Vec::new();
            let mut kept = None;
            if first {
                if !near {
                    arrival = state.table.take_n(tick, 3, "AI captain: arrival");
                    state.table.free(tick, arrival[0], "AI captain: arrival");
                }
                kept = Some(state.table.take(tick, "AI captain: kept"));
                for r in &mut records {
                    *r = Some(state.table.take(tick, "AI captain: order record"));
                }
                for &(_, h) in eaters.iter().filter(|_| !on_target) {
                    let waiting = state.table.take(tick, "captain: waiting order");
                    if let Some(e) = entries(state, h) {
                        frees.extend(e.order.pop());
                        e.order.push(waiting);
                    }
                }
                for &(_, h) in busy.iter().filter(|&&(n, _)| n == 0) {
                    frees.extend(captain_order_renewed(state, h));
                }
            }
            let target = state.table.take(tick, "AI captain: order target");
            let task = state.table.take(tick, "AI captain: task");
            // One with mana that is no real hero has a task less (SPEC-0027, "The AI move
            // (851988) of a member with mana"; c-SEA-4: image 37960 at 295.622498).
            // It keeps its own checks for enemies (`movement::move_checks_start`).
            let mana = !(on_target && key >= ATTACK_CAPTAIN)
                && state.unit(Some(h)).is_some_and(|u| {
                    f32::from_bits(u.mana.value()) > 0.0
                        && (u.illusion.is_some() || !crate::data::is_hero(u.type_id))
                });
            let run = state
                .table
                .take_n(tick, if mana { 10 } else { 11 }, "AI captain: search");
            // Only the last member takes a walk (c-SEA-2 119.0: the Blood
            // Mage, first of two, none; the footman, last, two).
            // PROVISIONAL: read on this one group of two.
            // A request makes its clusters then, a pair for each, kept with the
            // cluster's last member.
            let mut walk = Vec::new();
            if last && split {
                let limits = if request == ready_request {
                    (90, 150)
                } else {
                    (40, 60)
                };
                for c in super::movement::walk_clusters(state, &requests[request], limits) {
                    let pair = state.table.take_n(tick, 2, "AI captain: walk");
                    let of = c.last().copied().unwrap_or(h);
                    if of == h {
                        walk = pair;
                    } else {
                        if let Some(e) = entries(state, of) {
                            e.captain_walk = pair.iter().rev().copied().collect();
                            e.group_walk = false;
                        }
                        pairs.push((of, pair));
                    }
                    clusters.push(c);
                }
            } else if last {
                walk = state.table.take_n(tick, 2, "AI captain: walk");
            }
            if last && let Some(r) = records[request].take() {
                state.table.free(tick, r, "AI captain: order record");
            }
            let order = state.table.take(tick, "AI captain: order");
            // A walk of the order before still kept goes at the unit's next
            // update (c-SEA-4: ghoul 42460's 75749, 75748 of 162.431259 at
            // 163.010056, after the AttackMoveKill order of 163.0).
            let next = state.unit(Some(h)).and_then(|u| u.movement).map_or_else(
                || super::movement::next_update_after(tick),
                |m| m.next_update,
            );
            let worker = super::harvest::ghoul_lumber(state, h)
                || state
                    .unit(Some(h))
                    .and_then(|u| state.data.units.get(&u.type_id))
                    .is_some_and(|t| t.worker);
            let mut old_cleanup = Vec::new();
            let mut old_late = None;
            // What its next harvest order frees around its own (c-SEA-1: ghoul
            // 10641 at 82.099998: 21785, 21919, then 21910 .. 21906, 21904; its
            // walk 21918, 21917 in the next tick and 21902 at its next update).
            if let Some(e) = entries(state, h) {
                let old_walk = std::mem::take(&mut e.captain_walk);
                if !old_walk.is_empty() {
                    e.stale.extend(old_walk.into_iter().map(|w| (tick, w)));
                    e.stale_update = Some(next);
                }
                old_cleanup = std::mem::take(&mut e.captain_cleanup);
                // A fighter keeps that one (c-SEA-4: headhunter 40122's 113034 past
                // 304.224846).
                let tail = (worker && e.computer_kept.len() > 2).then(|| e.computer_kept.remove(2));
                e.captain_cleanup = tail
                    .into_iter()
                    .chain([order])
                    .chain(run[..5].iter().rev().copied())
                    .chain([target])
                    .collect();
                e.captain_walk = walk.iter().rev().copied().collect();
                old_late = std::mem::replace(&mut e.captain_late, if n > 1 { None } else { kept });
            }
            // The group record of an attack captain's order that walked one
            // member goes as that of a group of more (c-SEA-4: the Undead
            // 88135 of 201.430161, the Crypt Lord's, at 217.551636 after the
            // order of 217.500000).
            if (key >= ATTACK_CAPTAIN || sent.is_some())
                && let Some(old) = old_late
            {
                state.table.group_sweeps.push((old, 2));
            }
            // The kept object of a group of more goes with the arrival of a
            // member after the first (c-SEA-2: the Blood Mage's 32113 with
            // the footman's arrival at 121.161621, freed at 121.221588; not
            // with the mage's at 120.651).
            // PROVISIONAL: read on this one group.
            if n > 1
                && let Some(kept) = kept
                && let Some(owner) = captain_key(state, h)
            {
                // The group record of the order before, its walks replaced by
                // this one, goes at the sweep of the second update (c-SEA-4:
                // the Undead 74963 of 160.0 at 162.471176, after the
                // AttackMoveKill order of 162.431259).
                state.table.captain_group_ready.insert(
                    owner,
                    requests.get(ready_request).cloned().unwrap_or_default(),
                );
                state
                    .table
                    .captain_group_at
                    .insert(owner, (state.ticks, u32::MAX));
                if let Some((_, old)) = state.table.captain_group_late.insert(owner, (h, kept)) {
                    state.table.group_sweeps.push((old, 2));
                }
                state.table.captain_group_arrived.insert(owner, false);
                state.table.captain_group_left.insert(owner, n);
                // The walks of the order before still kept go at their units'
                // next updates (c-SEA-4: ghoul 42460's 75007, 75006 of 160.0
                // at 162.441238).
                let pending = state
                    .table
                    .captain_group_walks
                    .remove(&owner)
                    .unwrap_or_default();
                for e in pending {
                    let unit = state.table.captain_group_walkers.remove(&e);
                    if let Some(e2) = unit.and_then(|u| entries(state, u)) {
                        e2.stale.push((tick, e));
                    }
                }
            }
            let (mut old, old_walk, repeated) = entries(state, h)
                .map(|e| {
                    (
                        std::mem::take(&mut e.order),
                        std::mem::take(&mut e.walk),
                        e.home_record.take(),
                    )
                })
                .unwrap_or_default();
            // That of a home order given again before the task (c-SEA-4: footman
            // 43219's 93702, the task 94179, then 88385 .. 88378 at 223.763809).
            if repeated.is_some() && old.first() == repeated.as_ref() {
                frees.push(old.remove(0));
            }
            // The rest go from the last one made (c-SEA-4: footman 43219's 88385 .. 88378
            // of its move home at 223.763809, archer 40021's 122490 .. 122485 of its order
            // to the captain at 308.000099).
            old.sort_by_key(|&e| std::cmp::Reverse(state.table.creation_of(e)));
            // The record of a move away goes ahead of the task (c-SEA-4: hero 43647's
            // 123279, the task 123466, then 123269 .. 123262 at 308.984507).
            let away = entries(state, h).is_some_and(|e| std::mem::take(&mut e.flee_order));
            if away && old.len() == 8 && old_cleanup.is_empty() {
                frees.push(old.remove(0));
            }
            // The records of its captain order before go round its task: the
            // first, the task, the rest (c-SEA-4: the Crypt Lord's 74978,
            // 75708, 74971 .. 74967, 74965 at 162.431351).
            // PROVISIONAL: the split as for an order given up, read on the
            // Crypt Lord and ghoul 33702.
            let front = if old_cleanup.len() > 7 { 2 } else { 1 }.min(old_cleanup.len());
            frees.extend(old_cleanup[..front].iter().copied());
            frees.push(task);
            frees.extend(old_cleanup[front..].iter().copied());
            frees.extend(old);
            frees.extend(run[5..].iter().rev().copied());
            // The old walk goes at the unit's visit of this tick, given up
            // before it.
            if let Some(e) = entries(state, h) {
                let before = tick.saturating_sub(1);
                e.stale
                    .extend(old_walk.into_iter().map(|entry| (before, entry)));
            }
            // The arrival is the new walk: its other two go at the unit's visit
            // an update later, the units in the order of their visits (c-SEA-1:
            // the Priestess's 27383, 27382, then the Blademaster's 27362, 27361
            // at 125.034492).
            // They are the captain's move group, gone when the captain stops
            // referring to it: at once for a captain standing at its place;
            // for the Human one ordering one member six updates later
            // (c-SEA-2: the footman's 29562, 29561 at 103.221481; its captain
            // at (8944, -9840), off its place), ordering two at once
            // (119.032791).
            // PROVISIONAL: read on these; the captain unit is not built, and
            // why it keeps the group is not read.
            let human = state
                .unit(Some(h))
                .and_then(|u| state.data.units.get(&u.type_id))
                .is_some_and(|t| t.race.eq_ignore_ascii_case("human"));
            // An attack group's pair is its captain's agent's move to the place
            // it stands on, with no turn, checked at its last member's updates
            // (`movement::updates`; c-SEA-4: the Human attack captain at (8330.23,
            // -9491.97), freed at 152.092758 after its search waited two
            // updates for the budget).
            // On its way to an attack target the agent walks there: its pair stays
            // (c-SEA-4: the Human attack on mud golem 36720, 74290 and 74291
            // kept from 157.765961).
            // PROVISIONAL: when it goes is not read.
            let attacking = state.ai_attack_points.contains_key(&key);
            if key >= ATTACK_CAPTAIN && attacking || sent.is_some() {
                // (Its pair is kept: `game::ai_attack_move_kill`.) Each group
                // order sets the agent's speed again (c-SEA-4: the Undead
                // agent back at 270 at 163.000).
                if !arrival.is_empty() {
                    captain_agent_ordered(state, key, &arrival, at);
                }
            } else if key >= ATTACK_CAPTAIN && !arrival.is_empty() {
                if let Some(&last_member) = ordered.last() {
                    let pair = arrival.iter().skip(1).rev().copied().collect();
                    state.member_pairs.insert(last_member, (pair, false, 1));
                }
            } else if human
                && n == 1
                && !arrival.is_empty()
                && let (Some(&home), Some(&place)) = (
                    state.ai_captains.get(&key),
                    state.ai_captain_places.get(&key),
                )
            {
                // A Human captain's one member: the pair is the captain's
                // own agent's move to its home. The agent turns to the home
                // by 0.4 at each of the member's updates after its search,
                // and the pair goes at the update after the turn ends
                // (c-SEA-4: from heading 0 to 3.92701 in six turns, freed at
                // 107.214287; facing it already, freed at the first update,
                // 151.039948).
                // PROVISIONAL: read on these two; the agent's heading is
                // taken as 0 before its first turn.
                use ow3_math::{add, sub};
                let a = super::movement::angle(sub(home[0], place[0]), sub(home[1], place[1]));
                let turn = CAPTAIN_TURN.to_bits();
                let mut heading = state.captain_headings.get(&key).copied().unwrap_or(0);
                let mut turns = 0;
                loop {
                    let d = f32::from_bits(super::facing::angle_difference(a, heading));
                    if d == 0.0 {
                        break;
                    }
                    turns += 1;
                    heading = if d.abs() <= CAPTAIN_TURN {
                        a
                    } else if d > 0.0 {
                        add(heading, turn)
                    } else {
                        sub(heading, turn)
                    };
                }
                state.captain_headings.insert(key, a);
                if let Some(agent) = state.captain_agents.get_mut(&key) {
                    agent.heading = a;
                }
                let pair = arrival.iter().skip(1).rev().copied().collect();
                state.member_pairs.insert(h, (pair, false, turns + 1));
            } else if let Some(e) = entries(state, h) {
                e.stale
                    .extend(arrival.iter().skip(1).rev().map(|&entry| (tick + 5, entry)));
            }
            let captain = captain_point(state, captain_key(state, h).unwrap_or(-1));
            if let Some(captain) = captain {
                // A defense captain's target may be the one it took from its AI (c-SEA-4: the
                // Orc one on ghoul 43414 from 301.0, not yet at its order of 300.536835).
                let attack = on_target || super::base::target_of(state, key).is_some();
                super::movement::captain_reordered(state, h, at, captain, attack);
                if mana {
                    super::movement::move_checks_start(state, h);
                }
                // On an attack target a member has the attack to its place,
                // with checks of its own (c-SEA-4: the order of 253.392105, the
                // burrow taken by beetle 39552 at 261.402100 and by the Crypt
                // Lord at 261.902100).
                if on_target
                    && key >= ATTACK_CAPTAIN
                    && let Some(&enemy) = state.table.attack_targets.get(&key)
                {
                    // From the end of the tick the order is given in (c-SEA-4: that
                    // of 268.5 at q 268.502258, headhunter 38423 checking at q
                    // x.512258 after it, at 282.510071).
                    // One a hit brings about counts from the hit (that of 292.200134, the
                    // hit's q 292.204651: ghoul 43329 at q x.214630, at 307.214629).
                    let from = state
                        .event_time
                        .filter(|_| state.captain_second.is_none())
                        .unwrap_or_else(|| super::movement::order_tick_end(state));
                    super::movement::captain_order_checks(state, h, from, enemy);
                }
            }
            // A member before the last walks on the group's walk: its searches
            // take none (c-SEA-2: the Blood Mage's of 119.032791 and
            // 119.362610).
            if !last && let Some(e) = entries(state, h) {
                e.group_walk = true;
            }
            // (Keyed by the new movement's walk, the newest first.)
            let given = state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .map(|m| m.given);
            for &e in arrival.iter().skip(1).chain(&walk) {
                if let Some(given) = given {
                    state.table.walk_key.insert(e, given);
                }
            }
            for &(_, h) in busy.iter().filter(|&&(n, _)| n == i + 1) {
                frees.extend(captain_order_renewed(state, h));
            }
        }
        // The walks made from here on are of later orders.
        let made = state.table.next_creation();
        if let Some(at) = state.table.captain_group_at.get_mut(&key)
            && at.1 == u32::MAX
        {
            at.1 = made;
        }
        if near && let Some(at) = ordered_at {
            let arrival = state.table.take_n(tick, 3, "AI captain: arrival");
            state.table.free(tick, arrival[0], "AI captain: arrival");
            captain_agent_ordered(state, key, &arrival, at);
        }
        // The group walks in formation (SPEC-0025; c-SEA-2 119.0: the
        // footman's search goal 2.75 cells ahead of the order point, the
        // Blood Mage in the rank behind).
        let captain = ordered
            .first()
            .and_then(|&h| captain_key(state, h))
            .and_then(|k| captain_point(state, k));
        if n > 1
            && let Some(captain) = captain
        {
            // Its first update is that of this tick (c-SEA-2: 119.002808, the
            // mage held, the footman searching).
            let first = state.ticks;
            if split {
                super::movement::form_clusters_of(state, clusters, captain, first, true);
                // Each cluster's pair with its walk.
                for (of, pair) in pairs {
                    let given = state
                        .unit(Some(of))
                        .and_then(|u| u.movement)
                        .map(|m| m.given);
                    for e in pair {
                        if let Some(given) = given {
                            state.table.walk_key.insert(e, given);
                        }
                    }
                }
            } else {
                super::movement::form_clusters(state, &ordered, captain, first);
            }
            // A group ready at its captain is on its order to the point.
            if key >= ATTACK_CAPTAIN {
                let whole = state
                    .table
                    .captain_members
                    .get(&key)
                    .is_some_and(|m| m.iter().all(|h| state.table.captain_counted.contains(h)));
                match state.ai_attack_points.get(&key).copied() {
                    Some(p) if whole || on_target => state.table.captain_formations.insert(key, p),
                    _ => state.table.captain_formations.remove(&key),
                };
            }
            let given = state.orders_given;
            state.ai_group_orders.insert(given);
        }
        for h in same {
            frees.extend(captain_order_renewed(state, h));
        }
    }
    frees
}

/// Member `h` keeps its order and takes one record for the group's; the one before.
fn captain_order_renewed(state: &mut super::State, h: u32) -> Option<u32> {
    let order = state.table.take(state.table.now, "AI captain: order");
    let e = entries(state, h)?;
    // One with none of its captain's yet keeps it (c-SEA-4: 122807 of image 40483, from
    // 307.739591 to its next one at 307.844683).
    if e.captain_cleanup.is_empty() {
        e.captain_cleanup.push(order);
        return None;
    }
    // The record comes first where the order has fewer parts (c-SEA-4: 112669 of beetle
    // 39552 at 292.200134).
    let at = e.captain_cleanup.len().saturating_sub(7);
    let kept = e.captain_cleanup.get_mut(at)?;
    Some(std::mem::replace(kept, order))
}

/// The agent of captain `key` starts its walk of a group order, whose records are
/// `arrival` (the helper, freed already, the cluster and the path).
fn captain_agent_ordered(state: &mut super::State, key: i32, arrival: &[u32], at: u32) {
    // Its old pair goes at the next update (c-SEA-4: the Undead agent's 75753, 75752
    // at 163.010056).
    let old = state
        .table
        .attack_pairs
        .insert(key, arrival.iter().skip(1).copied().collect())
        .unwrap_or_default();
    let next = super::movement::next_update_tick(state);
    for &e in old.iter().rev() {
        state.table.late_frees.push((next, e));
        state.table.cluster_walks.push(e);
    }
    // So does its walk home, at its place among the others' (c-SEA-4: the Orc 122297,
    // 122296 of 306.284697 at 307.754590).
    if key >= ATTACK_CAPTAIN
        && let Some(home) = state.table.agent_walks.remove(&key)
    {
        state.table.agent_walks_gone.push((key, home));
    }
    if let Some(&point) = state.ai_attack_points.get(&key) {
        let speed = super::attack_agent_speed(state, key, point);
        if let Some(agent) = state.captain_agents.get_mut(&key) {
            agent.speed = speed;
        }
    }
    super::follow::agent_reordered(state, key, at);
}

/// Attack captain `key`'s group order that walks no member anew: its agent's
/// walk, the helper freed at once, and the cluster group, which goes with the
/// agent's old walk at the next update cycle, the group first (SPEC-0027;
/// c-SEA-4: the Orc 90779, then 90690, 90689 at 211.998184).
pub(super) fn captain_group_walk(state: &mut super::State, key: i32) {
    let tick = state.table.now;
    let helper = state.table.take(tick, "AI captain: agent walk");
    let pair = state.table.take_n(tick, 2, "AI captain: agent walk");
    state.table.free(tick, helper, "AI captain: agent walk");
    let group = state.table.take(tick, "AI captain: cluster group");
    let old = state
        .table
        .attack_pairs
        .insert(key, pair)
        .unwrap_or_default();
    let next = super::movement::next_update_tick(state);
    // A step of another captain at the same moment puts its group ahead of this one
    // (c-SEA-4: 114782, then 114755 at 284.146637).
    state.table.step_groups.push(group);
    // The old pair at its place among the walks freed there, the newest first
    // (c-SEA-4: peasant 43759's 90919, 90918 before 90785, 90784 at
    // 214.278442).
    state.table.cluster_walks.extend(old.iter().copied());
    for e in [group].into_iter().chain(old.into_iter().rev()) {
        state.table.late_frees.push((next, e));
    }
}

/// Attack captain `key` gives its order again to members that have it already: the
/// cluster group, freed first at the next update, and its agent's walk, the old
/// one going there (c-SEA-4: the Orc 102978 .. 102981 at 250.000000).
fn captain_order_repeated(state: &mut super::State, key: i32) {
    let tick = state.table.now;
    let next = super::movement::next_update_tick(state);
    let group = state.table.take(tick, "AI captain: cluster group");
    // Those of the coming update may be told already (`Game::tick`).
    let told = !state.late_due.is_empty();
    if told {
        state.late_due.insert(0, group);
    } else {
        let frees = &mut state.table.late_frees;
        let at = frees
            .iter()
            .position(|&(t, _)| t == next)
            .unwrap_or(frees.len());
        frees.insert(at, (next, group));
    }
    let helper = state.table.take(tick, "AI captain: agent walk");
    let pair = state.table.take_n(tick, 2, "AI captain: agent walk");
    state.table.free(tick, helper, "AI captain: agent walk");
    let old = state
        .table
        .attack_pairs
        .insert(key, pair)
        .unwrap_or_default();
    state.table.cluster_walks.extend(old.iter().copied());
    if told {
        // Among the walks the newest first (c-SEA-4: 102978, 102974, then 102977,
        // 102976, 102973, 102972 at 250.009140).
        let made = old.first().map(|&e| state.table.creation_of(e));
        let at = state
            .late_due
            .iter()
            .position(|e| {
                state.table.cluster_walks.contains(e) && Some(state.table.creation_of(*e)) < made
            })
            .unwrap_or(state.late_due.len());
        state.late_due.splice(at..at, old.into_iter().rev());
        return;
    }
    for e in old.into_iter().rev() {
        state.table.late_frees.push((next, e));
    }
}

/// Unit `h`'s order of the game (a creep's walk home) ends at its point:
/// with a stun's buff end still held, one more object; then 0.0001 s
/// later the order's objects, those of the order of the game, that object
/// and the buff end (c-SAK-1: 9786, 10020).
///
/// PROVISIONAL: what the one more object is, is not read.
pub(super) fn game_order_arrived(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    // Only with a stun's buff end held (c-SAK-1: none at 10020).
    let buffed = entries(state, h).is_some_and(|e| e.buff_end.is_some());
    let other = buffed.then(|| state.table.take(tick, "game order: end"));
    order_ended(state, h);
    let (game, buff) = entries(state, h)
        .map(|e| {
            e.game_order = false;
            (std::mem::take(&mut e.game_objects), e.buff_end.take())
        })
        .unwrap_or_default();
    for e in game {
        state.table.defer(e, "game order");
    }
    if let Some(o) = other {
        state.table.defer(o, "game order: end");
    }
    if let Some(b) = buff {
        state.table.defer(b, "buff end");
    }
}

/// Unit `h`'s attack-move ends at its arrival at its point (c-SAK-1:
/// footman 3 at 57.388206): the first of its order's kept objects is
/// freed, then, for a walk that ended short of the point (`short`), the
/// move ability starts the order once more: 3 objects, freed at once
/// after it (the last first); then the rest of its order's objects. A
/// walk that reached the point takes none (c-RZJ-1: footman 6 at
/// 38.577015, 14.3 from it). Without `short`, an attack-move taken up
/// again after an attack counts as ended short.
///
/// PROVISIONAL: the other callers' rule is not read.
pub(super) fn attack_move_arrived(state: &mut super::State, h: u32, short: Option<bool>) {
    let tick = state.table.now;
    let first = entries(state, h).and_then(|e| (!e.order.is_empty()).then(|| e.order.remove(0)));
    if let Some(f) = first {
        state.table.defer(f, "order end");
    }
    // Only an attack-move taken up again after an attack (c-SAK-1: none
    // for the Blademaster's, never interrupted, at 1573).
    let resumed = entries(state, h).is_some_and(|e| std::mem::take(&mut e.resumed_move));
    let ending = if short.unwrap_or(resumed) {
        state.table.take_n(tick, 3, "attack-move: arrival")
    } else {
        Vec::new()
    };
    for &e in ending.iter().rev() {
        state.table.defer(e, "attack-move: arrival");
    }
    order_ended(state, h);
}

/// Unit `h` takes up its attack-move again after its target's death: a
/// new goal with its walk, and its last acquisition's objects are freed
/// 0.0001 s later.
pub(super) fn attack_move_resumed(state: &mut super::State, h: u32) {
    if let Some(e) = entries(state, h) {
        e.resumed_move = true;
    }
    // Done at the backswing's end already (`attack::after_swing_walks`).
    if entries(state, h).is_some_and(|e| e.walk_ready) {
        return;
    }
    walk_made_at_order(state, h);
    // At a target's death its objects go in `target_died`, in its place
    // among the attackers (c-SAK-1: 3185, 4700).
    if state.table.dying.is_some() {
        state.table.resumed.push(h);
        return;
    }
    let old = entries(state, h).map(|e| std::mem::take(&mut e.acquisition));
    for e in old.unwrap_or_default() {
        state.table.defer(e, "acquisition: attack object");
    }
}

/// Unit `h`'s move from its order queue ends and the next entry is taken
/// up, in its update: a new goal with its walk, then the "attack ends"
/// kept with the move and its last acquisition's objects are freed
/// 0.0001 s later, the latter from the last (c-SAK-1: the Blademaster's
/// attack-move after the move of his fade at 4800, ogre 18's walk home
/// after its move to footman 7's death point at 5184).
pub(super) fn queue_taken_up(state: &mut super::State, h: u32) {
    walk_made_at_order(state, h);
    let old = entries(state, h).map(|e| {
        e.current
            .take()
            .into_iter()
            .chain(std::mem::take(&mut e.acquisition))
            .collect::<Vec<_>>()
    });
    for e in old.unwrap_or_default() {
        state.table.defer(e, "acquisition: attack object");
    }
}

/// Unit `h`, whose target died in its backswing, walks back to its guard
/// point at the backswing's end: a new goal with its walk, and its last
/// acquisition's objects are freed 0.0001 s later, from the last
/// (SPEC-0030, "Losing the target in a backswing"; c-SAK-1: gnoll 17 at
/// 4824).
pub(super) fn guard_walk_made(state: &mut super::State, h: u32) {
    walk_made_at_order(state, h);
    let old = entries(state, h).map(|e| {
        e.guard_walk = true;
        std::mem::take(&mut e.acquisition)
    });
    for e in old.unwrap_or_default() {
        state.table.defer(e, "acquisition: attack object");
    }
}

/// Unit `h` takes a script's attack order to a point (c-SAK-1, 1.5 s):
/// the order and its record, the old order ends, then the 11 objects of
/// the attack ability for the order and the walk. The record and the
/// last 6 of the ability are freed 0.0001 s later (the ability's from
/// the last), the order and the first 5 of the ability when the order
/// ends (`order_ended`, the ability's from the last, then the order).
///
/// PROVISIONAL: read for script attack orders to a point only.
pub(super) fn attack_point_ordered(state: &mut super::State, h: u32) {
    attack_point_parts(state, h, 11);
}

/// A unit that cannot attack runs from its attacker by an attack order to
/// a point: as a script's, with 10 parts of its ability (c-SBJ-1: the
/// Crypt Lord at 10.489942, 1570 .. 1584).
///
/// PROVISIONAL: when the order and the 5 kept parts go is not read.
pub(super) fn flee_ordered(state: &mut super::State, h: u32) {
    attack_point_parts(state, h, 10);
}

/// A creep hit by an attacker it cannot act against, standing with no
/// target, runs by a move order to a point away from it: an object, the
/// order's record, 13 objects of its start, the record and the last 7
/// (from the last) freed 0.0001 s later, and its walk (c-SCA-1: the turtle
/// at 22.537218, 1620 .. 1637, hub #14).
///
/// PROVISIONAL: when the kept ones go is not read.
pub(super) fn creep_flight_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "creep flight: order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    order_ended(state, h);
    let start = state.table.take_n(tick, 13, "move ability: order start");
    for &e in start[6..].iter().rev() {
        state.table.defer(e, "move ability: order start");
    }
    let mut kept: Vec<u32> = start[..6].iter().rev().copied().collect();
    kept.push(order);
    if let Some(e) = entries(state, h) {
        e.order = kept;
    }
    walk_made_at_order(state, h);
    // An object kept until it goes home (c-SCA-1: 1638, freed at its
    // return of 29.996065).
    let part = state.table.take(tick, "creep flight: kept");
    if let Some(e) = entries(state, h) {
        e.flight_part = Some(part);
        e.targeted_order = true;
    }
}

/// A critter wanders, by a move order to a point: the objects of a creep's
/// flight (`creep_flight_ordered`) without its kept one (c-SCC-1: nsea 9468
/// at 5.024874, 10624 .. 11300, hub #15).
///
/// PROVISIONAL: when the kept ones go is not read.
pub(super) fn critter_wander_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "critter wander: order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    order_ended(state, h);
    let start = state.table.take_n(tick, 13, "move ability: order start");
    for &e in start[6..].iter().rev() {
        state.table.defer(e, "move ability: order start");
    }
    let mut kept: Vec<u32> = start[..6].iter().rev().copied().collect();
    kept.push(order);
    if let Some(e) = entries(state, h) {
        e.order = kept;
    }
    walk_made_at_order(state, h);
}

/// A critter ends a wander in the short replacement band: the old order's
/// first part goes, a three-object order replacing it is made and dropped,
/// then the old order's other parts (c-SCC-1: nsea 9516 at 9.209455, 46.9
/// units short, hub #15).
///
/// PROVISIONAL: the three are not read one by one.
pub(super) fn critter_wander_replaced(state: &mut super::State, h: u32) {
    let old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    let tick = state.table.now;
    let Some((&first, rest)) = old.split_first() else {
        return;
    };
    state.table.defer(first, "critter wander: order");
    let new = state.table.take_n(tick, 3, "critter wander: given up");
    for &e in new.iter().rev() {
        state.table.defer(e, "critter wander: given up");
    }
    for &e in rest {
        state.table.defer(e, "critter wander: order");
    }
}

/// A critter's wander move ends at its point: its order's objects go in
/// the next tick.
pub(super) fn critter_wander_ended(state: &mut super::State, h: u32) {
    let old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    let tick = state.table.now;
    for entry in old {
        state
            .table
            .defer_at(tick, entry, "critter wander: order end");
    }
}

/// A creep's flight ends at its point (c-SCA-1: the turtle at 59.905293,
/// hub #14): one object first, then after its order's objects (freed
/// 0.0001 s later) that one and the flight's kept one
/// (`creep_flight_arrived`).
pub(super) fn creep_flight_arriving(state: &mut super::State, h: u32) -> Option<(u32, u32)> {
    let part = entries(state, h).and_then(|e| e.flight_part.take())?;
    let tick = state.table.now;
    let one = state.table.take(tick, "creep flight: arrival");
    Some((one, part))
}

/// The end of [`creep_flight_arriving`].
pub(super) fn creep_flight_arrived(state: &mut super::State, flight: Option<(u32, u32)>) {
    if let Some((one, part)) = flight {
        state.table.defer(one, "creep flight: arrival");
        state.table.defer(part, "creep flight: kept");
    }
}

/// Unit `h` on hold position lost its target out of its reach at its
/// cooldown's end: the objects of its acquisition go 0.0001 s later, the
/// newest first (c-SCA-1: the archer's 1246 .. 1240 at 24.626966).
///
/// PROVISIONAL: read for one acquisition of a holding unit.
pub(super) fn hold_target_lost(state: &mut super::State, h: u32) {
    let Some(e) = entries(state, h) else {
        return;
    };
    let mut all: Vec<u32> = std::mem::take(&mut e.acquisition);
    all.extend(std::mem::take(&mut e.reaction));
    all.extend(
        std::mem::take(&mut e.target_death)
            .into_iter()
            .map(|(_, o)| o),
    );
    all.extend(e.current.take());
    // On its captain's attack the tasks of that target too; its next target
    // is taken as the first (c-SEA-4: footman 41519's 86071 .. 86068 at
    // 199.219757).
    if e.captain_attack {
        all.extend(std::mem::take(&mut e.captain_tasks));
        e.captain_point = true;
    }
    if std::mem::take(&mut e.own_attack) {
        all.extend(std::mem::take(&mut e.order));
    }
    all.sort_by_key(|&o| std::cmp::Reverse(state.table.creation_of(o)));
    for o in all {
        state.table.defer(o, "acquisition: attack object");
    }
}

fn attack_point_parts(state: &mut super::State, h: u32, n: usize) {
    let tick = state.table.now;
    let order = state.table.take(tick, "script point order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    order_ended(state, h);
    let ability = state.table.take_n(tick, n, "attack ability: order start");
    for &e in ability[5..].iter().rev() {
        state.table.defer(e, "attack ability: order start");
    }
    let mut kept: Vec<u32> = ability[..5].iter().rev().copied().collect();
    kept.push(order);
    if let Some(e) = entries(state, h) {
        e.order = kept;
    }
    walk_made_at_order(state, h);
}

/// Unit `h` takes a script's attack order on a unit (c-SBL-1 at 2.0 s): the
/// order and its record, the old order ends (an acquisition's objects of
/// that moment go), then 13 objects of the order's start; the record and
/// the last 6 (from the last) are freed 0.0001 s later, the seventh when
/// the reaction delay ends, the first 6 and the order kept with it.
///
/// PROVISIONAL: when the kept ones go is not read.
pub(super) fn attack_target_ordered(state: &mut super::State, h: u32, idle: bool) {
    let tick = state.table.now;
    let order = state.table.take(tick, "script target order");
    // A unit let go from its pause in this tick takes the order alone now;
    // the rest comes 0.01 s later, without a record (c-SBQ-1: the ogre at
    // 2.0, its pause's objects and the order's start at 2.009998).
    // PROVISIONAL: read once.
    if state
        .unit(Some(h))
        .is_some_and(|u| u.unpaused_at == Some(state.ticks))
    {
        if let Some(e) = entries(state, h) {
            e.order = vec![order];
            e.script_attack = true;
        }
        state.table.unpause_starts.push((state.ticks + 2, h));
        return;
    }
    // An idle unit has no order to record (c-SBV-1: the Mountain King after
    // his Avatar at 4.999876, 13 parts and no record).
    // PROVISIONAL: read once.
    let idle = idle && entries(state, h).is_some_and(|e| e.order.is_empty());
    if !idle {
        let record = state.table.take(tick, "order record");
        state.table.defer(record, "order record");
    }
    order_ended(state, h);
    let parts = state.table.take_n(tick, 13, "attack: order start");
    for &e in parts[7..].iter().rev() {
        state.table.defer(e, "attack: order start");
    }
    // The seventh goes when the order is carried out at its reaction's end
    // (c-SBL-1: 1276 at 2.060097).
    let mut kept: Vec<u32> = parts[..6].iter().rev().copied().collect();
    kept.push(order);
    if let Some(e) = entries(state, h) {
        e.order = kept;
        e.reaction.push(parts[6]);
        e.script_attack = true;
    }
}

/// The attack orders taken in a pause's last tick are carried out 0.01 s
/// later: the pause's objects go, then the start's 13 parts as at
/// `attack_target_ordered` (c-SBQ-1: the ogre at 2.009998).
pub(super) fn unpause_starts(state: &mut super::State) {
    let now = state.ticks;
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.table.unpause_starts)
        .into_iter()
        .partition(|&(t, _)| t <= now);
    state.table.unpause_starts = later;
    for (_, h) in due {
        let tick = state.table.now;
        let (order, paused) = entries(state, h)
            .map(|e| {
                (
                    std::mem::take(&mut e.order),
                    std::mem::take(&mut e.game_objects),
                )
            })
            .unwrap_or_default();
        for o in paused {
            state.table.defer(o, "pause: order objects");
        }
        let parts = state.table.take_n(tick, 13, "attack: order start");
        for &e in parts[7..].iter().rev() {
            state.table.defer(e, "attack: order start");
        }
        let mut kept: Vec<u32> = parts[..6].iter().rev().copied().collect();
        kept.extend(order);
        if let Some(e) = entries(state, h) {
            e.order = kept;
            e.reaction.push(parts[6]);
        }
    }
}

/// Hero `h` takes a smart order on an item (c-SBQ-1 at 2.999973): the order
/// and its record, the old order ends, ten parts of the order's start, the
/// last five freed 0.0001 s later, and a walk as for a move. The first five
/// and the order are kept to the pick-up (`item_picked`).
pub(super) fn item_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "script target order");
    let record = state.table.take(tick, "order record");
    let parts = state.table.take_n(tick, 10, "item order: start");
    walk_made_at_order(state, h);
    state.table.defer(record, "order record");
    order_ended(state, h);
    for &e in parts[5..].iter().rev() {
        state.table.defer(e, "item order: start");
    }
    let mut kept: Vec<u32> = parts[..5].iter().rev().copied().collect();
    kept.push(order);
    if let Some(e) = entries(state, h) {
        e.order = kept;
    }
}

/// Hero `h` picks up an item (c-SBQ-1 at 3.119970): the item's ability on
/// the hero, kept; the last of the order's kept parts goes before the
/// pick-up event (`item_picked_end` the rest).
pub(super) fn item_picked(state: &mut super::State, h: u32, item: u32) {
    item_held(state, item);
    let first = entries(state, h).and_then(|e| (!e.order.is_empty()).then(|| e.order.remove(0)));
    if let Some(o) = first {
        state.table.defer(o, "item order: start");
    }
}

/// Hero `h` uses an item as it picks it up (SPEC-0034; c-SEA-4: 88978 .. 88981
/// at 204.498779): the item's ability and a watch, both for the event only, and
/// the parts of its attributes (mana and life regeneration) made anew. At the
/// end of the tick go the first of its order's kept parts, the old parts, the
/// watch and the ability.
pub(super) fn powerup_used(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let ability = state.table.take(tick, "item ability");
    let watch = state.table.take(tick, "item: limit watch");
    let level = state.table.take_n(tick, 2, "hero level");
    // The mana's part is made first and goes first (SPEC-0034); a level's pair has
    // the life's first (c-SEA-4: the Blood Mage's 88980, 88981 of the tome go
    // 88981 first at 249.939377).
    let level: Vec<u32> = level.into_iter().rev().collect();
    let (first, old) = entries(state, h)
        .map(|e| {
            (
                (!e.order.is_empty()).then(|| e.order.remove(0)),
                std::mem::replace(&mut e.level, level),
            )
        })
        .unwrap_or_default();
    for e in first
        .into_iter()
        .chain(old.into_iter().rev())
        .chain([watch, ability])
    {
        state.table.defer(e, "item used at the pick-up");
    }
}

/// The attributes of hero `h` changed with an item it carries: their two parts
/// (mana and life regeneration) are made anew, the old ones, the newest first,
/// go at the end of the tick (c-SEA-4: the Crypt Lord's 98224, 98225 for 98041,
/// 98040 at 235.070206).
pub(super) fn item_attributes_changed(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let level = state.table.take_n(tick, 2, "hero level");
    // Kept as a level's pair, life first (`level_changed`).
    let level = level.into_iter().rev().collect();
    let old = entries(state, h)
        .map(|e| std::mem::replace(&mut e.level, level))
        .unwrap_or_default();
    for e in old.into_iter().rev() {
        state.table.defer(e, "hero level");
    }
}

/// An item comes into a hero's inventory: its ability object, and for an
/// item with charges a limit watch on them, kept (c-SBQ-1: the potion's
/// 1242; c-SEA-1: the Blademaster's Town Portal scroll, AItp 27215 and
/// 27216).
/// PROVISIONAL: read for items with one charge.
pub(super) fn item_held(state: &mut super::State, item: u32) {
    let tick = state.table.now;
    let ability = state.table.take(tick, "item ability");
    let charged = match state.objects.get(&item) {
        Some(super::Object::Item(i)) => {
            state.data.item_uses.get(&i.type_id).is_some_and(|&u| u > 0)
        }
        _ => false,
    };
    let watch = charged.then(|| state.table.take(tick, "item: limit watch"));
    if let Some(super::Object::Item(i)) = state.objects.get_mut(&item) {
        i.held = std::iter::once(ability).chain(watch).collect();
    }
}

/// Hero `h` drops an item: the first of its order's kept parts goes before
/// the drop event (`item_picked_end` the rest after it).
pub(super) fn item_drop_first(state: &mut super::State, h: u32) {
    let first = entries(state, h).and_then(|e| (!e.order.is_empty()).then(|| e.order.remove(0)));
    if let Some(o) = first {
        state.table.defer(o, "item order: start");
    }
}

/// After the pick-up event: the order's other kept parts and the order go,
/// and its walk is given up.
pub(super) fn item_picked_end(state: &mut super::State, h: u32) {
    let rest = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    for o in rest {
        state.table.defer(o, "item order: start");
    }
    walk_dropped(state, h);
}

/// Hero `h` uses an item (c-SBQ-1 at 9.0): the order and its record, the old
/// order ends, nine parts, the last five freed 0.0001 s later now; the
/// first four and the order are returned, freed after the use's events
/// (`item_used_end`).
pub(super) fn item_used(state: &mut super::State, h: u32, parts: usize) -> Vec<u32> {
    let tick = state.table.now;
    let order = state.table.take(tick, "script item order");
    let record = state.table.take(tick, "order record");
    // (Nine for a use without a target, eleven with one: c-SBR-1, the salve
    // at 5.5.)
    let parts = state.table.take_n(tick, parts, "item use: order start");
    state.table.defer(record, "order record");
    order_ended(state, h);
    for &e in parts[4..].iter().rev() {
        state.table.defer(e, "item use: order start");
    }
    let mut rest: Vec<u32> = parts[..4].iter().rev().copied().collect();
    rest.push(order);
    rest
}

/// Hero `h` uses an item of its first slot on a unit by its player's AI (SPEC-0027,
/// "Computer heroes use a healing salve"; c-SEA-4: 43647's 122926 .. 122938 at
/// 307.744591): as `item_used` with a target, the records of its captain's order going as
/// at a spell.
pub(super) fn ai_item_used(state: &mut super::State, h: u32) -> Vec<u32> {
    let tick = state.table.now;
    let order = state.table.take(tick, "AI item order");
    let record = state.table.take(tick, "order record");
    let parts = state.table.take_n(tick, 11, "item use: order start");
    ai_spell_old_order(state, h, record);
    order_ended(state, h);
    for &e in parts[4..].iter().rev() {
        state.table.defer(e, "item use: order start");
    }
    let mut rest: Vec<u32> = parts[..4].iter().rev().copied().collect();
    rest.push(order);
    rest
}

/// Behind the use of an item, complete at queue time `q`, comes a stop, two records for the
/// event, then its captain gives hero `h` the attack to its point again (c-SEA-4: 122940,
/// 122941, then 122942 .. 122956 at 307.744591); its check comes 0.01 s on.
pub(super) fn captain_attack_after_item(state: &mut super::State, h: u32, q: u32) {
    let tick = state.table.now;
    let stop = state.table.take_n(tick, 2, "AI item: stop order");
    let transient = captain_attack_given(state, h);
    for &e in stop.iter().rev() {
        state.table.defer(e, "AI item: stop order");
    }
    if let Some(transient) = transient {
        super::movement::attack_check_after(state, h, q);
        for &e in transient.iter().rev() {
            state.table.defer(e, "attack regiven");
        }
    }
}

/// A hit on unit `h` ends the healing salve on it (SPEC-0027; c-SEA-4: 122939 at
/// 308.684557, ahead of what the hit itself gives up).
pub(super) fn item_effect_hit(state: &mut super::State, h: u32) {
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    let gone = entries(state, h).and_then(|e| e.item_effect.take());
    if let Some((o, end)) = gone.filter(|&(_, end)| f32::from_bits(end) > f32::from_bits(now)) {
        state
            .table
            .timed_q
            .retain(|t| *t != (end, o, "item effect"));
        state.table.defer(o, "item effect");
    }
}

/// A lasting item effect (Healing Salve's AIrl) on unit `h` for `duration`
/// seconds from now: its object, kept to the effect's end; a use while it
/// runs makes none and starts the effect's time again (c-SBR-1: 1191 made
/// at the first use, freed 45 s after the third, at 60.510059).
/// PROVISIONAL: the end is taken 0.01 s after the duration; the heal over
/// time itself is not applied.
pub(super) fn item_effect(state: &mut super::State, h: u32, _item: u32, duration: u32) {
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    let end = ow3_math::add(ow3_math::add(now, duration), super::movement::AFTER_DEATH);
    // (One that has ended no more.)
    let old = entries(state, h)
        .and_then(|e| e.item_effect.take())
        .filter(|&(_, q)| f32::from_bits(q) > f32::from_bits(now));
    let o = match old {
        Some((o, q)) => {
            state.table.timed_q.retain(|t| *t != (q, o, "item effect"));
            o
        }
        None => {
            let tick = state.table.now;
            state.table.take(tick, "item effect")
        }
    };
    state.table.free_at_q(end, o, "item effect");
    if let Some(e) = entries(state, h) {
        e.item_effect = Some((o, end));
    }
}

/// After the use's events: a used-up item's ability and watch on the hero
/// and its four objects go (in the order 2, 3, 1, 0), then the order's
/// rest (c-SBQ-1: 1242, 1241, 1001, 1002, 1000, 999, then 1305 .. 1300).
pub(super) fn item_used_end(
    state: &mut super::State,
    rest: Vec<u32>,
    gone: Option<(Vec<u32>, Vec<u32>)>,
) {
    if let Some((held, objects)) = gone {
        for o in held.into_iter().rev() {
            state.table.defer(o, "item ability");
        }
        for k in [2, 3, 1, 0] {
            if let Some(&o) = objects.get(k) {
                state.table.defer(o, "item");
            }
        }
    }
    for o in rest {
        state.table.defer(o, "item use: order start");
    }
}

/// Worker `h` takes a harvest order on a gold mine (c-RXI-1 at 1.5 s): the
/// order and its record, the old order ends, then 14 parts of the order's
/// start and the walk; the record and parts 13 .. 10 (from the last) go
/// 0.0001 s later, parts 9 and 8 when the walk to the mine ends, parts
/// 7 .. 0 and the order when the order ends (the worker leaves the mine
/// with its gold).
pub(super) fn harvest_ordered(state: &mut super::State, h: u32, tree: bool) {
    if let Some(idle) = state.table.computer_harvest.take() {
        computer_harvest_ordered(state, h, idle);
        return;
    }
    let tick = state.table.now;
    let order = state.table.take(tick, "script target order");
    // A worker moved off a site going back to its gathering takes no
    // record and keeps its old order's; five of its parts go (c-SEA-4: peon
    // 42149 at 81.923187, 57898 .. 57913, 57910 .. 57906 freed).
    let resuming = std::mem::take(&mut state.table.site_resuming);
    let record = if resuming {
        u32::MAX
    } else {
        state.table.take(tick, "order record")
    };
    // A builder released by its finished building keeps the order record
    // and gives up one more part (c-SEA-1: peon 11299 at 61.499996, 19520
    // kept, 19534 .. 19530 freed). PROVISIONAL: read on this one; which
    // records keep what is not read.
    // A kept record of its computer tail goes with its next order, first
    // (c-SEA-4: ghoul 42830's 43926 at its wood order of 2.1, as at
    // `ai_wood_without_target`).
    if let Some(kept) = entries(state, h).and_then(|e| e.guard_kept.take()) {
        state.table.defer(kept, "recycled guard: kept record");
    }
    let released = std::mem::take(&mut state.table.ai_builder_released);
    // A unit moved off a site: its old order's records go first, then the
    // record, then those of its move (c-SEA-4: ghoul 42830 at 4.1, 44893,
    // 45100, 45020 .. 45015, 45013).
    let site_move = entries(state, h)
        .map(|e| std::mem::take(&mut e.site_move))
        .unwrap_or_default();
    if !site_move.is_empty() && !resuming {
        let old = entries(state, h)
            .map(|e| std::mem::take(&mut e.order))
            .unwrap_or_default();
        for o in old {
            state.table.defer(o, "order end");
        }
    }
    // A unit its AI ordered to its captain gives up that order's records
    // around the record: its tail and order first, its search run and target
    // after; its walk at its next update and the kept one an update later
    // (c-SEA-4: ghoul 43414's harvest order of 81.098640, 57355, 57463,
    // then 57454 .. 57450, 57448; 57462, 57461 at 81.113632; 57446 at
    // 81.143616).
    let (own, captain_walk, captain_late) = entries(state, h)
        .map(|e| {
            (
                std::mem::take(&mut e.captain_cleanup),
                std::mem::take(&mut e.captain_walk),
                e.captain_late.take(),
            )
        })
        .unwrap_or_default();
    let front = if own.len() > 7 { 2 } else { 1 }.min(own.len());
    // It leaves its captain's group: not ordered again at the whole seconds
    // (c-SEA-4: ghoul 43414 not with ghoul 43329 at 98.0), also with no
    // captain records left (c-SEA-4: the ghoul at (9469, 4402) not in the
    // Undead group order of 136.0).
    if !own.is_empty() || state.table.captain_members.values().any(|m| m.contains(&h)) {
        for members in state.table.captain_members.values_mut() {
            members.retain(|&m| m != h);
        }
        for members in state.table.attack_members.values_mut() {
            members.retain(|&m| m != h);
        }
        state.table.ai_captain_moves.retain(|&(_, m)| m != h);
        state.table.captain_in_range.remove(&h);
        state.table.captain_counted.remove(&h);
    }
    for &o in &own[..front] {
        state.table.defer(o, "AI captain: given up");
    }
    let joined = entries(state, h)
        .map(|e| std::mem::take(&mut e.assault_kept))
        .unwrap_or_default();
    for o in joined {
        state.table.defer(o, "AI assault: kept");
    }
    if !released && !resuming {
        state.table.defer(record, "order record");
    }
    for &o in &own[front..] {
        state.table.defer(o, "AI captain: given up");
    }
    if !captain_walk.is_empty() || captain_late.is_some() {
        let next = state.unit(Some(h)).and_then(|u| u.movement).map_or_else(
            || super::movement::next_update_after(tick),
            |m| m.next_update,
        );
        // Keyed by the captain move that made them, unless keyed already
        // (c-SEA-4: ghoul 42894's 68972, 68971 at 137.123886 after peon 43046's
        // walk of 136.266556).
        if let Some(given) = state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .map(|m| m.given)
        {
            for &w in &captain_walk {
                state.table.walk_key.entry(w).or_insert(given);
            }
        }
        if let Some(u) = entries(state, h) {
            u.stale.extend(captain_walk.into_iter().map(|w| (tick, w)));
            u.stale_update = Some(next);
        }
        if let Some(e) = captain_late {
            // At the start of that tick (c-SEA-4: ghoul 42894's 68956 at 137.153824
            // before peasant 43689's takes).
            state.table.late_frees.push((next + 6, e));
        }
    }
    for o in site_move {
        state.table.defer(o, "site move: kept");
    }
    let ai_reassignment = std::mem::take(&mut state.table.ai_harvest_reassigning);
    if ai_reassignment {
        let starting_computer = super::harvest::starting_computer_harvest(state, h);
        let arrived = entries(state, h)
            .map(|e| std::mem::take(&mut e.harvest_arrive))
            .unwrap_or_default();
        for entry in arrived {
            state.table.defer(entry, "AI harvest: old arrival");
        }
        // An order of its captain is kept from its target on and goes the newest
        // first (c-SEA-4: ghoul 42460's 113196 .. 113191, 113189 at 281.097351).
        let order = entries(state, h)
            .map(|e| std::mem::take(&mut e.order))
            .unwrap_or_default();
        let made = |e: Option<&u32>| e.map(|&e| state.table.creation_of(e));
        let oldest_first = made(order.first()) < made(order.last());
        if let Some(e) = entries(state, h) {
            e.order = order;
            if oldest_first {
                e.order.reverse();
            }
        }
        if starting_computer && let Some(e) = entries(state, h) {
            e.computer_harvest = true;
        }
    }
    let old_order = if resuming {
        entries(state, h)
            .map(|e| std::mem::take(&mut e.order))
            .unwrap_or_default()
    } else {
        order_ended(state, h);
        Vec::new()
    };
    // On a tree 12 parts, the last 4 freed at once (c-RYP-1 at 1.5 s).
    // PROVISIONAL: the tree's kept parts' ends are taken as the mine's.
    // A new wood worker's order that found no place for it has the record
    // 852660 after its first part, freed before it (c-SEA-1: peon 10494 at
    // 71.099136, 20762 freed before 20761). PROVISIONAL: read on this one.
    let no_place = std::mem::take(&mut state.table.ai_harvest_no_place);
    // A released builder still carrying gold is routed to the hall first:
    // its search run is the hall route's, 3 shorter (c-SEA-2: peasant 12272
    // released by its Barracks at 81.42, 25893 .. 25904).
    let to_hall = released && super::harvest::carried(state, h).is_some();
    let n = if tree { 12 } else { 14 } - state.table.ai_harvest_fewer + usize::from(no_place)
        - 3 * usize::from(to_hall);
    // To a tree with gold still carried, or lumber on its way back to the hall,
    // one part fewer (c-SEA-4: peasant 43689, released by its barracks, sent
    // to wood at 85.096443 with 16 plain records; peasant 41372 at 129.095581;
    // not standing with its lumber at 132.099335).
    // PROVISIONAL: read on this one; which part is not read.
    let gold_to_tree = tree
        && !to_hall
        && matches!(
            super::harvest::carried(state, h),
            Some((super::harvest::Resource::Gold, _))
        );
    let lumber_to_tree = tree && !to_hall && super::harvest::returning_lumber(state, h);
    let n = n - usize::from(gold_to_tree || lumber_to_tree);
    if gold_to_tree {
        state.deliver_then_stand.insert(h);
    }
    let parts = state.table.take_n(tick, n, "harvest: order start");
    let extra = state.table.ai_harvest_extra;
    let extras = state.table.take_n(tick, extra, "AI harvest");
    if ai_reassignment {
        // An AI reassignment has a distinct order-state layout. Its first
        // part and the target order go with the old order. A normal Orc
        // assignment keeps parts 1..11 and gives up its last two parts;
        // paid workers keep parts 1..8 and give up the rest. A wood plan
        // without a tree gives up parts 1 and 13 but makes no world order
        // (c-SEA-1, hub #15).
        let paid = extra == 0;
        let no_world_target = extra == 4;
        let first_temporary = usize::from(no_world_target) + usize::from(no_place);
        for &entry in parts[..=first_temporary].iter().rev() {
            state.table.defer(entry, "AI harvest: replaced order");
        }
        state.table.defer(order, "AI harvest: replaced order");
        for &entry in extras.iter().rev() {
            state.table.defer(entry, "AI harvest");
        }
        let kept_end = if paid {
            9
        } else if no_world_target {
            n - 1
        } else {
            n - 2
        };
        for &entry in parts[kept_end..].iter().rev() {
            state.table.defer(entry, "harvest: order start");
        }
        let capture_cleanup = std::mem::take(&mut state.table.ai_harvest_cleanup_armed);
        let mut cleanup = Vec::new();
        let produced_paid = entries(state, h).is_some_and(|e| e.ai_paid_worker_unassigned);
        // A wisp that will be its mine's fourth or later occupant keeps its
        // order and its walk to its entry (c-SEA-1: wisp 11776 at 1.1, in at
        // 1.23, its order's 12585, 12584 freed then and its walk at 1.26).
        let before = state.table.next_creation();
        let wisp = super::harvest::is_wisp(state, h)
            && state
                .unit(Some(h))
                .and_then(|u| u.movement)
                .is_some_and(|m| match m.order {
                    super::movement::Order::Gather { target } => {
                        super::harvest::late_wisp_assignment(state, target)
                    }
                    _ => false,
                });
        if let Some(e) = entries(state, h) {
            if paid {
                e.harvest_arrive.clear();
                e.order = parts[first_temporary + 1..kept_end]
                    .iter()
                    .rev()
                    .copied()
                    .collect();
                if produced_paid {
                    e.ai_paid_worker_unassigned = false;
                    e.ai_paid_arrival = parts[kept_end - 2..kept_end]
                        .iter()
                        .rev()
                        .copied()
                        .collect();
                }
            } else {
                // A worker sent to a tree gives up one part at its arrival
                // (c-SEA-4: ghoul 42830's 45110 at 4.829888, 45109 kept to
                // its return order).
                let at_arrival = if tree && !no_world_target { 1 } else { 2 };
                e.harvest_arrive = parts[kept_end - at_arrival..kept_end]
                    .iter()
                    .rev()
                    .copied()
                    .collect();
                let order_start = first_temporary + 1;
                e.order = parts[order_start..kept_end - at_arrival]
                    .iter()
                    .rev()
                    .copied()
                    .collect();
            }
            // A worker sent to a tree keeps its records with its order
            // (c-SEA-4: ghoul 42830 at 4.1, 45102 .. 45109 to its return).
            if capture_cleanup && !tree {
                e.ai_harvest_cycle = e.order.clone();
                e.ai_harvest_cycle_before = before;
                cleanup = std::mem::take(&mut e.harvest_arrive);
                // A produced acolyte's kept records belong to its harvest
                // order and last as long as it (SPEC-0024; c-SEA-1:
                // acolyte 10269's 14323 .. 14328 to 31.430725), and a wisp's
                // go at its entry into the mine (11776 at 1.23).
                if !produced_paid && !wisp {
                    cleanup.extend(std::mem::take(&mut e.order));
                }
            }
        }
        if paid && !produced_paid && !super::harvest::is_wisp(state, h) {
            state.table.retained_harvest_cleanup = Some((
                h,
                parts[kept_end - 2..kept_end]
                    .iter()
                    .rev()
                    .copied()
                    .collect(),
            ));
        }
        if capture_cleanup {
            state.table.ai_harvest_cleanup = cleanup;
            state.table.ai_harvest_cleanup_worker = Some(h);
        }
        walk_made_at_order(state, h);
        // A wisp keeps its walk to its entry into the mine (c-SEA-1: wisp
        // 11776's 12593, 12592 freed at 1.26, after its entry at 1.23).
        if capture_cleanup && !wisp {
            let tick = state.table.now;
            if let Some(e) = entries(state, h) {
                let walk = std::mem::take(&mut e.walk);
                e.stale.extend(walk.into_iter().map(|entry| (tick, entry)));
            }
        }
        return;
    } else {
        let freed = if released || resuming { 5 } else { 4 };
        for &entry in parts[n - freed..].iter().rev() {
            state.table.defer(entry, "harvest: order start");
        }
        // A released builder still gives up two parts at its arrival
        // (c-SEA-2: peasant 12342's 22393, 22392 at 63.20; peon 10594's
        // 23785, 23784 at its wait of 71.87).
        if let Some(e) = entries(state, h) {
            // At the tree only its k 7 goes at the arrival (c-RYP-1: 1265).
            let kept = if tree && (resuming || released) {
                // (Its 7th goes at its arrival: c-SEA-4, peon 42149's 57905 at
                // 82.672874, ghoul 38997's 105827, back from its captain, at
                // 260.115570.)
                n - 6
            } else if tree {
                n - 5
            } else if released {
                n - 7
            } else {
                n - 6
            };
            e.harvest_arrive = parts[kept.min(n - freed)..n - freed]
                .iter()
                .rev()
                .copied()
                .collect();
            e.order = parts[..kept].iter().rev().copied().chain([order]).collect();
            if resuming {
                e.order.extend(old_order.iter().copied());
            }
            // The kept record goes before the order (c-SEA-1: 19520, then 19519
            // at 62.099998).
            if released {
                e.order.insert(e.order.len() - 1, record);
            }
        }
    }
    walk_made_at_order(state, h);
}

/// Ghoul `h`, held by an Ensnare, is sent to `tree` by its AI: the order is
/// a walk, and it leaves its captain's group (SPEC-0029, "Ghouls and captain
/// groups"; c-SEA-4: ghoul 43329 at 190.098724, 84289 .. 84307): the order
/// and its record, a part, seven kept, six transients and a walk. It ends in
/// `movement::updates`.
pub(super) fn ensnared_wood_ordered(state: &mut super::State, h: u32, tree: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "AI ensnared wood: order");
    let record = state.table.take(tick, "AI ensnared wood: record");
    let part = state.table.take(tick, "AI ensnared wood: part");
    let kept = state.table.take_n(tick, 7, "AI ensnared wood: kept");
    let transient = state.table.take_n(tick, 6, "AI ensnared wood");
    for members in state.table.captain_members.values_mut() {
        members.retain(|&m| m != h);
    }
    for members in state.table.attack_members.values_mut() {
        members.retain(|&m| m != h);
    }
    state.table.ai_captain_moves.retain(|&(_, m)| m != h);
    let joined = entries(state, h)
        .map(|e| std::mem::take(&mut e.assault_kept))
        .unwrap_or_default();
    for o in joined.into_iter().chain([record]) {
        state.table.defer(o, "AI ensnared wood: old");
    }
    order_ended(state, h);
    for o in [part, order].into_iter().chain(transient.into_iter().rev()) {
        state.table.defer(o, "AI ensnared wood");
    }
    super::movement::ensnared_wood_walk(state, h, tree);
    walk_made_at_order(state, h);
    if let Some(e) = entries(state, h) {
        e.order = kept.into_iter().rev().collect();
    }
}

/// Marks that the next order is a melee-AI harvest reassignment. Its old
/// arrival parts are released ahead of the rest of the old order at the
/// 0.0001 s cleanup (c-SEA-1, hub #15).
pub(super) fn ai_harvest_reassigning(state: &mut super::State, _h: u32) {
    state.table.ai_harvest_reassigning = true;
}

/// Reserves the last two approach updates of a produced wisp's accepted Moon
/// Well plan for the retained pairs of its intervening AI assignment.
pub(super) fn reserve_ai_build_assignment_cleanup(state: &mut super::State, h: u32, build_at: u64) {
    if let Some(e) = entries(state, h) {
        e.ai_build_update_cleanup = vec![
            (build_at.saturating_sub(18), Vec::new()),
            (build_at.saturating_sub(12), Vec::new()),
        ];
    }
}

/// Gives the outstanding Moon Well plan the two pairs made at the next gold
/// delivery boundary. Their table ownership is independent of the worker
/// state whose public order supplies the coincident allocation stream
/// (c-SEA-1, turns 157 and 179, hub #15).
fn fill_ai_build_assignment_cleanup(state: &mut super::State, h: u32, arrival: Vec<u32>) {
    let walk = entries(state, h)
        .map(|e| e.walk.clone())
        .unwrap_or_default();
    // Only a worker of the plan's player (c-SEA-2: not another's walk
    // at 17.818).
    let owner = state.unit(Some(h)).map(|u| u.owner);
    let plan = state.objects.values_mut().find_map(|object| match object {
        super::Object::Unit(u)
            if Some(u.owner) == owner
                && u.entries.ai_build_update_cleanup.len() == 2
                && u.entries
                    .ai_build_update_cleanup
                    .iter()
                    .all(|(_, entries)| entries.is_empty()) =>
        {
            Some(&mut u.entries.ai_build_update_cleanup)
        }
        _ => None,
    });
    if let Some(plan) = plan {
        plan[0].1 = arrival;
        plan[1].1 = walk;
    }
}

/// A repeated AI pass keeps the new walk made by its replacement harvest
/// order. The ordinary first-assignment capture has just placed that pair at
/// the end of the worker's stale list (c-SEA-1, turn 33).
pub(super) fn retain_repeated_harvest_walk(state: &mut super::State, h: u32) {
    if let Some(e) = entries(state, h)
        && e.walk.is_empty()
        && e.stale.len() >= 2
    {
        let pair = e.stale.split_off(e.stale.len() - 2);
        e.walk = pair.into_iter().map(|(_, entry)| entry).collect();
        e.walk_ready = true;
    }
}

/// A repeated melee-AI gold assignment keeps the two arrival records of its
/// first worker with that worker. The per-pass temporary cleanup otherwise
/// gives way to the next player's pass before this worker reaches the mine
/// (c-SEA-1, turns 33 and 48, hub #15).
pub(super) fn retain_repeated_harvest_arrival(state: &mut super::State, h: u32) {
    // Only its first worker's (c-SEA-2: peasant 12340's 22966, 22967 kept to
    // its exit at 69.19, not given to 12342 taken after it at 64.098).
    if state.table.ai_harvest_cleanup_worker != Some(h) {
        return;
    }
    if state.table.ai_harvest_cleanup.len() < 2 {
        return;
    }
    let arrival: Vec<u32> = state.table.ai_harvest_cleanup.drain(..2).collect();
    state.table.ai_harvest_cleanup_owner = Some(h);
    if let Some(e) = entries(state, h) {
        e.harvest_arrive = arrival;
    }
}

/// Starts a fresh AI harvesting pass. The first assignment's temporary
/// state is released when that pass records its accepted building plan.
pub(super) fn ai_harvest_cleared(state: &mut super::State) {
    state.table.ai_harvest_cleanup_armed = true;
}

/// Releases the first assignment's temporary state at the observed point
/// within an accepted building plan's cleanup (c-SEA-1, hub #15).
pub(super) fn ai_harvest_cleanup(state: &mut super::State, defer_tick: u64) {
    state.table.ai_harvest_cleanup_armed = false;
    for entry in std::mem::take(&mut state.table.ai_harvest_cleanup) {
        state
            .table
            .defer_at(defer_tick, entry, "AI harvest: plan cleanup");
    }
}

pub(super) fn ai_wood_without_target(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "script target order");
    let record = state.table.take(tick, "order record");
    let parts = state.table.take_n(tick, 2, "harvest: order start");

    // A unit its AI ordered to its captain has its own records here, its
    // walk freed in the next tick and one more at its next update (c-SEA-1:
    // ghoul 10641 at 82.099998).
    let (own, walk, late) = entries(state, h)
        .map(|e| {
            (
                std::mem::take(&mut e.captain_cleanup),
                std::mem::take(&mut e.captain_walk),
                e.captain_late.take(),
            )
        })
        .unwrap_or_default();
    let own_empty = own.is_empty();
    if own_empty {
        state.table.recycled_guard_unit = None;
    }
    let retained = if own_empty {
        std::mem::take(&mut state.table.recycled_guard_cleanup)
    } else {
        own
    };
    // The recycled guard's new walk goes at its next
    // visit after this order (`recycled_guards_arrived`).
    if own_empty {
        let walk = std::mem::take(&mut state.table.recycled_guard_walk);
        let next = super::movement::next_update_after(tick);
        // Visited first of the batch's walks (c-SEA-1: 12568, 12567 at
        // 1.109999 before the walks of 12399 and 12295).
        // PROVISIONAL: why it goes first is not read.
        for &w in &walk {
            state.table.walk_key.insert(w, u64::MAX);
        }
        if let Some(e) = entries(state, h) {
            e.stale.extend(walk.into_iter().map(|w| (tick, w)));
            e.stale_update = Some(next);
        }
        // Its late record at the visit after that (c-SEA-1: 12552 at
        // 1.139999; c-SEA-2: 13153 at 1.409999).
        if let Some(e) = state.table.recycled_guard_late.take() {
            state
                .table
                .defer_at(next + 6, e, "recycled guard: late record");
        }
    }
    for e in walk {
        state.table.defer_at(tick + 1, e, "AI captain: walk");
    }
    if let Some(e) = late {
        state.table.defer_at(tick + 6, e, "AI captain: late record");
    }
    for &entry in retained.iter().take(2) {
        state.table.defer(entry, "recycled guard: mixed cleanup");
    }
    if let Some(kept) = entries(state, h).and_then(|e| e.guard_kept.take()) {
        state.table.defer(kept, "recycled guard: kept record");
    }
    state.table.defer(record, "order record");
    for &entry in retained.iter().skip(2) {
        state.table.defer(entry, "recycled guard: mixed cleanup");
    }
    state.table.defer(parts[0], "AI harvest: no target");
    state.table.defer(order, "AI harvest: no target");
    state.table.defer(parts[1], "AI harvest: no target");
    state.table.ai_harvest_reassigning = false;

    if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
        u.shown_order = None;
    }
}

/// A payment of paying mine `mine` at world clock `e` replaces its two
/// records: the new pair is taken at the payment, the old one freed
/// 0.0001 s later (SPEC-0024, "Objects by mechanic"; SPEC-0029, items 8
/// and 9). The entangled mine's pair is made when its first wisp enters
/// it (c-SEA-1: 2.294999, 3.545099, 4.795198), the haunted mine's when
/// its first acolyte is put on its place (c-SEA-1 and c-SEA-2: 3.185).
pub(super) fn mine_paid(state: &mut super::State, mine: u32, e: u32) {
    let entangled = state.table.late_entangled_mine == Some(mine);
    if !entangled && state.table.ai_paid_records_mine != Some(mine) {
        return;
    }
    let old = if entangled {
        std::mem::take(&mut state.table.late_entangled_records)
    } else {
        std::mem::take(&mut state.table.ai_paid_records)
    };
    if old.is_empty() {
        return;
    }
    let tick = state.table.now;
    let new = state.table.take_n(tick, 2, "paying mine: payment");
    let release = ow3_math::add(e, 0.0001f32.to_bits());
    for entry in old {
        state.table.free_at_clock(release, entry, PAYMENT_PAIR);
    }
    if entangled {
        state.table.late_entangled_records = new;
    } else {
        state.table.ai_paid_records = new;
    }
}

/// Schedules the placement-record transition of the nearest acolyte in a
/// fresh melee-AI gold assignment. Two retained placement-order parts go at
/// the placement update's queue boundary; two replacement records take
/// their entries at the worker's join boundary and stay live (c-SEA-1:
/// 0.275000 and 0.280000, hub #15). A repeated call makes none: the walk
/// of the acolyte it sends goes at its visit after its placement at the
/// mine (c-SEA-2: acolyte 11648, 14308, 14307 at 9.269445).
pub(super) fn ai_paid_placement(state: &mut super::State, h: u32, mine: u32, repeat: bool) {
    let now = state.timers.time();
    if repeat {
        return;
    }
    let delay = 0.18f32;
    let placed = ow3_math::add(now, delay.to_bits());
    let placement_tick = state.ticks + (delay / f32::from_bits(crate::timers::TICK)).round() as u64;
    let records = entries(state, h).and_then(|e| {
        (e.order.len() >= 2).then(|| {
            let records = e.order.drain(..2).collect::<Vec<_>>();
            // Joining a paying mine gives up the assignment's walk at the
            // placement boundary. Its path and cluster remain stale until
            // the worker's first later update (c-SEA-1: placement at
            // 0.280000, cleanup in the later phase of 0.300000).
            e.stale.extend(
                std::mem::take(&mut e.walk)
                    .into_iter()
                    .map(|entry| (placement_tick, entry)),
            );
            records
        })
    });
    let Some(records) = records else {
        return;
    };
    let release = ow3_math::add(now, 0.175f32.to_bits());
    for entry in records {
        state
            .table
            .free_at_q(release, entry, "paid worker: old placement");
    }
    let new = vec![
        state.table.take_at_q(placed, "paid worker: placement"),
        state.table.take_at_q(placed, "paid worker: placement"),
    ];
    state.table.ai_paid_records = new;
    state.table.ai_paid_records_mine = Some(mine);
}

/// Releases a rooting computer town hall's plan object on its first
/// multi-worker production request (c-SEA-1, hub #15).
pub(super) fn ai_production_cleanup(state: &mut super::State, hall: u32) {
    if let Some(entry) = state.table.ai_production.remove(&hall) {
        state.table.defer(entry, "SetProduce: town plan");
    }
}

/// `RecycleGuardPosition` of the starting Undead ghoul. The native keeps
/// the guard-position records until the engine returns the unit to the
/// unsnapped point requested by `CreateUnit`, one second later (c-SEA-1,
/// turn 12).
pub(super) fn guard_position_recycled(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let made = state.table.take_n(tick, 35, "RecycleGuardPosition");
    state.table.free(tick, made[32], "RecycleGuardPosition");
    state.table.take(tick, "RecycleGuardPosition");
    // Most of them, with the unit's kept tail, go 0.0001 s later
    // (c-SEA-1: creations 11539, 11540, 12046 .. 12045, 11550, 12055 ..
    // 12054, 12063, 12062, 12076 .. 12071 in the map start's cleanup).
    // PROVISIONAL: what each of them is was not read.
    let kept = entries(state, h)
        .map(|e| std::mem::take(&mut e.computer_kept))
        .unwrap_or_default();
    let mut freed: Vec<u32> = kept.iter().take(2).copied().collect();
    freed.extend([1, 6, 5, 4, 3, 2, 0].map(|k| made[k]));
    freed.extend(kept.get(2).copied());
    freed.extend([10, 15, 14, 13, 12, 11, 9, 18, 17, 31, 30, 29, 28, 27, 26].map(|k| made[k]));
    for entry in freed {
        state.table.defer(entry, "RecycleGuardPosition");
    }
    let order = made[19..26].to_vec();
    let walk = made[33..35].to_vec();
    state.table.recycled_guard_cleanup.push(made[16]);
    state
        .table
        .recycled_guards
        .push((state.ticks + 201, h, order, walk));
}

/// Before the one-second script callback, the recycled ghoul is at its
/// guard point and still reports the engine's move order.
pub(super) fn recycled_guards_prepare(state: &mut super::State) {
    let due: Vec<u32> = state
        .table
        .recycled_guards
        .iter()
        .filter(|(tick, _, _, _)| *tick == state.ticks)
        .map(|(_, h, _, _)| *h)
        .collect();
    for h in due {
        let Some((point, facing, orient)) = state
            .unit(Some(h))
            .map(|u| (u.guard_point, u.facing, u.orient_interp))
        else {
            continue;
        };
        let Some((x, y)) = state.unit(Some(h)).map(|u| (u.x, u.y)) else {
            continue;
        };
        let heading =
            super::movement::angle(ow3_math::sub(point[0], x), ow3_math::sub(point[1], y));
        let (mut turned, mut step) = (facing, 0);
        for _ in 0..3 {
            (turned, step) = super::facing::follow(turned, heading, step, orient);
        }
        if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
            (u.x, u.y) = (point[0], point[1]);
            u.facing = turned;
            u.shown_order = Some((super::movement::ORDER_MOVE, state.ticks));
        }
    }
}

/// The update after [`recycled_guards_prepare`] finishes the recycled
/// guard transition. Its retained records have their independently
/// observed queue-time cleanups.
pub(super) fn recycled_guards_arrived(state: &mut super::State) {
    let mut due = Vec::new();
    state.table.recycled_guards.retain(|record| {
        if record.0 <= state.ticks {
            due.push(record.clone());
            false
        } else {
            true
        }
    });
    for (_, h, order, walk) in due {
        let tick = state.table.now;
        let arrival = state.table.take_n(tick, 3, "recycled guard: arrival");
        state
            .table
            .free(tick, arrival[0], "recycled guard: arrival");
        let made = state.table.take_n(tick, 17, "recycled guard: end");
        state.table.free(tick, made[1], "recycled guard: end");
        let retained = state.table.take(tick, "recycled guard: end");

        state.table.recycled_guard_cleanup.push(retained);
        state
            .table
            .recycled_guard_cleanup
            .extend([made[8], made[7], made[6], made[5], made[4], made[2]]);

        // The transition itself reports the internal guard-return order;
        // the preceding one-second logging callback still observes `move`
        // (c-SEA-1, turn 12, hub #15).
        if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
            u.shown_order = Some((851_988, state.ticks));
        }

        state.table.defer(made[3], "recycled guard: end");
        for entry in order.into_iter().rev() {
            state.table.defer(entry, "RecycleGuardPosition");
        }
        for &entry in made[9..=14].iter().rev() {
            state.table.defer(entry, "recycled guard: end");
        }

        // Its old walk goes at its next movement update, the one that
        // searches its new walk (c-SEA-1: 12079, 12078 at 1.019999; c-SEA-4:
        // ghoul 42830's 43944, 43943 after the peons of that update).
        let given = state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .map(|m| m.given);
        if let Some(e) = entries(state, h) {
            e.stale.extend(walk.iter().rev().map(|&w| (tick, w)));
        }
        for &w in &walk {
            match given {
                Some(g) => {
                    state.table.walk_key.insert(w, g);
                }
                None => {
                    state.table.walk_key.remove(&w);
                }
            }
        }
        // Its other two arrival records go at its first visit from 0.045 s
        // on (c-SEA-4: ghoul 42830's 44588, 44587 at 1.049999, its update
        // before wisp 43103's).
        let retained_at = ow3_math::add(state.update_time, 0.045f32.to_bits());
        let retained: Vec<u32> = arrival[1..].iter().rev().copied().collect();
        if let Some(e) = entries(state, h) {
            e.guard_retained = Some((retained_at, retained));
        }
        // Its late record and its new walk go with its next order: the record
        // among that order's deferred frees, the walk at its visit an update
        // later (c-SEA-1: at the pass of 1.1; c-SEA-2: at 1.35).
        state.table.recycled_guard_late = Some(made[0]);
        state.table.recycled_guard_walk = vec![made[16], made[15]];
        // And it walks to its AI's captain at once, its move ending there
        // as a captain's (`recycled_guard_ended`; c-SEA-2: ghoul 11533 from
        // 1.0, its move ending at 1.349999 short of the Undead marker).
        state.table.recycled_guard_unit = Some(h);
        let captain = state
            .unit(Some(h))
            .and_then(|u| state.ai_captains.get(&u.owner))
            .copied();
        if let Some(captain) = captain {
            let at = state.timers.time();
            super::movement::captain_reordered(state, h, at, captain, false);
        }
    }
}

/// A computer's new worker `h` is sent to its gold mine (c-SCC-1: the Orc's
/// peons, hub #15): the order and its record, kept for the whole game; a run of 18 (a head
/// of 4 and the 14 parts of the mine), freed 0.0001 s later, and a walk;
/// then the order started again: a run of 24 (9 freed 0.0001 s later, 9
/// kept, 2 freed when the walk to the mine ends, 4 freed 0.0001 s later)
/// and its walk, the first walk given up. The kept part grows by 3 for
/// each idle worker of its player, `idle` (c-SCX-1).
///
/// PROVISIONAL: the six entries of the second run the first lacks, and
/// where the growth sits in it, are not read.
fn computer_harvest_ordered(state: &mut super::State, h: u32, idle: usize) {
    let tick = state.table.now;
    state.table.take(tick, "script target order");
    state.table.take(tick, "order record");
    order_ended(state, h);
    let first = state.table.take_n(tick, 18, "harvest: order start");
    walk_made_at_order(state, h);
    let kept = 9 + 3 * idle;
    let run = state.table.take_n(tick, 15 + kept, "harvest: order start");
    // Their frees in the game's order (c-SCC-1: the peons' of call 3062 ..,
    // hub #15): the first run's 1, 2, 0, 17 .. 14, the second's 1, the
    // first's 13 .. 3, the second's 6 .. 2, 0, 8, 7 and its last four.
    // PROVISIONAL: read on these peons (no idle worker).
    let tail = 9 + kept + 2;
    let mut order_of: Vec<u32> = vec![first[1], first[2], first[0]];
    order_of.extend((14..18).rev().map(|k| first[k]));
    order_of.push(run[1]);
    order_of.extend((3..14).rev().map(|k| first[k]));
    order_of.extend((2..7).rev().map(|k| run[k]));
    order_of.extend([run[0], run[8], run[7]]);
    order_of.extend((tail..run.len()).rev().map(|k| run[k]));
    for e in order_of {
        state.table.defer(e, "harvest: order start");
    }
    if let Some(e) = entries(state, h) {
        e.harvest_arrive = run[9 + kept..9 + kept + 2].iter().rev().copied().collect();
        // The order and its record stay for the whole game (c-SCC-1: peon
        // 2's 11113, 11114 freed only at the replay's end, hub #15).
        e.order = run[9..9 + kept].iter().rev().copied().collect();
    }
    walk_made_at_order(state, h);
}

/// A worker comes to a gold mine first: an object made once, kept to the
/// end, once per mine (c-RXI-1: 1144 at 871, with four objects of the
/// second pool; c-SEA-2: the Human peasant at 0.45 and the Orc peon at
/// 0.57 at their own mines).
/// PROVISIONAL: whether per mine or per player, and at the first arrival
/// or entry, is not separated.
pub(super) fn harvest_entered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let mine = super::harvest::target_of(state, h).unwrap_or(0);
    if state.table.mine_used.insert(mine) {
        state.table.take(tick, "gold mine: in use");
    }
    // A worker pushed off its mine that goes straight in lets its held
    // record go (c-SEA-4: peon 42416's 78001 at 173.902496).
    if let Some(held) = state.table.pushed_held.remove(&h) {
        state.table.defer(held, "pushed: search");
    }
}

/// Worker `h` starts to wait at a gold mine: the mine's reference to it,
/// freed when it goes in (c-RXI-1: worker 4's 1145 at 871, freed at
/// 1071; 1162 .. 1165).
pub(super) fn harvest_waits(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let reference = state.table.take(tick, "gold mine: waiting worker");
    if let Some(held) = state.table.pushed_held.remove(&h) {
        state.table.defer(held, "pushed: search");
    }
    if let Some(e) = entries(state, h) {
        e.harvest_inside = Some(reference);
    }
    super::harvest::standby_waits(state, h);
}

/// Worker `h`, which waited, goes into the gold mine: the reference to
/// it goes 0.0001 s later.
pub(super) fn harvest_waited(state: &mut super::State, h: u32) {
    if let Some(r) = entries(state, h).and_then(|e| e.harvest_inside.take()) {
        state.table.defer(r, "gold mine: waiting worker");
    }
}

/// A worker comes out of mine `mine` and the next
/// goes in with more still waiting (c-RXI-1: the exits at 6.349778,
/// 7.349706 and 8.349600; c-RXD-1: 21.947317 and 22.947149): the mine's
/// rate part of a unit state, made ahead of the objects of the way out, or
/// its 11 s timer started again; it is freed 0.0001 s after that timer.
/// The timer counts from the world clock, so at an exit exactly 11 s after
/// the last start the part is freed first and made anew (c-SEA-4: 56541
/// freed and 59890 made at 92.977112).
///
/// PROVISIONAL: what the part's value (-1.0/s) means is not read.
pub(super) fn mine_queue_timer(state: &mut super::State, mine: u32) {
    let end = ow3_math::add(
        ow3_math::add(state.move_clock, 11f32.to_bits()),
        0x38D1_B717,
    );
    let running = state
        .table
        .mine_queues
        .get(&mine)
        .copied()
        .filter(|&p| state.table.timed_q.iter().any(|t| t.1 == p));
    let part = match running {
        Some(p) => {
            state.table.timed_q.retain(|t| t.1 != p);
            p
        }
        None => {
            let tick = state.table.now;
            state.table.take(tick, "unit state: rate part")
        }
    };
    state.table.mine_queues.insert(mine, part);
    state.table.free_at_q(end, part, "unit state: rate part");
}

/// Worker `h` comes out of a gold mine with its gold (c-RXI-1: worker 5 at
/// 1071): 13 parts of its order to take the gold back and its walk; then
/// its object of being inside goes, then its harvest order's kept parts
/// and order, then the new parts 12 .. 8 (from the last), all 0.0001 s
/// later; the new parts 7 .. 0 are kept with the new order.
/// PROVISIONAL: when the kept ones go (at the delivery) is not read.
pub(super) fn harvest_left(state: &mut super::State, h: u32, next: Option<u32>) {
    let tick = state.table.now;
    let parts = state.table.take_n(tick, 13, "harvest: return order start");
    walk_made_at_order(state, h);
    // The next worker's reference first, as it goes in (c-RXI-1: 1145).
    if let Some(n) = next {
        harvest_waited(state, n);
    }
    let (retained, before, old) = entries(state, h)
        .map(|e| {
            (
                std::mem::take(&mut e.ai_harvest_cycle),
                e.ai_harvest_cycle_before,
                std::mem::take(&mut e.order),
            )
        })
        .unwrap_or_default();
    // Those given up meanwhile and now held by newer objects stay (c-SEA-2:
    // peasant 12342 at 65.19, its kept entries of 0.1 holding the wolf
    // camp's 13070 .. 13078 since 0.5).
    for o in retained {
        if state.table.creation_of(o) >= before {
            continue;
        }
        state.table.defer(o, "AI harvest: retained order");
    }
    for o in old {
        state.table.defer(o, "harvest: order");
    }
    for &e in parts[8..].iter().rev() {
        state.table.defer(e, "harvest: return order start");
    }
    if let Some(e) = entries(state, h) {
        e.order = parts[..8].iter().rev().copied().collect();
    }
}

/// Worker `h`'s walk to the gold mine ends: two parts of its order go
/// (c-RXI-1: 1136, 1135 at 4.350023).
pub(super) fn harvest_arrived(state: &mut super::State, h: u32) {
    let (parts, starting) = entries(state, h)
        .map(|e| {
            (
                std::mem::take(&mut e.harvest_arrive),
                e.starting_arrival_order.take(),
            )
        })
        .unwrap_or_default();
    if let Some(order) = starting {
        state.table.starting_harvest_cleanup.push((order, parts));
        state.table.starting_harvest_left = state.table.starting_harvest_left.saturating_sub(1);
        if state.table.starting_harvest_left == 0 {
            let mut cleanup = std::mem::take(&mut state.table.starting_harvest_cleanup);
            cleanup.sort_by_key(|&(order, _)| order);
            for (_, parts) in cleanup {
                for entry in parts {
                    state.table.defer(entry, "harvest: order start");
                }
            }
        }
        return;
    }
    for e in parts {
        state.table.defer(e, "harvest: order start");
    }
}

/// Unit `h` queues an order behind its current one: one object, kept with
/// the queued order to its end (c-RTW-3: 1271 at 17.673035, freed with
/// the order at 3631).
pub(super) fn order_queued(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let o = state.table.take(tick, "order queue: entry");
    if let Some(e) = entries(state, h) {
        e.queued.push_back(o);
    }
}

/// Unit `h` starts its queued move: as a move order without its own order
/// object and record, the queued entry taking the order's place
/// (c-RTW-3 at 17.728025: 12 parts, the walk, the last 6 freed 0.0001 s
/// later, the first 6 and the entry kept to the order's end).
pub(super) fn queued_move_started(state: &mut super::State, h: u32, group: Option<&[u32]>) {
    let tick = state.table.now;
    let Some(entry) = entries(state, h).and_then(|e| e.queued.pop_front()) else {
        return;
    };
    order_ended(state, h);
    let parts = state.table.take_n(tick, 12, "move ability: order start");
    walk_made_at_order(state, h);
    // The walk replaces the one of the members that started before.
    for &m in group.unwrap_or_default() {
        if m != h && entries(state, m).is_some_and(|e| e.group_walk) {
            if let Some(e) = entries(state, m) {
                e.group_walk = false;
            }
            walk_dropped(state, m);
            if let Some(e) = entries(state, m) {
                e.group_walk = true;
            }
        }
    }
    for &e in parts[6..].iter().rev() {
        state.table.defer(e, "move ability: order start");
    }
    if let Some(e) = entries(state, h) {
        e.order = parts[..6].iter().rev().copied().chain([entry]).collect();
        // A member of a queued group walks on the walk made as it started:
        // its searches take none (c-RTW-3: 27.176439, the walk of 26.786505
        // freed at 27.206434 as the next member's replaced it).
        e.group_walk = group.is_some();
    }
}

/// Unit `h` takes a move order on a unit, following it (c-RTW-3: a right
/// click on a footman at 19.797678): the order and its record, the old
/// order ends, then 17 objects of the move ability (the last 6 freed
/// 0.0001 s later, from the last; the first 11 kept to the order's end)
/// and the walk.
pub(super) fn move_target_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "player target order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    order_ended(state, h);
    let ability = state.table.take_n(tick, 17, "move ability: order start");
    for &e in ability[11..].iter().rev() {
        state.table.defer(e, "move ability: order start");
    }
    if let Some(e) = entries(state, h) {
        e.order = ability[..11].iter().rev().copied().chain([order]).collect();
    }
    walk_made_at_order(state, h);
}

/// A script made destructable `h` (c-RYP-1: 35 trees after the hall): 7
/// objects, itself, three parts of it and three pathing parts, all kept
/// (the pathing parts to its death).
pub(super) fn destructable_made(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let parts = state.table.take_n(tick, 7, "destructable");
    state
        .table
        .destructable_paths
        .insert(h, parts[4..].to_vec());
}

/// Worker `h` reaches its tree (c-RYP-1: peasant 0 at 997): a part of its
/// harvest order goes 0.0001 s later; three objects of the harvest code
/// (the last two freed 0.0001 s later, the last first; the first at its
/// next update); then its new walk to the tree.
pub(super) fn tree_arrived(state: &mut super::State, h: u32) {
    harvest_arrived(state, h);
    let tick = state.table.now;
    let parts = state.table.take_n(tick, 3, "harvest: at the tree");
    state.table.defer(parts[2], "harvest: at the tree");
    state.table.defer(parts[1], "harvest: at the tree");
    let next = state.ticks + 6;
    if let Some(e) = entries(state, h) {
        e.tree_arrival = Some((parts[0], next));
    }
    walk_made_at_order(state, h);
}

/// The walk back of worker `h`, boxed in, ends with nothing delivered
/// (`harvest::boxed_return_over`; c-SEA-4: peon 43345 at 197.687943): three
/// records, two more and a short walk, then four records of the order that
/// follows. All of them but the last go in this tick, with the old order's.
pub(super) fn boxed_return_ended(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    // Its old walk goes at its visit after the short one (86307, 86306 after
    // 86479, 86478 at 197.717880).
    let old_walk = entries(state, h)
        .map(|e| std::mem::take(&mut e.walk))
        .unwrap_or_default();
    let ended = state.table.take_n(tick, 3, "boxed return: end");
    let part = state.table.take(tick, "boxed return: end");
    let task = state.table.take(tick, "boxed return: end");
    walk_made(state, h);
    let next = state.table.take_n(tick, 4, "boxed return: order again");
    let mut old = old.into_iter();
    let freed: Vec<u32> = old
        .next()
        .into_iter()
        .chain(ended.into_iter().rev())
        .chain([task, next[1], part])
        .chain(old)
        .chain([next[2], next[0]])
        .collect();
    if let Some(e) = entries(state, h) {
        e.order = freed;
        e.order.push(next[3]);
        e.boxed_return = old_walk;
    }
}

/// The new return order of that worker: its object, 11 parts and the walk;
/// the last 5 parts go 0.0001 s later, the rest are kept to the delivery.
pub(super) fn boxed_return_again(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let old_walk = entries(state, h)
        .map(|e| std::mem::take(&mut e.boxed_return))
        .unwrap_or_default();
    let order = state.table.take(tick, "harvest: return order");
    let parts = state.table.take_n(tick, 11, "harvest: return order start");
    walk_made_at_order(state, h);
    let mut old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    let record = old.pop();
    for e in old {
        state.table.defer(e, "boxed return: end");
    }
    for &e in parts[6..].iter().rev() {
        state.table.defer(e, "harvest: return order start");
    }
    if let Some(e) = entries(state, h) {
        e.stale.extend(old_walk.into_iter().map(|w| (tick, w)));
        e.order = parts[..6]
            .iter()
            .rev()
            .copied()
            .chain([order])
            .chain(record)
            .collect();
    }
}

/// Worker `h` turns back from its tree with a full load (c-RYP-1: peasant
/// 0 at 3183): the return order's object and 12 parts and the walk to the
/// hall; the harvest order's kept parts and object go, then the new parts
/// 11 .. 7 (0.0001 s later, from the last); 0 .. 6 and the object are kept
/// to the delivery.
pub(super) fn harvest_turned_back(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "harvest: return order");
    let parts = state.table.take_n(tick, 12, "harvest: return order start");
    walk_made_at_order(state, h);
    let old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    for o in old {
        state.table.defer(o, "harvest: order");
    }
    for &e in parts[7..].iter().rev() {
        state.table.defer(e, "harvest: return order start");
    }
    if let Some(e) = entries(state, h) {
        e.order = parts[..7].iter().rev().copied().chain([order]).collect();
    }
}

/// Worker `h` delivers its gold and goes back to its mine (c-RXI-1:
/// worker 5 at 1849): the new harvest order's object, its 15 parts, the
/// walk, then the return order's kept parts and object going, and parts
/// 10 .. 14 0.0001 s later (8 and 9 at the arrival, 0 .. 7 and the object
/// kept).
pub(super) fn gold_delivered(state: &mut super::State, h: u32) {
    // The automatic computer-worker order owns records retained for its
    // whole harvesting cycle. The replacement path consumes that retained
    // walk state without allocating another order or walk (c-SEA-1,
    // 3.989949 through 4.019947, hub #15).
    if entries(state, h).is_some_and(|e| e.computer_harvest) {
        if let Some(e) = entries(state, h) {
            e.walk_ready = true;
            // Only the first delivery belongs to the automatic game-start
            // assignment. Later cycles use the ordinary delivery lifecycle.
            e.computer_harvest = false;
        }
        return;
    }
    let tick = state.table.now;
    let order = state.table.take(tick, "harvest: order");
    let parts = state.table.take_n(tick, 15, "harvest: order start");
    walk_made_at_order(state, h);
    let old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    for o in old {
        state.table.defer(o, "harvest: return order");
    }
    for &e in parts[10..].iter().rev() {
        state.table.defer(e, "harvest: order start");
    }
    if let Some(e) = entries(state, h) {
        e.harvest_arrive = vec![parts[9], parts[8]];
        e.order = parts[..8].iter().rev().copied().chain([order]).collect();
    }
    fill_ai_build_assignment_cleanup(state, h, vec![parts[9], parts[8]]);
}

/// Worker `h` delivers its lumber and goes back to its tree (c-RYP-1:
/// peasant 0 at 3985): the new harvest order's object, the return
/// order's kept parts and object going, its 13 parts (8 .. 12 freed
/// 0.0001 s later, 7 at the arrival, 0 .. 6 and the object kept) and the
/// walk.
pub(super) fn lumber_delivered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "harvest: order");
    let old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    for o in old {
        state.table.defer(o, "harvest: return order");
    }
    let parts = state.table.take_n(tick, 13, "harvest: order start");
    for &e in parts[8..].iter().rev() {
        state.table.defer(e, "harvest: order start");
    }
    if let Some(e) = entries(state, h) {
        e.harvest_arrive = vec![parts[7]];
        e.order = parts[..7].iter().rev().copied().chain([order]).collect();
    }
    walk_made_at_order(state, h);
}

/// Worker `h` drops a tree it cannot reach (c-RYP-1: peasant 4 at 1243):
/// its harvest order's part 7 goes, a stop's 3 parts are made and freed
/// at once (0.0001 s later, from the last), then its part 6, and an object
/// of the wait before another tree is looked for, kept to then.
pub(super) fn tree_dropped(state: &mut super::State, h: u32) {
    harvest_arrived(state, h);
    let tick = state.table.now;
    let stop = state.table.take_n(tick, 3, "harvest: stop");
    for &e in stop.iter().rev() {
        state.table.defer(e, "harvest: stop");
    }
    let six = entries(state, h).and_then(|e| (!e.order.is_empty()).then(|| e.order.remove(0)));
    if let Some(o) = six {
        state.table.defer(o, "harvest: order start");
    }
    let wait = state.table.take(tick, "harvest: wait for a tree");
    if let Some(e) = entries(state, h) {
        e.tree_wait = Some(wait);
    }
}

/// Worker `h` arrives where its tree was felled: the two parts of its harvest
/// order that go at an arrival and with a dropped tree (c-SEA-4: peasant
/// 33135's 89795, 89794 at 210.047333).
pub(super) fn felled_arrived(state: &mut super::State, h: u32) {
    harvest_arrived(state, h);
    let six = entries(state, h).and_then(|e| (!e.order.is_empty()).then(|| e.order.remove(0)));
    if let Some(o) = six {
        state.table.defer(o, "harvest: order start");
    }
}

/// Worker `h` takes another tree after its wait (c-RYP-1: peasant 4 at
/// 1343): the wait's object goes, the new order's object is made, the old
/// order's kept parts go, then its 12 parts (8 .. 11 freed 0.0001 s
/// later, 7 at the arrival, 0 .. 6 and the object kept) and the walk. A
/// wisp leaving a held tree frees 7 with them (c-SEA-4: wisp 43612's
/// 60563 .. 60559 at 95.335915).
pub(super) fn tree_switched(state: &mut super::State, h: u32, wisp: bool) {
    let wait = entries(state, h).and_then(|e| e.tree_wait.take());
    if let Some(o) = wait {
        state.table.defer(o, "harvest: wait for a tree");
    }
    let tick = state.table.now;
    let order = state.table.take(tick, "harvest: order");
    let old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    for o in old {
        state.table.defer(o, "harvest: order");
    }
    let parts = state.table.take_n(tick, 12, "harvest: order start");
    let freed = if wisp { 7 } else { 8 };
    for &e in parts[freed..].iter().rev() {
        state.table.defer(e, "harvest: order start");
    }
    if let Some(e) = entries(state, h) {
        e.harvest_arrive = if wisp { Vec::new() } else { vec![parts[7]] };
        e.order = parts[..7].iter().rev().copied().chain([order]).collect();
    }
    walk_made_at_order(state, h);
}

/// Worker `h`'s update after reaching its tree: its arrival's kept object
/// goes (c-RYP-1: 1358 at 1003, after the old walk).
pub(super) fn tree_arrival_ended(state: &mut super::State, h: u32) {
    let tick = state.ticks;
    let due =
        entries(state, h).and_then(|e| e.tree_arrival.filter(|&(_, t)| t <= tick).map(|(o, _)| o));
    if let Some(o) = due {
        if let Some(e) = entries(state, h) {
            e.tree_arrival = None;
        }
        state.table.defer(o, "harvest: at the tree");
    }
}

/// Unit `h`'s follow leg ends at its update after it stopped in the follow
/// range (c-RTW-3: footman (825, 828) at 21.419670): 4 of the order's
/// kept parts go 0.0001 s later and a new walk is made at once.
pub(super) fn follow_leg_ended(state: &mut super::State, h: u32) {
    let tick = state.ticks;
    let due = entries(state, h).is_some_and(|e| e.follow_leg_end.is_some_and(|t| t <= tick));
    if !due {
        return;
    }
    let parts: Vec<u32> = entries(state, h)
        .map(|e| {
            e.follow_leg_end = None;
            let n = e.order.len().saturating_sub(1).min(4);
            e.order.drain(..n).collect()
        })
        .unwrap_or_default();
    for p in parts {
        state.table.defer(p, "move ability: order start");
    }
    walk_made_at_order(state, h);
    if let Some(e) = entries(state, h) {
        e.follow_walk = true;
    }
}

/// Unit `h` takes a patrol order (c-RTW-3: the player's at 13.523731): an
/// order object, its record and one more, all three freed 0.0001 s
/// later (the record, the third, the first), the old order ends, then 12
/// objects of the patrol's start (the last 5 freed 0.0001 s later, from
/// the last; the first 7 kept to the order's end) and the walk.
pub(super) fn patrol_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let first = state.table.take(tick, "patrol order");
    let record = state.table.take(tick, "order record");
    let third = state.table.take(tick, "patrol order");
    state.table.defer(record, "order record");
    state.table.defer(third, "patrol order");
    state.table.defer(first, "patrol order");
    order_ended(state, h);
    let parts = state.table.take_n(tick, 12, "patrol: order start");
    for &e in parts[7..].iter().rev() {
        state.table.defer(e, "patrol: order start");
    }
    if let Some(e) = entries(state, h) {
        e.order = parts[..7].iter().rev().copied().collect();
    }
    walk_made_at_order(state, h);
}

/// Unit `h` takes a script's move order to a point (c-SBG-1, ogre 3 at
/// 1.5 s): as an attack order to a point, with 13 objects of the move
/// ability, the last 7 freed 0.0001 s later and the first 6 kept to the
/// order's end.
///
/// PROVISIONAL: read for a creep that had acquired a target.
pub(super) fn move_point_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "script point order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    // 13 for a unit that had taken a target, 12 for one that had not
    // (c-SBG-1: ogre 3; c-RTW-3: footman (825, 828) at 10.924168, the
    // first 6 kept either way).
    let targeted =
        entries(state, h).is_some_and(|e| !e.acquisition.is_empty() || e.current.is_some());
    order_ended(state, h);
    let n = if targeted { 13 } else { 12 };
    let ability = state.table.take_n(tick, n, "move ability: order start");
    for &e in ability[6..].iter().rev() {
        state.table.defer(e, "move ability: order start");
    }
    let mut kept: Vec<u32> = ability[..6].iter().rev().copied().collect();
    kept.push(order);
    if let Some(e) = entries(state, h) {
        e.order = kept;
    }
    walk_made_at_order(state, h);
}

/// The members `units` take a group's move or right click on the ground
/// (c-RTW-3: 7 footmen at 24.021969): two search helpers, then each
/// member's order as [`move_point_ordered`] without its own walk, then one
/// walk for the group; the helpers are freed at the end.
///
/// The group's walk goes with the last member's order (c-RTW-3: freed at
/// 27.686354, the update after the last member started its queued move).
pub(super) fn group_move_ordered(state: &mut super::State, units: &[u32]) {
    let tick = state.table.now;
    let helpers = state.table.take_n(tick, 2, "search: helper");
    for &h in units {
        let order = state.table.take(tick, "script point order");
        let record = state.table.take(tick, "order record");
        state.table.defer(record, "order record");
        let targeted =
            entries(state, h).is_some_and(|e| !e.acquisition.is_empty() || e.current.is_some());
        order_ended(state, h);
        let n = if targeted { 13 } else { 12 };
        let ability = state.table.take_n(tick, n, "move ability: order start");
        for &e in ability[6..].iter().rev() {
            state.table.defer(e, "move ability: order start");
        }
        let mut kept: Vec<u32> = ability[..6].iter().rev().copied().collect();
        kept.push(order);
        if let Some(e) = entries(state, h) {
            e.order = kept;
            e.group_walk = true;
        }
    }
    let cluster = state.table.take(tick, "walk: cluster");
    let path = state.table.take(tick, "walk: path");
    state
        .table
        .group_walks
        .push((units.to_vec(), vec![path, cluster]));
    for &e in &helpers {
        state.table.free(tick, e, "search: helper");
    }
}

/// Unit `h` takes a script's order of a spell on a point (c-RZJ-1: the
/// Archmage's Blizzards of 2.5 and 9.5): the order and its record, the
/// old order ends, then the ability's objects: walking into range 11 (the
/// last 6 freed 0.0001 s later, the fifth when the cast starts, the first
/// 4 kept with the order) and the walk; cast at once 10, without the one
/// of the cast's start and without a walk.
///
/// PROVISIONAL: when the kept ones go is not read.
pub(super) fn spell_point_ordered(state: &mut super::State, h: u32, at_once: bool) {
    let tick = state.table.now;
    let order = state.table.take(tick, "script point order");
    let record = state.table.take(tick, "order record");
    // Ordered by its player's hero AI, a captain's member lets its captain
    // records go: its member record before the order record, then its
    // target's, tasks and the order's parts; an order record more follows
    // the walk (SPEC-0039; c-SEA-4: the Blood Mage's Flame Strike at
    // 181.102432, 80432, 80434, 80256 .. 80191, then 80449).
    let ai = std::mem::take(&mut state.table.ai_spell_order);
    if ai {
        ai_spell_old_order(state, h, record);
    } else {
        state.table.defer(record, "order record");
    }
    order_ended(state, h);
    let n = if at_once { 10 } else { 11 };
    let ability = state
        .table
        .take_n(tick, n, "spell ability: point order start");
    for &e in ability[n - 6..].iter().rev() {
        state.table.defer(e, "spell ability: point order start");
    }
    let mut kept: Vec<u32> = ability[..4].iter().rev().copied().collect();
    kept.push(order);
    if let Some(e) = entries(state, h) {
        e.order = kept;
        if !at_once {
            e.cast_start = vec![ability[4]];
        }
    }
    if !at_once {
        walk_made_at_order(state, h);
    }
    if ai {
        let extra = state.table.take(tick, "AI spell: order");
        if let Some(e) = entries(state, h) {
            e.order.push(extra);
        }
    }
}

/// The captain's records of hero `h` go at a spell its player's AI orders, with the new
/// order's `record` (`spell_point_ordered`).
fn ai_spell_old_order(state: &mut super::State, h: u32, record: u32) {
    let old = entries(state, h).map(|e| {
        let mut cleanup = std::mem::take(&mut e.captain_cleanup);
        let first = (!cleanup.is_empty()).then(|| cleanup.remove(0));
        let current = e.current.take();
        let tasks: Vec<u32> = std::mem::take(&mut e.captain_tasks)
            .into_iter()
            .rev()
            .collect();
        e.captain_attack = false;
        e.captain_point = false;
        (
            first,
            current
                .into_iter()
                .chain(tasks)
                .chain(cleanup)
                .collect::<Vec<u32>>(),
        )
    });
    // The order's own go from the newest (c-SEA-4: 83264 .. 83259 at
    // 191.600693).
    let mut kept = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    kept.sort_by_key(|&e| std::cmp::Reverse(state.table.creation_of(e)));
    if let Some(e) = entries(state, h) {
        e.order = kept;
    }
    let (first, rest) = old.unwrap_or_default();
    if let Some(f) = first {
        state.table.defer(f, "AI spell: captain record");
    }
    state.table.defer(record, "order record");
    for e in rest {
        state.table.defer(e, "AI spell: captain record");
    }
}

/// A creep's spell ordered by its spell timer (SPEC-0047; c-RZJ-1: the
/// Ogre Lord's Shockwave at 3.177711): as a script's spell order, without
/// a walk; the kept objects go with the cast's end (4.249930).
pub(super) fn creep_spell_ordered(state: &mut super::State, h: u32, turned: bool) {
    if turned {
        spell_order_objects(state, h, "creep spell order");
        return;
    }
    // Not facing its target, as a target spell walking into range: 12,
    // the fifth at the cast's start, the sixth at the order's end, and a
    // walk (c-RZJ-1: the Ogre Lord's second, 12.110987).
    let tick = state.table.now;
    let order = state.table.take(tick, "creep spell order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    order_ended(state, h);
    let ability = state.table.take_n(tick, 12, "spell ability: order start");
    for &e in ability[6..].iter().rev() {
        state.table.defer(e, "spell ability: order start");
    }
    let mut kept: Vec<u32> = ability[..4].iter().rev().copied().collect();
    kept.push(order);
    if let Some(e) = entries(state, h) {
        e.order = kept;
        e.cast_start = vec![ability[4]];
        e.impact = vec![ability[5]];
    }
    walk_made_at_order(state, h);
}

fn spell_order_objects(state: &mut super::State, h: u32, tag: &'static str) {
    let tick = state.table.now;
    let order = state.table.take(tick, tag);
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    order_ended(state, h);
    let ability = state
        .table
        .take_n(tick, 11, "spell ability: point order start");
    for &e in ability[5..].iter().rev() {
        state.table.defer(e, "spell ability: point order start");
    }
    let mut kept: Vec<u32> = ability[..5].iter().rev().copied().collect();
    kept.push(order);
    if let Some(e) = entries(state, h) {
        e.order = kept;
    }
}

/// Unit `h` gets a new walk (an event `cluster` of the path lists): a
/// search helper freed at once, the cluster and the path. The walk it
/// had is given up (`walk_dropped`).
pub(super) fn walk_made(state: &mut super::State, h: u32) {
    walk_dropped(state, h);
    // A new walk takes the place of one made in the cluster pass: stepped
    // in the next cycle again (c-SEA-4: footman 41519's of 182.878738).
    super::movement::first_step_restored(state, h);
    let tick = state.table.now;
    let helper = state.table.take(tick, "search: helper");
    let cluster = state.table.take(tick, "walk: cluster");
    let path = state.table.take(tick, "walk: path");
    state.table.free(tick, helper, "search: helper");
    // The movement it belongs to; one being given now takes its key when
    // the movement is stored (`resolve_walk_keys`).
    match state.unit(Some(h)).and_then(|u| u.movement) {
        Some(m) => {
            state.table.walk_key.insert(path, m.given);
            state.table.walk_key.insert(cluster, m.given);
        }
        None => {
            state
                .table
                .walk_pending
                .insert(h, (vec![path, cluster], None));
        }
    }
    if let Some(e) = entries(state, h) {
        e.walk = vec![path, cluster];
        // A goal in reach after a swing is that walk's alone (c-SAK-1: the
        // Mountain King's attack-move walk of 10000 kept through his stop
        // at 10557).
        e.quiet_walk = false;
    }
    // The objects kept to the end of a backswing after its target's death
    // go with a walk it takes instead of standing (c-RZH-1: creep 13 at
    // 5142, after footman 2's death at 5116).
    let lost = entries(state, h)
        .map(|e| std::mem::take(&mut e.lost_later))
        .unwrap_or_default();
    for e in lost {
        state.table.defer(e, "acquisition: attack object");
    }
}
/// Unit `h` has `walk`, cluster and path, made with the order it was just given: its
/// first search takes none.
fn walk_of_order(state: &mut super::State, h: u32, walk: &[u32]) {
    walk_dropped(state, h);
    if let Some(given) = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map(|m| m.given)
    {
        for &e in walk {
            state.table.walk_key.insert(e, given);
        }
    }
    if let Some(e) = entries(state, h) {
        e.walk = walk.iter().rev().copied().collect();
        e.quiet_walk = false;
        e.walk_ready = true;
    }
}

/// Unit `h` made a walk at its order: its first search takes none.
pub(super) fn walk_made_at_order(state: &mut super::State, h: u32) {
    walk_made(state, h);
    // Made before the order's movement is stored (after a swing), it
    // belongs to that coming movement (c-RXR-1: unit 1048703 at 1235).
    let current = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map(|m| m.given);
    if let Some(given) = current.filter(|&g| g != state.orders_given)
        && let Some(walk) = entries(state, h).map(|e| e.walk.clone())
    {
        for e in &walk {
            // With no such movement it goes by the one it has (c-SEA-4: 117098, 117097
            // of headhunter 40122 at 292.215057).
            state.table.walk_key.insert(*e, given);
        }
        state.table.walk_pending.insert(h, (walk, Some(given)));
    }
    if let Some(e) = entries(state, h) {
        e.walk_ready = true;
    }
}

/// Unit `h` searches a new path: a new walk, unless its order made one.
pub(super) fn path_searched(state: &mut super::State, h: u32) {
    match entries(state, h) {
        Some(e) if e.group_walk => {}
        // A follower keeps the walk of its leg's end through its later legs
        // (c-RTW-3: 828's walk of 21.417406 kept to 91.438118).
        Some(e) if e.follow_walk => {}
        Some(e) if e.walk_ready => e.walk_ready = false,
        Some(_) => walk_made(state, h),
        None => {}
    }
}

/// Unit `h` stands in reach of its target, facing it: the walk of its
/// chase ends (c-SAK-1: the image 20 at 48.718559).
pub(super) fn chase_walk_ended(state: &mut super::State, h: u32) {
    if entries(state, h).is_some_and(|e| !e.walk.is_empty()) {
        walk_dropped(state, h);
    }
}

/// `walk_dropped` at the unit's update of this tick, whenever it is
/// handled: freed at its next update (c-RXI-1: workers going in or
/// starting to wait at 871, their walks freed at 877).
/// Worker `h` starts to wait at a mine: its walk comes to rest and goes at
/// the visit of its movement an update later, after the frees its wait
/// start defers (SPEC-0029; c-SEA-1: peon 10494's 30883, 30882 at
/// 158.723969 after its wait start of 158.694031).
pub(super) fn walk_rests_at_wait(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let before: usize = entries(state, h).map_or(0, |e| e.stale.len());
    walk_dropped_at_update(state, h);
    if let Some(e) = entries(state, h) {
        for (at, _) in e.stale.iter_mut().skip(before) {
            *at = (*at).max(tick + 5);
        }
    }
}

pub(super) fn walk_dropped_at_update(state: &mut super::State, h: u32) {
    let started = std::mem::replace(&mut state.updates_started, state.ticks);
    walk_dropped(state, h);
    state.updates_started = started;
}

/// Unit `h`'s walk stops or is replaced: its path and cluster are freed
/// at its first update after this tick (SPEC-0024, "Walks").
pub(super) fn walk_dropped(state: &mut super::State, h: u32) {
    // The walk of a follow leg or of a group stays to the order's end.
    if entries(state, h).is_some_and(|e| e.follow_walk || e.group_walk) {
        return;
    }
    // That of a wisp turning to a held tree stays to its next order (c-SEA-4:
    // wisp 42666's 91635, 91634, standing since 217.367020, freed at
    // 217.516708, ordered at 217.486771).
    if super::harvest::wisp_turning(state, h) {
        return;
    }
    // A walk made early for a chase to come stays through its order.
    // Not once an update of an earlier tick came after it: the walk was
    // given up there (c-RZH-1: the Mountain King's walk of 5573, update
    // 5574, his goal in 5575, freed at the update after, 5580; one in the
    // goal's own tick keeps it, c-SAK-1: 6955).
    // Nor a dead unit's.
    let alive = state.unit(Some(h)).is_some_and(|u| u.alive);
    let (last_update, now) = (state.last_update_tick, state.ticks);
    if let Some(e) = entries(state, h)
        && std::mem::take(&mut e.early_walk)
        && alive
        && (last_update <= e.early_walk_at || last_update == now)
    {
        return;
    }
    // Given up before the updates of the tick, the unit's update in this
    // tick frees it (c-SAK-1: the Blademaster's fade at 4620, the Mountain
    // King's check at 6234).
    let before_update = state.updates_started != state.ticks
        && state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .is_some_and(|m| m.next_update <= state.ticks);
    let tick = if !state.table.at_fade && !before_update {
        state.table.now
    } else {
        state.table.now.saturating_sub(1)
    };
    // The unit's next update: walks given up by a unit that stands then
    // still go at it (c-SAK-1: the Blademaster at his point, 1573 -> 1579).
    let next = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map(|m| m.next_update);
    if let Some(e) = entries(state, h) {
        let old = std::mem::take(&mut e.walk);
        if !old.is_empty() {
            // Dropped in its update, the stored next update is still this
            // one: the next comes 6 ticks on (SPEC-0018).
            e.stale_update = next.map(|n| if n > tick { n } else { tick + 6 });
        }
        e.stale.extend(old.into_iter().map(|w| (tick, w)));
        e.walk_ready = false;
    }
}

/// The walk unit `h` gave up at its update in this tick goes an update later, its
/// movement gone or not (c-SEA-4: peon 42416's 106894, 106893 at 260.926300).
pub(super) fn stale_at_next_update(state: &mut super::State, h: u32) {
    let next = state.ticks + 6;
    if let Some(e) = entries(state, h)
        && !e.stale.is_empty()
    {
        e.stale_update.get_or_insert(next);
    }
}

/// Unit `h`'s walk given up in this tick stays its own (`harvest::wisp_turning`).
pub(super) fn walk_taken_back(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    if let Some(e) = entries(state, h)
        && e.walk.is_empty()
    {
        let (back, stale): (Vec<_>, Vec<_>) = std::mem::take(&mut e.stale)
            .into_iter()
            .partition(|&(at, _)| at + 1 >= tick);
        e.stale = stale;
        e.walk = back.into_iter().map(|(_, w)| w).collect();
    }
}

/// Unit `h` updates: its retained AI build objects due by now are freed;
/// its given-up walks go at their own movements' visits (`walk_visits`).
pub(super) fn unit_updated(state: &mut super::State, h: u32) {
    let sim_tick = state.ticks;
    let scheduled = entries(state, h)
        .map(|e| {
            let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut e.ai_build_update_cleanup)
                .into_iter()
                .partition(|(at, _)| *at <= sim_tick);
            e.ai_build_update_cleanup = later;
            due.into_iter()
                .flat_map(|(_, entries)| entries)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for entry in scheduled {
        for object in state.objects.values_mut() {
            let super::Object::Unit(u) = object else {
                continue;
            };
            u.entries.order.retain(|&held| held != entry);
            u.entries.harvest_arrive.retain(|&held| held != entry);
            u.entries.walk.retain(|&held| held != entry);
            u.entries.stale.retain(|&(_, held)| held != entry);
            u.entries.ai_harvest_cycle.retain(|&held| held != entry);
        }
        state
            .table
            .defer(entry, "AI build: retained assignment state");
    }
    // Its given-up walks go at their own movements' visits (`walk_visits`).
}

/// The walks made before their movement was stored take its key.
pub(super) fn resolve_walk_keys(state: &mut super::State) {
    let pending = std::mem::take(&mut state.table.walk_pending);
    for (h, (walk, before)) in pending {
        match state.unit(Some(h)).and_then(|u| u.movement) {
            Some(m) if before.is_none_or(|b| m.given > b) => {
                for e in walk {
                    state.table.walk_key.insert(e, m.given);
                }
            }
            _ => {
                state.table.walk_pending.insert(h, (walk, before));
            }
        }
    }
}

/// The given-up walks due in this batch, each with the key of the movement
/// it belongs to: its visit frees it (SPEC-0018, "Order within the batch";
/// SPEC-0024, Walks). A moving unit's walk given up before this tick, a
/// unit at rest's once its update is due. A unit's walks of different
/// movements are visited apart (c-RXR-1: unit 1048704 at 6420).
pub(super) fn walk_visits(state: &super::State) -> Vec<(u64, u32)> {
    let tick = state.table.now;
    let mut visits = Vec::new();
    for &h in &state.units {
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        let e = &u.entries;
        let moving = u.movement.is_some();
        if !moving && !e.stale_update.is_some_and(|n| n <= tick) {
            continue;
        }
        let mut keys: Vec<u64> = Vec::new();
        for &(t, entry) in &e.stale {
            if moving && t >= tick {
                continue;
            }
            let key = state.table.walk_key.get(&entry).copied().unwrap_or(0);
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        visits.extend(keys.into_iter().map(|key| (key, h)));
    }
    visits
}

/// The entries of the walks given up in this tick so far.
pub(super) fn walks_given_up_now(state: &super::State) -> std::collections::BTreeSet<u32> {
    let tick = state.table.now;
    state
        .units
        .iter()
        .filter_map(|&h| state.unit(Some(h)))
        .flat_map(|u| u.entries.stale.iter())
        .filter(|&&(t, _)| t == tick)
        .map(|&(_, e)| e)
        .collect()
}

/// The walks given up since `before` (`walks_given_up_now`) by a hit at place `at` of
/// the update's list, whose own places come after it: they are due in this pass. Each
/// with its place, the newest first.
pub(super) fn walks_left_by_hit(
    state: &mut super::State,
    before: &std::collections::BTreeSet<u32>,
    at: u64,
) -> Vec<(u64, u32)> {
    let tick = state.table.now;
    let mut left = Vec::new();
    for h in state.units.clone() {
        if state.unit(Some(h)).is_none_or(|u| u.movement.is_none()) {
            continue;
        }
        let keys = std::mem::take(&mut state.table.walk_key);
        if let Some(e) = entries(state, h) {
            for (t, entry) in &mut e.stale {
                let key = keys.get(entry).copied().unwrap_or(0);
                if *t == tick && !before.contains(entry) && (1..=at).contains(&key) {
                    *t = tick.saturating_sub(1);
                    if !left.contains(&(key, h)) {
                        left.push((key, h));
                    }
                }
            }
        }
        state.table.walk_key = keys;
    }
    left.sort_by_key(|&(key, _)| std::cmp::Reverse(key));
    left
}

/// The creation number of unit `h`'s given-up walk of movement `key` that
/// its visit frees (`walk_visited`), the newest of them.
pub(super) fn visited_walk_creation(state: &super::State, h: u32, key: u64) -> Option<u32> {
    let u = state.unit(Some(h))?;
    u.entries
        .stale
        .iter()
        .filter(|&&(_, e)| state.table.walk_key.get(&e).copied().unwrap_or(0) == key)
        .map(|&(_, e)| state.table.creation_of(e))
        .max()
}

/// The visit of unit `h`'s given-up walk of the movement `key`
/// (`walk_visits`): path before cluster.
pub(super) fn walk_visited(state: &mut super::State, h: u32, key: u64) {
    let tick = state.table.now;
    let moving = state.unit(Some(h)).is_some_and(|u| u.movement.is_some());
    let keys = std::mem::take(&mut state.table.walk_key);
    let due = entries(state, h)
        .map(|e| {
            let (due, kept) = std::mem::take(&mut e.stale)
                .into_iter()
                .partition::<Vec<_>, _>(|&(t, entry)| {
                    (!moving || t < tick) && keys.get(&entry).copied().unwrap_or(0) == key
                });
            e.stale = kept;
            if !moving && e.stale.is_empty() {
                e.stale_update = None;
            }
            due
        })
        .unwrap_or_default();
    state.table.walk_key = keys;
    // Two walks of one movement: the newest first (c-SCA-1: unit 1048708
    // at 2137, a walk made at its order back after a stun).
    let due: Vec<u32> = due.into_iter().map(|(_, e)| e).collect();
    let mut walks: Vec<&[u32]> = due.chunks(2).collect();
    walks.sort_by_key(|w| std::cmp::Reverse(state.table.creation_of(w[0])));
    for walk in walks {
        let c = state.table.creation_of(walk[0]);
        cluster_walks_flushed(state, Some(c));
        for &entry in walk {
            state.table.walk_key.remove(&entry);
            state.table.free(tick, entry, "walk");
        }
    }
}

/// The newest walk the units' visits of this tick free (`walk_visits`), by
/// creation number.
pub(super) fn newest_visited_walk(state: &super::State) -> Option<u32> {
    if !state.update_now {
        return None;
    }
    let tick = state.table.now;
    let mut newest = None;
    for &h in &state.units {
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        let moving = u.movement.is_some();
        if !moving && !u.entries.stale_update.is_some_and(|n| n <= tick) {
            continue;
        }
        for &(t, entry) in &u.entries.stale {
            if moving && t >= tick {
                continue;
            }
            let c = state.table.creation_of(entry);
            newest = newest.max(Some(c));
        }
    }
    // So do the captains' walks the members' updates free
    // (`captain_walk_freed`; c-SEA-4: 80234 .. 80226 at 180.528625).
    for &h in &state.units {
        if let Some(u) = state.unit(Some(h))
            && u.entries.captain_walk_gone
        {
            for &e in &u.entries.captain_walk {
                newest = newest.max(Some(state.table.creation_of(e)));
            }
        }
    }
    newest
}

/// The walks of `cluster_due` newer than creation `older` (all of them
/// without it) are freed: at their clusters' updates, newer clusters first.
pub(super) fn cluster_walks_flushed(state: &mut super::State, older: Option<u32>) {
    if state.table.cluster_due.is_empty() {
        return;
    }
    // Not before a member's arrival at the first step of a newer cluster.
    if older.is_some() && super::movement::cluster_arrives_at_once(state) {
        return;
    }
    let tick = state.table.now;
    let (due, kept): (Vec<u32>, Vec<u32>) = std::mem::take(&mut state.table.cluster_due)
        .into_iter()
        .partition(|&e| older.is_none_or(|c| state.table.creation_of(e) > c));
    state.table.cluster_due = kept;
    for e in due {
        state.table.free(tick, e, "AI captain: late record");
    }
}

/// The walks the units gave up are freed after the updates of the tick,
/// the newest walk first, each path before its cluster (c-SAK-1: 709,
/// 931, 1027).
pub(super) fn walks_freed(state: &mut super::State) {
    let tick = state.table.now;
    // Units that stand: their walks go at the update they would have had, a
    // tick later when the update cycle itself has moved on by one (c-SEA-4: sea
    // turtle 40974's 97848, 97847 at 237.170837, after the haunted mine's payment
    // of 237.167130).
    let updating = state.update_now;
    let standing: Vec<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&h| updating && state.unit(Some(h)).is_some_and(|u| u.movement.is_none()))
        .collect();
    for h in standing {
        let due = entries(state, h).and_then(|e| {
            (e.stale_update.is_some_and(|n| n <= tick) && !e.stale.is_empty()).then(|| {
                e.stale_update = None;
                std::mem::take(&mut e.stale)
            })
        });
        let due: Vec<u32> = due
            .unwrap_or_default()
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        for walk in due.chunks(2) {
            state.table.walks_due.push(walk.to_vec());
        }
    }
    let mut due = std::mem::take(&mut state.table.walks_due);
    due.sort_by_key(|w| std::cmp::Reverse(state.table.creation_of(w[0])));
    for walk in due {
        for e in walk {
            state.table.free(tick, e, "walk");
        }
    }
}

/// The orders of the game that ended at their points in the updates,
/// after the walks freed there (`game_order_arrived`).
pub(super) fn homes_arrived(state: &mut super::State) {
    for h in std::mem::take(&mut state.table.homes) {
        game_order_arrived(state, h);
    }
}

/// Unit `h` takes a script's order of a spell on a target (c-SAK-1: the
/// Storm Bolt at 2.5 s): the order and its record, the old order ends,
/// then 12 objects of the ability, and a walk when it has to walk into
/// range. The record and the ability's last 6 are freed 0.0001 s later
/// (from the last), the ability's fifth when the cast starts, its first
/// four and the order when the order ends.
///
/// PROVISIONAL: read for Storm Bolt only; when the ability's sixth goes
/// is not read.
pub(super) fn spell_ordered(state: &mut super::State, h: u32, walks: bool) {
    let tick = state.table.now;
    let order = state.table.take(tick, "script target order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    order_ended(state, h);
    // In range and turned, the cast starts at once: 11 objects, the last 6
    // freed 0.0001 s later, the first 5 and the order at the order's end
    // (c-SAK-1: the Storm Bolt of 4400).
    if !walks && state.table.cast_at_once {
        state.table.cast_at_once = false;
        let ability = state.table.take_n(tick, 11, "spell ability: order start");
        for &e in ability[5..].iter().rev() {
            state.table.defer(e, "spell ability: order start");
        }
        let mut kept: Vec<u32> = ability[..5].iter().rev().copied().collect();
        kept.push(order);
        if let Some(e) = entries(state, h) {
            e.order = kept;
        }
        return;
    }
    let ability = state.table.take_n(tick, 12, "spell ability: order start");
    for &e in ability[6..].iter().rev() {
        state.table.defer(e, "spell ability: order start");
    }
    let mut kept: Vec<u32> = ability[..4].iter().rev().copied().collect();
    kept.push(order);
    if let Some(e) = entries(state, h) {
        e.order = kept;
        e.cast_start = vec![ability[4]];
        e.impact = vec![ability[5]];
    }
    if walks {
        walk_made_at_order(state, h);
    }
}

/// Unit `h` gains the buff of aura `ability`: its object, kept while it
/// has the buff (c-RZJ-1 at 1.505). The bearer's own buff has its object
/// from the aura's learning or the unit's making.
///
/// PROVISIONAL: the order of the gains in a check is the order of the
/// bearers, then of the units.
pub(super) fn aura_buff_gained(state: &mut super::State, h: u32, ability: i32) {
    let tick = state.table.now;
    let own = state.unit(Some(h)).is_some_and(|u| {
        u.skills.iter().any(|&(a, _)| a == ability)
            || state
                .data
                .units
                .get(&u.type_id)
                .is_some_and(|t| t.abilities.contains(&ability))
    });
    if own {
        return;
    }
    let o = state.table.take(tick, "aura buff");
    if let Some(e) = entries(state, h) {
        e.aura_buffs.push((ability, o));
    }
    // Brilliance's buff makes a rate part for its mana regeneration
    // (c-RZJ-1: 1444 after the Paladin's buff 1443 at 1.505), Unholy
    // Aura's for its life's (c-SBN-1: 1527 at 12.189039).
    // PROVISIONAL: kept; what frees it is not read.
    let brilliance = state
        .data
        .abilities
        .get(&ability)
        .is_some_and(|d| [*b"AHab", *b"AUau"].contains(&d.code.to_be_bytes()));
    if brilliance {
        state.table.take(tick, "aura buff: rate part");
    }
}

/// The creation number of unit `h`'s buff of aura `ability`.
pub(super) fn aura_buff_creation(state: &super::State, h: u32, ability: i32) -> u32 {
    state
        .unit(Some(h))
        .and_then(|u| u.entries.aura_buffs.iter().find(|b| b.0 == ability))
        .map_or(u32::MAX, |b| state.table.creation_of(b.1))
}

/// Unit `h` loses the buff of aura `ability`: its object goes 0.0001 s
/// later.
pub(super) fn aura_buff_lost(state: &mut super::State, h: u32, ability: i32) {
    let lost = entries(state, h).and_then(|e| {
        let k = e.aura_buffs.iter().position(|b| b.0 == ability)?;
        Some(e.aura_buffs.remove(k).1)
    });
    if let Some(o) = lost {
        state.table.defer(o, "aura buff");
    }
}

/// Unit `h`'s attack ability is removed (`UnitRemoveAbility` 'Aatk'): its
/// object, made with the unit, is freed 0.0001 s later (c-SBG-1: the
/// Mountain King's 13).
pub(super) fn attack_removed(state: &mut super::State, h: u32) {
    if let Some(e) = entries(state, h).and_then(|e| e.attack_ability.take()) {
        state.table.defer(e, "attack ability");
    }
}

/// Unit `h` takes a script's `holdposition` (c-SBG-1, the map start): the
/// order and its record, the old order ends, then 5 objects of the hold's
/// start; all freed 0.0001 s later, the record first, then the 5 (the
/// last first), then the order.
///
/// PROVISIONAL: read for units whose order before was their start order.
pub(super) fn hold_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "script immediate order");
    let record = state.table.take(tick, "order record");
    // A builder leaving its building: the building's rate row and its
    // work's two timers first, its work's parts and order after the record
    // (c-SBZ-1: peasant 0's stop at 19.497728, hub #13).
    let work = entries(state, h)
        .map(|e| std::mem::take(&mut e.work))
        .unwrap_or_default();
    if work.len() == 7 {
        if let Some(b) = state.building_left.take()
            && let Some(o) = entries(state, b).and_then(|e| e.construction_rates.pop())
        {
            state.table.defer(o, "unit state: rate part");
        }
        state.table.defer(work[6], "work order: timer");
        state.table.defer(work[5], "work order: timer");
    }
    state.table.defer(record, "order record");
    if work.len() == 7 {
        for &e in work[..5].iter().rev() {
            state.table.defer(e, "work order");
        }
    }
    order_ended(state, h);
    // A group member's walk, kept through its order, goes now (c-RTW-3:
    // the stop of 27.921314, the last member's walk freed at its update).
    walk_dropped(state, h);
    let start = state.table.take_n(tick, 5, "hold: order start");
    for &e in start.iter().rev() {
        state.table.defer(e, "hold: order start");
    }
    state.table.defer(order, "script immediate order");
}

/// Unit `h` takes a script's order of a spell without a target (c-SAK-1:
/// the Mirror Image at 7101): the order and its record, the old order
/// ends, then 9 objects of the ability. The record and the ability's last
/// 5 are freed 0.0001 s later (from the last), its first 4 and the order
/// when the order ends.
///
/// PROVISIONAL: when the kept ones go is not read.
pub(super) fn immediate_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "script immediate order");
    let record = state.table.take(tick, "order record");
    // Ordered by its player's AI, the order that waits behind the cast is one record
    // more (SPEC-0040; c-SEA-4: 110852 .. 110863 at 274.217804).
    let ai = std::mem::take(&mut state.table.ai_spell_order);
    if ai {
        ai_spell_old_order(state, h, record);
    } else {
        state.table.defer(record, "order record");
    }
    order_ended(state, h);
    let ability = state.table.take_n(tick, 9, "spell ability: order start");
    for &e in ability[4..].iter().rev() {
        state.table.defer(e, "spell ability: order start");
    }
    let mut kept: Vec<u32> = ability[..4].iter().rev().copied().collect();
    kept.push(order);
    if ai {
        kept.push(state.table.take(tick, "AI spell: order"));
    }
    if let Some(e) = entries(state, h) {
        e.order = kept;
    }
}

/// Unit `h` takes Divine Shield, an order without a target and without a
/// cast time (c-RZJ-1: the Paladin at 24.0): the order and its record;
/// the object its old order kept for an impact goes first, then the
/// record and the old order's objects. The order is given back, freed
/// 0.0001 s later after the effect.
pub(super) fn divine_shield_ordered(state: &mut super::State, h: u32) -> u32 {
    let tick = state.table.now;
    let order = state.table.take(tick, "script immediate order");
    let record = state.table.take(tick, "order record");
    impact_unused(state, h);
    state.table.defer(record, "order record");
    order_ended(state, h);
    order
}

/// Unit `h`'s Divine Shield takes effect at queue time `at` for `seconds`:
/// the effect's event, then the buff's object, freed at the buff's end
/// (c-RZJ-1: 3680, 23.996973 to 38.996883).
pub(super) fn divine_shield_effect(state: &mut super::State, h: u32, at: u32, seconds: u32) {
    spell_effect_event(state, h);
    let tick = state.table.now;
    let buff = state.table.take(tick, "Divine Shield: buff");
    state
        .table
        .free_at_q(ow3_math::add(at, seconds), buff, "Divine Shield: buff");
}

/// Unit `h` is ordered the spell it is casting again before its effect:
/// the order is taken and kept.
///
/// PROVISIONAL: when it is freed is not read (not by 60 s in c-SAK-1).
pub(super) fn spell_ordered_again(state: &mut super::State) {
    let tick = state.table.now;
    state.table.take(tick, "script target order");
}

/// Unit `h`'s cast ends with the object kept for an impact unused (a
/// target spell without a missile): freed 0.0001 s later, before the
/// order's.
pub(super) fn impact_unused(state: &mut super::State, h: u32) {
    let kept = entries(state, h).map(|e| std::mem::take(&mut e.impact));
    for e in kept.unwrap_or_default() {
        state.table.defer(e, "spell ability: order start");
    }
}

/// Unit `h` starts a cast: the object of its order kept to then is freed.
pub(super) fn cast_started(state: &mut super::State, h: u32) {
    // At the tick's end (c-RZJ-1: the Ogre Lord's 2465 at 12.153961,
    // after the walks freed at its update).
    let start = entries(state, h).map(|e| std::mem::take(&mut e.cast_start));
    for e in start.unwrap_or_default() {
        state.table.defer(e, "spell ability: order start");
    }
    // The walk into range ends.
    walk_dropped(state, h);
    // A Town Portal's eight, for ten seconds (c-SEA-4: 108905 .. 108912 from
    // 268.278412 to 278.276978).
    let ports = state
        .unit(Some(h))
        .and_then(|u| u.casting)
        .is_some_and(|c| c.order_id == super::portal::ORDER);
    if ports {
        let tick = state.table.now;
        // Its mana watches and the record of its making go (c-SEA-4: the Blademaster's
        // 66299 and 66326 at 268.278503).
        // PROVISIONAL: read on this one; why they go is not read.
        let gone = entries(state, h).map(|e| {
            let watches = std::mem::take(&mut e.mana_watches);
            e.portal_costs = watches.iter().map(|w| w.0).collect();
            let mut gone: Vec<u32> = watches.into_iter().map(|w| w.1).collect();
            gone.extend(e.made_kept.take());
            gone
        });
        for e in gone.unwrap_or_default() {
            state.table.defer(e, "portal: channel");
        }
        let end = ow3_math::add(state.timers.time(), 10f32.to_bits());
        // Their order at the end (c-SEA-4: 108907, 108908, 108906, 108905, 108911,
        // 108912, 108910, 108909 at 278.276978).
        let parts = state.table.take_n(tick, 8, "portal: channel");
        for i in [2, 3, 1, 0, 6, 7, 5, 4] {
            state.table.free_at_q(end, parts[i], "portal: channel");
        }
    }
    // A Cannibalize's channel: a part freed at the end of the tick and two
    // kept (SPEC-0051; c-SEA-4: ghoul 42830 at 187.728653, 83167 .. 83169).
    let eats = state
        .unit(Some(h))
        .and_then(|u| u.casting)
        .is_some_and(|c| c.order_id == super::cast::CANNIBALIZE_ORDER);
    if eats {
        let tick = state.table.now;
        let part = state.table.take(tick, "cannibalize: channel");
        state.table.defer(part, "cannibalize: channel");
        // A Graveyard's corpse leaves its place as the meal begins.
        let corpse = super::cast::cast_target(state, h);
        if let Some(corpse) = corpse {
            let q = state.event_time.unwrap_or_else(|| state.timers.time());
            super::graveyard::corpse_eaten(state, corpse, q);
        }
        let parts = state.table.take_n(tick, 2, "cannibalize: channel");
        if let Some(e) = entries(state, h) {
            e.eating = vec![parts[1], parts[0]];
        }
        // The corpse's death objects still waiting go, the newest first
        // (c-SEA-4: troll 40672's 81346 .. 81344).
        if let Some(corpse) = corpse {
            let pending: Vec<u32> = dead_queue_of(state, corpse)
                .into_iter()
                .filter(|&e| {
                    state.table.timed_q.iter().any(|t| t.1 == e)
                        || state.table.rest_q.iter().any(|t| t.1 == e)
                        || state.table.rest_w.iter().any(|t| t.1 == e)
                        || state.table.timed_w.iter().any(|t| t.1 == e)
                })
                .collect();
            state.table.timed_q.retain(|t| !pending.contains(&t.1));
            state.table.rest_q.retain(|t| !pending.contains(&t.1));
            state.table.rest_w.retain(|t| !pending.contains(&t.1));
            state.table.timed_w.retain(|t| !pending.contains(&t.1));
            if let Some(e) = entries(state, corpse) {
                e.dead_queue.retain(|x| !pending.contains(x));
            }
            let mut pending = pending;
            pending.sort_by_key(|&e| std::cmp::Reverse(state.table.creation_of(e)));
            for e in pending {
                state.table.defer(e, "cannibalize: corpse");
            }
        }
    }
}

/// Unit `h` takes a target at an acquisition (SPEC-0024, "Acquisition";
/// c-SAK-1 from 3.51 s), after the event's objects:
/// - on attack-move, 7: the last two freed 0.0001 s later (the last
///   first), the fifth at the end of the reaction delay, the fourth at the
///   target's death, the first three at the unit's next acquisition; the
///   attack-move goes on;
/// - without an order, 10: an attack order of its own, the last two freed
///   0.0001 s later, the eighth at the end of the reaction delay, the
///   others with the order;
/// - with an attack order of its own already, 2 and a new walk at once:
///   the first freed at the new target's death, the second 0.0001 s
///   later (c-SAK-1: gnoll 12 at 908).
pub(super) fn acquired(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let at = state.table.next_creation();
    if let Some(e) = entries(state, h) {
        e.taken_at = at;
        e.by_call = false;
    }
    let target = state.unit(Some(h)).and_then(|u| {
        u.movement.and_then(|m| match m.order {
            super::movement::Order::Attack { target } => Some(target),
            _ => None,
        })
    });
    // A unit given its captain's group attack to a point takes its target
    // with four records, three kept with that order, the fourth freed at
    // the end of the tick, and a walk (SPEC-0027; c-SEA-4: the Crypt Lord on
    // troll 40672 at 178.048782, 79557 .. 79563).
    // Waiting a reaction delay it takes seven: the four, one freed at the
    // delay's end, two at the end of the tick (the last first); its walk
    // comes at the delay's end (c-SEA-4: ghoul 42460 at 183.622192, 81645 ..
    // 81651, 81649 freed at 183.781952).
    if entries(state, h).is_some_and(|e| e.captain_point) && super::movement::reacting(state, h) {
        let parts = state.table.take_n(tick, 7, "captain: acquisition");
        state.table.defer(parts[6], "captain: acquisition");
        state.table.defer(parts[5], "captain: acquisition");
        if let Some(e) = entries(state, h) {
            e.captain_point = false;
            e.captain_tasks = parts[..3].to_vec();
            e.reaction.push(parts[4]);
            e.current = Some(parts[3]);
            // An earlier acquisition's mark is over: this delay's end makes a walk.
            e.walk_at_acquire = false;
            // The walk made at a net's hit stands for its walk (c-SEA-4:
            // footman 41519's 83935, 83934 at 196.310806).
            if e.walk.is_empty() && e.ensnare.len() >= 16 {
                e.walk = e.ensnare.drain(14..16).collect();
            }
            e.walk_stops = true;
        }
        // Its update of this tick already come, at once (ours runs the checks
        // after the updates; the game's check comes before that update). Not
        // after a check later than it (c-SEA-4: ghoul 42830 at q 238.371170,
        // its walk to 238.398285).
        let later = state
            .check_times
            .iter()
            .any(|&(c, at)| c == h && f32::from_bits(at) > f32::from_bits(state.update_time));
        if state.updated.contains(&h) && !later {
            // Given up already, it waits for a visit: freed now, as stored.
            let walk = entries(state, h).map(|e| {
                e.walk_stops = false;
                let mut walk: Vec<u32> = std::mem::take(&mut e.stale)
                    .into_iter()
                    .map(|(_, w)| w)
                    .collect();
                walk.extend(std::mem::take(&mut e.walk).into_iter().rev());
                walk
            });
            for e in walk.unwrap_or_default() {
                state.table.free(tick, e, "walk");
            }
        }
        return;
    }
    if entries(state, h).is_some_and(|e| e.captain_point) {
        let parts = state.table.take_n(tick, 4, "captain: acquisition");
        // It leaves the walk of the group's order, which goes at the next update with
        // the last member on it, the order's group record an update later (c-SEA-4:
        // the Crypt Lord's 104001, 104000 at 261.916199 and 103954 at 261.946045,
        // ghoul 42894's 104474, 104473 at 261.975891).
        captain_order_left(state, h);
        // The walk it takes is its own (c-SEA-4: beetle 39552's 107170, 107169,
        // standing at its target from 262.667328, at 262.697174).
        if let Some(e) = entries(state, h) {
            e.group_walk = false;
        }
        walk_made_at_order(state, h);
        state.table.defer(parts[3], "captain: acquisition");
        // A target in reach: the walk ends at the first update that starts
        // with the heading on it (c-SEA-4: the Crypt Lord, turned at
        // 178.073730, in range at 178.098679, walk freed 178.128616).
        let in_reach = target.is_some_and(|t| super::movement::reaches(state, h, t));
        if let Some(e) = entries(state, h) {
            e.captain_point = false;
            e.captain_tasks = parts[..3].to_vec();
            e.quiet_walk |= in_reach;
            // Its reaction delay's end makes no other walk (c-SEA-4: the Blood
            // Mage's walk to 36720 of 182.798904 kept to 182.868759).
            e.walk_at_acquire = true;
        }
        return;
    }
    // A member on its captain's attack takes a new target as one with an
    // attack of its own, the third task of that order standing for the old
    // target's object (c-SEA-4: ghoul 43414 at 176.008026, 77337 freed).
    if let Some(e) = entries(state, h)
        && e.captain_attack
        && e.current.is_none()
        && e.captain_tasks.len() == 3
    {
        e.current = e.captain_tasks.pop();
    }
    // Its captain's walk goes at its next update (c-SEA-4: 77341, 77340 at
    // 176.032974).
    if entries(state, h).is_some_and(|e| e.captain_attack) {
        captain_walk_given_up(state, h);
    }
    if entries(state, h).is_some_and(|e| e.own_attack || e.captain_attack) {
        // The object of the old target goes 0.0001 s later; those kept to
        // the target's death follow the new one (c-SAK-1: gnoll 12, 908
        // and 4764).
        // A reaction delay still running goes first (c-RZJ-1: 2903, then
        // the old target's 2902, at 15.708464).
        let old = entries(state, h).map(|e| {
            let mut old = std::mem::take(&mut e.reaction);
            old.extend(e.current.take());
            old
        });
        for c in old.unwrap_or_default() {
            state.table.defer(c, "acquisition: attack object");
        }
        let a = state.table.take_n(tick, 2, "acquisition: extra object");
        state.table.defer(a[1], "acquisition: extra object");
        if let (Some(e), Some(t)) = (entries(state, h), target) {
            // The first is the new target's object (c-SAK-1: freed at the
            // next change at 1127, at the target's death at 4764).
            e.current = Some(a[0]);
            for d in &mut e.target_death {
                d.0 = t;
            }
        }
        walk_made_at_order(state, h);
        // A captain's member's walk of the switch is a cluster of its own,
        // newer than those before it (c-SEA-4: footman 42667's walk of
        // 180.513657, visited at 180.773117 before sea turtle 40846's of
        // 180.348999).
        if entries(state, h).is_some_and(|e| e.captain_attack)
            && let Some((walk, _)) = state.table.walk_pending.remove(&h)
        {
            state.orders_given += 1;
            let given = state.orders_given;
            for e in walk {
                state.table.walk_key.insert(e, given);
            }
        }
        // Several units switching together have their movements stored before
        // these records: the walk is the stored movement's own (c-SEA-4: troll
        // 39946's 98800, 98799 at 236.387466 after troll 39976's, before the
        // sea turtle 41166's arrival).
        let stored = state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .filter(|m| {
                target.is_some_and(|t| m.order == super::movement::Order::Attack { target: t })
            })
            .map(|m| m.given);
        if let Some(given) = stored
            && let Some((walk, _)) = state.table.walk_pending.remove(&h)
        {
            for e in walk {
                state.table.walk_key.insert(e, given);
            }
        }
        return;
    }
    // On attack-move, still attacking an acquired target: the object kept
    // to that target's death goes 0.0001 s later, and the same 2 and walk
    // (c-SAK-1: footman 7 answering a call at 965).
    // So does a creep that took its target walking back to its guard
    // point (c-RZJ-1: the kobold of 24.186941 again at 25.686689).
    let attacking = entries(state, h).is_some_and(|e| !e.target_death.is_empty());
    if attacking {
        // A reaction delay still running goes first (c-SAK-1: ogre 18 at
        // 2927).
        let old = entries(state, h).map(|e| {
            let mut old = std::mem::take(&mut e.reaction);
            old.extend(
                std::mem::take(&mut e.target_death)
                    .into_iter()
                    .map(|(_, o)| o),
            );
            old
        });
        for o in old.unwrap_or_default() {
            state.table.defer(o, "acquisition: attack object");
        }
        let a = state.table.take_n(tick, 2, "acquisition: extra object");
        state.table.defer(a[1], "acquisition: extra object");
        if let (Some(e), Some(t)) = (entries(state, h), target) {
            e.target_death = vec![(t, a[0])];
        }
        walk_made_at_order(state, h);
        return;
    }
    // An engaged unit's answer to a hit lets go only the first of its last
    // acquisition's (c-SCA-1: the turtle's 1147 at 9.35943, its 1145 and
    // 1146 kept).
    // PROVISIONAL: when the kept two go is not read.
    if state.table.answering && entries(state, h).is_some_and(|e| e.engaged) {
        let first = entries(state, h)
            .and_then(|e| (!e.acquisition.is_empty()).then(|| e.acquisition.remove(0)));
        if let Some(o) = first {
            state.table.defer(o, "acquisition: attack object");
        }
    }
    let answering = state.table.answering && entries(state, h).is_some_and(|e| e.engaged);
    if !answering {
        let old = entries(state, h).map(|e| std::mem::take(&mut e.acquisition));
        for e in old.unwrap_or_default() {
            state.table.defer(e, "acquisition: attack object");
        }
    }
    // A unit without any order makes an attack order of its own; one on
    // attack-move or with an order of the game (a creep going home) not
    // (c-SAK-1: ogre 18 at 2915).
    let own = state.unit(Some(h)).is_some_and(|u| {
        u.attack_move.is_none()
                && !u.entries.game_order
                // Nor one walking back to its guard point after its target's
                // death (c-SAK-1: gnoll 12 at 4766).
                && !u.entries.guard_walk
    });
    if let Some(e) = entries(state, h) {
        e.guard_walk = false;
    }
    // One already engaged (a wake's attack-move): four, the fourth freed
    // 0.0001 s later, and a chase walk when its target is out of reach
    // (c-SCA-1: the turtle at 7.009730, hub #14).
    // PROVISIONAL: only a wake marks a unit engaged; when it goes back to
    // idle is not read.
    // Its answer to a hit: two and its walk (c-SCA-1: the turtle answering
    // the archer at 9.35943, hub #14).
    if !own && state.table.answering && entries(state, h).is_some_and(|e| e.engaged) {
        let a = state.table.take_n(tick, 2, "acquisition: extra object");
        state.table.defer(a[1], "acquisition: extra object");
        if let Some(e) = entries(state, h) {
            e.acquisition.push(a[0]);
        }
        walk_made_at_order(state, h);
        if let Some(e) = entries(state, h) {
            e.walk_at_acquire = true;
        }
        return;
    }
    if !own && entries(state, h).is_some_and(|e| e.engaged) {
        let a = state.table.take_n(tick, 4, "acquisition: attack object");
        state.table.defer(a[3], "acquisition: attack object");
        if let Some(e) = entries(state, h) {
            e.acquisition = vec![a[2], a[1], a[0]];
        }
        if target.is_some_and(|t| !super::movement::reaches(state, h, t)) {
            walk_made_at_order(state, h);
            if let Some(e) = entries(state, h) {
                e.walk_at_acquire = true;
            }
        }
        return;
    }
    let n = if own { 10 } else { 7 };
    let a = state.table.take_n(tick, n, "acquisition: attack object");
    state.table.defer(a[n - 1], "acquisition: attack object");
    state.table.defer(a[n - 2], "acquisition: attack object");
    if own {
        // Its old order ends at the end of the tick (c-SAK-1: kobold 10's
        // order back after its stun, freed after the hit of 1745).
        let old = entries(state, h).map(|e| {
            let mut old: Vec<u32> = Vec::new();
            if std::mem::take(&mut e.own_attack) {
                old.extend(e.current.take());
                old.extend(
                    std::mem::take(&mut e.target_death)
                        .into_iter()
                        .map(|(_, o)| o),
                );
            }
            old.extend(std::mem::take(&mut e.order));
            old
        });
        if let Some(e) = entries(state, h) {
            e.old_order = old.unwrap_or_default();
        }
        state.table.ends_late.push(h);
    }
    if let Some(e) = entries(state, h) {
        e.reaction = vec![a[n - 3]];
        // An earlier acquisition's mark is over: this delay's end makes a walk (c-SEA-4:
        // ghoul 42830's 114514 .. 114516 at 283.335815).
        e.walk_at_acquire = false;
        if own {
            // The first three go with the order, the next three at the
            // target's death, the seventh when the target changes.
            e.order = vec![a[2], a[1], a[0]];
            e.current = Some(a[6]);
            if let Some(t) = target {
                e.target_death = vec![(t, a[5]), (t, a[4]), (t, a[3])];
            }
            e.own_attack = true;
        } else {
            e.acquisition = vec![a[2], a[1], a[0]];
            if let Some(t) = target {
                e.target_death.push((t, a[n - 4]));
            }
        }
    }
}

/// Unit `h`'s reaction delay ends: its acquisition's object kept to then
/// is freed 0.0001 s later.
pub(super) fn reaction_ended(state: &mut super::State, h: u32) {
    let reaction = entries(state, h).map(|e| std::mem::take(&mut e.reaction));
    for e in reaction.unwrap_or_default() {
        state.table.defer(e, "acquisition: attack object");
    }
}

/// Unit `dead` died: the acquisitions that took it free their objects
/// kept to its death.
pub(super) fn target_died(state: &mut super::State, dead: u32) {
    // The attackers in the order they took their targets, each one's
    // objects from the last (c-SAK-1: footman 2 before the Mountain King
    // at 4700).
    let mut units = state.units.clone();
    units.sort_by_key(|&h| state.unit(Some(h)).map_or(u32::MAX, |u| u.entries.taken_at));
    let resumed = std::mem::take(&mut state.table.resumed);
    for h in units {
        let goes_on = resumed.contains(&h);
        let held = entries(state, h).map(|e| {
            let (gone, kept) = std::mem::take(&mut e.target_death)
                .into_iter()
                .partition::<Vec<_>, _>(|&(t, _)| t == dead);
            e.target_death = kept;
            // The object of the current target goes first.
            let current = if gone.is_empty() {
                None
            } else {
                e.current.take()
            };
            // One going on with its attack-move frees its acquisition too.
            let acquisition = if goes_on {
                std::mem::take(&mut e.acquisition)
            } else {
                Vec::new()
            };
            current
                .into_iter()
                .chain(gone.into_iter().map(|(_, o)| o))
                .chain(acquisition)
                .collect::<Vec<_>>()
        });
        for o in held.unwrap_or_default() {
            state.table.defer(o, "acquisition: attack object");
        }
    }
    state.table.dying = None;
}

/// `EVENT_UNIT_ACQUIRED_TARGET` of common.j.
const EVENT_UNIT_ACQUIRED_TARGET: i32 = 60;

/// Unit `h` answers a call (SPEC-0019): its acquired-target event's
/// objects and those of the attack are taken at the call, before the hit
/// that made it ends (c-SAK-1: footman 7 at 965); its triggers run later
/// without objects (`widgets::acquired_at_call`).
pub(super) fn call_answered(state: &mut super::State, h: u32) {
    let registrations = state
        .events
        .iter()
        .filter(|r| {
            matches!(**r, super::widgets::Registration::Unit { unit, event, .. }
                if unit == h && event == EVENT_UNIT_ACQUIRED_TARGET)
        })
        .count();
    event_without_triggers(state, registrations);
    // In the backswing after a kill the answer only records the target
    // (SPEC-0019, "During such a backswing"; c-SAK-1: gnoll 17 at 4766).
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    let recording = state.unit(Some(h)).is_some_and(|u| {
        u.attack
            .is_none_or(|a| state.unit(Some(a.target)).is_none_or(|t| !t.alive))
            && f32::from_bits(u.backswing_end) > f32::from_bits(now)
    });
    if recording {
        return;
    }
    state.table.answering = true;
    acquired(state, h);
    state.table.answering = false;
    if let Some(e) = entries(state, h) {
        e.by_call = true;
    }
}

/// Unit `h`'s mana crossed the cost of an ability it learned: the watch
/// on it is made anew (for the other direction) and the old one freed
/// 0.0001 s later (c-SAK-1: the Mountain King's third Storm Bolt at 4480
/// took him below 75).
///
/// PROVISIONAL: the watch's limit taken to be the cost; the crossing back
/// up is checked at the end of each tick.
pub(super) fn mana_watches(state: &mut super::State, h: u32, spent: i32) {
    mana_watches_crossed(state, h, spent);
    // A cost paid re-bases the mana (c-SAK-1: 39.896290).
    if spent > 0 {
        let clock = state.move_clock;
        watches_rebased(state, h, clock);
    }
}

/// A script set unit `h`'s mana (`SetUnitState`): its watches take the
/// side of their costs it is on now, making nothing (c-SCC-1: the nwna and
/// nwns set to 0 make no watch at the start of play, hub #15).
///
/// PROVISIONAL: read for a set below the costs before play.
pub(super) fn mana_set(state: &mut super::State, h: u32) {
    let Some(mana) = state.unit(Some(h)).map(|u| f32::from_bits(u.mana.value())) else {
        return;
    };
    let mut below = Vec::new();
    if let Some(e) = entries(state, h) {
        for w in &mut e.mana_watches {
            w.2 = mana >= w.0 as f32;
            if !w.2 && !e.watch_checks.iter().any(|c| c.0 == w.1) {
                below.push(w.1);
            }
        }
    }
    // A watch now below its cost is checked from the set on, as one made
    // below it (c-SEA-1: the nwna 3324 and 3254, set to 0 at the start,
    // their War Stomp watches fired at 60.070202 when the mana reached 90).
    for entry in below {
        watch_scheduled(state, h, entry);
    }
}

fn mana_watches_crossed(state: &mut super::State, h: u32, spent: i32) {
    let tick = state.table.now;
    let Some(mana) = state
        .unit(Some(h))
        .map(|u| f32::from_bits(u.mana.value()) - spent as f32)
    else {
        return;
    };
    let watches = entries(state, h)
        .map(|e| e.mana_watches.clone())
        .unwrap_or_default();
    // The old watches go 0.0001 s later, the newest first (c-RZH-1: the
    // Mountain King's Thunder Clap at 26.40, 2947 then 1167; c-RZJ-1: the
    // Archmage's 2814 then 1230 at 22.797274).
    let mut old = Vec::new();
    for (k, (cost, entry, above)) in watches.into_iter().enumerate() {
        let now = mana >= cost as f32;
        if now == above {
            continue;
        }
        // Back above the cost, the watch fires at its next check
        // (`watches_checked`).
        if now {
            continue;
        }
        let new = state.table.take(tick, "unit state: limit watch");
        day_watch_replaced(state, h, entry, new);
        old.push(entry);
        if let Some(e) = entries(state, h) {
            e.mana_watches[k] = (cost, new, now);
            e.watch_checks.retain(|&(w, _)| w != entry);
        }
        watch_scheduled(state, h, new);
    }
    old.sort_by_key(|&e| std::cmp::Reverse(state.table.creation(e)));
    for entry in old {
        state.table.defer(entry, "unit state: limit watch");
    }
}

/// The step of a watch's checks while its cost is far (c-SAK-1: the
/// Mountain King's 3914, made at 22.397242, checked at 26.39724).
const WATCH_STEP: f32 = 4.0;

/// A watch `entry` of unit `h` below its cost is made: its first check
/// comes 4.0 s after the last re-base of the mana, by the world clock
/// (c-SAK-1: the watch learned at the level-up of 30.255922 counts from
/// the rate change of 30.256021).
pub(super) fn watch_scheduled(state: &mut super::State, h: u32, entry: u32) {
    let clock = state.move_clock;
    if let Some(e) = entries(state, h) {
        let base = if f32::from_bits(e.watch_base) > f32::from_bits(clock) {
            e.watch_base
        } else {
            clock
        };
        e.watch_checks
            .push((entry, ow3_math::add(base, WATCH_STEP.to_bits())));
    }
}

/// Unit `h`'s mana is re-based at world clock `base`: every watch below
/// its cost is checked next 4.0 s from it, or where the mana reaches it (c-SAK-1: the Mountain King's
/// watches at the fourth bolt's cost, 39.896290 -> 43.896290).
pub(super) fn watches_rebased(state: &mut super::State, h: u32, base: u32) {
    let Some((mana, rate)) = state.unit(Some(h)).map(|u| {
        (
            f32::from_bits(u.mana.value()),
            f32::from_bits(u.mana.rate()),
        )
    }) else {
        return;
    };
    if let Some(e) = entries(state, h) {
        e.watch_base = base;
        for c in &mut e.watch_checks {
            // A nearer crossing comes first, at the value and the rate after the
            // change (SPEC-0013, "Cost watches"; c-SEA-4: the Blood Mage's 84844
            // re-based at 249.939377, fired at 251.095688).
            let near = e
                .mana_watches
                .iter()
                .find(|w| w.1 == c.0)
                .map(|w| (w.0 as f32 + 0.1 - mana) / rate)
                .filter(|&n| rate > 0.0 && n > 0.0 && n < WATCH_STEP)
                .unwrap_or(WATCH_STEP);
            c.1 = ow3_math::add(base, near.to_bits());
        }
    }
}

/// Unit `h`'s mana rate changed (c-SAK-1: the Mountain King's level-up,
/// rate changed at 30.256021, next checks 34.25602).
pub(super) fn watches_rescheduled(state: &mut super::State, h: u32) {
    // The change is stamped 0.0001 s after the clock of the tick
    // (30.255922 + 0.0001).
    let change = ow3_math::add(state.move_clock, crate::timers::MIN_TIMEOUT);
    watches_rebased(state, h, change);
}

/// The checks of unit `h`'s watches below their costs, on the world
/// clock at the start of the next tick: one whose cost is passed fires,
/// made anew above it and the old freed 0.0001 s later; else the next
/// check comes where the mana reaches the cost + 0.1, or 4.0 s on when
/// that is later (c-SAK-1: the Mountain King's at 38.25602, next
/// 39.508526, fired 7903; the Blademaster's at 52.478168, next
/// 55.605343).
pub(super) fn watches_checked(state: &mut super::State, h: u32, before: u32) {
    let tick = state.table.now;
    let clock = state.move_clock;
    let due: Vec<(u32, u32)> = entries(state, h)
        .map(|e| {
            e.watch_checks
                .iter()
                .filter(|&&(_, n)| f32::from_bits(n) < f32::from_bits(before))
                .copied()
                .collect()
        })
        .unwrap_or_default();
    let Some((mana, rate)) = state.unit(Some(h)).map(|u| {
        (
            f32::from_bits(u.mana.value()),
            f32::from_bits(u.mana.rate()),
        )
    }) else {
        return;
    };
    for (entry, at) in due {
        let cost = entries(state, h)
            .and_then(|e| e.mana_watches.iter().find(|w| w.1 == entry).map(|w| w.0));
        let Some(cost) = cost else {
            if let Some(e) = entries(state, h) {
                e.watch_checks.retain(|&(w, _)| w != entry);
            }
            continue;
        };
        // The value at the check's own time: the world clock stands there while it runs
        // (SPEC-0018; c-SEA-4: the Blademaster's watch for 125.1, checked at 287.1878 and
        // fired at 287.812805).
        let value = state
            .unit(Some(h))
            .map_or(mana, |u| f32::from_bits(u.mana.value_at(at)));
        // The watch tests the cost plus 0.1 (c-SEA-1: the nwns' Roar watches,
        // cost 100, at 80.079994 with the mana from 0 at 1.25 a second).
        if value >= cost as f32 + 0.1 {
            let new = state.table.take(tick, "unit state: limit watch");
            day_watch_replaced(state, h, entry, new);
            state.table.defer(entry, "unit state: limit watch");
            if let Some(e) = entries(state, h) {
                e.watch_checks.retain(|&(w, _)| w != entry);
                if let Some(w) = e.mana_watches.iter_mut().find(|w| w.1 == entry) {
                    w.1 = new;
                    w.2 = true;
                }
            }
            continue;
        }
        let near = if rate > 0.0 {
            (cost as f32 + 0.1 - value) / rate
        } else {
            f32::INFINITY
        };
        let step = if near < WATCH_STEP { near } else { WATCH_STEP };
        // Counted from the check's own time (26.397 -> 30.397).
        let next = ow3_math::add(at, step.to_bits());
        // A check just short of it comes again at the next tick, at that
        // tick's value (c-SEA-1: the nwna's War Stomp watch, cost 90, 90.09999
        // at 60.066658, fired at 60.070202).
        let next = if f32::from_bits(next) <= f32::from_bits(at) {
            ow3_math::add(clock, crate::timers::TICK)
        } else {
            next
        };
        if let Some(e) = entries(state, h)
            && let Some(c) = e.watch_checks.iter_mut().find(|c| c.0 == entry)
        {
            c.1 = next;
        }
    }
}

/// Unit `h`'s attack ends at its Wind Walk's fade (c-SAK-1: the
/// Blademaster at 4620): one object kept with its order, and the objects
/// kept to its target's death freed at once.
pub(super) fn attack_ended_at_fade(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let o = state.table.take(tick, "attack ends");
    // Its objects kept to the target's death go now; the new one goes
    // first at its next order (4800).
    let gone = entries(state, h).map(|e| {
        let gone: Vec<u32> = e
            .current
            .replace(o)
            .into_iter()
            .chain(
                std::mem::take(&mut e.target_death)
                    .into_iter()
                    .map(|(_, t)| t),
            )
            .collect();
        gone
    });
    // They go after the fade's state parts (`wind_walk_faded`).
    let gone = gone.unwrap_or_default();
    if let Some(e) = entries(state, h) {
        e.fade.extend(gone);
    }
}

/// Unit `h`'s attack on a unit that died ends: one object, freed 0.0001 s
/// later, or kept with the move it takes up instead (`kept`; a creep
/// whose return waited behind the attack) (SPEC-0024, "Unit death";
/// c-SAK-1: 4764).
pub(super) fn attack_ended(state: &mut super::State, h: u32, kept: bool) {
    let tick = state.table.now;
    let o = state.table.take(tick, "attack ends at the target death");
    if kept {
        // Kept with the move it goes on to (`queue_taken_up`).
        if let Some(e) = entries(state, h) {
            match e.current {
                None => e.current = Some(o),
                Some(_) => e.order.insert(0, o),
            }
        }
    } else {
        state.table.defer(o, "attack ends at the target death");
    }
}

/// Unit `h`'s script attack order lost its target: the sixth of its start
/// objects goes, 0.0001 s later (c-SBL-1: 1275 at kobold 3's death).
/// Returned, for 0.0001 s later after the attack's end, the rest of a unit
/// not in a backswing at queue time `now` (c-SBM-1: the footman's at the
/// Far Seer's kill of 7.144721, 1384, then 1405, 1383 .. 1379, 1377;
/// c-SBL-1: the Mountain King's at the footman's kill of 11.569).
pub(super) fn script_attack_lost(state: &mut super::State, h: u32, now: u32) -> Vec<u32> {
    let end = state.unit(Some(h)).map_or(0, |u| u.backswing_end);
    let swinging = f32::from_bits(end) > f32::from_bits(now);
    let first = entries(state, h).and_then(|e| (!e.order.is_empty()).then(|| e.order.remove(0)));
    if let Some(o) = first {
        state.table.defer(o, "attack: order start");
    }
    // The rest, with the order, at the end of the backswing of the kill: the
    // order ends there (c-SBL-1: 1274 .. 1270, 1268 at 2.884976).
    let rest = entries(state, h)
        .map(|e| {
            e.script_attack = false;
            std::mem::take(&mut e.order)
        })
        .unwrap_or_default();
    if !swinging {
        return rest;
    }
    for &o in &rest {
        state.table.free_at_q(end, o, "attack: order end");
    }
    if let Some(e) = entries(state, h) {
        e.order_ending = rest.into_iter().map(|o| (end, o)).collect();
    }
    Vec::new()
}

/// Unit `h`'s backswing ending at queue time `old` ends at `new` instead:
/// the objects of its order lost with its target go then.
pub(super) fn backswing_moved(state: &mut super::State, h: u32, old: u32, new: u32) {
    let Some(e) = entries(state, h) else {
        return;
    };
    let mut moved = Vec::new();
    for p in &mut e.order_ending {
        if p.0 == old {
            p.0 = new;
            moved.push(p.1);
        }
    }
    for t in &mut state.table.timed_q {
        if t.0 == old && t.2 == "attack: order end" && moved.contains(&t.1) {
            t.0 = new;
        }
    }
}

/// Attacker `h` of unit `dead` is handled at the death: the object of its
/// current target is freed 0.0001 s later now, the others it kept to the
/// death at the end of its handling (`attacker_done`), after its attack's
/// end (c-SAK-1: kobold 19 at 4764: 3593, "attack ends", 3533 .. 3531).
pub(super) fn attacker_lost(state: &mut super::State, h: u32, dead: u32) {
    let current = entries(state, h).map(|e| {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut e.target_death)
            .into_iter()
            .partition::<Vec<_>, _>(|&(t, _)| t == dead);
        e.target_death = kept;
        let mut gone: Vec<u32> = gone.into_iter().map(|(_, o)| o).collect();
        // The current target's object, or the first kept to the death.
        let first = if gone.is_empty() {
            None
        } else {
            e.current.take().or_else(|| Some(gone.remove(0)))
        };
        e.lost = gone;
        // A reaction delay still running goes first (c-SAK-1: footman 2,
        // 4910 at gnoll 16's death in 6130).
        let reaction = if first.is_some() {
            std::mem::take(&mut e.reaction)
        } else {
            Vec::new()
        };
        (reaction, first)
    });
    if let Some((reaction, first)) = current {
        for c in reaction.into_iter().chain(first) {
            state.table.defer(c, "acquisition: attack object");
        }
    }
}

/// Hero `hidden` can no longer be a target: the members of attack captains on it keep
/// the two tasks of their attack to their next walk, the last first (c-SEA-4: ghoul
/// 42894, 110229 and 110228 at its backswing's end, 274.655640).
/// PROVISIONAL: read on this one, in its backswing.
pub(super) fn hidden_target_lost(state: &mut super::State, hidden: u32) {
    for h in state.units.clone() {
        if attack_target_of(state, h) != Some(hidden)
            || captain_key(state, h).is_none_or(|k| k < ATTACK_CAPTAIN)
        {
            continue;
        }
        let on_point = super::movement::attack_check_due(state, h).is_some();
        if let Some(e) = entries(state, h) {
            let mut tasks = std::mem::take(&mut e.captain_tasks);
            // Its target's record goes at once (110517 at 274.516357).
            let target = (tasks.len() == 3).then(|| tasks.pop()).flatten();
            e.lost_later.extend(tasks.into_iter().rev());
            // Back on its captain's attack to the point, it takes its next target as
            // from there, with no reaction delay (111009 .. 111015 at 274.665497).
            e.captain_point = on_point;
            e.order_check |= on_point;
            if let Some(t) = target {
                state.table.defer(t, "captain: target hidden");
            }
        }
    }
}

/// The end of attacker `h`'s handling at a death (`attacker_lost`).
pub(super) fn attacker_done(state: &mut super::State, h: u32) {
    // Its attack on the dead unit is over.
    if let Some(e) = entries(state, h) {
        e.own_attack = false;
    }
    let goes_on = state.table.resumed.contains(&h);
    let rest = entries(state, h).map(|e| {
        if std::mem::take(&mut e.keep_lost) {
            let lost = std::mem::take(&mut e.lost);
            e.lost_later.extend(lost);
        }
        let mut rest = std::mem::take(&mut e.lost);
        // One walking back frees its acquisition's too (c-SAK-1: kobold 19
        // at 4764, 3533 .. 3531).
        if goes_on || std::mem::take(&mut e.lose_acquisition) {
            rest.extend(std::mem::take(&mut e.acquisition));
        }
        if std::mem::take(&mut e.lose_order) {
            rest.extend(std::mem::take(&mut e.order));
            e.own_attack = false;
        }
        rest
    });
    for o in rest.unwrap_or_default() {
        state.table.defer(o, "acquisition: attack object");
    }
}

/// Attacker `h`, in its backswing at its target's death, keeps the
/// objects it held to the death to its backswing's end
/// (`backswing_ended_idle`).
pub(super) fn lost_at_backswing_end(state: &mut super::State, h: u32) {
    if let Some(e) = entries(state, h) {
        e.keep_lost = true;
    }
}

/// Unit `h`'s backswing after its target's death ended and it stays: the
/// objects it kept to the death go, then its order ends (c-SAK-1: the
/// image 20, 6455 .. 6453 and its order 6452 .. 6450 at 10950).
pub(super) fn backswing_ended_idle(state: &mut super::State, h: u32) {
    let lost = entries(state, h)
        .map(|e| std::mem::take(&mut e.lost_later))
        .unwrap_or_default();
    if lost.is_empty() {
        return;
    }
    for e in lost {
        state.table.defer(e, "acquisition: attack object");
    }
    order_ended(state, h);
}

/// Attacker `h`'s order ends with its attack at a death (`attacker_done`).
/// Attacker `h`'s acquisition ends with its attack at a death.
pub(super) fn acquisition_lost_with(state: &mut super::State, h: u32) {
    if let Some(e) = entries(state, h) {
        e.lose_acquisition = true;
        e.guard_walk = true;
    }
}

pub(super) fn order_lost_with(state: &mut super::State, h: u32) {
    if let Some(e) = entries(state, h) {
        e.lose_order = true;
    }
}

/// `EVENT_UNIT_SPELL_EFFECT` of common.j.
const EVENT_UNIT_SPELL_EFFECT: i32 = 291;

/// The objects of a unit event with `registrations` registrations that
/// fire (SPEC-0024, "Event objects"), for events whose triggers are not
/// run yet: none without one, else the event's and one per registration,
/// all freed 0.0001 s later (the registrations' first).
fn event_without_triggers(state: &mut super::State, registrations: usize) {
    if registrations == 0 {
        return;
    }
    let tick = state.table.now;
    let event = state.table.take(tick, "event");
    for _ in 0..registrations {
        let e = state.table.take(tick, "event object");
        state.table.defer(e, "event object");
    }
    state.table.defer(event, "event");
}

/// The objects of the spell effect event of unit `h` (SPEC-0024, "Event
/// objects").
pub(super) fn spell_effect_event(state: &mut super::State, h: u32) {
    let registrations = state
        .events
        .iter()
        .filter(|r| {
            matches!(**r, super::widgets::Registration::Unit { unit, event, .. }
                if unit == h && event == EVENT_UNIT_SPELL_EFFECT)
        })
        .count();
    event_without_triggers(state, registrations);
}

/// Hero `h`'s Mirror Image takes effect, its `cost` not spent yet
/// (c-SAK-1: the Blademaster at 7161): the effect's object and its
/// event's, a new mana watch for each costed ability whose cost the mana
/// crosses, and the effect's own object, kept. Then, 0.0001 s later: the
/// effect's two, the old watches (the last first), the first new watch,
/// the order's objects (the order ends with the effect), the other new
/// watches and the parts of its level: hidden, the hero has no rate, and
/// its watches go with it.
///
/// PROVISIONAL: what the hero takes at its return is not read.
pub(super) fn mirror_effect(state: &mut super::State, h: u32, cost: i32) -> Vec<u32> {
    let tick = state.table.now;
    let ai = state.ai_spell_casters.remove(&h);
    spell_effect_event(state, h);
    let Some(mana) = state
        .unit(Some(h))
        .map(|u| f32::from_bits(u.mana.value()) - cost as f32)
    else {
        return Vec::new();
    };
    let watches = entries(state, h)
        .map(|e| std::mem::take(&mut e.mana_watches))
        .unwrap_or_default();
    let crossed: Vec<u32> = watches
        .iter()
        .filter(|&&(cost, _, above)| (mana >= cost as f32) != above)
        .map(|&(_, entry, _)| entry)
        .collect();
    let new = state
        .table
        .take_n(tick, crossed.len(), "unit state: limit watch");
    for &e in crossed.iter().rev() {
        state.table.defer(e, "unit state: limit watch");
    }
    // Its older images die between its watch and the effect (c-SEA-4: 121568, then
    // 121569 .. 121576 of 37960, then 121577).
    let mut died = super::cast::images_of(state, h);
    died.retain(|&image| super::widgets::unit_killed(state, Some(image), None));
    let effect = state.table.take(tick, "Mirror Image effect");
    if let Some(&first) = new.first() {
        state.table.defer(first, "unit state: limit watch");
    }
    let started = if ai {
        mirror_order_over(state, h)
    } else {
        Vec::new()
    };
    order_ended(state, h);
    for &e in new.iter().skip(1) {
        state.table.defer(e, "unit state: limit watch");
    }
    let level = entries(state, h).map(|e| {
        e.mirror_effect = Some(effect);
        e.hidden_watches = watches
            .iter()
            .filter(|w| crossed.contains(&w.1))
            .map(|w| w.0)
            .collect();
        // The watches that did not cross stay with the hero.
        e.mana_watches = watches
            .into_iter()
            .filter(|w| !crossed.contains(&w.1))
            .collect();
        std::mem::take(&mut e.level)
    });
    for e in level.unwrap_or_default() {
        state.table.defer(e, "hero level");
    }
    for e in started {
        state.table.defer(e, "attack regiven");
    }
    died
}

/// The order of hero `h`'s Mirror Image that its player's AI gave ends: the order that
/// waited starts, a task, and asks the captain, whose attack starts and ends with the
/// hero hidden. Its walk goes at the next update; its kept records, given back, after
/// the parts of the hero's level (SPEC-0040; c-SEA-4: 110951 .. 110966 at 274.516266).
/// PROVISIONAL: read on a hero in its captain's inner range.
fn mirror_order_over(state: &mut super::State, h: u32) -> Vec<u32> {
    let tick = state.table.now;
    let mut old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    let waited = old.pop();
    let task = state.table.take(tick, "cast end: task");
    let transient = captain_attack_given(state, h).unwrap_or_default();
    for e in old
        .into_iter()
        .chain([task])
        .chain(waited)
        .chain(transient.into_iter().rev())
    {
        state.table.defer(e, "order end");
    }
    // The watch for items near it goes too, made again at the return.
    if let Some(watch) = entries(state, h).and_then(|e| {
        e.hidden_items = e.made_kept.is_some();
        e.made_kept.take()
    }) {
        state.table.defer(watch, "unit state: item watch");
    }
    let (kept, walk) = entries(state, h)
        .map(|e| (std::mem::take(&mut e.order), std::mem::take(&mut e.walk)))
        .unwrap_or_default();
    // Among the walks freed there, the newest first (c-SEA-4: 121593, 121592 after 121619,
    // 121618 of the Undead captain's step at 304.784805).
    for e in walk {
        captain_late(state, e, true, 0);
    }
    kept.into_iter().rev().collect()
}

/// A copy `unit` of a hero is made by its Mirror Image (c-SAK-1: the
/// image and the stand-in at 7261): 36 objects, 12 of them, parts of its
/// state, freed 0.0001 s later, after the 0 s timers of the copies' enter
/// events (`copies_freed`); the others are kept to its removal.
///
/// PROVISIONAL: what each of the 36 holds is not read.
pub(super) fn mirror_copy(state: &mut super::State, unit: u32) {
    let tick = state.table.now;
    let o = state.table.take_n(tick, 36, "Mirror Image: copy");
    for k in [17, 18, 23, 22, 19, 20, 24, 25, 26, 27, 32, 29] {
        state.table.copy_parts.push(o[k]);
    }
    // In the order they go at the stand-in's removal (c-SAK-1: 7297).
    let kept = [
        35, 33, 34, 10, 11, 31, 30, 28, 21, 16, 15, 14, 13, 12, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0,
    ]
    .map(|k| o[k])
    .to_vec();
    state.table.copies.insert(unit, kept);
}

/// A copy `unit` of a computer player's hero is made by its Mirror Image: 53 records, 23
/// kept to its removal; then it joins its player's attack captain, whose `move` to the
/// captain it gets, hidden still (SPEC-0040; SPEC-0027, "Units with timed life join the
/// attack captain"; c-SEA-4: 37960 and 41395 at 275.018677, 111115 .. 111183 and 111184 ..
/// 111252).
/// PROVISIONAL: the script's switch for it (`GroupTimedLife`) is taken as on.
pub(super) fn mirror_copy_joins(state: &mut super::State, unit: u32, key: i32) {
    let tick = state.table.now;
    let o = state.table.take_n(tick, 53, "Mirror Image: copy");
    for k in [
        17, 18, 23, 22, 29, 34, 33, 32, 31, 30, 28, 36, 35, 19, 20, 38, 39, 27, 45, 50, 49, 48, 47,
        46, 44, 52, 51,
    ] {
        state.table.defer(o[k], "Mirror Image: copy");
    }
    // In the order they go at the stand-in's removal (111208 .. at 275.187897).
    let kept = [
        24, 25, 43, 42, 37, 40, 41, 10, 11, 26, 21, 16, 15, 14, 13, 12, 8, 7, 6, 5, 4, 9, 2, 3, 1,
        0,
    ]
    .map(|k| o[k])
    .to_vec();
    state.table.copies.insert(unit, kept);
    state
        .table
        .captain_members
        .entry(key)
        .or_default()
        .insert(0, unit);
    // Of the group on its attack too (c-SEA-4: 37960 first at 275.197754).
    if let Some(m) = state.table.attack_members.get_mut(&key) {
        m.insert(0, unit);
    }
    let record = state.table.take(tick, "captain: member record");
    if let Some(e) = entries(state, unit) {
        e.captain_cleanup = vec![record];
    }
    state.portal_waiting.insert(unit, (key, true));
    portal_order_starts(state, unit);
    // The record of its waiting order goes with the order (111168 at 275.197845).
    if let Some(e) = entries(state, unit) {
        let waited = std::mem::take(&mut e.captain_cleanup);
        e.order.splice(0..0, waited);
    }
    // Its reach is 50 (c-SEA-4: both walk from 400 and 430 away).
    if state.captain_walkers.contains_key(&unit) {
        state
            .captain_walkers
            .insert(unit, super::movement::BACK_REACH);
    }
}

/// The stand-in `h` of a Mirror Image leaves its captain's group with its order; its
/// walk goes at the next update (c-SEA-4: 111243 .. 111237, later 111252, 111251).
fn stand_in_leaves(state: &mut super::State, h: u32) {
    for members in state.table.captain_members.values_mut() {
        members.retain(|&m| m != h);
    }
    for members in state.table.attack_members.values_mut() {
        members.retain(|&m| m != h);
    }
    state.table.captain_in_range.remove(&h);
    state.table.captain_counted.remove(&h);
    state.captain_walkers.remove(&h);
    let Some((order, record, walk)) = entries(state, h).map(|e| {
        (
            std::mem::take(&mut e.order),
            std::mem::take(&mut e.captain_cleanup),
            std::mem::take(&mut e.walk),
        )
    }) else {
        return;
    };
    for e in order.into_iter().rev().chain(record) {
        state.table.defer(e, "captain call: kept");
    }
    let next = super::movement::next_update_tick(state);
    for e in walk {
        // At its place among the walks given up (111252, 111251 after 111419, 111418).
        state.table.cluster_walks.push(e);
        state.table.late_frees.push((next, e));
    }
}

/// Unit `h` died of the hit that stunned it: the stun's missile objects
/// go at the tick its stun would have ended (c-SAK-1: gnoll 17, killed by
/// the bolt of 7981, its objects freed at 8981).
pub(super) fn stunned_dead(state: &mut super::State, h: u32, end_tick: u64) {
    for e in state.table.dead_missiles.remove(&h).unwrap_or_default() {
        state.table.free_at(end_tick, e, "missile");
    }
}

/// The parts of the copies' states made by a Mirror Image go, before
/// the objects of their enter events (c-SAK-1: 7261).
pub(super) fn copies_freed(state: &mut super::State) {
    for e in std::mem::take(&mut state.table.copy_parts) {
        state.table.defer(e, "Mirror Image: copy");
    }
}

/// The missile of a Mirror Image to the place of copy `unit`: 5 objects,
/// freed at its arrival after the copy's summon event (`mirror_arrived`).
pub(super) fn mirror_missile(state: &mut super::State, unit: u32) {
    let tick = state.table.now;
    let o = state.table.take_n(tick, 5, "Mirror Image: missile");
    state
        .table
        .missiles
        .insert(unit, vec![o[4], o[2], o[3], o[1], o[0]]);
}

/// The missile to copy `unit`'s place arrived: its objects go 0.0001 s
/// later, after the summon event's (c-SAK-1: 7288, 7297).
pub(super) fn mirror_arrived(state: &mut super::State, unit: u32) {
    copies_freed(state);
    for e in state.table.missiles.remove(&unit).unwrap_or_default() {
        state.table.defer(e, "Mirror Image: missile");
    }
}

/// Hero `h` comes back at its stand-in's place (c-SAK-1: 7297): an order
/// record and 5 objects of the placing, its mana watches and the parts of
/// its level made anew, one more of the placing, and the record and 5
/// objects of its order after the return. Freed 0.0001 s later: the
/// record, 3 of the placing, the stand-in's objects with one more of the
/// placing among them, the first of the placing, the order's, the last of
/// the placing and the effect's object.
pub(super) fn mirror_hero_back(state: &mut super::State, h: u32, stand_in: u32) {
    let tick = state.table.now;
    let record = state.table.take(tick, "order record");
    let p = state.table.take_n(tick, 5, "Mirror Image: hero placed");
    let costs = entries(state, h)
        .map(|e| std::mem::take(&mut e.hidden_watches))
        .unwrap_or_default();
    let watches = state
        .table
        .take_n(tick, costs.len(), "unit state: limit watch");
    if entries(state, h).is_some_and(|e| std::mem::take(&mut e.hidden_items)) {
        let watch = state.table.take(tick, "unit state: item watch");
        if let Some(e) = entries(state, h) {
            e.made_kept = Some(watch);
        }
    }
    let level = state.table.take_n(tick, 2, "hero level");
    let mana = state
        .unit(Some(h))
        .map_or(0.0, |u| f32::from_bits(u.mana.value()));
    if let Some(e) = entries(state, h) {
        e.level = level;
        // Made anew the last first (c-SAK-1: the Blademaster's Wind Walk
        // watch is 5608, made after his Mirror Image's 5607).
        for (&cost, &w) in costs.iter().rev().zip(&watches) {
            e.mana_watches.push((cost, w, mana >= cost as f32));
        }
    }
    for (&cost, &w) in costs.iter().rev().zip(&watches) {
        if mana < cost as f32 {
            watch_scheduled(state, h, w);
        }
    }
    state.table.defer(record, "order record");
    stand_in_leaves(state, stand_in);
    for &e in [p[4], p[3], p[2]].iter() {
        state.table.defer(e, "Mirror Image: hero placed");
    }
    let copy = state.table.copies.remove(&stand_in).unwrap_or_default();
    // A computer player's has nine before the second of the placing (`mirror_copy_joins`).
    let first = if copy.len() > 24 { 9 } else { 5 };
    let (a, b) = copy.split_at(copy.len().min(first));
    for &e in a {
        state.table.defer(e, "Mirror Image: copy");
    }
    state.table.defer(p[1], "Mirror Image: hero placed");
    for &e in b {
        state.table.defer(e, "Mirror Image: copy");
    }
    state.table.defer(p[0], "Mirror Image: hero placed");
}

/// Hero `h`, back from its Mirror Image and told to the units round it, gets a `stop`:
/// the order, its record and 5 objects, freed 0.0001 s later, then the effect's object
/// (c-SAK-1: 7297; c-SEA-4: 111333 .. 111339 at 275.187805).
pub(super) fn mirror_hero_stops(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    // It is on no order of its captain any more: its next target it takes as an idle unit
    // does (c-SEA-4: 111340 .. 111349 at 275.197754).
    if let Some(e) = entries(state, h) {
        e.captain_attack = false;
        e.captain_point = false;
        e.formation_attack = false;
        e.order_check = false;
        e.group_walk = false;
        // The first record it gets without an order stays through the next group order
        // (c-SEA-4: 111423 of 275.197754, freed at 278.247131).
        e.captain_no_record = true;
    }
    let last = state.table.take(tick, "Mirror Image: hero placed");
    let record2 = state.table.take(tick, "order record");
    let order = state.table.take_n(tick, 5, "order objects");
    let effect = entries(state, h).and_then(|e| e.mirror_effect.take());
    state.table.defer(record2, "order record");
    for &e in order.iter().rev() {
        state.table.defer(e, "order objects");
    }
    state.table.defer(last, "Mirror Image: hero placed");
    if let Some(e) = effect {
        state.table.defer(e, "Mirror Image effect");
    }
}

/// Unit `h`'s Thunder Clap takes effect (c-RZH-1, 26.40 s): the spell
/// effect event, then the watches its cost crosses.
pub(super) fn clap_effect(state: &mut super::State, h: u32, cost: i32) {
    spell_effect_event(state, h);
    mana_watches(state, h, cost);
}

/// An area spell of `source` passed over units at queue time `at` (a
/// thunder clap's hits): the source's timed fog modifier, made at its
/// first pass, lasts `FOG_TIME` from its last restart; any later pass of
/// the source, or a target the source acquires, restarts it (c-SBG-1:
/// 1064, the clap at 2.9, freed at 5.9; c-RZH-1: 3059, the clap at 26.40,
/// restarted by the Mountain King's acquisition at 27.341698, freed at
/// 30.34).
pub(super) fn clap_area(state: &mut super::State, at: u32, source: Option<u32>) {
    if let Some(h) = source {
        fog_pass(state, h, at, true);
    }
}

/// The source `h`'s fog modifier at queue time `at`: restarted if it runs,
/// else made when `make` (an area pass).
pub(super) fn fog_pass(state: &mut super::State, h: u32, at: u32, make: bool) {
    let tick = state.table.now;
    let end = ow3_math::add(at, FOG_TIME.to_bits());
    let running = entries(state, h)
        .and_then(|e| e.fog)
        .filter(|&(_, until)| f32::from_bits(until) >= f32::from_bits(at));
    let o = match running {
        Some((o, _)) => {
            state.table.timed_q.retain(|t| t.1 != o);
            o
        }
        None if make => state.table.take(tick, "fog modifier"),
        None => return,
    };
    state.table.free_at_q(end, o, "fog modifier");
    if let Some(e) = entries(state, h) {
        e.fog = Some((o, end));
    }
}

/// How long a timed fog modifier lasts from its last restart (3.0 s).
const FOG_TIME: f32 = 3.0;

/// Unit `h` is slowed by a thunder clap and lives, to queue time `end`:
/// the slow's object, kept, and its walk made again for the new speed
/// (c-RZH-1: tunneler 10 at 26.40 s; c-SBG-1: ogre 3).
///
/// PROVISIONAL: the walk taken to be made again only for a unit that has
/// one; a slow on a unit slowed already is not read.
pub(super) fn clap_slowed(state: &mut super::State, h: u32, end: u32) {
    let tick = state.table.now;
    let buff = state.table.take(tick, "Thunder Clap effect");
    let walking = entries(state, h).is_some_and(|e| {
        e.slow_buff = Some(buff);
        e.slow_end_q = Some(end);
        !e.walk.is_empty()
    });
    if walking {
        // Its search comes at its next update but one and takes none
        // (hub #10).
        walk_made_at_order(state, h);
        super::movement::slowed_now(state, h);
        super::movement::chase_renewed(state, h, true);
    }
}

/// Unit `h` is rooted by Entangling Roots: the roots' object, a walk made
/// for it (it stands now), one more object, both kept; then its order ends
/// and the walk is given up (c-SBK-1: the ogre at 7.239974: 1413, walk
/// 1415/1416 freed at its next update, 1417, its acquired attack's
/// objects 1145 .. 1139).
///
/// PROVISIONAL: read for one unit with an acquired attack; when the two
/// objects go and what the unit does after are not read.
pub(super) fn rooted(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    state.table.take(tick, "roots");
    walk_made(state, h);
    state.table.take(tick, "roots: other");
    order_ended(state, h);
    walk_dropped(state, h);
    if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
        u.attack = None;
    }
}

/// The thunder clap slows that end by time in this tick (c-SBG-1: the
/// paladin at q 5.900000, the ogres at 7.900000), in the order the clap
/// hit them. A creep is given the order that ends the buff (its buff end
/// object): standing, it is carried out at once with a second object,
/// both freed 0.0001 s later; walking its move, it waits to the move's
/// end (`buff_end_carried_out`). Then the slow's object goes, and with
/// the first unit's the clap's area object.
///
/// PROVISIONAL: a player's unit is taken to have no buff end, as at a
/// stun's end.
pub(super) fn slow_ends(state: &mut super::State, limit: u32) {
    let tick = state.table.now;
    // Equal ends in the order of the hits: by their slows' objects.
    let mut ending: Vec<(u32, u32, u32)> = state
        .units
        .iter()
        .filter_map(|&h| {
            let e = &state.unit(Some(h))?.entries;
            let end = e.slow_end_q?;
            let made = e.slow_buff.map_or(0, |b| state.table.creation_of(b));
            (f32::from_bits(end) <= f32::from_bits(limit)).then_some((h, end, made))
        })
        .collect();
    ending.sort_by(|a, b| {
        f32::from_bits(a.1)
            .total_cmp(&f32::from_bits(b.1))
            .then(a.2.cmp(&b.2))
    });
    for (h, end, _) in ending {
        let Some(u) = state.unit(Some(h)) else {
            continue;
        };
        let creep = u.owner == super::creeps::CREEPS;
        let moving = super::movement::on_move(state, h);
        // A creep stunned or attacking holds it: freed when its stun's
        // order comes back, or kept (c-SBJ-1: the frost on gnoll 4, under
        // Impale, freed at 9.914337; kobolds 5 and 6 attacking).
        let busy = state
            .unit(Some(h))
            .is_some_and(|u| u.entries.stun_ticks.is_some() || u.attack.is_some());
        if creep && busy && !moving {
            let buff_end = state.table.take(tick, "buff end");
            if let Some(e) = entries(state, h) {
                e.buff_end = Some(buff_end);
            }
        } else if creep {
            let buff_end = state.table.take(tick, "buff end");
            if moving {
                if let Some(e) = entries(state, h) {
                    e.buff_end_waiting = Some(buff_end);
                }
            } else {
                let second = state.table.take(tick, "buff end: second object");
                state.table.defer(second, "buff end: second object");
                state.table.defer(buff_end, "buff end");
            }
        }
        // Its speed comes back at its next update (SPEC-0037), its attack
        // times at once (c-SBJ-1: kobold 6 at 8.96).
        let cooldown = super::attack::swing_cooldown(state, h);
        if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
            u.move_slow = None;
            if let Some((_, speed)) = u.slowed_until.take() {
                super::attack::unslow_cooldown(u, end, speed, cooldown);
            }
        }
        // A backswing that ends later resumes in the tick its new end falls
        // in (c-SBJ-1: kobold 5's at 9.059998, after kobold 6's hit at
        // 9.059997).
        let back = state.unit(Some(h)).map_or(0, |u| u.backswing_end);
        if f32::from_bits(back) > f32::from_bits(end) {
            let resume = super::cast::tick_of(state, back) + 1;
            if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h)
                && let Some(a) = u.attack.as_mut()
                && a.resume.is_some()
            {
                a.resume = Some(resume);
            }
        }
        let buff = entries(state, h)
            .map(|e| {
                e.slow_end_q = None;
                e.slow_buff.take()
            })
            .unwrap_or_default();
        if let Some(b) = buff {
            state.table.defer(b, "Thunder Clap effect");
        }
    }
}

/// Unit `h`'s move ended with a buff end order waiting behind it: it is
/// carried out now, a second object made, both freed 0.0001 s later
/// (c-SBG-1: ogre 3 at 8.819954).
pub(super) fn buff_end_carried_out(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let Some(buff_end) = entries(state, h).and_then(|e| e.buff_end_waiting.take()) else {
        return;
    };
    let second = state.table.take(tick, "buff end: second object");
    state.table.defer(second, "buff end: second object");
    state.table.defer(buff_end, "buff end");
}

/// A creep's Shockwave takes effect (c-RZJ-1, the Ogre Lord at 3.74):
/// the wave's object and 4 of its missile (position, two regions, the
/// flight), freed as a missile's 5.0 s after the wave's last step
/// (`missile_hit`; 9.504406).
pub(super) fn shockwave_effect(state: &mut super::State) -> Vec<u32> {
    let tick = state.table.now;
    let m = state.table.take_n(tick, 5, "Shockwave: wave");
    vec![m[4], m[2], m[3], m[1], m[0]]
}

/// Unit `h` is hit by a Shockwave of `caster` at the step of queue time
/// `at`: the wave's hit buff before its damage, ending `SHOCKWAVE_HIT`
/// after the last step that covers the unit (`shockwave_covered`), then
/// freed at that tick's end (c-RZJ-1: the Paladin's 1690, hit at
/// 3.937711, last covered at 4.237710, off at 4.357710).
pub(super) fn shockwave_hit(state: &mut super::State, caster: u32, h: u32, at: u32) {
    let tick = state.table.now;
    let o = state.table.take(tick, "Shockwave: hit buff");
    state.table.free_at_q(
        ow3_math::add(at, SHOCKWAVE_HIT.to_bits()),
        o,
        "Shockwave: hit buff",
    );
    state.table.shock_buffs.push((caster, h, o));
}

/// A later step of `caster`'s Shockwave covers unit `h` again at queue
/// time `at`: its hit buff starts again.
pub(super) fn shockwave_covered(state: &mut super::State, caster: u32, h: u32, at: u32) {
    // The latest (an earlier wave's buff on the unit may be gone).
    let Some(&(_, _, o)) = state
        .table
        .shock_buffs
        .iter()
        .rev()
        .find(|b| b.0 == caster && b.1 == h)
    else {
        return;
    };
    if !state.table.timed_q.iter().any(|t| t.1 == o) {
        return;
    }
    state.table.timed_q.retain(|t| t.1 != o);
    state.table.free_at_q(
        ow3_math::add(at, SHOCKWAVE_HIT.to_bits()),
        o,
        "Shockwave: hit buff",
    );
}

/// How long a Shockwave's hit buff lasts from its last start (0.12 s).
const SHOCKWAVE_HIT: f32 = 0.12;

/// A Blizzard wave hits unit `h`: its short buff, taken off at queue
/// time `end` (the wave's plus 0.99 s) and freed at that tick's end
/// (c-RZJ-1: 1751 at 4.139997, off at 5.129997).
///
/// PROVISIONAL: a unit's death before that is not read.
pub(super) fn blizzard_hit(state: &mut super::State, h: u32, end: u32) {
    let tick = state.table.now;
    let o = state.table.take(tick, "Blizzard: buff");
    state.table.free_at_q(end, o, "Blizzard: buff");
    if let Some(e) = entries(state, h) {
        e.blizzard_buff = Some((o, end));
    }
}

/// A missile of an attack is launched (c-RZJ-1: the water elemental's at
/// 4.839993): its own object, its position, two regions and its flight.
/// Given in the order they are freed then: the flight, the regions, the
/// position, its own (c-RZJ-1 at 10.099306, as the Storm Bolt's).
pub(super) fn missile_launched(state: &mut super::State) -> Vec<u32> {
    let tick = state.table.now;
    let m = state.table.take_n(tick, 5, "missile");
    vec![m[4], m[2], m[3], m[1], m[0]]
}

/// The walk of a missile (SPEC-0016, "A missile that walks"; c-SEA-4: 120410 ..
/// 120412 at 301.194912): a search helper freed at once, the cluster and the
/// path. The path first, as they are freed.
pub(super) fn missile_walk(state: &mut super::State) -> Vec<u32> {
    let tick = state.table.now;
    let w = state.table.take_n(tick, 3, "missile: walk");
    state.table.free(tick, w[0], "missile: walk");
    vec![w[2], w[1]]
}

/// A missile hits at queue time `at`: its objects are freed by a 5.0 s
/// timer from there, at that tick's end (c-RZJ-1: 5.094869 -> 10.099306;
/// c-SAK-1: the Storm Bolt's, 3.699956 -> 8.704540).
///
/// PROVISIONAL: a missile lost with its target keeps its objects.
pub(super) fn missile_hit(state: &mut super::State, objects: &[u32], at: u32) {
    let end = ow3_math::add(at, MISSILE_AFTER.to_bits());
    for &e in objects {
        state.table.free_at_q(end, e, "missile");
    }
}

/// The time from a missile's impact to the free of its objects (5.0 s).
const MISSILE_AFTER: f32 = 5.0;

/// Unit `h`'s Blizzard takes effect (c-RZJ-1 at 3.24): the spell effect
/// event, then the channel's object, kept to the channel's end.
pub(super) fn blizzard_effect(state: &mut super::State, h: u32, cost: i32) {
    spell_effect_event(state, h);
    // The watches its cost crosses, before the channel's object (c-RZJ-1:
    // 2249, then 2250, at the second Blizzard's 9.80).
    mana_watches(state, h, cost);
    let tick = state.table.now;
    let channel = state.table.take(tick, "Blizzard: channel");
    if let Some(e) = entries(state, h) {
        e.channel = Some(channel);
    }
}

/// Unit `h`'s cast ends: a channel's object goes 0.0001 s later (c-RZJ-1:
/// 1621 at 9.144466).
pub(super) fn channel_ended(state: &mut super::State, h: u32) {
    if let Some(c) = entries(state, h).and_then(|e| e.channel.take()) {
        state.table.defer(c, "Blizzard: channel");
    }
}

/// Unit `h`'s Storm Bolt takes effect (c-SAK-1, 3.04 s): the spell effect
/// event, then the 5 objects of the missile, kept to the end of the stun
/// of its hit; gives them in the order they are freed then.
///
/// PROVISIONAL: read for Storm Bolt in c-SAK-1 only.
pub(super) fn bolt_effect(state: &mut super::State, h: u32, cost: i32) -> Vec<u32> {
    spell_effect_event(state, h);
    // Its cost, spent now, may cross a watch (c-SAK-1: 4480).
    mana_watches(state, h, cost);
    let tick = state.table.now;
    let m = state.table.take_n(tick, 5, "missile");
    vec![m[4], m[2], m[3], m[1], m[0]]
}

/// A spell's missile of `caster` stuns `target` (c-SAK-1: the bolt of
/// 3.7 s), between the two damage events of its hit: the stun object,
/// kept to the stun's end with the missile's `objects`; the stun order and
/// its record, the target's order ending; 10 objects of the stun order, 4
/// of them freed 0.0001 s later, the others and the order when the order
/// comes back; and the caster's order object kept to the impact is freed
/// 0.0001 s later.
///
/// PROVISIONAL: read for Storm Bolt in c-SAK-1 only, on a target not
/// stunned before.
pub(super) fn stun_objects(state: &mut super::State, caster: u32, target: u32, objects: Vec<u32>) {
    let tick = state.table.now;
    let stun = state.table.take(tick, "stun");
    // A paused unit keeps its pause as its order: the stun object alone
    // (c-SBL-1: the paused ogre at the bolt of 5.28).
    if state.unit(Some(target)).is_some_and(|u| u.paused) {
        if let Some(e) = entries(state, target) {
            e.stun_end = std::iter::once(stun).chain(objects).collect();
        }
        impact_freed(state, caster);
        return;
    }
    let order = state.table.take(tick, "stun: order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    // An order of the game the target had comes back after the stun.
    let had = entries(state, target).is_some_and(|e| e.game_order);
    if let Some(e) = entries(state, target) {
        e.stun_game_order = had;
    }
    // An attack-move keeps its order's own object through the stun; its
    // order comes back after it (c-RZH-1: the footman stunned by the
    // bash of 8.03, his script order 1252 kept to 25.58). So does a
    // harvest order, the parts kept to its arrival going first (c-RXD-1:
    // the peasant bashed at 21.677362, his order 1243 kept to 25.946646).
    let harvesting = state
        .unit(Some(target))
        .is_some_and(|u| u.harvest.is_some());
    if harvesting {
        harvest_arrived(state, target);
    }
    if let Some(e) = entries(state, target) {
        e.stun_harvest = harvesting;
    }
    let kept = state
        .unit(Some(target))
        .is_some_and(|u| u.attack_move.is_some() || harvesting)
        .then(|| entries(state, target).and_then(|e| e.order.pop()))
        .flatten();
    order_ended(state, target);
    if let (Some(o), Some(e)) = (kept, entries(state, target)) {
        e.order = vec![o];
    }
    let parts = state.table.take_n(tick, 10, "stun: order objects");
    for &e in parts[6..].iter().rev() {
        state.table.defer(e, "stun: order objects");
    }
    impact_freed(state, caster);
    if let Some(e) = entries(state, target) {
        e.stun_end = std::iter::once(stun).chain(objects).collect();
        e.stun_order = parts[..6].iter().rev().copied().chain([order]).collect();
    }
}

/// The caster's object kept to the impact: freed now if its order ended,
/// else with the order (c-SAK-1: the bolts of 741 and 2616).
fn impact_freed(state: &mut super::State, caster: u32) {
    let impact = entries(state, caster).map(|e| {
        let impact = std::mem::take(&mut e.impact);
        if e.order.is_empty() {
            impact
        } else {
            e.order.splice(0..0, impact);
            Vec::new()
        }
    });
    for e in impact.unwrap_or_default() {
        state.table.defer(e, "spell ability: order start");
    }
}

/// Unit `h` is stunned to the end tick `end`, its order coming back in
/// tick `back`.
pub(super) fn stun_ticks(state: &mut super::State, h: u32, end: u64, back: u64, end_q: u32) {
    if let Some(e) = entries(state, h) {
        e.stun_ticks = Some((end, back));
        e.stun_end_q = end_q;
    }
}

/// The earliest queue time of a stun ending in this tick still to come.
pub(super) fn next_stun_end(state: &super::State) -> Option<u32> {
    let tick = state.ticks;
    state
        .units
        .iter()
        .filter_map(|&h| state.unit(Some(h)))
        .filter(|u| u.entries.stun_ticks.is_some_and(|(end, _)| end == tick))
        .map(|u| u.entries.stun_end_q)
        .min_by(|a, b| f32::from_bits(*a).total_cmp(&f32::from_bits(*b)))
}

/// The stuns that end and the orders that come back in this tick (c-SAK-1:
/// 8.70 s and 8.71 s): at the end the buff's end takes an object, and the
/// stun and missile objects are freed 0.0001 s later; when the order comes
/// back it takes an object kept to the next order and one freed 0.0001 s
/// later, and the stun order and the buff's end object go 0.0001 s later.
pub(super) fn stuns(state: &mut super::State) {
    stuns_with(state, true);
}

/// The ends of stuns in this tick only, not the orders coming back.
/// The ends of Impale's stuns in this tick, in the order of the stuns:
/// per unit a 0.00 hit from the caster, then its stun's objects go
/// (c-SBJ-1: 9.9, the three units thrown at 6.9).
pub(super) fn impale_ends(
    vm: &mut ow3_jass::vm::Vm,
    state: &std::rc::Rc<std::cell::RefCell<super::State>>,
) {
    let ended = std::mem::take(&mut state.borrow_mut().impale_ends);
    for h in ended {
        let source = state.borrow().unit(Some(h)).and_then(|u| u.stunner);
        super::widgets::damage_widget(vm, state, source, Some(h), 0, 0, 0);
        let mut s = state.borrow_mut();
        let objects = entries(&mut s, h)
            .map(|e| {
                e.impale = false;
                std::mem::take(&mut e.stun_end)
            })
            .unwrap_or_default();
        for e in objects {
            s.table.defer(e, "stun end");
        }
    }
}

pub(super) fn stun_ends(state: &mut super::State) {
    stuns_with(state, false);
}

fn stuns_with(state: &mut super::State, backs: bool) {
    let tick = state.table.now;
    let mut units: Vec<u32> = state.units.clone();
    // In the order the stuns were made (c-SBI-1: War Stomp's four).
    let made = |s: &super::State, h: u32| {
        s.unit(Some(h))
            .and_then(|u| {
                u.entries
                    .stun_end
                    .first()
                    .or(u.entries.stun_order.last())
                    .copied()
            })
            .map_or(u32::MAX, |o| s.table.creation_of(o))
    };
    units.sort_by_key(|&h| made(state, h));
    for h in units {
        let Some((end, back)) = entries(state, h).and_then(|e| e.stun_ticks) else {
            continue;
        };
        if end == tick && !backs && entries(state, h).is_some_and(|e| e.impale) {
            if let Some(e) = entries(state, h) {
                e.stun_ticks = Some((u64::MAX, back));
            }
            state.impale_ends.push(h);
        } else if end == tick {
            // Only a creep is given the order that ends the stun, the buff
            // end object (c-RZH-1: none at the ends of footman 2's bash
            // stuns, 2007, 2817 and 4976).
            let buff = state
                .unit(Some(h))
                .is_some_and(|u| u.owner == super::creeps::CREEPS)
                .then(|| state.table.take(tick, "buff end"));
            let ended = entries(state, h).map(|e| {
                e.buff_end = buff;
                e.stun_ticks = Some((u64::MAX, back));
                std::mem::take(&mut e.stun_end)
            });
            for e in ended.unwrap_or_default() {
                state.table.defer(e, "stun end");
            }
        }
        if backs && back == tick && entries(state, h).is_some_and(|e| e.stun_harvest) {
            // A harvest order comes back: the object of its coming back, 13
            // parts (the last 4 freed 0.0001 s later, after the stun order's)
            // and a walk (c-RXD-1: the peasant bashed at 21.677362, back at
            // 23.687025).
            //
            // PROVISIONAL: when the kept parts go is not read; taken as for a
            // harvest order's start, 7 and 8 at the arrival.
            let order = state.table.take(tick, "order back after a stun");
            let parts = state.table.take_n(tick, 13, "harvest: order start");
            walk_made_at_order(state, h);
            let (stun, buff) = entries(state, h)
                .map(|e| {
                    e.stun_ticks = None;
                    e.stun_harvest = false;
                    let kept = std::mem::take(&mut e.order);
                    e.harvest_arrive = vec![parts[8], parts[7]];
                    e.order = parts[..7]
                        .iter()
                        .rev()
                        .copied()
                        .chain([order])
                        .chain(kept)
                        .collect();
                    (std::mem::take(&mut e.stun_order), e.buff_end.take())
                })
                .unwrap_or_default();
            for e in stun {
                state.table.defer(e, "stun: order objects");
            }
            for &e in parts[9..].iter().rev() {
                state.table.defer(e, "harvest: order start");
            }
            if let Some(b) = buff {
                state.table.defer(b, "buff end");
            }
            continue;
        }
        if backs && back == tick && entries(state, h).is_some_and(|e| e.stun_game_order) {
            // Its order of the game comes back: 13 objects of the move
            // ability (the last 7 freed 0.0001 s later, after the stun
            // order's, the first 6 kept with the order) and a walk; the
            // object of the order's coming back goes 2 ticks on (c-SAK-1:
            // gnoll 16 at 3618).
            let back_object = state.table.take(tick, "order back after a stun");
            state
                .table
                .free_at(tick + 2, back_object, "order back after a stun");
            let ability = state.table.take_n(tick, 13, "move ability: order start");
            walk_made_at_order(state, h);
            let parts = entries(state, h)
                .map(|e| {
                    e.stun_ticks = None;
                    e.stun_game_order = false;
                    e.game_order = true;
                    e.order = ability[..6].iter().rev().copied().collect();
                    std::mem::take(&mut e.stun_order)
                })
                .unwrap_or_default();
            for e in parts {
                state.table.defer(e, "stun: order objects");
            }
            for &e in ability[6..].iter().rev() {
                state.table.defer(e, "move ability: order start");
            }
            continue;
        }
        // An attack-move comes back as a new order: the 11 objects of the
        // attack ability and a walk, the stun order's objects and the last
        // 6 of the ability freed 0.0001 s later, the first 5 kept with the
        // order's own object (c-RZH-1: footman 2 at 2009, after the bash
        // of 8.03).
        if backs && back == tick && state.unit(Some(h)).is_some_and(|u| u.attack_move.is_some()) {
            let ability = state.table.take_n(tick, 11, "attack ability: order start");
            walk_made_at_order(state, h);
            let (parts, buff) = entries(state, h)
                .map(|e| {
                    let mut kept: Vec<u32> = ability[..5].iter().rev().copied().collect();
                    kept.append(&mut e.order);
                    e.order = kept;
                    e.stun_ticks = None;
                    (std::mem::take(&mut e.stun_order), e.buff_end.take())
                })
                .unwrap_or_default();
            for e in parts {
                state.table.defer(e, "stun: order objects");
            }
            for &e in ability[5..].iter().rev() {
                state.table.defer(e, "attack ability: order start");
            }
            if let Some(b) = buff {
                state.table.defer(b, "buff end");
            }
            continue;
        }
        if backs && back == tick {
            let order = state.table.take(tick, "order back after a stun");
            // The buff end's order carried out, for a unit that holds one
            // (c-SBJ-1: the gnoll's of the frost at 9.909338, none for the
            // kobolds out of Impale's stun).
            let holds = entries(state, h).is_some_and(|e| e.buff_end.is_some());
            let other = holds.then(|| state.table.take(tick, "order back: other"));
            let (parts, buff) = entries(state, h)
                .map(|e| {
                    // Freed 0.01 s later by the stun's own timer, after its 0.00
                    // hit (`order_back_freed`; c-SBI-1: 1434 at 1599; c-SAK-1:
                    // kobold 10's at 8.719954).
                    e.order_back = Some((order, tick + 2));
                    e.stun_ticks = None;
                    (std::mem::take(&mut e.stun_order), e.buff_end.take())
                })
                .unwrap_or_default();
            for e in parts {
                state.table.defer(e, "stun: order objects");
            }
            if let Some(o) = other {
                state.table.defer(o, "order back: other");
            }
            if let Some(b) = buff {
                state.table.defer(b, "buff end");
            }
        }
    }
}

/// Unit `h` casts Wind Walk at a script's immediate order (c-SAK-1, 2.0
/// s): the order and its record, the old order ends, the spell effect
/// event, then two objects kept to the end of the Wind Walk and a rate
/// part and a limit watch of the unit's state kept to its fade; the order
/// is freed 0.0001 s later, after the event.
///
/// PROVISIONAL: read in c-SAK-1 only; the triggers of the spell effect
/// event are not run yet, only their objects are taken.
pub(super) fn wind_walk_cast(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "script immediate order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    order_ended(state, h);
    spell_effect_event(state, h);
    let lasting = state.table.take_n(tick, 2, "wind walk");
    let fading = state.table.take_n(tick, 2, "wind walk: state parts");
    state.table.defer(order, "script immediate order");
    if let Some(e) = entries(state, h) {
        e.fade = fading;
        e.lasting = lasting.into_iter().rev().collect();
    }
}

/// Unit `h`'s Wind Walk fades: its state parts are freed.
pub(super) fn wind_walk_faded(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let fade = entries(state, h).map(|e| std::mem::take(&mut e.fade));
    for e in fade.unwrap_or_default() {
        state.table.free(tick, e, "wind walk: state parts");
    }
}

/// Unit `h`'s Wind Walk ends: its objects are freed 0.0001 s later.
pub(super) fn wind_walk_ended(state: &mut super::State, h: u32) {
    let lasting = entries(state, h).map(|e| std::mem::take(&mut e.lasting));
    for e in lasting.unwrap_or_default() {
        state.table.defer(e, "wind walk");
    }
}

/// Unit `h` died: the objects it holds until its death are freed.
pub(super) fn unit_died(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let Some(owner) = state.unit(Some(h)).map(|u| u.owner) else {
        return;
    };
    super::cast::stream_target_died(state, h);
    // PROVISIONAL: read on a computer player's Orc Burrow alone.
    if state
        .unit(Some(h))
        .is_some_and(|u| super::burrow::is_burrow(u.type_id) && u.construction.is_none())
        && entries(state, h).is_some_and(|e| !e.made.is_empty())
    {
        building_died(state, h);
        return;
    }
    // A stunned unit's order comes back first; that object goes 2 ticks
    // on (c-SAK-1: gnoll 13 at 3509, freed at 3511).
    // Also one whose stun came with the hit that kills it (c-SAK-1: gnoll
    // 17 at the bolt of 7981).
    // Not a paused one: its order is the pause (c-SBL-1: the ogre killed by
    // Storm Bolt at 5.28).
    let paused = state.unit(Some(h)).is_some_and(|u| u.paused);
    let stunned =
        entries(state, h).is_some_and(|e| e.stun_ticks.is_some() || !e.stun_order.is_empty());
    if stunned && !paused {
        let back = state.table.take(tick, "order back after a stun");
        state
            .table
            .free_at(tick + 2, back, "order back after a stun");
    }
    // A summon whose time ran out: a record and 7 queue objects; freed at
    // once the record, the last 3 of the queue, its buffs, the objects it
    // kept to its death and the fourth of the queue; at the end of its
    // death time the third and second of the queue, its corpse's objects
    // and the first (c-RZJ-1: the first Water Elemental at 62.298977 and
    // 63.798252).
    // So does a summon that is killed; what a computer's captain keeps for it and
    // its orders go with it (c-SEA-4: beetle 43808 at 256.170898, 105303 .. 105310).
    let killed_summon = state.unit(Some(h)).is_some_and(|u| {
        u.owner != super::creeps::CREEPS
            && u.illusion.is_none()
            && !u.raised
            && super::cast::is_summon_type(state, u.type_id)
    });
    if state.table.expiring == Some(h) && state.unit(Some(h)).is_some_and(|u| u.illusion.is_none())
        || killed_summon
    {
        let expired = state.table.expiring == Some(h);
        let (first, mut own, buff) = entries(state, h)
            .filter(|_| !expired)
            .map(|e| {
                let mut first = std::mem::take(&mut e.death_first);
                let mut cleanup = std::mem::take(&mut e.captain_cleanup);
                if !cleanup.is_empty() {
                    first.push(cleanup.remove(0));
                }
                let mut own = std::mem::take(&mut e.reaction);
                own.extend(e.current.take());
                own.extend(
                    std::mem::take(&mut e.target_death)
                        .into_iter()
                        .map(|(_, o)| o),
                );
                own.extend(std::mem::take(&mut e.acquisition));
                own.extend(std::mem::take(&mut e.captain_tasks));
                own.extend(std::mem::take(&mut e.order));
                own.extend(cleanup);
                (first, own, e.summon_buff.take())
            })
            .unwrap_or_default();
        own.sort_by_key(|&x| std::cmp::Reverse(state.table.creation_of(x)));
        for e in first {
            state.table.defer(e, "unit death");
        }
        let record = state.table.take(tick, "death order record");
        let queue = state.table.take_n(tick, 7, "death order queue");
        state.table.defer(record, "death order record");
        for e in own {
            state.table.defer(e, "unit death");
        }
        for &e in queue[4..].iter().rev() {
            state.table.defer(e, "death order queue");
        }
        let (buffs, mut death, mut corpse) = entries(state, h)
            .map(|e| {
                (
                    std::mem::take(&mut e.aura_buffs),
                    std::mem::take(&mut e.death),
                    std::mem::take(&mut e.corpse),
                )
            })
            .unwrap_or_default();
        for (_, b) in buffs {
            state.table.defer(b, "aura buff");
        }
        if let Some(b) = buff {
            state.table.defer(b, "beetles: buff");
        }
        // The first of the two a plain unit keeps to its death goes with the corpse's.
        if death.len() == 2 {
            corpse.push(death.remove(0));
            corpse.sort_by_key(|&x| std::cmp::Reverse(state.table.creation_of(x)));
        }
        for e in death {
            state.table.defer(e, "unit death");
        }
        // The fourth after the death's events (c-SBX-1: 1517 at 43.449436,
        // after the event object of the raised kobold's death).
        state.table.rest_after.push(queue[3]);
        let at = state.event_time.unwrap_or_else(|| state.timers.time());
        let time = state
            .unit(Some(h))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(3.0f32.to_bits(), |t| t.death_time);
        let later = ow3_math::add(at, time);
        // The parts of its making in the order of any corpse's (`corpse` of the
        // plans; c-SEA-4: beetle 43808's 99388 .. 99375 at 259.200287).
        let first = corpse
            .iter()
            .map(|&e| state.table.creation_of(e))
            .min()
            .unwrap_or(0);
        corpse.sort_by_key(|&e| {
            let part = state.table.creation_of(e) - first;
            std::cmp::Reverse(match part {
                // After the fourth, and the second before the third.
                9 => 7,
                2 => 6,
                3 => 5,
                _ => 2 * part,
            })
        });
        for &e in [queue[2], queue[1]]
            .iter()
            .chain(&corpse)
            .chain([&queue[0]])
        {
            state.table.free_at_q(later, e, "summon: corpse");
        }
        // Those of a net it was held by go 0.0001 s after them (99795, 99796).
        let seen = entries(state, h)
            .map(|e| std::mem::take(&mut e.ensnare_seen))
            .unwrap_or_default();
        for e in seen {
            let after = ow3_math::add(later, 0.0001f32.to_bits());
            state.table.free_at_q(after, e, "summon: net");
        }
        return;
    }
    // A Mirror Image copy: a record and 7 queue objects; freed at once
    // the record, the last 3 of the queue, the first 5 objects it kept
    // from its making and the fourth of the queue; the first 3 of the
    // queue at the end of its death time (c-SAK-1: the image 20 at 96.3 s,
    // 6986 .. 6993, the 3 before 98.25 s), and before the first of them the rest of its
    // making (c-SEA-4: 111141 .. 111115 of 37960 at 306.674768).
    if state.unit(Some(h)).is_some_and(|u| u.illusion.is_some()) {
        let record = state.table.take(tick, "death order record");
        let queue = state.table.take_n(tick, 7, "death order queue");
        // One of a computer's captain: what the captain and its orders keep for it goes
        // too, its member record first, the rest from the last made round the record, and
        // four more of its making (c-SEA-4: 37960 at 304.774906, 111139, 111140, 111158,
        // 121141, 121569, 120977 .. 118676, 121576 .. 121574, 111157 .. 111126, 121573).
        // PROVISIONAL: read on this one, standing in its swing.
        let grouped = captain_key(state, h).is_some();
        let (member, mut own) = entries(state, h)
            .filter(|_| grouped)
            .map(|e| {
                let mut cleanup = std::mem::take(&mut e.captain_cleanup);
                let member = (!cleanup.is_empty()).then(|| cleanup.remove(0));
                let mut own = cleanup;
                own.extend(std::mem::take(&mut e.reaction));
                own.extend(e.current.take());
                own.extend(
                    std::mem::take(&mut e.target_death)
                        .into_iter()
                        .map(|(_, o)| o),
                );
                own.extend(std::mem::take(&mut e.acquisition));
                own.extend(std::mem::take(&mut e.captain_tasks));
                own.extend(std::mem::take(&mut e.order));
                (member, own)
            })
            .unwrap_or_default();
        own.sort_by_key(|&x| std::cmp::Reverse(state.table.creation_of(x)));
        let mut copy = state.table.copies.remove(&h).unwrap_or_default();
        if grouped {
            for e in copy.drain(..copy.len().min(3)).chain(member) {
                state.table.defer(e, "Mirror Image: copy");
            }
        }
        state.table.defer(record, "death order record");
        for e in own {
            state.table.defer(e, "Mirror Image: copy's order");
        }
        for &e in queue[4..].iter().rev() {
            state.table.defer(e, "death order queue");
        }
        let more = if grouped { 6 } else { 5 };
        for &e in copy.iter().take(more) {
            state.table.defer(e, "Mirror Image: copy");
        }
        state.table.defer(queue[3], "death order queue");
        // At the end of its type's death time (the Blademaster's 1.9 s).
        let at = state.event_time.unwrap_or_else(|| state.timers.time());
        let death = state
            .unit(Some(h))
            .and_then(|u| state.data.units.get(&u.type_id))
            .map_or(3.0f32.to_bits(), |t| t.death_time);
        let later = ow3_math::add(at, death);
        for e in [queue[2], queue[1]]
            .into_iter()
            .chain(copy.into_iter().skip(more))
            .chain([queue[0]])
        {
            state.table.free_at_q(later, e, "death order queue");
        }
        return;
    }
    // The corpse it was eating goes first (SPEC-0051, "Other ends"; c-SEA-4: 118784 and
    // 118785 before the death of ghoul 42894, 118786 .., at 295.622498).
    let from = state.table.deferred_count();
    super::cast::eater_died(state, h);
    let meal = state.table.deferred_since(from);
    // Its death order: a record and 9 queue objects, and for a unit not
    // of the creeps 1 more (SPEC-0024, "Unit death").
    // A hero's: 3 more before them, freed with the record (c-SBP-1: the
    // paladins at 6.2 and 6.95).
    // PROVISIONAL: read for heroes on hold position killed by KillUnit.
    // PROVISIONAL: a hero of the creeps is not read.
    let hero = owner != super::creeps::CREEPS
        && state
            .unit(Some(h))
            .is_some_and(|u| crate::data::is_hero(u.type_id));
    let hero_order = hero.then(|| state.table.take_n(tick, 3, "hero death order"));
    // A paused unit, not a hero, with a costed ability, whose watches the
    // pause freed: a watch on its mana, freed first of its own (c-SBL-1,
    // c-SBN-1: the ogre lord with Shockwave, 1503 at 11.569, 1502 at
    // 11.689; none for c-RZJ-1's Ogre Lord, not paused, at 37.137806).
    // PROVISIONAL: what the watch is.
    let costed = state
        .unit(Some(h))
        .filter(|u| u.paused && !crate::data::is_hero(u.type_id))
        .and_then(|u| state.data.units.get(&u.type_id))
        .is_some_and(|t| {
            t.abilities.iter().any(|a| {
                state
                    .data
                    .abilities
                    .get(a)
                    .and_then(|d| d.per_level.first())
                    .is_some_and(|l| l.cost > 0)
            })
        });
    let watch = costed.then(|| state.table.take(tick, "death mana watch"));
    let record = state.table.take(tick, "death order record");
    let queue = state.table.take_n(tick, 9, "death order queue");
    // (Defend's order at the death: only a unit with Defend; c-RXR-1:
    // none for the grunt dead at 12.888838.)
    let defends = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .is_some_and(|t| {
            t.abilities.iter().any(|&a| {
                state
                    .data
                    .abilities
                    .get(&a)
                    .is_some_and(|d| d.code == i32::from_be_bytes(*b"Adef"))
            })
        });
    let other =
        (owner != super::creeps::CREEPS && defends).then(|| state.table.take(tick, "death order"));
    // The parts its unit state took at the last change to day (the rate
    // part has gone 3 s after it) go first of its own (c-SEA-4: troll 35748's
    // Ensnare watch 41751 and its other part 41752 at 177.569870).
    let mut day: Vec<u32> = state
        .table
        .day_of
        .remove(&h)
        .map(|(own, rest)| own.into_iter().chain(rest).collect())
        .unwrap_or_default();
    // The part that goes 3 s after the change stays to its time (c-SEA-4:
    // murloc 36720's 87733 of 200.199966, at 203.200058).
    let timed: Vec<u32> = day
        .iter()
        .copied()
        .filter(|e| state.table.day_rates.iter().any(|r| r.1 == h && r.2 == *e))
        .collect();
    if !timed.is_empty() {
        day.retain(|e| !timed.contains(e));
        state.table.day_of.insert(h, (Vec::new(), timed));
    }
    // The order that waits behind its move away from an attacker (c-SEA-4: 116580 of ghoul
    // 42460 at 291.906738).
    let waiting = entries(state, h).and_then(|e| {
        // Or behind its Cannibalize (117894 of 42894 at 295.622589).
        let eater = !meal.is_empty() && e.order.len() == 6;
        (e.flee_order && e.order.len() == 8 && !e.computer_kept.is_empty() || eater)
            .then(|| e.order.pop())
            .flatten()
    });
    let held = entries(state, h).map(|e| {
        let death = std::mem::take(&mut e.death);
        // The last two of a creep's (its pair) before its order, the
        // first two after all (c-SAK-1: kobold 9 at 2753).
        // A peasant's three all after (c-RXD-1: 972, 963, 964 at 33.315006).
        let n = if death.len() == 3 {
            3
        } else {
            death.len().min(2)
        };
        let (core, pair) = death.split_at(n);
        let mut core = core.to_vec();
        core.splice(0..0, day.iter().copied());
        // A hero's: its level's parts, then the two (c-SBP-1: the paladin
        // at 6.2, 1211, 1212, 1202, 1203).
        if hero {
            core.splice(0..0, std::mem::take(&mut e.level));
        }
        if let Some(m) = e.death_mana.take() {
            core.insert(core.len().min(1), m);
        }
        if let Some(w) = watch {
            core.insert(0, w);
        }
        // The objects of an order of the game and a stun's buff end go
        // before its stun's order, the rest of its own after the record
        // (c-SAK-1: gnoll 16 at 6130, 2625, 2643, 3439, then 4929 ..).
        let mut game = std::mem::take(&mut e.game_objects);
        game.extend(e.buff_end.take());
        // So does the order object a stunned unit keeps (c-RXD-1: the peasant
        // bashed and killed at 33.314907, his return order's 1649).
        let mut order = std::mem::take(&mut e.order);
        if !e.stun_order.is_empty() {
            game.append(&mut order);
        }
        let own: Vec<u32> = std::mem::take(&mut e.reaction)
            .into_iter()
            .chain(e.current.take())
            .chain(
                std::mem::take(&mut e.target_death)
                    .into_iter()
                    .map(|(_, o)| o),
            )
            .chain(std::mem::take(&mut e.acquisition))
            .chain(order)
            .collect();
        e.own_attack = false;
        // A stun's objects: its order's after the pair, its own after the
        // queue's (c-SAK-1: 3509).
        // A missile's objects stay to the stun's own end (c-SAK-1: kobold
        // 14 dead at 4700, the bolt's objects freed at 5513).
        let end_tick = e.stun_ticks.take().map(|(end, _)| end);
        let stun_order = std::mem::take(&mut e.stun_order);
        let mut stun_end = std::mem::take(&mut e.stun_end);
        let missile: Vec<u32> = if stun_end.len() > 1 {
            stun_end.split_off(1)
        } else {
            Vec::new()
        };
        (
            game,
            pair.to_vec(),
            own,
            core,
            stun_order,
            stun_end,
            missile,
            end_tick,
        )
    });
    let Some((game, pair, own, core, stun_order, mut stun_end, missile, end_tick)) = held else {
        return;
    };
    match end_tick {
        Some(end) if end != u64::MAX => {
            for e in missile {
                state.table.free_at(end, e, "missile");
            }
        }
        // Killed by the hit that stuns it: they wait for the stun's end
        // (`stunned_dead`).
        None if !missile.is_empty() => {
            state.table.dead_missiles.insert(h, missile);
        }
        _ => {}
    }
    // A creep's ability parts going first (`death_first`).
    let (first, late) = entries(state, h)
        .map(|e| {
            (
                std::mem::take(&mut e.death_first),
                std::mem::take(&mut e.death_late),
            )
        })
        .unwrap_or_default();
    // What a computer player keeps for it goes first (SPEC-0024, "Frees at a death").
    let mut computer = entries(state, h)
        .map(|e| std::mem::take(&mut e.computer_kept))
        .unwrap_or_default();
    let inventory = (computer.len() > 2).then(|| computer.remove(2));
    computer.extend(waiting);
    // Then the order waiting behind its current one; the current one's from the last.
    let mut own = own;
    if !computer.is_empty()
        && let Some(e) = entries(state, h)
    {
        let mut cleanup = std::mem::take(&mut e.captain_cleanup);
        if !cleanup.is_empty() {
            computer.push(cleanup.remove(0));
        }
        own.extend(std::mem::take(&mut e.captain_tasks));
        own.extend(cleanup);
        own.sort_by_key(|&x| std::cmp::Reverse(state.table.creation_of(x)));
    }
    for e in computer {
        state.table.defer(e, "unit death");
    }
    state.table.deferred_again(meal);
    for e in first {
        state.table.defer(e, "unit death");
    }
    for e in pair.into_iter().chain(game).chain(stun_order) {
        state.table.defer(e, "unit death");
    }
    // A hero's own objects go after the first of its three, before the
    // record (c-SBQ-1: the Paladin's acquisition objects at 9.329535).
    // What an ability order under way is aimed at goes before the record (c-SEA-4:
    // troll 39976's 104297 of its Ensnare at 255.213409).
    // One cast already is freed with its order, its entry may hold another.
    let aiming = state
        .unit(Some(h))
        .and_then(|u| u.casting)
        .is_some_and(|c| c.effect_at.is_none_or(|e| e > tick));
    let aim = entries(state, h).and_then(|e| e.ability_target.take());
    if let Some(aim) = aim.filter(|_| aiming)
        && let Some(i) = own.iter().position(|&e| e == aim)
    {
        state.table.defer(own.remove(i), "unit death");
    }
    if let Some(o) = &hero_order {
        state.table.defer(o[0], "hero death order");
        for e in std::mem::take(&mut own) {
            state.table.defer(e, "unit death");
        }
    }
    state.table.defer(record, "death order record");
    if let Some(o) = &hero_order {
        state.table.defer(o[2], "hero death order");
        state.table.defer(o[1], "hero death order");
    }
    for e in own {
        state.table.defer(e, "unit death");
    }
    for &e in queue[6..].iter().rev() {
        state.table.defer(e, "death order queue");
    }
    // The range check of its inventory and its Cannibalize's alarm.
    // (The check is taken with the unit's first captain order: c-SEA-4, 73220 of ghoul 42460.)
    let (check, meal) = entries(state, h)
        .map(|e| (e.made_kept.take(), e.meal_alarm.take()))
        .unwrap_or_default();
    for e in inventory.into_iter().chain(check).chain(meal) {
        state.table.defer(e, "unit death");
    }
    // Its spell steps' objects still on, then its Earthquake's (c-SBW-1:
    // kobold 4's 1420 and 1203 at 6.699852).
    let (steps, after) = entries(state, h)
        .map(|e| {
            (
                std::mem::take(&mut e.step_objects),
                std::mem::take(&mut e.after_queue),
            )
        })
        .unwrap_or_default();
    // (Those whose timers ran are gone; their entries may hold others.)
    for (o, creation) in steps {
        if state.table.creation_of(o) == creation
            && state
                .table
                .timed_q
                .iter()
                .any(|t| t.1 == o && t.2 == "spell: effect")
        {
            state
                .table
                .timed_q
                .retain(|t| !(t.1 == o && t.2 == "spell: effect"));
            state.table.defer(o, "spell: effect");
        }
    }
    for o in after {
        state.table.defer(o, "Earthquake: unit");
    }
    // A paused unit's stun object goes with them (c-SBL-1: the ogre killed
    // by Storm Bolt, 1333 at 5.279955).
    if paused {
        for e in std::mem::take(&mut stun_end) {
            state.table.defer(e, "unit death");
        }
    }
    // Its buffs, then the Defend order, with the rest after the levels its
    // death gives (c-RZJ-1: footman 5 at 15.70, its Blizzard buff 2877,
    // its Devotion buff 1446, then 2890, then its own).
    // (Only one still on: its timer not run yet.)
    if let Some((b, end)) = entries(state, h).and_then(|e| e.blizzard_buff.take())
        && state.table.timed_q.iter().any(|t| t.1 == b && t.0 == end)
    {
        state.table.timed_q.retain(|t| !(t.1 == b && t.0 == end));
        state.table.rest.push((b, "Blizzard: buff"));
    }
    // A Shockwave's hit buff still on goes there too (c-RZJ-1: footman
    // 4409 at 32.610394, before his Devotion buff).
    let shocks: Vec<u32> = state
        .table
        .shock_buffs
        .iter()
        .filter(|b| b.1 == h)
        .map(|b| b.2)
        .filter(|o| {
            state
                .table
                .timed_q
                .iter()
                .any(|t| t.1 == *o && t.2 == "Shockwave: hit buff")
        })
        .collect();
    for o in shocks {
        state
            .table
            .timed_q
            .retain(|t| !(t.1 == o && t.2 == "Shockwave: hit buff"));
        state.table.shock_buffs.retain(|b| b.2 != o);
        state.table.rest.push((o, "Shockwave: hit buff"));
    }
    // The newest first (c-SBL-1: kobold 3's two, 1253 then 1250).
    let auras = entries(state, h).map(|e| std::mem::take(&mut e.aura_buffs));
    for (_, b) in auras.unwrap_or_default().into_iter().rev() {
        state.table.rest.push((b, "aura buff"));
    }
    for e in late {
        state.table.rest.push((e, "unit death"));
    }
    if let Some(o) = other {
        state.table.rest.push((o, "death order"));
    }
    // The rest go after the levels its experience gives (`death_rest`;
    // c-SAK-1: ogre 13 at 6052, both heroes' levels before 1143, 1144).
    for e in stun_end {
        state.table.rest.push((e, "unit death"));
    }
    // A thunder clap's slow on it goes with its death, before its own
    // objects (c-RZH-1: tunneler 10's 3040 at 28.49).
    if let Some(b) = entries(state, h).and_then(|e| e.slow_buff.take()) {
        state.table.rest.push((b, "Thunder Clap effect"));
    }
    if let Some(e) = entries(state, h) {
        e.slow_end_q = None;
    }
    if let Some(e) = entries(state, h).and_then(|e| e.blight_rate.take()) {
        state.table.rest.push((e, "unit state: rate part"));
    }
    for e in core {
        state.table.rest.push((e, "unit death"));
    }
    // The fourth from the last after them (c-SAK-1: 2851 at 2753), and after
    // the death's events (c-SBL-1: 1295 after 1306, 1305 at 2.354989).
    state.table.rest_after.push(queue[5]);
    // Of the first 5 queue objects 2 go at the end of the unit's death
    // time (`death` of its type, from the death), 1 2.0 s after that, 2
    // stay (c-SAK-1: 2753 -> 3353, 3353, 3753; footman 7's death time
    // 3.04 at 4764 -> 5372, 5772).
    // PROVISIONAL: which of the five.
    let at = state.event_time.unwrap_or_else(|| state.timers.time());
    let death = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(3.0f32.to_bits(), |t| t.death_time);
    let three = ow3_math::add(at, death);
    let five = ow3_math::add(three, 2.0f32.to_bits());
    if hero {
        hero_dead(state, h, &queue, three);
        return;
    }
    state.table.rest_q.push((three, queue[4]));
    state.table.rest_q.push((three, queue[3]));
    state.table.rest_q.push((five, queue[2]));
    // Its corpse goes at the end of its decay, DecayTime and BoneDecayTime
    // on (2 and 88 s), a timer of the world clock: the second of the queue,
    // the objects of its making it still has, the first of the queue
    // (c-SAK-1: kobold 9 at 106.758; footman 5's at 120.2495 after the
    // turn checksum of 120.15, the queue time ahead of the world clock).
    // A hero leaves no corpse that decays.
    let corpse = entries(state, h)
        .map(|e| std::mem::take(&mut e.corpse))
        .unwrap_or_default();
    if !state
        .unit(Some(h))
        .is_some_and(|u| crate::data::is_hero(u.type_id))
    {
        let gone = ow3_math::add(five, (CORPSE_DECAY - 2.0).to_bits());
        // A unit with Defend: the ability, taken away with the unit, orders
        // its end, an object freed after the ability's (c-SAK-1: footman 7
        // at 116.859).
        let defend = state
            .unit(Some(h))
            .and_then(|u| state.data.units.get(&u.type_id))
            .is_some_and(|t| {
                t.abilities.iter().any(|a| {
                    state.data.abilities.get(a).map_or(*a, |d| d.code)
                        == i32::from_be_bytes(*b"Adef")
                })
            });
        let made = queue[..5].iter().map(|&e| state.table.creation_of(e)).max();
        if let Some(e) = entries(state, h) {
            e.dead_queue_made = made.unwrap_or(0);
            e.dead_queue = queue[..5].to_vec();
            e.dead_corpse = Some((gone, corpse.clone()));
        }
        state.table.rest_w.push((gone, queue[1]));
        for (k, e) in corpse.into_iter().enumerate() {
            state.table.rest_w.push((gone, e));
            if k == 0 && defend {
                state.table.rest_w.push((gone, TAKE_AT));
            }
        }
        state.table.rest_w.push((gone, queue[0]));
    }
}

/// In `ObjectTable::flush_q`, an object to be made at the timer and freed
/// in its place.
const TAKE_AT: u32 = u32::MAX;
/// A repeated single-worker AI production plan due on the world clock.
const AI_PRODUCE_AT: u32 = u32::MAX - 1;
/// The keys of `ObjectTable::take_at_q`, and its mark for the making.
const MADE_KEY: u32 = 0x2000_0000;
const MADE_NOW: u32 = 0x4000_0000;

/// DecayTime + BoneDecayTime of the game's constants, from the end of the
/// death time (c-SAK-1: 2 + 88).
/// PROVISIONAL: read for the creeps of c-SAK-1 only.
const CORPSE_DECAY: f32 = 90.0;

/// The last frees of a death (`unit_died`), after the levels its
/// experience gave.
/// The death queue objects left for after the death's events.
pub(super) fn death_after(state: &mut super::State) {
    for e in std::mem::take(&mut state.table.rest_after) {
        state.table.defer(e, "death order queue");
    }
}

pub(super) fn death_rest(state: &mut super::State) {
    for (e, tag) in std::mem::take(&mut state.table.rest) {
        state.table.defer(e, tag);
    }
    for (q, e) in std::mem::take(&mut state.table.rest_q) {
        state.table.free_at_q(q, e, "death order queue");
    }
    for (c, e) in std::mem::take(&mut state.table.rest_w) {
        state.table.free_at_clock(c, e, "corpse");
    }
}

/// Unit `h` is removed by `RemoveUnit` (c-SCK-1, c-SCO-1, hub #15): a
/// building frees 3 of its own at once (its 12th to 14th), then the call
/// takes 7 objects (a hero 9). 0.0001 s later its 1st, 7th, 6th and 5th go
/// with the tick's other frees, call after call; after those its tail: its
/// 4th, 3rd and 2nd.
///
/// PROVISIONAL: the unit's own objects in its tail (two groups between the
/// 4th and 3rd and between the 3rd and 2nd, by their roles) are not built
/// yet, nor a hero's two extra ones.
pub(super) fn unit_removed(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    second_pool_left(state, h);
    // A gold mine frees its three w first, at once (c-SCC-1: 733 .. 735 at
    // call 3104, hub #15).
    let w = entries(state, h)
        .map(|e| std::mem::take(&mut e.mine_w))
        .unwrap_or_default();
    for e in w {
        state.table.free(tick, e, "gold mine: removed");
    }
    let made = entries(state, h)
        .map(|e| e.made.clone())
        .unwrap_or_default();
    if made.len() >= 14 {
        for &e in &made[11..14] {
            if state.table.live.contains_key(&e) {
                state.table.free(tick, e, "RemoveUnit: building");
            }
        }
    }
    let hero = state
        .unit(Some(h))
        .is_some_and(|u| crate::data::is_hero(u.type_id));
    let r = state
        .table
        .take_n(tick, if hero { 9 } else { 7 }, "RemoveUnit");
    for k in [0, 6, 5, 4] {
        state.table.defer(r[k], "RemoveUnit");
    }
    // A creep's own objects between them (`UnitEntries::removal`).
    let (mut a, b) = entries(state, h)
        .map(|e| std::mem::take(&mut e.removal))
        .unwrap_or_default();
    // Its parts of the hour go before its own R (`day_of`).
    // PROVISIONAL: read on the nrvi; its watch only, its rate part goes later.
    if let Some((own, rest)) = state.table.day_of.remove(&h) {
        state
            .table
            .day
            .retain(|e| !own.contains(e) && !rest.contains(e));
        state.table.removal_late.extend(rest.iter().rev().copied());
        // (A ends with its R, a mana R if it has mana, and its L.)
        let mana = state
            .unit(Some(h))
            .is_some_and(|u| f32::from_bits(u.mana.max) > 0.0);
        let k = if mana { 3 } else { 2 };
        if a.len() >= k {
            let at = a.len() - k;
            a.splice(at..at, own);
        }
    }
    let mut tail = vec![r[3]];
    tail.extend(a);
    tail.push(r[2]);
    tail.extend(b);
    tail.push(r[1]);
    if hero {
        tail.extend([r[7], r[8]]);
    }
    state.table.removal_tails.push((tick, tail));
}
/// The objects a native's first call of the game makes once (c-SCC-1's
/// init, hub #15): the first `CreateTimer` 8 more than its own, the first
/// `SetStartLocPrio` 13, all kept.
///
/// PROVISIONAL: what they are and when they go is not read.
pub(super) fn first_call(state: &mut super::State, name: &'static str) {
    let n = match name {
        "CreateTimer" => 8,
        // And one per player in the game after the config (`players_loaded`).
        "SetStartLocPrio" => 9,
        _ => return,
    };
    // Only in the map's loading (c-SCA-1: its first CreateTimer at 1.0 s takes
    // its one).
    if state.ticks == 0 && state.table.first_calls.insert(name) {
        let tick = state.table.now;
        let made = state.table.take_n(tick, n, "first call");
        // The first timer's eighth goes at the start of play (c-SCC-1: 647).
        if name == "CreateTimer" {
            state.table.play_frees.1.push(made[7]);
        }
    }
}

/// The number of objects a native of the script takes when called
/// (SPEC-0024, the analyst's reading of c-SAK-1's map start), for the
/// natives whose objects do not depend on their arguments.
///
/// PROVISIONAL: read at the map start of c-SAK-1 only.
pub(super) fn native_objects(name: &str) -> usize {
    match name {
        "CreateTimer"
        | "TimerStart"
        | "TriggerRegisterUnitEvent"
        | "TriggerRegisterPlayerUnitEvent"
        | "TriggerRegisterEnterRegion"
        | "TriggerRegisterTimerEvent"
        // (c-SCC-1's init, hub #15: the natives that make a handle.)
        | "TriggerRegisterTimerExpireEvent"
        | "TriggerExecute"
        | "CreateGroup"
        | "Rect"
        | "Location"
        | "GetUnitLoc"
        | "GetStartLocationLoc"
        | "CreateSoundFromLabel"
        | "CreateMIDISound" => 1,
        "CreateRegion" | "Filter" | "TriggerRegisterGameStateEvent" => 2,
        "CreateTrigger" | "CreateForce" => 3,
        _ => 0,
    }
}

/// Unit `h` is paused by a script (c-SBL-1: the creeps at the map start):
/// an order of its own, as a stun's order without the stun object. The
/// order and its record; 9 parts, the last 4 freed 0.0001 s later from the
/// last, the first 5 kept with the order (freed from the last, then the
/// order, when the order ends; c-SBL-1: at the creep's death, 2.359989).
///
/// PROVISIONAL: an unpause is not read.
pub(super) fn paused(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    // Its mana watches go after them: a paused unit casts nothing (c-SBL-1: the
    // ogre lord's Shockwave watch, 1038).
    let watches = entries(state, h)
        .map(|e| {
            let w: Vec<u32> = std::mem::take(&mut e.mana_watches)
                .into_iter()
                .map(|(_, o, _)| o)
                .collect();
            e.death_late.retain(|o| !w.contains(o));
            w
        })
        .unwrap_or_default();
    let order = state.table.take(tick, "pause: order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    // The order it had ends (c-SBQ-1: the ogre paused in the Paladin's death
    // event, its script attack's 1130 .. 1126), but the order's own object
    // stays (1125, kept to the game's end).
    // PROVISIONAL: what keeps it is not read.
    // (Also when the order lost its target and waits for its backswing's end.)
    let kept_order = entries(state, h).and_then(|e| {
        if e.order.is_empty() {
            e.order_ending.pop().map(|(q, o)| (Some(q), o))
        } else {
            e.order.pop().map(|o| (None, o))
        }
    });
    if let Some((Some(q), o)) = kept_order {
        state
            .table
            .timed_q
            .retain(|t| *t != (q, o, "attack: order end"));
    }
    let kept_order = kept_order.map(|(_, o)| o);
    order_ended(state, h);
    if let (Some(o), Some(e)) = (kept_order, entries(state, h)) {
        e.game_objects.push(o);
    }
    let parts = state.table.take_n(tick, 9, "pause: order objects");
    for &e in parts[5..].iter().rev() {
        state.table.defer(e, "pause: order objects");
    }
    // A unit not of the creeps with Defend takes one more, kept, as at its
    // death (c-SBU-1: the footman paused at the map start, 1049).
    // PROVISIONAL: when it goes is not read.
    let defends = state
        .unit(Some(h))
        .filter(|u| u.owner != super::creeps::CREEPS)
        .and_then(|u| state.data.units.get(&u.type_id))
        .is_some_and(|t| {
            t.abilities.iter().any(|&a| {
                state
                    .data
                    .abilities
                    .get(&a)
                    .is_some_and(|d| d.code == i32::from_be_bytes(*b"Adef"))
            })
        });
    if defends {
        state.table.take(tick, "pause: Defend's order");
    }
    if let Some(e) = entries(state, h) {
        let mut kept: Vec<u32> = parts[..5].iter().rev().copied().collect();
        kept.push(order);
        // Kept as an order of the game's: at the death before the record
        // (c-SBL-1: kobold 3 at 2.354989).
        kept.append(&mut e.game_objects);
        e.game_objects = kept;
    }
    for o in watches {
        state.table.defer(o, "mana watch");
    }
}

/// Unit `h` is made invulnerable by a script, or no longer (`on`): one
/// object while it lasts, freed 0.0001 s later at its end (c-SBL-1: 1145,
/// from the map start to 2.0 s).
pub(super) fn invulnerable_set(state: &mut super::State, h: u32, on: bool) {
    let tick = state.table.now;
    if on {
        let o = state.table.take(tick, "invulnerability");
        if let Some(e) = entries(state, h) {
            e.invulnerable = Some(o);
        }
        // The units attacking it lose it: their acquisition's objects go
        // (c-SBQ-1: the Archmage on the ogre made invulnerable in the
        // Paladin's death event, 1323 .. 1317).
        // PROVISIONAL: read for one attacker standing on hold position.
        let attackers: Vec<u32> = state
            .units
            .iter()
            .copied()
            .filter(|&a| {
                a != h
                    && state.unit(Some(a)).is_some_and(|u| {
                        u.alive
                            && (u.attack.is_some_and(|t| t.target == h)
                                || u.movement.is_some_and(|m| {
                                    m.order == super::movement::Order::Attack { target: h }
                                }))
                    })
            })
            .collect();
        // One past its swing's damage point keeps the swing to the end of its
        // backswing, its acquisition check 0.01 s after (hub #6).
        let now = state.event_time.unwrap_or_else(|| state.timers.time());
        for a in attackers {
            // (In its backswing: past the damage point.)
            let swing_end = state
                .unit(Some(a))
                .filter(|u| f32::from_bits(u.backswing_end) > f32::from_bits(now))
                .map(|u| u.backswing_end);
            order_ended_with(state, a, swing_end);
            if let Some(super::Object::Unit(u)) = state.objects.get_mut(&a) {
                u.attack = None;
                u.movement = None;
                if let Some(end) = swing_end {
                    u.next_acquire = ow3_math::add(end, super::movement::AFTER_DEATH);
                }
            }
        }
    } else if let Some(o) = entries(state, h).and_then(|e| e.invulnerable.take()) {
        state.table.defer(o, "invulnerability");
    }
}

/// A player's hero dead, at the end of its death time `end`: 5 objects
/// of its state are made (a state change, a path agent's, a rate part
/// and two limit watches), then the third to fifth of its death queue go;
/// the last watch 0.5 s later; the first two of the queue 3.0 s after the
/// end, then the other four (c-SBP-1: the paladin dead at 6.199680, 1650
/// .. 1654 at 7.699680, 1654 at 8.19978, the rest at 10.6997).
///
/// PROVISIONAL: what the 3.0 s is, and what a revival does with them.
fn hero_dead(state: &mut super::State, h: u32, queue: &[u32], end: u32) {
    // It joins its player's list of dead heroes then (c-SBP-1: G changed
    // at 7.69968).
    if let Some(e) = entries(state, h) {
        e.dead_listed = Some(end);
    }
    let made: Vec<u32> = (0..5)
        .map(|_| state.table.take_at_q(end, "dead hero state"))
        .collect();
    for k in [4, 3, 2] {
        state.table.rest_q.push((end, queue[k]));
    }
    let half = ow3_math::add(end, 0.5f32.to_bits());
    state.table.rest_q.push((half, made[4]));
    let later = ow3_math::add(end, 3.0f32.to_bits());
    for e in [queue[1], queue[0], made[3], made[1], made[0], made[2]] {
        state.table.rest_q.push((later, e));
    }
}
/// A unit is put somewhere by `SetUnitPosition`: an object, an order's
/// record and five order objects, freed 0.0001 s later, the record first,
/// the five from the last, the object last (c-SBU-1: the revived Paladin
/// at 51.75, 1010, 906, 844 .. 932).
///
/// PROVISIONAL: read once, on a hero standing without an order.
pub(super) fn position_set(state: &mut super::State) {
    let tick = state.table.now;
    let first = state.table.take(tick, "position: order");
    let record = state.table.take(tick, "order record");
    let parts = state.table.take_n(tick, 5, "position: order objects");
    state.table.defer(record, "order record");
    for &o in parts.iter().rev() {
        state.table.defer(o, "position: order objects");
    }
    state.table.defer(first, "position: order");
}

/// Dead unit `h` is brought back by a Resurrection (c-SBV-1 at 3.5): a limit
/// watch and a rate part of its state, a Defend order for a unit with
/// Defend, its start order's five; then, 0.0001 s later, the Defend order,
/// the five of its death order's queue still held (the last first) and
/// the start order's (the last first). Its corpse no longer decays: the
/// objects of its making stay with it.
///
/// PROVISIONAL: what the watch and the rate part are, and when they go,
/// is not read.
pub(super) fn resurrected(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let (queue, corpse) = held_dead(state, h);
    state.table.take_n(tick, 2, "resurrection: unit state");
    let defends = state
        .unit(Some(h))
        .filter(|u| u.owner != super::creeps::CREEPS)
        .and_then(|u| state.data.units.get(&u.type_id))
        .is_some_and(|t| {
            t.abilities.iter().any(|a| {
                state.data.abilities.get(a).map_or(*a, |d| d.code) == i32::from_be_bytes(*b"Adef")
            })
        });
    let defend = defends.then(|| state.table.take(tick, "resurrection: Defend's order"));
    let order = state.table.take_n(tick, 5, "resurrection: start order");
    if let Some(d) = defend {
        state.table.defer(d, "resurrection: Defend's order");
    }
    for &o in queue.iter().rev() {
        state.table.defer(o, "death order queue");
    }
    for &o in order.iter().rev() {
        state.table.defer(o, "resurrection: start order");
    }
    if let (Some((_, list)), Some(e)) = (corpse, entries(state, h)) {
        e.corpse = list;
    }
}

/// Hero `h`'s Avatar takes effect at `q` (c-SBV-1 at 4.5): its effect's
/// event, an object kept to its end, a rate part of the hero's state freed
/// 1.0 s later, a limit watch kept to its end. The watch on the cost of
/// `ability` goes 0.0001 s later, after the effect's event.
///
/// PROVISIONAL: what the kept object and the watch are is not read.
pub(super) fn avatar_effect(state: &mut super::State, h: u32, ability: i32, q: u32) {
    let tick = state.table.now;
    spell_effect_event(state, h);
    let kept = state.table.take(tick, "Avatar: buff");
    let rate = state.table.take(tick, "Avatar: rate part");
    let watch = state.table.take(tick, "Avatar: limit watch");
    state.table.free_at_q(
        ow3_math::add(q, 1.0f32.to_bits()),
        rate,
        "Avatar: rate part",
    );
    let cost = state
        .data
        .abilities
        .get(&ability)
        .and_then(|d| d.per_level.first())
        .map_or(0, |l| l.cost);
    let old = entries(state, h).and_then(|e| {
        let k = e.mana_watches.iter().position(|w| w.0 == cost)?;
        let w = e.mana_watches.remove(k).1;
        e.watch_checks.retain(|&(x, _)| x != w);
        Some(w)
    });
    if let Some(w) = old {
        state.table.defer(w, "unit state: limit watch");
    }
    if let Some(e) = entries(state, h) {
        e.avatar = vec![watch, kept];
    }
}

/// Hero `h`'s Avatar ends (c-SBV-1 at 64.5): a rate part and two limit
/// watches, the second the watch on the cost of `ability` again; its kept
/// two go 0.0001 s later.
///
/// PROVISIONAL: what the first watch is and when it goes is not read.
pub(super) fn avatar_ended(state: &mut super::State, h: u32, ability: i32) {
    let tick = state.table.now;
    // Its rate part goes 1.0 s later, as at the start (c-SBV-1: 2095 at
    // 65.49786).
    let rate = state.table.take(tick, "Avatar end: rate part");
    // (By the world clock: 1.0001 s after the clock of the tick.)
    let at = ow3_math::add(state.move_clock, 1.0001f32.to_bits());
    state.table.free_at_clock(at, rate, "Avatar end: rate part");
    state.table.take(tick, "Avatar end: limit watch");
    let watch = state.table.take(tick, "unit state: limit watch");
    let cost = state
        .data
        .abilities
        .get(&ability)
        .and_then(|d| d.per_level.first())
        .map_or(0, |l| l.cost);
    let mana = state
        .unit(Some(h))
        .map_or(0.0, |u| f32::from_bits(u.mana.value()));
    let kept = entries(state, h).map(|e| {
        e.mana_watches.push((cost, watch, mana >= cost as f32));
        std::mem::take(&mut e.avatar)
    });
    if mana < cost as f32 {
        watch_scheduled(state, h, watch);
    }
    for o in kept.unwrap_or_default() {
        state.table.defer(o, "Avatar: end");
    }
}

/// An Earthquake's area acts the first time (c-SBW-1 at 3.8, hub #10): its
/// five objects, kept to its last action.
pub(super) fn quake_area(state: &mut super::State) -> Vec<u32> {
    let tick = state.table.now;
    state.table.take_n(tick, 5, "Earthquake: area")
}

/// Unit `h` comes into an Earthquake: its object, kept while it stays, then,
/// walking, its walk made again at the slowed speed (c-SBW-1 at 3.8 and
/// 4.8). It goes with the unit at its death.
pub(super) fn quake_entered(state: &mut super::State, h: u32) -> u32 {
    let tick = state.table.now;
    let o = state.table.take(tick, "Earthquake: unit");
    quake_renewed(state, h, true);
    if let Some(e) = entries(state, h) {
        e.after_queue.push(o);
    }
    o
}

/// An Earthquake's action finds unit `h` in it: its slow is set anew and,
/// walking, its walk is made again (c-SBW-1: kobold 5 at 4.799891, 1269 ..
/// 1271, hub #10). Its search comes at its next update and takes none.
pub(super) fn quake_renewed(state: &mut super::State, h: u32, fresh: bool) {
    let walking = entries(state, h).is_some_and(|e| !e.walk.is_empty());
    if walking {
        walk_made_at_order(state, h);
        // (One already slowed keeps its speed.)
        if fresh {
            super::movement::slowed_now(state, h);
        }
        super::movement::chase_renewed(state, h, fresh);
    }
}

/// Unit `h` left an Earthquake: its object goes (c-SBW-1: 1215 at 10.8).
pub(super) fn quake_left(state: &mut super::State, h: u32, o: u32) {
    if let Some(e) = entries(state, h) {
        e.death.retain(|&d| d != o);
    }
    state.table.defer(o, "Earthquake: unit");
}

/// An Earthquake's last action (c-SBW-1 at 27.8): its objects go, the
/// first, the fourth, the fifth, the third, the second, then its units'.
pub(super) fn quake_ended(state: &mut super::State, objects: &[u32], inside: &[(u32, u32)]) {
    for k in [0, 3, 4, 2, 1] {
        if let Some(&o) = objects.get(k) {
            state.table.defer(o, "Earthquake: area");
        }
    }
    for &(h, o) in inside {
        quake_left(state, h, o);
    }
}

/// Dead unit `h` is raised by Animate Dead (c-SBX-1 at 3.449962): two rate
/// parts and a limit watch of its state, its start order's five, and one
/// object kept while it lives; then, 0.0001 s later, the five of its
/// death order's queue still held (the last first) and the start order's
/// (the last first). Its corpse no longer decays.
///
/// PROVISIONAL: what the state's three and the kept object are is not
/// read; the kept one is taken to go at its death.
pub(super) fn animated(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let (queue, corpse) = held_dead(state, h);
    // The first goes 3.0001 s on by the world clock (c-SBX-1: 1152, 1161, 1170
    // at 6.450062).
    let parts = state.table.take_n(tick, 3, "Animate Dead: unit state");
    let at = ow3_math::add(state.move_clock, 3.0001f32.to_bits());
    state
        .table
        .free_at_clock(at, parts[0], "Animate Dead: unit state");
    let order = state.table.take_n(tick, 5, "Animate Dead: start order");
    let kept = state.table.take(tick, "Animate Dead: unit");
    for &o in queue.iter().rev() {
        state.table.defer(o, "death order queue");
    }
    for &o in order.iter().rev() {
        state.table.defer(o, "Animate Dead: start order");
    }
    if let Some(e) = entries(state, h) {
        if let Some((_, list)) = corpse {
            e.corpse = list;
        }
        e.death.push(kept);
        // Then its state's third and second (c-SBX-1: 1160, 1154, 1153 at
        // 43.449436).
        e.death.push(parts[2]);
        e.death.push(parts[1]);
    }
}

/// The death-queue objects of dead unit `h`, without those whose entries
/// something else has taken since (c-SEA-4: troll 35710's 41557, 41555, taken by
/// a missile as 99151, 99152 before the Crypt Lord's beetle of 238.557953).
fn dead_queue_of(state: &mut super::State, h: u32) -> Vec<u32> {
    let (queue, made) = entries(state, h)
        .map(|e| (e.dead_queue.clone(), e.dead_queue_made))
        .unwrap_or_default();
    queue
        .into_iter()
        .filter(|e| state.table.live.get(e).is_none_or(|&c| c <= made))
        .collect()
}

/// The death-queue objects dead unit `h` still holds and its corpse's,
/// their timers cancelled, for a unit brought back.
fn held_dead(state: &mut super::State, h: u32) -> (Vec<u32>, Option<(u32, Vec<u32>)>) {
    let queue = dead_queue_of(state, h);
    let corpse = entries(state, h).and_then(|e| {
        e.dead_queue.clear();
        e.dead_corpse.take()
    });
    state.table.timed_q.retain(|t| !queue.contains(&t.1));
    if let Some((gone, list)) = &corpse {
        state.table.timed_w.retain(|t| {
            !(t.0 == *gone && (t.1 == TAKE_AT || list.contains(&t.1) || queue.contains(&t.1)))
        });
    }
    (queue, corpse)
}

/// An Earthquake has units in it again: an object it holds while they are
/// (c-SBW-1: 1215 at 3.8).
pub(super) fn quake_occupied(state: &mut super::State) -> u32 {
    let tick = state.table.now;
    state.table.take(tick, "Earthquake: occupied")
}

/// A Death and Decay takes effect (c-SBX-1 at 4.9, hub #12): its area's
/// eight objects, the others freed 5.0 s after its end; the last, returned,
/// goes at its end (`cast::decays`), before the channel's order.
pub(super) fn decay_area(state: &mut super::State, end: u32) -> u32 {
    let tick = state.table.now;
    let objects = state.table.take_n(tick, 8, "Death and Decay: area");
    let later = ow3_math::add(end, 5.0f32.to_bits());
    // In this order (c-SBX-1: 1285, 1286, 1284, 1282, 1283, 1281, 1280 at
    // 44.998585).
    for k in [5, 6, 4, 2, 3, 1, 0] {
        state
            .table
            .free_at_q(later, objects[k], "Death and Decay: area");
    }
    objects[7]
}

/// A Tranquility heals a unit (c-SBY-1: the Priestess's 1386, 1387, 1388 at
/// 10.209288, hub #11): its heal's object, a limit watch on its life and
/// a rate part, all kept to the channel's end.
pub(super) fn tranquility_heal(state: &mut super::State) -> (u32, u32, u32) {
    let tick = state.table.now;
    let object = state.table.take(tick, "Tranquility: heal");
    let watch = state.table.take(tick, "unit state: limit watch");
    let rate = state.table.take(tick, "unit state: rate part");
    (object, watch, rate)
}

/// A unit's life reached its maximum: its limit watch `old` is made anew
/// for the other direction, the old freed 0.0001 s later (c-SBY-1: 1487
/// for 1387 at 38.425983, hub #11). The new watch.
pub(super) fn life_watch_renewed(state: &mut super::State, old: u32) -> u32 {
    let tick = state.table.now;
    let new = state.table.take(tick, "unit state: limit watch");
    state.table.defer(old, "unit state: limit watch");
    new
}

/// A Starfall's star streams start (c-SBY-1: 1198 .. 1201 at 3.509961, hub
/// #11): an object each, freed at its target's death (`cast::stream_target_died`).
pub(super) fn star_streams(state: &mut super::State, n: usize) -> Vec<u32> {
    let tick = state.table.now;
    state.table.take_n(tick, n, "Starfall: stream")
}

/// A Death and Decay's step 0.01 s after its effect: an object, freed at
/// `end` (c-SBX-1: 1288, 4.909883 to 5.399983).
/// PROVISIONAL: what it is is not read.
pub(super) fn decay_step(state: &mut super::State, end: u32) {
    let tick = state.table.now;
    let o = state.table.take(tick, "Death and Decay: step");
    state.table.free_at_q(end, o, "Death and Decay: step");
}

/// Worker `h` takes a build order (c-SBZ-1 at 1.999998, hub #13): the
/// order, its record (freed 0.0001 s later), twelve parts (the last six
/// freed 0.0001 s later, the first six kept with the order to the
/// construction's start), then its walk to the site.
pub(super) fn build_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "build order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    order_ended(state, h);
    let parts = state.table.take_n(tick, 12, "build order: order start");
    for &e in parts[6..].iter().rev() {
        state.table.defer(e, "build order: order start");
    }
    walk_made_at_order(state, h);
    if let Some(e) = entries(state, h) {
        let mut kept = vec![parts[5]];
        kept.extend(parts[..5].iter().rev());
        kept.push(order);
        e.build_order = kept;
    }
}

/// Worker `h` starts building `building` (c-SBZ-1 at 2.759979, hub #13):
/// the building's objects as a unit made by a script (its dispel waiting
/// for the completion), then the start's: one freed 0.0001 s later, the
/// construction-start event's, the construction's progress pair (kept to
/// the completion), three freed 0.0001 s later, the worker's work order
/// with eleven parts (four kept with it, one kept by the building to the
/// completion, six freed 0.0001 s later) and three more (two kept with
/// the order, one kept to the first helper). The build order's objects go
/// then: its sixth part first, before the building's.
///
/// This first part takes the building and the start's first two; the
/// construction-start event's triggers run after it, before the rest
/// (`construction_rest`; c-SCA-1: the script's timer 1101, 1102 after the
/// event's 1100, hub #14).
///
/// PROVISIONAL: the construction-start event's object is taken whatever
/// triggers are registered.
pub(super) fn construction_begun(state: &mut super::State, h: u32, building: u32) {
    let tick = state.table.now;
    if let Some(e) = entries(state, h)
        && !e.build_order.is_empty()
    {
        let first = e.build_order.remove(0);
        state.table.defer(first, "build order");
    }
    state.table.constructing = true;
    unit_made(state, building);
    state.table.constructing = false;
    let one = state.table.take(tick, "construction: start");
    let event = state.table.take(tick, "construction: event");
    if state.table.ai_constructing
        || state.table.ai_wisp_constructing
        || state.table.ai_hall_constructing
        || state.table.ai_other_constructing
        || state.table.ai_ancient_constructing
    {
        state.table.ai_construction_start = Some([one, event]);
    } else {
        state.table.defer(event, "construction: event");
        state.table.defer(one, "construction: start");
    }
}

/// The rest of the start: the progress pair, three timers, the worker's
/// work order with its parts, and the construction's life rows. A worker
/// not yet facing the building (`turning`) takes a twelfth part (its
/// fifth, let go when it faces it) and a walk that turns it, and the life
/// rows come only then (`turned_to_work`; c-SCA-1: 1109 .. 1123, the rows
/// at 6.959734, hub #14).
pub(super) fn construction_rest(state: &mut super::State, h: u32, building: u32, turning: bool) {
    let tick = state.table.now;
    let order = entries(state, h)
        .map(|e| std::mem::take(&mut e.build_order))
        .unwrap_or_default();
    // A wisp's Hunter's Hall: the start and event kept (its build-in-progress
    // ability and progress), its timer of three, no work order: the wisp is
    // inside (c-SEA-4: edob 40860 at 160.280731, 75115 .. 75119).
    if std::mem::take(&mut state.table.ai_hall_constructing) {
        // They stay with it to its finish (c-SEA-4: 75118, 75117, 75119, 75116,
        // 75115 at 220.280731).
        let timer = state.table.take_n(tick, 3, "construction: timer");
        let start = state.table.ai_construction_start.take();
        if let Some(e) = entries(state, building) {
            e.undead_finish = start.into_iter().flatten().chain(timer).collect();
        }
        for entry in order {
            state.table.defer(entry, "build order");
        }
        return;
    }
    // An Ancient's start takes only the progress pair; the building's and
    // its tail's objects go in the next tick between the build order's two
    // (c-SEA-1: the Ancient of War at 33.115017).
    // PROVISIONAL: what each of them is was not read.
    if state.table.ai_ancient_constructing {
        let progress = state.table.take_n(tick, 2, "construction: progress");
        let made = entries(state, building)
            .map(|e| e.made.clone())
            .unwrap_or_default();
        let tail = std::mem::take(&mut state.table.ai_ancient_tail);
        // The tail's last, the start's two and the progress pair stay with
        // the building to its finish (c-SEA-1: the Ancient of War's 16402
        // .. 16406, freed at 93.115013).
        let start = state.table.ai_construction_start.take();
        if let (Some(&last), Some([one, event])) = (tail.last(), start)
            && let Some(e) = entries(state, building)
        {
            e.undead_finish = vec![last, one, event, progress[0], progress[1]];
        }
        // An Ancient of Wonders, with more of its own, frees others of them,
        // two after the tail's (c-SEA-4: 43057 at 110.242622, 63230, 63237,
        // 63236, then 63233, 63227).
        // PROVISIONAL: read on one of each.
        let wonders = state
            .unit(Some(building))
            .is_some_and(|b| b.type_id == i32::from_be_bytes(*b"eden"));
        let (front, back): (&[usize], &[usize]) = if wonders {
            (&[27, 34, 33], &[30, 24])
        } else {
            (&[24, 30, 29], &[])
        };
        let freed = front
            .iter()
            .filter_map(|&k| made.get(k).copied())
            .chain(
                [3, 8, 7, 6, 5, 4, 2, 10, 9]
                    .into_iter()
                    .filter_map(|k| tail.get(k).copied()),
            )
            .chain(back.iter().filter_map(|&k| made.get(k).copied()));
        for entry in freed.collect::<Vec<_>>() {
            state.table.defer(entry, "AI ancient construction");
        }
        // Then the last object of the accepted plan.
        if let Some(last) = entries(state, h).and_then(|e| e.ai_build_release.pop()) {
            state.table.defer(last, "AI build: accepted plan");
        }
        for entry in order {
            state.table.defer(entry, "build order");
        }
        return;
    }
    if state.table.ai_wisp_constructing {
        let progress = state.table.take_n(tick, 2, "construction: progress");
        let timer = state.table.take_n(tick, 3, "construction: timer");
        let work = state.table.take(tick, "work order");
        let parts = state.table.take_n(tick, 4, "work order: order start");
        for entry in order {
            state.table.defer(entry, "build order");
        }
        state
            .table
            .defer(progress[1], "AI wisp construction: progress");
        state
            .table
            .defer(progress[0], "AI wisp construction: progress");
        if let Some([one, event]) = state.table.ai_construction_start.take() {
            state.table.defer(event, "construction: event");
            state.table.defer(one, "construction: start");
        }
        let tail = std::mem::take(&mut state.table.ai_wisp_construction_tail);
        for &entry in tail.iter().take(2) {
            state
                .table
                .defer(entry, "AI wisp construction: computer unit");
        }
        state.table.defer(timer[1], "AI wisp construction: timer");
        state.table.defer(timer[0], "AI wisp construction: timer");
        if let Some(entry) = entries(state, building)
            .and_then(|e| e.made.get(11))
            .copied()
        {
            state
                .table
                .defer(entry, "AI wisp construction: building unit");
        }
        if let Some(&entry) = tail.get(2) {
            state
                .table
                .defer(entry, "AI wisp construction: computer unit");
        }
        state.table.defer(timer[2], "AI wisp construction: timer");
        // Its work's five records stay with the building to its finish
        // (c-SEA-1: the Moon Well's 14643 .. 14647, freed at 67.907997).
        if let Some(e) = entries(state, building) {
            e.undead_finish = std::iter::once(work).chain(parts).collect();
        }
        return;
    }
    if state.table.ai_constructing {
        let progress = state.table.take_n(tick, 2, "construction: progress");
        let timer = state.table.take_n(tick, 3, "construction: timer");
        let work = state.table.take(tick, "work order");
        let part_count = if state.table.ai_supply_constructing {
            3
        } else {
            4
        };
        let parts = state
            .table
            .take_n(tick, part_count, "work order: order start");
        if state.table.ai_supply_constructing {
            for &entry in &order {
                state.table.defer(entry, "build order");
            }
            state
                .table
                .defer(progress[1], "AI supply construction: progress");
            state
                .table
                .defer(progress[0], "AI supply construction: progress");
            if let Some([one, event]) = state.table.ai_construction_start.take() {
                state.table.defer(event, "construction: event");
                state.table.defer(one, "construction: start");
            }
            for entry in std::mem::take(&mut state.table.ai_supply_construction_tail) {
                state
                    .table
                    .defer(entry, "AI supply construction: computer unit");
            }
            state.table.defer(timer[1], "AI supply construction: timer");
            state.table.defer(timer[0], "AI supply construction: timer");
            // Its last timer, the work order and its parts stay with the
            // building to its finish (c-SEA-1: the Ziggurat's 13043 ..
            // 13047, freed at 56.152355).
            if let Some(e) = entries(state, building) {
                e.undead_finish = [timer[2], work].into_iter().chain(parts).collect();
            }
            return;
        }
        for &entry in &order {
            state.table.defer(entry, "build order");
        }
        state.table.defer(timer[0], "AI construction: timer");
        state.table.defer(progress[1], "AI construction: progress");
        state.table.defer(progress[0], "AI construction: progress");
        if let Some([one, event]) = state.table.ai_construction_start.take() {
            state.table.defer(event, "construction: event");
            state.table.defer(one, "construction: start");
        }
        if let Some(entry) = state.table.ai_construction_tail.take() {
            state.table.defer(entry, "AI construction: computer unit");
        }
        state.table.defer(timer[2], "AI construction: timer");
        state.table.defer(timer[1], "AI construction: timer");
        for entry in std::mem::take(&mut state.table.ai_shop_parts)
            .into_iter()
            .rev()
        {
            state.table.defer(entry, "AI construction: shop");
        }
        // Its work order and the order's parts stay with the building to
        // its finish (c-SEA-1: the Crypt's 12633 .. 12637, freed at
        // 61.354496).
        if let Some(e) = entries(state, building) {
            e.undead_finish = std::iter::once(work).chain(parts).collect();
        }
        return;
    }
    if state.table.ai_other_constructing {
        let mut progress = state.table.take_n(tick, 2, "construction: progress");
        progress.push(state.table.take(tick, "construction: timer"));
        // A Human building takes one record more in its build step and sets
        // up one more ability: eleven records, the last six freed with the
        // start's, and a timer group of three (c-SEA-2: the Altar of
        // Kings at 1.949998, 13406, 13407 .. 13417, 13418 .. 13420); its
        // first group is freed then too, after the build order.
        // PROVISIONAL: read on the Altar alone; the ability is not named.
        let human = state
            .unit(Some(building))
            .and_then(|u| state.data.units.get(&u.type_id))
            .is_some_and(|t| t.race.eq_ignore_ascii_case("human"));
        if human {
            // One more before its build step when its builder was moved far
            // off (c-SEA-2: the barracks' 16477 at 21.327421, farm 10068 of
            // 50.665371; none for the altar and the farm of 16.858). It stays
            // with the building and goes to its builder at the finish, freed
            // with its old order (c-SEA-2: 16477 at 81.4236).
            // PROVISIONAL: what it is is not read.
            let moved_off = std::mem::take(&mut state.table.human_moved_off);
            let research =
                moved_off.then(|| state.table.take(tick, "Human construction: research"));
            let step = state.table.take(tick, "Human construction: build step");
            let ability = state.table.take_n(tick, 11, "Human construction: ability");
            // A builder moved off its ground walks there; its work step (the
            // timer group) comes three batches later, with one of the
            // ability's records (c-SEA-2: peasant 12272 at 21.327421, its walk
            // 16490 .. 16492, then 16493 .. 16495 and 16482 at 21.417406).
            // The step waits for its turn to the building (c-SEA-2: 18 ticks at
            // the barracks, 12 at farm 10068 of 50.665371).
            // PROVISIONAL: the turn as the rule is read on these two.
            let timer = if moved_off {
                walk_made(state, h);
                state.table.human_work_steps.push((
                    state.ticks + state.table.human_work_delay.max(6),
                    building,
                    ability[3],
                    h,
                ));
                Vec::new()
            } else {
                state
                    .table
                    .take_n(tick, 3, "Human construction: ability timer")
            };
            for &e in progress.iter().rev() {
                state
                    .table
                    .defer(e, "Human construction: first timer group");
            }
            for &entry in &order {
                state.table.defer(entry, "build order");
            }
            // Its builder's records of the accepted plan but the last go then
            // (c-SEA-2: 13014 .. 13010, 13008).
            let release = entries(state, h)
                .map(|e| {
                    let last = e.ai_build_release.pop();
                    let rest = std::mem::take(&mut e.ai_build_release);
                    e.ai_build_release.extend(last);
                    rest
                })
                .unwrap_or_default();
            for e in release {
                state.table.defer(e, "Human construction: build plan");
            }
            for &e in ability[5..].iter().rev() {
                state.table.defer(e, "Human construction: ability");
            }
            let start = state.table.ai_construction_start.take();
            if let Some(e) = entries(state, building) {
                e.undead_finish = start
                    .into_iter()
                    .flatten()
                    .chain(research)
                    .chain([step])
                    .chain(ability[..5].iter().copied())
                    .chain(timer)
                    .collect();
            }
            return;
        }
        // The last five records of its start stay with the building to its
        // finish (c-SEA-1: the Altar of Storms' 12677 .. 12681 at 61.499996).
        let start = state.table.ai_construction_start.take();
        if let Some(e) = entries(state, building) {
            if let Some([one, event]) = start {
                e.undead_finish = [one, event]
                    .into_iter()
                    .chain(progress.iter().copied())
                    .collect();
            } else {
                e.construction = progress;
            }
        }
        for entry in order {
            state.table.defer(entry, "build order");
        }
        return;
    }
    let progress = state.table.take_n(tick, 2, "construction: progress");
    let timer = state.table.take_n(tick, 3, "construction: timer");
    let work = state.table.take(tick, "work order");
    let mut parts = state.table.take_n(
        tick,
        if turning { 12 } else { 11 },
        "work order: order start",
    );
    let turn_part = turning.then(|| parts.remove(4));
    let more = if turning {
        Vec::new()
    } else {
        state.table.take_n(tick, 3, "work order: timer")
    };
    for &e in timer.iter().rev() {
        state.table.defer(e, "construction: timer");
    }
    for &e in &order {
        state.table.defer(e, "build order");
    }
    for &e in parts[5..].iter().rev() {
        state.table.defer(e, "work order: order start");
    }
    if let Some(e) = entries(state, h) {
        let mut kept = vec![work];
        kept.extend(&parts[..4]);
        kept.extend(more.iter().take(2));
        e.work = kept;
        e.turn_part = turn_part;
    }
    if let Some(e) = entries(state, building) {
        e.construction = progress;
        e.construction_work = Some(parts[4]);
        e.first_helper = more.get(2).copied();
    }
    if turning {
        walk_made(state, h);
    }
}

/// Starts the cleanup of a retained Undead supply plan. One plan record is
/// released with the construction start; its next pair is the builder's
/// walk to the site, at rest, freed at its movement's next visit, ahead of
/// that update's deferred frees (c-SEA-2: 13527, 13526 at 6.269784). The
/// returned records stay with the builder until its one-second
/// construction order ends (c-SEA-1, turns 63 and 73, hub #15).
pub(super) fn ai_supply_construction_started(state: &mut super::State, h: u32) -> Vec<u32> {
    let mut records = std::mem::take(&mut state.table.ai_supply_records);
    let retained = if records.len() > 3 {
        records.split_off(3)
    } else {
        Vec::new()
    };
    if let Some(&entry) = records.first() {
        state
            .table
            .defer(entry, "AI supply construction: retained plan");
    }
    let walk: Vec<u32> = records.iter().skip(1).copied().collect();
    let given = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map(|m| m.given);
    if let (Some(given), Some(e)) = (given, entries(state, h)) {
        e.walk = walk.clone();
        for &entry in &walk {
            state.table.walk_key.insert(entry, given);
        }
        walk_dropped_at_update(state, h);
    } else {
        let release = ow3_math::add(state.move_clock, 0.03f32.to_bits());
        for &entry in &walk {
            state
                .table
                .free_at_clock(release, entry, "AI supply construction: retained plan");
        }
    }
    retained
}

/// Worker `h` faces `building` and its work begins (c-SCA-1: 6.959734, two
/// updates after the start, hub #14): the construction's life rows, the
/// fifth part of its order let go, its turning walk freed at its next
/// update.
pub(super) fn turned_to_work(state: &mut super::State, h: u32, building: u32) {
    let tick = state.table.now;
    let more = state.table.take_n(tick, 3, "work order: timer");
    if let Some(e) = entries(state, h) {
        e.work.extend(&more[..2]);
        if let Some(o) = e.turn_part.take() {
            state.table.defer(o, "work order: order start");
        }
    }
    if let Some(e) = entries(state, building) {
        e.first_helper = Some(more[2]);
    }
    walk_dropped_at_update(state, h);
}

/// Building `building` under construction is cancelled (c-SCA-1 at
/// 7.399702, hub #14): the cancel order's eight objects, three of the
/// building's freed at once, the cancel event's two; then, 0.0001 s later
/// in this order, the cancel's record, the worker's life rate rows and
/// the first helper's part, the progress pair, the cancel order's own,
/// the building's watch, the event's, the work's part kept by the
/// building, the building's dispel and the rest of its making; the
/// worker's kept parts go with its next order. The event's two, for the
/// triggers between.
pub(super) fn construction_cancelled(
    state: &mut super::State,
    worker: u32,
    building: u32,
) -> [u32; 2] {
    let tick = state.table.now;
    let order = state.table.take(tick, "cancel order");
    let record = state.table.take(tick, "order record");
    let record2 = state.table.take(tick, "order record");
    let parts = state.table.take_n(tick, 5, "cancel order: parts");
    let made = entries(state, building)
        .map(|e| std::mem::take(&mut e.made))
        .unwrap_or_default();
    for k in [11, 12, 13] {
        if let Some(&e) = made.get(k) {
            state.table.free(tick, e, "construction: cancelled");
        }
    }
    let one = state.table.take(tick, "construction: cancel");
    let event = state.table.take(tick, "construction: event");
    state.table.defer(record, "order record");
    // The worker's life rate rows (two with its work, one kept for the
    // first helper) and the progress pair.
    let rows = entries(state, worker).map_or(Vec::new(), |e| {
        if e.work.len() == 7 {
            e.work.split_off(5)
        } else {
            Vec::new()
        }
    });
    for &e in rows.iter().rev() {
        state.table.defer(e, "unit state: rate part");
    }
    let (progress, first, kept, dispel) =
        entries(state, building).map_or((Vec::new(), None, None, Vec::new()), |e| {
            (
                std::mem::take(&mut e.construction),
                e.first_helper.take(),
                e.construction_work.take(),
                std::mem::take(&mut e.dispel),
            )
        });
    if let Some(f) = first {
        state.table.defer(f, "unit state: rate part");
    }
    for &e in progress.iter().rev() {
        state.table.defer(e, "construction: progress");
    }
    state.table.defer(record2, "order record");
    state.table.defer(order, "cancel order");
    state.table.defer(parts[4], "cancel order: parts");
    state.table.defer(parts[3], "cancel order: parts");
    if let Some(&e) = made.get(10) {
        state.table.defer(e, "construction: cancelled");
    }
    state.table.defer(event, "construction: event");
    state.table.defer(one, "construction: cancel");
    state.table.defer(parts[2], "cancel order: parts");
    state.table.defer(parts[1], "cancel order: parts");
    if let Some(k) = kept {
        state.table.defer(k, "work order");
    }
    for k in [20, 19] {
        if let Some(&e) = made.get(k) {
            state.table.defer(e, "construction: cancelled");
        }
    }
    for e in dispel {
        state.table.defer(e, "construction: cancelled");
    }
    for k in [8, 7, 6, 5, 4, 9, 2, 3, 1, 0] {
        if let Some(&e) = made.get(k) {
            state.table.defer(e, "construction: cancelled");
        }
    }
    state.table.defer(parts[0], "cancel order: parts");
    // The worker's kept parts of its work go with its next order, the
    // last first (1112 .. 1108).
    if let Some(e) = entries(state, worker) {
        let work = std::mem::take(&mut e.work);
        e.order = work.into_iter().rev().collect();
    }
    [one, event]
}

/// Creep `h`'s chase walk ended out of reach of a target it cannot act
/// against: its guard check gives the chase up (c-SCA-1: the turtle under
/// the archer's cliff at 10.649214, hub #14). The target's object goes,
/// three objects, for an attack-move a walk to its place, an object and the new
/// standing order's two records; 0.0001 s later in the game's order the
/// last acquisition's, the wake's part, a record, the old order's kept
/// parts and the order, the other record and the object.
pub(super) fn guard_given_up(state: &mut super::State, h: u32, moving_order: bool) {
    let tick = state.table.now;
    let acquisition = entries(state, h)
        .map(|e| {
            // An attack of its own acquisition: its target's three and its
            // order's three go in the place of the acquisition's, its
            // current target's first (c-SCA-1: 1280, then 1279 .. 1274 at
            // 11.549162, hub #14).
            if std::mem::take(&mut e.own_attack) {
                let mut all: Vec<u32> = std::mem::take(&mut e.target_death)
                    .into_iter()
                    .map(|(_, o)| o)
                    .collect();
                all.extend(std::mem::take(&mut e.order));
                all.extend(e.current.take());
                all
            } else {
                // Its target's object last (c-SCA-1: the turtle's 1703 of the
                // call answer at 38.686954, freed first at 40.526043, hub #14).
                let mut all = std::mem::take(&mut e.acquisition);
                all.extend(
                    std::mem::take(&mut e.target_death)
                        .into_iter()
                        .map(|(_, o)| o),
                );
                all
            }
        })
        .unwrap_or_default();
    if let Some(&last) = acquisition.last() {
        state.table.defer(last, "acquisition: extra object");
    }
    let three = state.table.take_n(tick, 3, "guard: given up");
    for &e in three.iter().rev() {
        state.table.defer(e, "guard: given up");
    }
    // An attack-move (the wake's) is ended with a walk made; a plain attack
    // (from an idle acquisition) without one (c-SCA-1: 10.649214 and
    // 11.549063, hub #14).
    // PROVISIONAL: the walk's cause is read from these two only.
    if moving_order {
        walk_made(state, h);
    }
    // It stands: the walk goes at its next update, before the older one
    // (1268, 1267, then 1226, 1225 at 10.679209).
    walk_dropped(state, h);
    let one = state.table.take(tick, "guard: given up");
    let record = state.table.take(tick, "order record");
    let record2 = state.table.take(tick, "order record");
    for &e in acquisition.iter().take(acquisition.len().saturating_sub(1)) {
        state.table.defer(e, "acquisition: attack object");
    }
    if let Some(p) = entries(state, h).and_then(|e| e.wake_part.take()) {
        state.table.defer(p, "creep: woken");
    }
    // An order of the game it had (a return home it was stopped on) goes
    // with it: its extra object here, its order after the order's objects
    // (c-SCA-1: 1674 and 1656 at 40.526043, hub #14).
    let game = entries(state, h)
        .map(|e| {
            e.game_order = false;
            std::mem::take(&mut e.game_objects)
        })
        .unwrap_or_default();
    if let Some(&extra) = game.get(1) {
        state.table.defer(extra, "game order: extra object");
    }
    state.table.defer(record, "order record");
    let order = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    for e in order {
        state.table.defer(e, "order: given up");
    }
    if let Some(&k) = game.first() {
        state.table.defer(k, "game order");
    }
    state.table.defer(record2, "order record");
    state.table.defer(one, "guard: given up");
}

/// Five more of an AI building's own records go 0.88 s of queue time
/// after its finish at `q`, the second last, the last, then the third to
/// the fifth last (c-SEA-1: the Altar of Storms' 12658, 12659, 12657, 12656,
/// 12655 at 62.388927; the Altar of Elders' 12718 .. 12715 at 62.478878;
/// the Ancient of War's 16381, 16382, 16380 .. 16378 at 94.001549; c-SEA-4:
/// the Moon Well's at 141.444992, within 0.8832 of its finish).
/// PROVISIONAL: what times them is not read.
fn finish_effect_scheduled(state: &mut super::State, building: u32, q: u32) {
    let effect = entries(state, building)
        .map(|e| std::mem::take(&mut e.finish_effect))
        .unwrap_or_default();
    if let [fifth, fourth, third, second, last] = effect[..] {
        let end = ow3_math::add(q, 0.88f32.to_bits());
        for e in [second, last, third, fourth, fifth] {
            state
                .table
                .free_at_q(end, e, "AI construction: finish effect");
        }
    }
}

/// A shop building at its completion takes a range watcher per shop
/// ability, kept while it stands: item purchase first, then shop sharing
/// (SPEC-0026, "shop buildings"; c-SEA-4: the Ancient of Wonders 43057 at
/// 170.242615, 77431 and 77432).
fn shop_watchers(state: &mut super::State, building: u32, tick: u64) {
    // The shop sharing watcher looks first 2.0 s on (`shops::looks`).
    state
        .shops
        .looks
        .push((ow3_math::add(state.move_clock, 2.0f32.to_bits()), building));
    let abilities: Vec<i32> = state
        .unit(Some(building))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map(|t| t.abilities.clone())
        .unwrap_or_default();
    for code in [b"Apit", b"Aall"] {
        let base = i32::from_be_bytes(*code);
        if abilities
            .iter()
            .any(|&a| state.data.abilities.get(&a).map_or(a, |d| d.code) == base)
        {
            state.table.take(tick, "shop: range watcher");
        }
    }
}

/// The idle wisps of builder `builder`'s player at its building's finish,
/// the builder included: alive, out and with no order (c-SEA-1: 2219 and
/// 11938 at 61.589996, 10264, 2219 and 11938 at 67.907997).
fn idle_wisps(state: &super::State, builder: u32) -> usize {
    let Some(owner) = state.unit(Some(builder)).map(|u| u.owner) else {
        return 0;
    };
    state
        .units
        .iter()
        .filter(|&&h| {
            super::harvest::is_wisp(state, h)
                && state.unit(Some(h)).is_some_and(|u| {
                    u.owner == owner
                        && u.alive
                        && (h == builder
                            || !u.hidden
                                && u.movement.is_none()
                                && u.shown_order.is_none()
                                // Not one in its tree (c-SEA-4: three at the Ancient
                                // of 93.7467).
                                && !state.wisp_trees.values().any(|&(w, _)| w == h))
                })
        })
        .count()
}

/// Building `building` is finished at queue time `q` (c-SBZ-1: the
/// barracks at 44.043449, hub #13): an object and the construction-finish
/// event's, both freed at once after the construction's progress pair;
/// its dispel runs from 0.01 s after the completion. Returns whether an AI
/// builder is released to its mine.
pub(super) fn construction_finished(
    state: &mut super::State,
    building: u32,
    builder: u32,
    q: u32,
) -> bool {
    let tick = state.table.now;
    // An Undead building makes nothing at its finish: it frees the last
    // five records of its start, the second last, the third last, the
    // last, then the fourth and fifth last (c-SEA-1: the Ziggurat at
    // 56.152355, 13046, 13045, 13047, 13044, 13043; the Crypt at 61.354496,
    // 12636, 12635, 12637, 12634, 12633). PROVISIONAL: read on these two.
    let kept = entries(state, building)
        .map(|e| std::mem::take(&mut e.undead_finish))
        .unwrap_or_default();
    // A Human AI building makes nothing at its finish: it frees its timer
    // group (the second, the first, the third) and its start's two at once;
    // its build step and the five records of its ability go with its
    // builder's next order (c-SEA-2: the farm of 16.858171 at 51.858368,
    // 15635, 15634, 15636, 15618, 15617; 15627 .. 15622 at 51.869709).
    // PROVISIONAL: read on this farm.
    let human = state
        .unit(Some(building))
        .and_then(|u| state.data.units.get(&u.type_id))
        .is_some_and(|t| t.race == "human");
    if human
        && kept.len() >= 5
        && let [one, event, ref rest @ .., t0, t1, t2] = kept[..]
    {
        let rest = rest.to_vec();
        for e in [t1, t0, t2, event, one] {
            state.table.free(tick, e, "Human construction: finished");
        }
        if let Some(e) = entries(state, builder) {
            e.order.extend(rest.iter().rev().copied());
            // And the last record of its plan (c-SEA-2: 15437).
            let last = std::mem::take(&mut e.ai_build_release);
            e.order.extend(last);
        }
        // Its dispel's five go in the 0.0001 s run of the first tick at or
        // after 0.88 s from its finish, its world time (c-SEA-2: the farm
        // of 51.858368, 15600, 15601, 15599, 15598, 15597 in the tick of
        // 52.739231; the house of 85.725334 in the tick of 86.605614).
        let dispel = entries(state, building)
            .map(|e| std::mem::take(&mut e.dispel))
            .unwrap_or_default();
        let type_id = state.unit(Some(building)).map_or(0, |u| u.type_id);
        let after = building_layout(state, type_id)
            .filter(|b| b.2 >= 0.0)
            .map_or(0, |b| b.2.to_bits());
        let mark = ow3_math::add(state.move_clock, after);
        state.table.dispel_marks.push((mark, dispel));
        return false;
    }
    if let [fifth, fourth, third, second, last] = kept[..] {
        let order = [second, third, last, fourth, fifth];
        shop_watchers(state, building, tick);
        // An Orc building takes one record and frees, in the next tick,
        // the same five, its builder's records of the build order but
        // the last, its own record, then that last one (c-SEA-1: the
        // Altar of Storms at 61.499996). Its builder goes back to the
        // mine (`game::finish_construction`). PROVISIONAL: read on this one.
        let release = entries(state, builder)
            .map(|e| std::mem::take(&mut e.ai_build_release))
            .unwrap_or_default();
        // An Ancient uses its wisp up: at its finish it takes six with the
        // wisp and three for each idle wisp of its player; it frees the five,
        // the first of the six, the wisp's build-order records, the sixth to
        // fourth, the wisp's own records with the third among them, the
        // second, then the idle wisps' threes; the wisp is gone (c-SEA-1:
        // the Ancient of War at 93.115013, 23515 .. 23535). PROVISIONAL:
        // read on this one.
        let ancient = state
            .unit(Some(building))
            .and_then(|u| state.data.units.get(&u.type_id))
            .is_some_and(|t| roots_type(state, t));
        if ancient && super::harvest::is_wisp(state, builder) {
            let six = state.table.take_n(tick, 6, "AI construction: finished");
            let idle = idle_wisps(state, builder).saturating_sub(1);
            let extra = state
                .table
                .take_n(tick, 3 * idle, "AI construction: finished");
            let (made, kept) = entries(state, builder)
                .map(|e| (e.wisp_made.clone(), std::mem::take(&mut e.computer_kept)))
                .unwrap_or_default();
            let mut freed: Vec<u32> = order.to_vec();
            freed.push(six[0]);
            freed.extend(release.iter().copied());
            freed.extend([six[5], six[4], six[3]]);
            freed.extend(kept.iter().take(2).copied());
            freed.extend(
                [17, 15, 10]
                    .into_iter()
                    .filter_map(|k| made.get(k).copied()),
            );
            freed.push(six[2]);
            freed.extend(
                [19, 18, 16, 14, 13, 12, 11, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0]
                    .into_iter()
                    .filter_map(|k| made.get(k).copied()),
            );
            freed.push(six[1]);
            for e in freed {
                state.table.defer(e, "AI construction: finished");
            }
            for triple in extra.chunks(3) {
                for &e in triple[1..].iter().chain(&triple[..1]) {
                    state.table.defer(e, "AI construction: finished");
                }
            }
            finish_effect_scheduled(state, building, q);
            state.objects.remove(&builder);
            state.units.retain(|&u| u != builder);
            return false;
        }
        if let Some((&release_last, release)) = release.split_last() {
            let wisp = super::harvest::is_wisp(state, builder);
            // A supply building first takes records of its own, which stay:
            // an Orc Burrow two, a Moon Well three, the first of them freed
            // after the third last of the five (c-SEA-1: the Burrow's 20475,
            // 20476 at 69.197777; the Moon Well's 20335 .. 20337 at
            // 67.907997). PROVISIONAL: read on these two; what the kept ones
            // are is not read.
            let supply = state
                .unit(Some(building))
                .and_then(|u| state.data.units.get(&u.type_id))
                .is_some_and(|t| t.food_made > 0);
            let own = match (supply, wisp) {
                (false, _) => Vec::new(),
                (true, true) => state.table.take_n(tick, 3, "AI construction: supply"),
                (true, false) => {
                    let two = state.table.take_n(tick, 2, "AI construction: supply");
                    if let Some(e) = entries(state, building) {
                        e.supply = two;
                    }
                    Vec::new()
                }
            };
            // The first is its mana's rate: at night, when the well regenerates, it
            // stays with the parts of the hour (SPEC-0017, "Night regeneration";
            // c-SEA-4: 95691 at 229.271240, against 70077 of 140.566727 by day).
            let own = if state.night {
                state.table.day.extend(own.first());
                state
                    .table
                    .day_of
                    .entry(building)
                    .or_default()
                    .1
                    .extend(own.first());
                Vec::new()
            } else {
                own
            };
            let finish = state.table.take(tick, "AI construction: finished");
            // A Night Elf building takes three more for each idle wisp of
            // its player, its builder included, freed after the rest as
            // rotated triples, and its wisp gets no order (c-SEA-1: the
            // Altar of Elders at 61.589996 with two, 19539 .. 19544 freed
            // as 19540, 19541, 19539, 19543, 19544, 19542; the Moon Well at
            // 67.907997 with three). PROVISIONAL: what the triples are is
            // not read.
            // With a tree for it the wisp gets a wood order instead, and no
            // triples are taken (c-SEA-4: wisp 43365 from the Altar of Elders
            // at 61.499996; `game::finish_construction`).
            let wood = wisp && super::ai_wisp_has_tree(state, builder);
            if wood {
                state.table.wisp_wood = Some(builder);
            }
            let idle = if wisp && !wood {
                idle_wisps(state, builder)
            } else {
                0
            };
            let extra = state
                .table
                .take_n(tick, 3 * idle, "AI construction: finished");
            for e in [second, third]
                .into_iter()
                .chain(own.first().copied())
                .chain([last, fourth, fifth])
                .chain(release.iter().copied())
            {
                state.table.defer(e, "AI construction: finished");
            }
            state.table.defer(finish, "AI construction: finished");
            state.table.defer(release_last, "AI build: released");
            finish_effect_scheduled(state, building, q);
            for triple in extra.chunks(3) {
                for &e in triple[1..].iter().chain(&triple[..1]) {
                    state.table.defer(e, "AI construction: finished");
                }
            }
            return !wisp;
        }
        for e in order {
            state.table.free(tick, e, "Undead construction: finished");
        }
        return false;
    }
    let type_id = state.unit(Some(building)).map_or(0, |u| u.type_id);
    let after = building_layout(state, type_id)
        .filter(|b| b.2 >= 0.0)
        .map_or(0, |b| b.2.to_bits());
    let one = state.table.take(tick, "construction: finished");
    let event = state.table.take(tick, "construction: event");
    let (progress, dispel, rates) = entries(state, building)
        .map(|e| {
            (
                std::mem::take(&mut e.construction),
                std::mem::take(&mut e.dispel),
                std::mem::take(&mut e.construction_rates),
            )
        })
        .unwrap_or_default();
    // The builder's two work timers first (c-SBZ-1: the barracks' 1145,
    // 1144), its rate rows (1180; a takeover's three as its limit watch,
    // then its rate parts: the farm's 1234, 1233, 1235), then its progress
    // pair (hub #13).
    // PROVISIONAL: the order of the rows read on these two buildings.
    let timers = entries(state, builder)
        .filter(|e| e.work.len() == 7)
        .map(|e| e.work.split_off(5))
        .unwrap_or_default();
    for e in timers.into_iter().rev() {
        state.table.defer(e, "work order: timer");
    }
    let rates = match rates[..] {
        [a, b, c] => vec![b, a, c],
        _ => rates.into_iter().rev().collect(),
    };
    for e in rates {
        state.table.defer(e, "unit state: rate part");
    }
    for &e in progress.iter().rev() {
        state.table.defer(e, "construction: progress");
    }
    state.table.defer(event, "construction: event");
    state.table.defer(one, "construction: finished");
    let end = ow3_math::add(ow3_math::add(q, crate::timers::TICK), after);
    for e in dispel {
        state.table.free_at_q(end, e, "building: dispel");
    }
    false
}

/// The work on building `building` ends two ticks after its completion
/// (c-SBZ-1: 44.054104): each worker's work order and kept parts in the
/// order of `workers`, the construction's kept part where `building`
/// stands among them.
pub(super) fn work_ended(state: &mut super::State, workers: &[u32], building: u32) {
    for &w in workers {
        if w == building {
            if let Some(o) = entries(state, building).and_then(|e| e.construction_work.take()) {
                state.table.defer(o, "work order");
            }
            continue;
        }
        let work = entries(state, w)
            .map(|e| std::mem::take(&mut e.work))
            .unwrap_or_default();
        for e in work.into_iter().rev() {
            state.table.defer(e, "work order");
        }
    }
}

/// The work that ends in this tick (`work_ended`).
pub(super) fn work_ends_due(state: &mut super::State) {
    let now = state.ticks;
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.table.work_ends)
        .into_iter()
        .partition(|w| w.0 <= now);
    state.table.work_ends = later;
    for (_, building, workers) in due {
        work_ended(state, &workers, building);
    }
}

/// Worker `h` takes a repair order on a building under construction
/// (c-SBZ-1: peasant 1 at 7.499695, hub #13): the order, its record (freed
/// 0.0001 s later), eleven parts (the last six freed 0.0001 s later, the
/// fifth at the start of its help, the first four kept with the order),
/// then its walk to the building.
pub(super) fn repair_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "repair order");
    let record = state.table.take(tick, "order record");
    state.table.defer(record, "order record");
    order_ended(state, h);
    let parts = state.table.take_n(tick, 11, "repair order: order start");
    for &e in parts[5..].iter().rev() {
        state.table.defer(e, "repair order: order start");
    }
    walk_made_at_order(state, h);
    if let Some(e) = entries(state, h) {
        let mut kept = vec![order];
        kept.extend(&parts[..4]);
        e.work = kept;
        e.repair_part = Some(parts[4]);
    }
}

/// Worker `h` orders itself to repair `building` (SPEC-0056; c-SEA-4: 106253 ..
/// 106268 of peon 41863 at 258.697784): the order target, the notice, five parts
/// of the order, the building's ability target for the first worker sent to it,
/// five more and the walk. The notice and the five go 0.0001 s later.
pub(super) fn repair_ordered_itself(state: &mut super::State, h: u32, building: u32) {
    repair_order_records(state, h, building, false);
}

/// Worker `h` is sent to repair `building` by its computer player (c-SEA-4: peon
/// 42556 at 263.995483, 107824 .. 107841): as above with one transient part more and
/// a record at the end that goes with the order. The mine's mark of one that waited
/// goes first, its harvest order's records after the notice.
pub(super) fn repair_ordered_by_ai(state: &mut super::State, h: u32, building: u32) {
    repair_order_records(state, h, building, true);
}

fn repair_order_records(state: &mut super::State, h: u32, building: u32, by_ai: bool) {
    let tick = state.table.now;
    let order = state.table.take(tick, "repair order");
    let notice = state.table.take(tick, "order record");
    harvest_waited(state, h);
    state.table.defer(notice, "order record");
    if by_ai {
        let arrive = entries(state, h).map(|e| std::mem::take(&mut e.harvest_arrive));
        for e in arrive.into_iter().flatten().rev() {
            state.table.defer(e, "harvest: order given up");
        }
    }
    order_ended(state, h);
    let parts = state.table.take_n(tick, 5, "repair order: order start");
    if entries(state, building).is_some_and(|e| e.repair_target.is_none()) {
        let target = state.table.take(tick, "repair order: ability target");
        if let Some(e) = entries(state, building) {
            e.repair_target = Some(target);
        }
    }
    let more = state
        .table
        .take_n(tick, 5 + usize::from(by_ai), "repair order: order start");
    for &e in more.iter().rev() {
        state.table.defer(e, "repair order: order start");
    }
    walk_made_at_order(state, h);
    let last = by_ai.then(|| state.table.take(tick, "repair order: last"));
    if let Some(e) = entries(state, h) {
        let mut kept = vec![order];
        kept.extend(&parts[..4]);
        kept.extend(last);
        e.work = kept;
        e.repair_part = Some(parts[4]);
    }
}

/// Peon `h` called into its burrow gives up its repair order: its rate, if it
/// was at work, and the order's kept parts, the newest first (c-SEA-4: 106822,
/// 106258 .. 106255, 106253 of 41863, 106275 .. 106271, 106269 of 42019, still on
/// its way, at 260.873566).
pub(super) fn repair_given_up(state: &mut super::State, h: u32) -> (Vec<u32>, Vec<u32>) {
    let working = state.repairs.at_work(h);
    let Some(e) = entries(state, h) else {
        return (Vec::new(), Vec::new());
    };
    let mut kept = std::mem::take(&mut e.work);
    let mut rate: Vec<u32> = working.then(|| kept.pop()).flatten().into_iter().collect();
    // The last record of one sent by its computer player goes before the rate
    // (c-SEA-4: 107841, 108899 of peon 42556 at 271.845123).
    if kept.len() > 5 {
        rate.insert(0, kept.remove(5));
    }
    kept.reverse();
    // PROVISIONAL: of one on its way its fifth part is not freed there (106259's
    // like of 42019, 106275, is among the kept ones).
    let part = e.repair_part.take();
    (rate, part.into_iter().chain(kept).collect())
}

/// Worker `h`, stopped, loses the `building` it was to repair, dead: its stop's four
/// go with the repair order's records (c-SEA-4: peon 43345's 111925 .. 111928, freed
/// as 110730, 111927, 110731, 111926, 111925, 110729 .. 110726, 110724, 111928,
/// 110741 at 276.565796).
pub(super) fn repair_target_died(state: &mut super::State, h: u32, building: u32) {
    let tick = state.table.now;
    let stop = state.table.take_n(tick, 4, "repair order: target died");
    let (last, kept) = repair_given_up(state, h);
    let target = repair_target_gone(state, building);
    let mut kept = kept.into_iter();
    let frees: Vec<u32> = kept
        .next()
        .into_iter()
        .chain([stop[2]])
        .chain(target)
        .chain([stop[1], stop[0]])
        .chain(kept)
        .chain([stop[3]])
        .chain(last)
        .collect();
    for e in frees {
        state.table.defer(e, "repair order: target died");
    }
}

/// Worker `h` of a computer player, its repair order over, brings its load back (order
/// 852660), the repair order behind it: 13 records, the walk and that order's own,
/// which goes with the first eight at the delivery (`harvest::deliver`; c-SEA-4:
/// 111929 .. 111945 of peon 43345 at 276.565704).
pub(super) fn repair_load_back(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state
        .table
        .take_n(tick, 13, "repair order: load brought back");
    if super::harvest::order_back(state, h) {
        walk_made_at_order(state, h);
    }
    let waiting = state.table.take(tick, "repair order: waiting");
    for &e in order[8..].iter().rev() {
        state.table.defer(e, "repair order: load brought back");
    }
    let kept: Vec<u32> = order[..8].iter().rev().copied().collect();
    for e in order_replaced(state, h, kept.clone()) {
        state.table.defer(e, "harvest: order given up");
    }
    if let Some(e) = entries(state, h) {
        e.repair_waiting = Some(waiting);
    }
    super::harvest::no_delivery(state, h, kept);
}

/// Building `h` of a computer player keeps the record `part` of its first alarm check.
pub(super) fn alarm_checked(state: &mut super::State, h: u32, part: u32) {
    if let Some(e) = entries(state, h) {
        e.alarm_part = Some(part);
    }
}

/// StructureDecayTime of the game's constants: how long a dead building's remains stay
/// after its death time.
const STRUCTURE_DECAY: f32 = 30.0;

/// A finished building `h` of a computer player dies (SPEC-0055; c-SEA-4: burrow
/// 41919, 112062 .. 112070 at 276.565704): a record and eight queue objects. Three
/// parts of its making go at once; 0.0001 s later its fire's record, three parts
/// more (the last two of the computer player's), the record, the last three of the queue, what it took at its finish, the
/// first part of the four and the fifth of the queue. The third and fourth of the
/// queue go at the end of its death time. StructureDecayTime later its remains go
/// (307.204730): the second of the queue, its first alarm check's record, the rest of
/// its making and the first of the queue.
/// PROVISIONAL: the later three parts and the order of the remains' are those of an
/// Orc Burrow.
fn building_died(state: &mut super::State, h: u32) {
    // The parts of its making that stay with its remains, in the order they go.
    const REMAINS: [usize; 17] = [28, 26, 24, 22, 21, 20, 14, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0];
    let tick = state.table.now;
    let record = state.table.take(tick, "building death: record");
    let queue = state.table.take_n(tick, 8, "building death: queue");
    let (made, fire, supply, tail, alarm) = entries(state, h)
        .map(|e| {
            let tail = std::mem::take(&mut e.computer_kept);
            (
                std::mem::take(&mut e.made),
                e.fire.take(),
                std::mem::take(&mut e.supply),
                tail,
                e.alarm_part.take(),
            )
        })
        .unwrap_or_default();
    for e in made.iter().skip(11).take(3) {
        state.table.free(tick, *e, "building death: part");
    }
    let parts = made.get(27).copied().into_iter().chain(tail);
    let frees: Vec<u32> = fire
        .map(|(_, e)| e)
        .into_iter()
        .chain(parts)
        .chain([record, queue[7], queue[6], queue[5]])
        .chain(supply)
        .chain(made.get(10).copied())
        .collect();
    for e in frees {
        state.table.defer(e, "building death");
    }
    state.table.rest_after.push(queue[4]);
    let at = state.event_time.unwrap_or_else(|| state.timers.time());
    let death = state
        .unit(Some(h))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(3.0f32.to_bits(), |t| t.death_time);
    let end = ow3_math::add(at, death);
    state.table.rest_q.push((end, queue[3]));
    state.table.rest_q.push((end, queue[2]));
    let gone = ow3_math::add(end, STRUCTURE_DECAY.to_bits());
    let parts = REMAINS.iter().filter_map(|&k| made.get(k).copied());
    let remains = [queue[1]]
        .into_iter()
        .chain(alarm)
        .chain(parts)
        .chain([queue[0]]);
    state.table.rest_q.extend(remains.map(|e| (gone, e)));
}

/// The ability target of `building`, kept for the workers sent to repair it.
pub(super) fn repair_target_gone(state: &mut super::State, building: u32) -> Option<u32> {
    entries(state, building).and_then(|e| e.repair_target.take())
}

/// Worker `h` starts its repair (SPEC-0056; c-SEA-4: 106822 taken, 106259 freed
/// 0.0001 s later at 260.687531).
/// PROVISIONAL: when the building's ability target goes is not read.
pub(super) fn repair_begun(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let rate = state.table.take(tick, "unit state: rate part");
    if let Some(o) = entries(state, h).and_then(|e| e.repair_part.take()) {
        state.table.defer(o, "repair order: order start");
    }
    if let Some(e) = entries(state, h) {
        e.work.push(rate);
    }
}

/// Worker `h` starts helping on `building` (c-SBZ-1: peasant 1 at 8.489576,
/// hub #13): the building's life rate is set anew (a rate part, kept to
/// the completion), then the fifth part of the worker's order and, for the
/// first helper, the building's object kept for it go.
pub(super) fn helper_started(state: &mut super::State, h: u32, building: u32) {
    let tick = state.table.now;
    let rate = state.table.take(tick, "unit state: rate part");
    // It replaces the row of the last change, freed then (c-SBZ-1: 1163
    // by 1213 at 14.758524).
    if let Some(o) = entries(state, h).and_then(|e| e.repair_part.take()) {
        state.table.defer(o, "repair order: order start");
    }
    let old = entries(state, building).and_then(|e| e.construction_rates.pop());
    if let Some(o) = old {
        state.table.defer(o, "unit state: rate part");
    }
    if let Some(e) = entries(state, building) {
        e.construction_rates.push(rate);
    }
    if let Some(o) = entries(state, building).and_then(|e| e.first_helper.take()) {
        state.table.defer(o, "work order: timer");
    }
}

/// A helper takes over a building whose builder left, at its 1.0 s timer
/// (c-SBZ-1: peasant 2 at 19.757685, hub #13): its new work order. The
/// order.
pub(super) fn takeover_started(state: &mut super::State) -> u32 {
    let tick = state.table.now;
    state.table.take(tick, "work order")
}

/// The takeover of `building` by helper `h` ends one update later
/// (c-SBZ-1: 19.767683, hub #13): ten parts of its new work order (the last
/// six freed 0.0001 s later), the building's rate rows (a rate part, a
/// limit watch, a rate part, kept to the completion); its repair order's
/// kept parts and order go, then the new parts.
pub(super) fn takeover_done(state: &mut super::State, h: u32, building: u32, order: u32) {
    let tick = state.table.now;
    let parts = state.table.take_n(tick, 10, "work order: order start");
    let rates = state.table.take_n(tick, 3, "unit state: rate part");
    let repair = entries(state, h)
        .map(|e| std::mem::take(&mut e.work))
        .unwrap_or_default();
    for e in repair.into_iter().rev() {
        state.table.defer(e, "repair order");
    }
    for &e in parts[4..].iter().rev() {
        state.table.defer(e, "work order: order start");
    }
    if let Some(e) = entries(state, h) {
        let mut kept = vec![order];
        kept.extend(&parts[..4]);
        e.work = kept;
    }
    if let Some(e) = entries(state, building) {
        e.construction_rates.extend(rates);
    }
}

/// The parts of unit `h` of the last change of the hour, over with its type.
pub(super) fn night_parts_ended(state: &mut super::State, h: u32) -> Vec<u32> {
    let parts = state
        .table
        .day_of
        .get_mut(&h)
        .map(|(_, rest)| std::mem::take(rest));
    let parts = parts.unwrap_or_default();
    state.table.day.retain(|e| !parts.contains(e));
    state.table.day_rates.retain(|r| !parts.contains(&r.2));
    parts
}

/// Night regeneration part `e` of unit `h`, kept as those of the dusk are.
pub(super) fn night_part_kept(state: &mut super::State, h: u32, e: u32) {
    state.table.day.push(e);
    state.table.day_of.entry(h).or_default().1.push(e);
}

/// The first parts of the last change of the hour due by queue time
/// `limit`: each still kept by its unit is freed 3.0 s after the change,
/// in the order they were made (c-SCC-1: 286 of call 1844 at 3.000100,
/// hub #15; those of units removed before go with the removals).
/// PROVISIONAL: what the part is (a rate ending after 3.0 s) is not read.
pub(super) fn day_rates_due(state: &mut super::State, limit: u32) {
    let due: Vec<(u32, u32, u32)> = state
        .table
        .day_rates
        .iter()
        .copied()
        .filter(|&(end, _, _)| f32::from_bits(end) <= f32::from_bits(limit))
        .collect();
    if due.is_empty() {
        return;
    }
    state
        .table
        .day_rates
        .retain(|&(end, _, _)| f32::from_bits(end) > f32::from_bits(limit));
    for (end, h, e) in due {
        let kept = state
            .table
            .day_of
            .get_mut(&h)
            .and_then(|(_, rest)| rest.iter().position(|&x| x == e).map(|i| rest.remove(i)));
        if kept.is_some() {
            state.table.free_at_q(end, e, "time of day: unit part");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_freed_first() {
        let mut t = ObjectTable::new(821, vec![818, 805, 806], 821);
        assert_eq!(t.next_entry(), 806);
        assert_eq!(t.take(201, "a"), 806);
        assert_eq!(t.take(201, "a"), 805);
        assert_eq!(t.take(201, "a"), 818);
        assert_eq!(t.take(201, "a"), 821);
        assert_eq!(t.next_creation(), 825);
        t.free(202, 805, "a");
        t.free(202, 821, "a");
        assert_eq!(t.take(203, "a"), 821);
        assert_eq!(t.take(203, "a"), 805);
        assert_eq!(t.next_entry(), 822);
    }
}

/// Unit `h`'s walk takes an entry of its own at the front of the movement
/// list, its movement keeping its place.
pub(super) fn walk_entry_started(state: &mut super::State, h: u32) {
    state.orders_given += 1;
    let given = state.orders_given;
    state.table.walk_pending.remove(&h);
    if let Some(walk) = entries(state, h).map(|e| e.walk.clone()) {
        for e in walk {
            state.table.walk_key.insert(e, given);
        }
    }
}

/// Watch `old` of unit `h` was replaced by `new`: the hour's lists hold
/// the new one (`day_of`), so the next change of the hour frees it.
fn day_watch_replaced(state: &mut super::State, h: u32, old: u32, new: u32) {
    for e in state.table.day.iter_mut().filter(|e| **e == old) {
        *e = new;
    }
    if let Some((own, _)) = state.table.day_of.get_mut(&h) {
        for e in own.iter_mut().filter(|e| **e == old) {
            *e = new;
        }
    }
}

/// The order of unit `h`'s due watch checks in the timer queue: by time,
/// then the older watch first (c-SEA-1: the nwna 3324's watch 10535 before
/// the nwna 3254's 10538, both at 60.070202).
pub(super) fn watch_check_key(state: &super::State, h: u32) -> (u32, u32) {
    let clock = state.move_clock;
    state
        .unit(Some(h))
        .and_then(|u| {
            u.entries
                .watch_checks
                .iter()
                .filter(|&&(_, n)| f32::from_bits(n) <= f32::from_bits(clock))
                .map(|&(e, n)| (n, state.table.creation_of(e)))
                .min_by(|a, b| {
                    f32::from_bits(a.0)
                        .total_cmp(&f32::from_bits(b.0))
                        .then(a.1.cmp(&b.1))
                })
        })
        .unwrap_or((u32::MAX, u32::MAX))
}

/// Member `h` gave up its walk to its place in the formation, its captain still on
/// the way and without a target: counted inside at the last whole second it gets
/// the AI move (851988) to the captain's agent, which the giving up takes away, then
/// the same again (SPEC-0027, "A member without an order", case 3; c-SEA-4: archer
/// 40021 at 306.764662, 122463 .. 122499). Returns whether that is the case.
/// PROVISIONAL: a walk that reached its place, a captain on its way home and a walk
/// shared with other members are not built.
fn captain_walk_gave_up(state: &mut super::State, h: u32) -> bool {
    let Some(key) = captain_key(state, h).filter(|&k| k >= ATTACK_CAPTAIN) else {
        return false;
    };
    let targeted = state
        .table
        .attack_targets
        .get(&key)
        .is_some_and(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
    let own = state
        .unit(Some(h))
        .map(|u| u.entries.captain_cleanup.clone())
        .unwrap_or_default();
    let [record, last, rest @ ..] = own.as_slice() else {
        return false;
    };
    if rest.len() != 5
        || targeted
        || state.walking_arrivals.contains(&h)
        || !state.table.captain_in_range.contains(&h)
        || super::follow::agent_at_goal(state, key)
        || super::follow::agent_homeward(state, key)
    {
        return false;
    }
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(place) = state
        .captain_agents
        .get(&key)
        .map(|a| super::movement::absolute(a.origin, min))
    else {
        return false;
    };
    let tick = state.table.now;
    let end = state.table.take_n(tick, 4, "captain: walk given up");
    let first = state.table.take_n(tick, 12, "captain: first order");
    let helper = state.table.take(tick, "walk: search helper");
    let gone = state.table.take_n(tick, 2, "walk: cluster and path");
    state.table.free(tick, helper, "walk: search helper");
    let again = state.table.take_n(tick, 3, "captain: order again");
    let kept = state.table.take_n(tick, 6, "captain: order again, kept");
    let transient = state.table.take_n(tick, 6, "captain: order again");
    super::movement::captain_ai_move(state, h, place);
    if let Some(type_id) = state.unit(Some(h)).map(|u| u.type_id) {
        let reach = super::training::captain_reach(state, type_id);
        state.captain_walkers.insert(h, reach);
    }
    let (old_walk, late) = entries(state, h)
        .map(|e| {
            e.captain_cleanup.clear();
            e.captain_attack = false;
            e.captain_point = false;
            e.group_walk = false;
            e.group_point = None;
            e.order = kept;
            (std::mem::take(&mut e.captain_walk), e.captain_late.take())
        })
        .unwrap_or_default();
    walk_made_at_order(state, h);
    for e in gone.iter().rev().chain(&old_walk) {
        state.table.late_frees.push((tick + 6, *e));
    }
    // The record of a group order that walked it alone goes an update later (c-SEA-4:
    // 123075 at 309.374342).
    if let Some(e) = late {
        state.table.late_frees.push((tick + 12, e));
    }
    let frees = std::iter::once(last)
        .chain(end[..3].iter().rev())
        .chain(rest)
        .chain([&end[3], record])
        .chain(first[6..].iter().rev())
        .chain([&again[1]])
        .chain(first[..6].iter().rev())
        .chain([&again[2], &again[0]])
        .chain(transient.iter().rev());
    for &e in frees {
        state.table.defer(e, "captain: walk given up");
    }
    true
}

/// Unit `h`, ordered again to its AI's captain, arrives there and its move
/// ends: the AI gives its order again, seven objects, freed 0.0001 s later
/// among the re-order's own; the re-order's walk an update later, its
/// late record one more on (c-SEA-1: the Blademaster at 126.383751,
/// 27543 .. 27549, frees 27371, 27545 .. 27543, 27370 .. 27367, 27365,
/// 27546, 27380, 27548, 27549, 27547; 27379, 27378 at 126.413734 and 27363
/// at 126.443718).
/// PROVISIONAL: read on this one; what the seven are is read by kind only.
pub(super) fn ai_captain_arrived(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    if captain_walk_gave_up(state, h) {
        return;
    }
    let (own, walk, late) = entries(state, h)
        .map(|e| {
            (
                std::mem::take(&mut e.captain_cleanup),
                std::mem::take(&mut e.captain_walk),
                e.captain_late.take(),
            )
        })
        .unwrap_or_default();
    let owner = captain_key(state, h);
    let group = owner.and_then(|o| state.table.captain_group_late.get(&o).copied());
    let arrived = owner
        .and_then(|o| state.table.captain_group_arrived.get(&o).copied())
        .unwrap_or(false);
    if group.is_some()
        && let Some(o) = owner
    {
        state.table.captain_group_arrived.insert(o, true);
    }
    // The group's kept one goes with its last arrival (c-SEA-4: 67412 of the
    // group of three of 129.0 not at the second's, 131.750061).
    let last = owner
        .and_then(|o| state.table.captain_group_left.get(&o).copied())
        .is_none_or(|n| n <= 1);
    let late = match (late, group) {
        (Some(l), _) => Some(l),
        (None, Some((_, kept))) if arrived && last => {
            owner.and_then(|o| state.table.captain_group_late.remove(&o));
            Some(kept)
        }
        _ => None,
    };
    // A computer tail's last, first in the list, stays to its next order
    // (c-SEA-2: ghoul 11533's 12499, freed by the HarvestWood of 2.1).
    if own.len() > 7
        && let Some(e) = entries(state, h)
    {
        e.guard_kept = Some(own[0]);
    }
    let own = if own.len() > 7 { &own[1..] } else { &own[..] };
    // One arriving by the test of its place takes one, freed after its own and
    // before the kept one; one that gave up, marked at a block or its path's
    // end, takes seven (c-SEA-4 at 139.793335: archer 40844 and
    // footman 42667 walking, one each; archer 42659 at 120.352066 after its
    // stand, seven; c-SEA-2: the footman alone at 105.954979, 30016; frees
    // 29571, 29570 .. 29567, 29565, 30016, 29580).
    let walking = state.walking_arrivals.contains(&h);
    if walking {
        let new = state.table.take(tick, "AI captain: arrived");
        if let [retained, m8, m7, m6, m5, m4, m2] = *own {
            for e in [m8, m7, m6, m5, m4, m2, new, retained] {
                state.table.defer(e, "AI captain: arrived");
            }
        }
        captain_walks_freed(state, h, owner, walk, tick);
        // At the start of its tick too (c-SEA-4: 62644 at 110.572441 before
        // a sea critter's 63129, 63128).
        if let Some(e) = late {
            state.table.late_frees.push((tick + 12, e));
        }
        return;
    }
    let new = state.table.take_n(tick, 7, "AI captain: arrived");
    if let [retained, m8, m7, m6, m5, m4, m2] = *own {
        for e in [
            m8, new[2], new[1], new[0], m7, m6, m5, m4, m2, new[3], retained, new[5], new[6],
            new[4],
        ] {
            state.table.defer(e, "AI captain: arrived");
        }
    }
    captain_walks_freed(state, h, owner, walk, tick);
    // Its late record goes at the start of its tick, before the walks freed
    // at the visits there (c-SEA-2: 33174 before 33334, 33333 at
    // 127.972878).
    if let Some(e) = late {
        state.table.late_frees.push((tick + 12, e));
    }
}

/// The slots are filled after a config that set start location priorities:
/// one record per player in the game (c-SEA-1: 664 .. 667 for players 0 ..
/// 3; c-SEA-2: 664 .. 668 with a fifth player).
/// PROVISIONAL: whether users and computers both count is not separated.
pub(super) fn players_loaded(state: &mut super::State) {
    if !state.table.first_calls.contains("SetStartLocPrio") {
        return;
    }
    let players = (0..super::players::PLAYABLE)
        .filter(|&id| state.setup.slots[id as usize].present)
        .count();
    let tick = state.table.now;
    state.table.take_n(tick, players, "players in the game");
    // Then the map file's destructables, before the map script's main
    // (c-SEA-4: from entry 669, before the main's timer).
    map_destructables_made(state);
}

/// The recycled guard's move to its AI's captain ends before another
/// order: the seven records of a captain's arrival, freed among the guard's
/// own, its walk an update later and its late record one more on
/// (`ai_captain_arrived`; c-SEA-2: ghoul 11533 at 1.349999, 13193 ..
/// 13199, the walk 13169, 13168 at 1.379999, 13153 at 1.409999).
pub(super) fn recycled_guard_ended(state: &mut super::State, h: u32) {
    if state.table.recycled_guard_unit != Some(h) {
        return;
    }
    state.table.recycled_guard_unit = None;
    let own = std::mem::take(&mut state.table.recycled_guard_cleanup);
    let walk = std::mem::take(&mut state.table.recycled_guard_walk);
    let late = state.table.recycled_guard_late.take();
    let tick = state.table.now;
    // Its walk at its visit an update later, first of the batch's walks
    // (c-SEA-2: 13169, 13168 at 1.379999 before the acolyte's 12778, 12777;
    // as at its next order in c-SEA-1, `ai_wood_without_target`).
    for &w in &walk {
        state.table.walk_key.insert(w, u64::MAX);
    }
    let next = super::movement::next_update_after(tick);
    if let Some(e) = entries(state, h) {
        e.captain_cleanup = own;
        e.captain_late = late;
        e.stale.extend(walk.into_iter().map(|w| (tick, w)));
        e.stale_update = Some(next);
    }
    ai_captain_arrived(state, h);
}

/// The work steps of Human buildings whose builders walked off their
/// ground (`construction_rest`): the timer group taken, one ability record
/// freed 0.0001 s later (c-SEA-2: the barracks' 16493 .. 16495 and 16482 at
/// 21.417406).
pub(super) fn human_work_steps_due(state: &mut super::State, at_visit: Option<u32>) {
    let tick = state.ticks;
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.table.human_work_steps)
        .into_iter()
        .partition(|&(at, _, _, b)| at <= tick && at_visit.is_none_or(|h| h == b));
    state.table.human_work_steps = later;
    for (_, building, record, builder) in due {
        // Its walk off the ground goes at its visit after this (c-SEA-2:
        // 16492, 16491 at 21.447401).
        // The walk was made with no movement: it takes its place in the visit
        // list as the newest (c-SEA-2: 20735, 20734 at 50.755322 before peon
        // 11051's wait start).
        let given = state.orders_given;
        let walk = entries(state, builder)
            .map(|e| e.walk.clone())
            .unwrap_or_default();
        for w in walk {
            state.table.walk_key.entry(w).or_insert(given);
        }
        walk_dropped(state, builder);
        let next = tick + 6;
        if let Some(e) = entries(state, builder)
            && e.stale_update.is_none()
            && !e.stale.is_empty()
        {
            e.stale_update = Some(next);
        }
        let now = state.table.now;
        let timer = state
            .table
            .take_n(now, 3, "Human construction: ability timer");
        state.table.defer(record, "Human construction: ability");
        if let Some(e) = entries(state, building) {
            e.undead_finish.retain(|&r| r != record);
            e.undead_finish.extend(timer);
        }
    }
}

/// The captains' range checks at a whole world second (SPEC-0027, "Which
/// units are handed: the range checks"): a member its
/// captain's check finds newly in range (all found, when the range
/// changed) is counted; when all of a captain's members are counted, the
/// group is ordered again at that second.
/// PROVISIONAL: the range as 800 + 25 per member is read on the
/// Human captain's 825 and 850 alone.

/// The living target of captain `key`, a defense captain's that its AI knows at its
/// base too.
pub(super) fn captain_target(state: &super::State, key: i32) -> Option<u32> {
    state
        .table
        .attack_targets
        .get(&key)
        .copied()
        .or_else(|| super::base::target_of(state, key))
        .filter(|&t| state.unit(Some(t)).is_some_and(|u| u.alive))
}

/// Whether member `h`, found in its captain's inner range, takes the
/// captain's target: with more than 100 life, on no attack order and casting nothing.
/// One that attacks is offered it by `captain_offer_preferred`.
fn captain_offer_taken(state: &super::State, h: u32) -> bool {
    let now = f32::from_bits(state.timers.time());
    attack_target_of(state, h).is_none()
        && state.unit(Some(h)).is_some_and(|u| {
            u.alive
                && u.casting.is_none()
                && u.attack_move.is_none()
                // One held by an Ensnare keeps its attack (c-SEA-4: ghoul
                // 42460 at 182.0).
                && !u.entries.in_net(now)
                && f32::from_bits(u.life.value()) > 100.0
        })
}

/// Whether member `h`, attacking another unit as it comes into its captain's inner range,
/// takes the captain's target `enemy` (SPEC-0027, "The members' attack targets").
fn captain_offer_preferred(state: &super::State, h: u32, enemy: u32) -> bool {
    attack_target_of(state, h)
        .is_some_and(|c| c != enemy && super::movement::notice_takes(state, h, c, enemy))
        && in_offer_range(state, h, enemy)
        && state.unit(Some(h)).is_some_and(|u| {
            u.alive && u.casting.is_none() && f32::from_bits(u.life.value()) > 100.0
        })
}

/// Member `h` of attack captain `key`, whatever it does, is called to the
/// captain, by `move` when it `left` the outer range: its attack or move away ends.
/// A hero on its Town Portal keeps the order waiting, as one record in the old one's
/// place (c-SEA-4: 109190 for 108901, 109241 for 109190 at 269.000092).
fn captain_member_recalled(state: &mut super::State, key: i32, h: u32, at: u32, left: bool) {
    if super::cast::mirror_away(state, h) {
        return;
    }
    let ports = state
        .unit(Some(h))
        .and_then(|u| u.casting)
        .is_some_and(|c| c.order_id == super::portal::ORDER);
    if ports {
        let tick = state.table.now;
        state.portal_waiting.insert(h, (key, left));
        let record = state.table.take(tick, "captain: member record");
        let old = entries(state, h).and_then(|e| match e.captain_cleanup.first_mut() {
            Some(first) => Some(std::mem::replace(first, record)),
            None => {
                e.captain_cleanup.push(record);
                None
            }
        });
        if let Some(e) = old {
            state.table.defer(e, "captain: member record");
        }
        return;
    }
    super::movement::attack_given_up(state, h);
    captain_member_called(state, key, h, at, left);
}

/// Idle member `h` of attack captain `key` is called to the captain by the
/// captain's event at whole second `at` (SPEC-0027; c-SEA-4: ghoul 43329 at
/// 182.998489, 81115 .. 81130): the AI move (851988) to the captain's
/// agent, with the order target and five records kept, a task action and
/// six transients freed at the end of the tick (the six from the last),
/// and a walk.
/// With `left` it is a `move` (851986), of one kept record more.
/// PROVISIONAL: the kept records go with the captain's next group order
/// (183.108353), not built.
fn captain_member_called(state: &mut super::State, key: i32, h: u32, at: u32, left: bool) {
    // Its agent's place at the call (c-SEA-4: (2822.268, -8172.485) at
    // 197.0).
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let place = state
        .captain_agents
        .get(&key)
        .map(|a| super::movement::absolute(a.place_at(at), min));
    if let Some(place) = place {
        captain_member_sent(state, key, h, at, left, place, false);
    }
}

/// The order of `captain_member_called` to `place`, the captain unit's or with
/// `home` that of the captain's home (c-SEA-4: 113138 .. 113154 of ghoul 42830 at
/// 279.605042).
fn captain_member_sent(
    state: &mut super::State,
    key: i32,
    h: u32,
    at: u32,
    left: bool,
    place: [u32; 2],
    home: bool,
) {
    // Hidden by its Mirror Image it takes the order without a record, and it is over
    // at its return (SPEC-0040; c-SEA-4: 43647 at 275.000000).
    if super::cast::mirror_away(state, h) {
        return;
    }
    let tick = state.table.now;
    let order_target = state.table.take(tick, "captain call: order target");
    let first = state.table.take(tick, "captain call: task action");
    let kept = state
        .table
        .take_n(tick, 5 + usize::from(left), "captain call: kept");
    let transient = state.table.take_n(tick, 6, "captain call");
    // What it did before: a move away's record goes first, the rest from the
    // last after the call's task action (c-SEA-4: 85558, 86310, 85548 ..
    // 85541; 86326, 86189 .. 86166 at 197.0).
    let (record, old) = entries(state, h)
        .map(|e| {
            let mut old = std::mem::take(&mut e.order);
            let record = if std::mem::take(&mut e.flee_order) {
                old.pop()
            } else if !e.captain_cleanup.is_empty() {
                // Its group order's own record (c-SEA-4: 109006, then 109159 and 108963
                // .. 108957 at 269.000092), also with an order of its own (112666, then
                // 113156 and 111660 .. 104446 at 279.605042).
                Some(e.captain_cleanup.remove(0))
            } else {
                None
            };
            old.extend(std::mem::take(&mut e.captain_tasks));
            // On a target it took itself the parts of that attack too (c-SEA-4: hero
            // 43647's 122069 .. 122067 at 306.284697).
            if std::mem::take(&mut e.own_attack) {
                old.extend(
                    std::mem::take(&mut e.target_death)
                        .into_iter()
                        .map(|(_, o)| o),
                );
            }
            old.extend(std::mem::take(&mut e.captain_cleanup));
            old.extend(std::mem::take(&mut e.reaction));
            old.extend(e.current.take());
            e.captain_attack = false;
            e.captain_point = false;
            (record, old)
        })
        .unwrap_or_default();
    let mut old = old;
    old.sort_by_key(|&x| std::cmp::Reverse(state.table.creation_of(x)));
    if home {
        super::movement::stopped_at(state, h, at);
        super::movement::captain_home_move(state, h, place);
        if super::movement::coming_update_time(state).is_some() {
            super::movement::ordered_before_update(state, h);
        }
    } else {
        super::movement::captain_reordered(state, h, at, place, false);
    }
    if left && let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
        u.shown_order = Some((super::movement::ORDER_MOVE, state.ticks));
    }
    // It walks to the captain's agent as a chase does (SPEC-0027, "The walk to
    // the captain unit").
    if home {
        state.captain_walkers.remove(&h);
    } else if let Some(type_id) = state.unit(Some(h)).map(|u| u.type_id) {
        let reach = super::training::captain_reach(state, type_id);
        state.captain_walkers.insert(h, reach);
    }
    // Its walk is its own now: the one it had, its group's or that of an order given
    // just before, goes at its next update (c-SEA-4: 109206 .. 109172 of the orders 851988
    // and 108999, 108998 of the group at 269.029541).
    let next = state.unit(Some(h)).and_then(|u| u.movement).map_or_else(
        || super::movement::next_update_after(tick),
        |m| m.next_update,
    );
    if let Some(e) = entries(state, h) {
        e.group_walk = false;
        let walk = std::mem::take(&mut e.captain_walk);
        if !walk.is_empty() {
            e.stale.extend(walk.into_iter().map(|w| (tick, w)));
            e.stale_update = Some(next);
        }
    }
    // With the last member of the ready request off the group's order its kept object
    // goes at the sweep of the second update (c-SEA-4: the Orc 108938 of 268.5 at
    // 269.059387, headhunter 38423 of the other request walking on to 275.2).
    let ready = state
        .table
        .captain_group_ready
        .get(&key)
        .cloned()
        .unwrap_or_default();
    if record.is_some()
        && ready.contains(&h)
        && ready
            .iter()
            .all(|&m| entries(state, m).is_none_or(|e| e.captain_cleanup.is_empty()))
        && let Some((_, kept)) = state.table.captain_group_late.remove(&key)
    {
        state.table.group_sweeps.push((kept, 2));
    }
    walk_made_at_order(state, h);
    if let Some(r) = record {
        state.table.defer(r, "captain call: old order");
    }
    state.table.defer(first, "captain call: task action");
    for e in old {
        state.table.defer(e, "captain call: old order");
    }
    if let Some(e) = entries(state, h) {
        e.group_point = None;
    }
    for &e in transient.iter().rev() {
        state.table.defer(e, "captain call");
    }
    if let Some(e) = entries(state, h) {
        e.order = std::iter::once(order_target).chain(kept).collect();
    }
}
fn ai_captain_checks(state: &mut super::State, next: u32) {
    squares_kept(state);
    let now = f32::from_bits(state.table.captain_clock);
    let then = f32::from_bits(next);
    state.table.captain_clock = next;
    let second = then.floor();
    if !(now < second && second <= then) {
        return;
    }
    for (key, h) in std::mem::take(&mut state.table.summon_joins) {
        captain_member_joins(state, key, h, second.to_bits());
    }
    let mut owners: Vec<i32> = state.table.captain_members.keys().copied().collect();
    // Player by player, the attack captain before the defense captain (c-SEA-4: the
    // Human ones at 263.000000).
    owners.sort_by_key(|&k| (k % ATTACK_CAPTAIN, k < ATTACK_CAPTAIN));
    for owner in owners {
        let Some(point) = state.ai_captains.get(&owner).copied() else {
            continue;
        };
        // An attack captain's checks are centred on its agent (c-SEA-4: the
        // Undead attack captain's at (722.718, 574.389) cells at 182.0,
        // counting beetle 39552 there).
        // So are those of a defense captain on an enemy.
        let min = [state.world_bounds[0], state.world_bounds[1]];
        let point = match state.captain_agents.get(&owner) {
            Some(agent) if owner >= ATTACK_CAPTAIN || state.bases.contains_key(&owner) => {
                super::movement::absolute(agent.place_at(second.to_bits()), min)
            }
            _ => point,
        };
        let mut members = state.table.captain_members[&owner].clone();
        // The dead are no members (c-SEA-4: beetle 43808, dead at 256.170807, not in the
        // range of 950 for six at 292.000000).
        members.retain(|&h| state.unit(Some(h)).is_some_and(|u| u.alive));
        state.table.captain_members.insert(owner, members.clone());
        if members.is_empty() {
            continue;
        }
        let range = 800.0 + 25.0 * members.len() as f32;
        let changed =
            state.table.captain_range.insert(owner, range.to_bits()) != Some(range.to_bits());
        // Their places at the second, each found by its size beyond the range
        // (c-SEA-4: footman 38520 at 224.000000, 976 away with a range of 950).
        let before = state.captain_second.replace(second.to_bits());
        let found = members_within(state, owner, point, range);
        state.captain_second = before;
        let mut all = true;
        let mut newly = false;
        // The members that left the inner range and those found newly in it,
        // in the list's order.
        let mut reports = Vec::new();
        for &h in &members {
            let inside = found.contains(&h);
            let was = state.table.captain_in_range.contains(&h);
            if inside && (!was || changed) {
                newly |= state.table.captain_counted.insert(h);
                state.table.captains_entered.insert(owner);
                reports.push((h, true));
            }
            if inside {
                state.table.captain_in_range.insert(h);
            } else if state.table.captain_in_range.remove(&h) {
                // One that leaves is counted no longer (c-SEA-4: ghoul 42830
                // at 192.0, so no group order at 199.0 with the others in).
                state.table.captain_counted.remove(&h);
                reports.push((h, false));
            }
            // Those that enter are told before those that leave: one that leaves
            // counts for the order yet (c-SEA-4: footman 38799 at 256.000000 with
            // 38346 entering).
            all &= state.table.captain_counted.contains(&h) || reports.contains(&(h, false));
        }
        let listed = captain_listed(state, owner, false, point, range);
        reports.sort_by_key(|&(h, _)| listed.iter().position(|&l| l == h));
        // The count stays after the group order: a later check orders the
        // group again only when it counts a member newly (c-SEA-4: the
        // Undead group at 155.0 for the Crypt Lord, the ghoul counted since
        // 154.0; none at 156.0).
        // Not by a captain with a target unit (SPEC-0027; c-SEA-4: the Undead
        // attack captain on troll 40672 counting beetle 39552 at 182.0, no
        // order).
        let targeted = captain_target(state, owner).is_some();
        // A member that left the inner range while the captain has a target it
        // does not attack itself is called to the captain (SPEC-0027; c-SEA-4:
        // footman 42667 and the Blood Mage at 197.0).
        // A defense captain does the same (c-SEA-4: headhunter 38423 onto beetle 43808
        // at 255.000000, 104587 .. 104609).
        if targeted && !state.captains_retreating.contains(&owner) {
            let target = captain_target(state, owner);
            for (h, entered) in reports {
                let at = second.to_bits();
                if !entered {
                    if attack_target_of(state, h) != target {
                        captain_member_recalled(state, owner, h, at, false);
                    }
                } else if captain_offer_taken(state, h) && !walks_in_formation(state, owner, h) {
                    // (Not one on the group's order onto that target: c-SEA-4,
                    // ghoul 43414 at 218.0.)
                    // One that comes in and attacks nothing takes the
                    // captain's target (SPEC-0027; c-SEA-4: the Blood Mage
                    // at 199.0 and 201.0, footman 42667 at 200.0).
                    captain_member_joins(state, owner, h, at);
                } else if let Some(enemy) = target.filter(|&t| captain_offer_preferred(state, h, t))
                {
                    // One that attacks another unit is offered it too, and takes it by its
                    // rating (c-SEA-4: headhunter 43593 at 288.000000, from ghoul 42830
                    // to 42460, 115675 .. 115679).
                    if let Some(place) = super::movement::position_of(state, enemy) {
                        let before = state.captain_second.replace(at);
                        for e in captain_member_switched(state, h, enemy, place) {
                            state.table.defer(e, "captain: offer");
                        }
                        state.captain_second = before;
                    }
                }
            }
            if owner >= ATTACK_CAPTAIN {
                captain_outer_called(state, owner, point, range, second.to_bits());
            }
        }
        let homeward =
            owner >= ATTACK_CAPTAIN && state.captain_agents.get(&owner).is_some_and(|a| a.homeward);
        // A defense captain at home after its retreat gives the home order.
        let sent_home = owner < ATTACK_CAPTAIN
            && members
                .iter()
                .any(|&h| state.table.defense_moves.contains_key(&h) || on_home_move(state, h));
        if sent_home && !targeted && !state.captains_retreating.contains(&owner) {
            let before = state.captain_second.replace(second.to_bits());
            if all && newly {
                if members.iter().all(|&h| on_home_move(state, h)) {
                    captain_home_repeated(state, owner);
                } else {
                    defense_home_moves(state, owner, true);
                }
            }
            if defense_outer_left(state, owner, second.to_bits()) {
                defense_home_moves(state, owner, false);
            }
            state.captain_second = before;
        } else if all && newly && !targeted && homeward {
            // At the check's own time (c-SEA-4: footman 42667 at 261.000000).
            let before = state.captain_second.replace(second.to_bits());
            captain_home_repeated(state, owner);
            state.captain_second = before;
        } else if all && newly && !targeted {
            let at = second.to_bits();
            for &h in &members {
                state.table.ai_captain_moves.retain(|&(_, m)| m != h);
                state.table.ai_captain_moves.push((at, h));
            }
        }
    }
    captain_idle_lists(state, second.to_bits());
}

/// The range checks of the captains at home keep their lists too, from the start of
/// the game: what stands in them when a group leaves gives the order of the reports
/// later (SPEC-0027, "Which units are handed"; c-SEA-4: the Orc attack captain's at
/// 212.000000, the Great Hall first, grunt 38455 and peon 42626 last).
/// The inner range is 1100 until the captain has its first member.
/// PROVISIONAL: 800 for a captain that has lost all its members.
fn captain_idle_lists(state: &mut super::State, second: u32) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let players: Vec<i32> = state
        .ai_captains
        .keys()
        .copied()
        .filter(|&k| k < ATTACK_CAPTAIN)
        .collect();
    for key in players.into_iter().flat_map(|p| [p + ATTACK_CAPTAIN, p]) {
        let n = state.table.captain_members.get(&key).map_or(0, Vec::len);
        let point = match state.captain_agents.get(&key) {
            Some(agent) if key >= ATTACK_CAPTAIN || state.bases.contains_key(&key) => {
                Some(super::movement::absolute(agent.place_at(second), min))
            }
            _ => captain_home(state, key),
        };
        let Some(point) = point else {
            continue;
        };
        let range = if n > 0 || state.table.captain_range.contains_key(&key) {
            800.0 + 25.0 * n as f32
        } else {
            1100.0
        };
        for (outer, range) in [(false, range), (true, range + 200.0)] {
            // Those with members are kept with their reports, the outer one of an
            // attack captain later in the second.
            if n > 0 && (!outer || key >= ATTACK_CAPTAIN) {
                continue;
            }
            captain_listed(state, key, outer, point, range);
        }
    }
}

/// The first and last square a unit touches, and each one with its count of entry.
type UnitSquares = ([[i32; 2]; 2], Vec<([i32; 2], u64)>);

/// The squares of 256 that unit `h` touches with its size, from the south-west one to
/// the north-east one, as rows and columns.
fn squares_of(state: &super::State, h: u32) -> Option<[[i32; 2]; 2]> {
    let u = state.unit(Some(h)).filter(|u| u.alive && !u.hidden)?;
    let min = [state.world_bounds[0], state.world_bounds[1]].map(f32::from_bits);
    let size = state
        .data
        .units
        .get(&u.type_id)
        .map_or(0.0, |t| f32::from_bits(t.collision));
    let at = [f32::from_bits(u.x) - min[0], f32::from_bits(u.y) - min[1]];
    let square = |by: f32| [1, 0].map(|i| ((at[i] + by) / 256.0).floor() as i32);
    Some([square(-size), square(size)])
}

/// Keeps which units are in each square of 256 and in which order they came to it,
/// for the order in which a captain's range check finds them.
fn squares_kept(state: &mut super::State) {
    if state.ai_captains.is_empty() {
        return;
    }
    let mut kept = std::mem::take(&mut state.table.unit_squares);
    kept.retain(|&h, _| state.unit(Some(h)).is_some_and(|u| u.alive && !u.hidden));
    for &h in &state.units {
        let Some(now) = squares_of(state, h) else {
            continue;
        };
        let old = kept.get(&h);
        if old.is_some_and(|(at, _)| *at == now) {
            continue;
        }
        state.table.square_entries += 1;
        let entry = state.table.square_entries;
        let mut cells = Vec::new();
        for row in now[0][0]..=now[1][0] {
            for col in now[0][1]..=now[1][1] {
                let since = old
                    .and_then(|(_, cells)| cells.iter().find(|(c, _)| *c == [row, col]))
                    .map_or(entry, |&(_, since)| since);
                cells.push(([row, col], since));
            }
        }
        kept.insert(h, (now, cells));
    }
    state.table.unit_squares = kept;
}

/// Unit `h`, out of a building, comes to its squares now, before the next look at all
/// (`squares_kept`; c-SEA-4: the four peons of 270.875031 in the order of the hold).
pub(super) fn squares_entered(state: &mut super::State, h: u32) {
    if state.ai_captains.is_empty() {
        return;
    }
    let Some(now) = squares_of(state, h) else {
        return;
    };
    state.table.square_entries += 1;
    let entry = state.table.square_entries;
    let cells = (now[0][0]..=now[1][0])
        .flat_map(|row| (now[0][1]..=now[1][1]).map(move |col| ([row, col], entry)))
        .collect();
    state.table.unit_squares.insert(h, (now, cells));
}

/// The units `found` by a captain's range check that are not in its `list`, in the
/// order it finds them: by squares of 256, row by row from the south, each row from
/// the west, over the box `at` +- `range`, a unit at the first square of it that it
/// touches with its size; in one square the one that came to it last goes first
/// (SPEC-0027, "Which units are handed").
fn newly_found(
    state: &super::State,
    at: [f32; 2],
    range: f32,
    list: &[u32],
    found: &std::collections::BTreeSet<u32>,
) -> Vec<u32> {
    let first = [1, 0]
        .map(|i| ((at[i] - range - f32::from_bits(state.world_bounds[i])) / 256.0).floor() as i32);
    let mut new: Vec<u32> = found
        .iter()
        .copied()
        .filter(|h| !list.contains(h))
        .collect();
    new.sort_by_key(|&h| visit_order(state, h, first));
    new
}

/// The place of unit `h` in a look at the units around by squares of 256 from square
/// `first` on: its first square there, then the one that came to it last goes first
/// (SPEC-0019, "Order of the responders"). The smaller is found first.
pub(super) fn visit_order(
    state: &super::State,
    h: u32,
    first: [i32; 2],
) -> (Option<[i32; 2]>, std::cmp::Reverse<u64>) {
    let square = squares_of(state, h).map(|s| [0, 1].map(|i| s[0][i].max(first[i])));
    let since = state
        .table
        .unit_squares
        .get(&h)
        .and_then(|(_, cells)| cells.iter().find(|(c, _)| Some(*c) == square))
        .map_or(u64::MAX, |&(_, since)| since);
    (square, std::cmp::Reverse(since))
}

/// Whether a look of `range` around `at` finds unit `a` before unit `b`; not known
/// where the squares are not kept.
pub(super) fn found_before(
    state: &super::State,
    at: [f32; 2],
    range: f32,
    a: u32,
    b: u32,
) -> Option<bool> {
    let kept = &state.table.unit_squares;
    if !kept.contains_key(&a) || !kept.contains_key(&b) {
        return None;
    }
    let first = [1, 0]
        .map(|i| ((at[i] - range - f32::from_bits(state.world_bounds[i])) / 256.0).floor() as i32);
    Some(visit_order(state, a, first) < visit_order(state, b, first))
}

/// Whether unit `h` is found by a range check of `range` around `at`: its size counts
/// (c-SEA-4: 40672 at 501 from the Undead centre in a check of 487.5, 36788 at 458 in
/// one of 450, barracks 41593 at 535 in one of 437.5 at 214.000000).
fn in_check(state: &super::State, h: u32, at: [f32; 2], range: f32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        let (dx, dy) = (f32::from_bits(u.x) - at[0], f32::from_bits(u.y) - at[1]);
        let size = state
            .data
            .units
            .get(&u.type_id)
            .map_or(0.0, |t| f32::from_bits(t.collision));
        let reach = range + size;
        u.alive && !u.hidden && dx * dx + dy * dy < reach * reach
    })
}

/// A range check's `list` after a run that finds `found`: the `new` ones come at its
/// end, then each one gone, from the end back, gives its place to the last one, also
/// when the range has changed (SPEC-0027, "Which units are handed").
fn list_updated(list: &mut Vec<u32>, new: &[u32], found: &std::collections::BTreeSet<u32>) {
    list.extend(new);
    for i in (0..list.len()).rev() {
        if !found.contains(&list[i]) {
            list.swap_remove(i);
        }
    }
}

/// One search of a range check within `range` of `at` with its `list` (`list_updated`): the
/// units that are new in it, in the order found.
pub(super) fn range_searched(
    state: &super::State,
    list: &mut Vec<u32>,
    at: [u32; 2],
    range: f32,
) -> Vec<u32> {
    let at = at.map(f32::from_bits);
    let found: std::collections::BTreeSet<u32> = state
        .units
        .iter()
        .copied()
        .filter(|&h| in_check(state, h, at, range))
        .collect();
    let new = newly_found(state, at, range, list, &found);
    list_updated(list, &new, &found);
    new
}

/// The inner or the `outer` check of captain `key` within `range` of `at`: every unit
/// found stands in its list (`list_updated`). Its reports go from the end of the list, those
/// that left still in it: the captain's members so (SPEC-0027, "Which units are
/// handed"; c-SEA-4: the Orc one's 43593, 43590, 43647, 38455 inside and 43593, 38455,
/// 43647, 43590 outside, at 257.000000 and 269.000000).
fn captain_listed(
    state: &mut super::State,
    key: i32,
    outer: bool,
    at: [u32; 2],
    range: f32,
) -> Vec<u32> {
    let mut list = state
        .table
        .captain_lists
        .remove(&(key, outer))
        .unwrap_or_default();
    let kept = list.clone();
    let new = range_searched(state, &mut list, at, range);
    let mut reports: Vec<u32> = kept.iter().chain(&new).rev().copied().collect();
    state.table.captain_lists.insert((key, outer), list);
    let members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    reports.retain(|h| members.contains(h));
    reports
}

/// Whether member `h` is on its `move` to its captain's home.
fn on_home_move(state: &super::State, h: u32) -> bool {
    state.unit(Some(h)).is_some_and(|u| {
        u.entries.home_move.is_some() && u.entries.home_move == u.movement.map(|m| m.given)
    }) && !state.captain_walkers.contains_key(&h)
}

/// Whether member `h` stands at the end of its `move` to its captain's home, that
/// order its last.
fn at_home_place(state: &super::State, h: u32) -> bool {
    state
        .unit(Some(h))
        .is_some_and(|u| u.movement.is_none() && keeps_home_record(u))
}

/// Whether unit `u` has the records of its `move` to its captain's home still.
fn keeps_home_record(u: &super::Unit) -> bool {
    u.entries.home_record.is_some() && u.entries.home_record == u.entries.order.first().copied()
}

/// The outer check of defense captain `key`, at home: whether a member left the
/// outer range with more than a tenth of the members outside the inner one
/// (SPEC-0027, "While the group walks home"; c-SEA-4: footman 38799 at 256.000000).
fn defense_outer_left(state: &mut super::State, key: i32, second: u32) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(agent) = state.captain_agents.get(&key) else {
        return false;
    };
    let point = super::movement::absolute(agent.place_at(second), min);
    let members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let range = 1000.0 + 25.0 * members.len() as f32;
    let near = members_within(state, key, point, range);
    captain_listed(state, key, true, point, range);
    let seen = state
        .captain_outer_seen
        .insert(key, near.clone())
        .unwrap_or_default();
    let outside = members
        .iter()
        .filter(|h| !state.table.captain_in_range.contains(h))
        .count();
    outside > members.len() / 10
        && members
            .iter()
            .any(|h| seen.contains(h) && !near.contains(h))
}

/// The group step of defense captain `key`, sent home, in full: with the group
/// ready its agent walks and each member gets `move` to the home; else `move` to the
/// captain unit, put by a member, which walks home from there (SPEC-0027, "While the
/// group walks home"; c-SEA-4: the Human one at 256.000000, 105199 .. 105237, and
/// 257.000000, 105740 .. 105776).
/// PROVISIONAL: read on these two.
fn defense_home_moves(state: &mut super::State, key: i32, ready: bool) {
    // The one that joined last comes first (c-SEA-4: footmen 38520, 38346 and 38799
    // at 262.000000).
    let members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    home_group_order(state, key, ready, members);
}

/// The home order of captain `key`'s group in full, to `members` in this order.
fn home_group_order(state: &mut super::State, key: i32, ready: bool, members: Vec<u32>) {
    let Some(home) = captain_home(state, key) else {
        return;
    };
    let tick = state.table.now;
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let next = super::movement::next_update_tick(state);
    let joined = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let owner = key % ATTACK_CAPTAIN;
    let speed = super::attack_agent_speed(state, key, home);
    let agent_walk = |state: &mut super::State, from: [u32; 2]| {
        super::follow::agent_order(state, key, owner, from, home, speed);
        if key >= ATTACK_CAPTAIN {
            super::follow::agent_quiet(state, key);
            if let Some(agent) = state.captain_agents.get_mut(&key) {
                agent.homeward = true;
            }
        }
        let old = captain_agent_walk(state, key);
        if !old.is_empty() {
            state.table.agent_walks_gone.push((key, old));
        }
    };
    if ready && let Some(a) = state.captain_agents.get(&key) {
        let from = super::movement::absolute(a.origin, min);
        agent_walk(state, from);
    }
    let spot = if ready {
        None
    } else {
        super::agent_spot(state, &joined)
    };
    // A member on its `move` to a place less than 200 from this one keeps it, with one
    // record (SPEC-0027, "When a member gets the order in full"; c-SEA-4: footman
    // 38799 at 262.000000, 107365, 105776 going).
    // PROVISIONAL: with every member so, all get it in full.
    let kept: Vec<u32> = members
        .iter()
        .copied()
        .filter(|&h| {
            ready
                && (on_home_move(state, h) || at_home_place(state, h))
                && home_order_near(state, h, home)
        })
        .collect();
    let kept = if kept.len() == members.len() {
        Vec::new()
    } else {
        kept
    };
    let all = members;
    let members: Vec<u32> = all.iter().copied().filter(|h| !kept.contains(h)).collect();
    let group = state.table.take(tick, "captain: home group");
    let helper = state.table.take(tick, "walk: search helper");
    // A walk request for those inside and one for the others, on the captain unit.
    let (inside, others): (Vec<u32>, Vec<u32>) = members
        .iter()
        .partition(|h| ready || state.table.captain_in_range.contains(h));
    // Each request is split by the cost of the paths between its members, each part
    // with its own walk (SPEC-0025, "Clusters"; c-SEA-4: the Blood Mage alone between
    // two farms at 281.000000, 113616 and 113617 behind the five others' 113614).
    let requests: Vec<Vec<u32>> = [(inside, (90, 150)), (others, (40, 60))]
        .into_iter()
        .flat_map(|(request, limits)| super::movement::walk_clusters(state, &request, limits))
        .collect();
    let mut frees = Vec::new();
    let mut walks: Vec<u32> = Vec::new();
    for &h in &all {
        if kept.contains(&h) {
            let record = state.table.take(tick, "captain: home order");
            if let Some(e) = entries(state, h) {
                if !e.order.is_empty() && e.home_record == e.order.first().copied() {
                    frees.push(std::mem::replace(&mut e.order[0], record));
                } else {
                    e.order.insert(0, record);
                }
                e.home_record = Some(record);
            }
            continue;
        }
        let target = state.table.take(tick, "captain: home order");
        let task = state.table.take(tick, "captain: home order");
        let run = state.table.take_n(tick, 12, "captain: home order");
        if members.last() == Some(&h) {
            walks = state
                .table
                .take_n(tick, 2 * requests.len(), "captain: home walk");
            state.table.free(tick, helper, "walk: search helper");
        }
        let order = state.table.take(tick, "captain: home order");
        if let Some(spot) = spot {
            super::movement::captain_home_move(state, h, spot);
            state
                .captain_walkers
                .insert(h, super::movement::GROUP_CAPTAIN_REACH);
            // The walk goes on where it touches the agent (c-SEA-4: footman 38799
            // beside it from 256.006653, on its order to 257.0).
            if let Some(m) = state.unit(Some(h)).and_then(|u| u.movement) {
                state.captain_group_walks.insert(m.given);
            }
        } else {
            state.captain_walkers.remove(&h);
            super::movement::captain_home_move(state, h, home);
        }
        // Its walk is its own, whatever order made it (c-SEA-4: footman 38346's
        // 106371, 106370 at 262.005737).
        if let Some(e) = entries(state, h) {
            e.group_walk &= e.walk.is_empty();
        }
        walk_dropped(state, h);
        if let Some(e) = entries(state, h) {
            // What its Ensnare's end kept first (c-SEA-4: footman 38520's 106459 at
            // 262.000092).
            frees.extend(e.ensnare_kept.take());
            let mut old = std::mem::take(&mut e.order);
            // Its order's own record goes before the task.
            if !old.is_empty() && e.home_record.take() == old.first().copied() {
                frees.push(old.remove(0));
            }
            frees.push(task);
            frees.extend(old);
            frees.extend(run[6..].iter().rev());
            e.group_walk = true;
            e.home_record = Some(order);
            e.order = std::iter::once(order)
                .chain(run[..6].iter().rev().copied())
                .chain([target])
                .collect();
        }
        if key < ATTACK_CAPTAIN {
            state.table.defense_moves.insert(h, key);
        }
    }
    if ready && members.len() > 1 {
        for (i, cluster) in requests.iter().enumerate() {
            if i > 0 {
                super::movement::counts_as_newest(state);
            }
            super::movement::form_clusters_of(state, vec![cluster.clone()], home, next, false);
        }
        for &h in &members {
            if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
                u.entries.home_move = u.movement.map(|m| m.given);
            }
        }
    }
    for e in frees {
        state.table.defer(e, "captain: home order");
    }
    if let Some(spot) = spot {
        agent_walk(state, spot);
        let clock = state.captain_second.unwrap_or(state.move_clock);
        if let Some(agent) = state.captain_agents.get_mut(&key) {
            agent.origin = super::movement::relative(spot, min);
            agent.since = clock;
        }
    }
    // They stay while a member is on them (`home_orders_left`).
    let walks = requests
        .iter()
        .zip(walks.chunks(2))
        .map(|(on, walk)| {
            let on = on
                .iter()
                .filter_map(|&h| Some((h, state.unit(Some(h))?.movement?.given)))
                .collect();
            (on, walk.to_vec())
        })
        .collect();
    state.table.home_orders.push(HomeOrder { walks, group });
}

/// A captain's home order in full: each walk with the members on it and the counts of
/// their orders, and the group record.
#[derive(Clone, Debug)]
pub struct HomeOrder {
    walks: Vec<(Vec<(u32, u64)>, Vec<u32>)>,
    group: u32,
}

/// At an update: the walks of home orders that no member is on any more go, the newest
/// first among the walks freed there, and with the last of them the order's group
/// record an update later (c-SEA-4: 105775, 105774 of 257.000000 at 262.786713 and
/// 105743 at 262.816559, footman 38799 given another order at 262.761841, its order of
/// 262.000000 one record). One that stands at its place is on it still.
pub(super) fn home_orders_left(state: &mut super::State) {
    let mut orders = std::mem::take(&mut state.table.home_orders);
    let (mut gone, mut groups) = (Vec::new(), Vec::new());
    for order in &mut orders {
        for (on, walk) in &mut order.walks {
            on.retain(|&(h, given)| {
                state.unit(Some(h)).is_some_and(|u| {
                    // One that only turns at its place has ended its move (c-SEA-4:
                    // footman 42667 at 267.586975, 107646, 107645 at 267.616821).
                    u.alive
                        && match u.movement {
                            Some(m) if !m.arrived => m.given == given,
                            _ => keeps_home_record(u),
                        }
                })
            });
            if on.is_empty() {
                gone.append(walk);
            }
        }
        order.walks.retain(|(on, _)| !on.is_empty());
        if order.walks.is_empty() {
            groups.push(order.group);
        }
    }
    orders.retain(|o| !o.walks.is_empty());
    state.table.home_orders = orders;
    for e in groups {
        state.table.late_frees.push((state.ticks + 6, e));
    }
    if gone.is_empty() {
        return;
    }
    state.table.cluster_walks.extend(&gone);
    state.late_due.extend(gone);
    late_due_sorted(state);
}

/// The late records due now: the walks last, the newest first.
fn late_due_sorted(state: &mut super::State) {
    let mut due = std::mem::take(&mut state.late_due);
    due.sort_by_key(|&e| {
        (
            state.table.cluster_walks.contains(&e),
            std::cmp::Reverse(state.table.creation_of(e)),
        )
    });
    state.late_due = due;
}

/// The same list with the outer range of a captain of inner range `inner`.
fn captain_outer_listed(state: &mut super::State, key: i32, inner: f32) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let at = state
        .captain_agents
        .get(&key)
        .map(|agent| match state.captain_second {
            Some(second) => agent.place_at(second),
            None => agent.origin,
        });
    if let Some(at) = at {
        captain_listed(
            state,
            key,
            true,
            super::movement::absolute(at, min),
            inner + 200.0,
        );
    }
}

/// The outer check of attack captain `key`, `at` its place, with a target: each member
/// that left the outer range gets `move` to the captain unit, unless it attacks that
/// target (SPEC-0027; c-SEA-4: the Orc members at 269.000000, 109207 .. 109258).
fn captain_outer_called(state: &mut super::State, key: i32, at: [u32; 2], inner: f32, second: u32) {
    let range = inner + 200.0;
    let before = state.captain_second.replace(second);
    let near = members_within(state, key, at, range);
    state.captain_second = before;
    let listed = captain_listed(state, key, true, at, range);
    let seen = state
        .captain_outer_seen
        .insert(key, near.clone())
        .unwrap_or_default();
    let target = captain_target(state, key);
    for h in listed {
        if seen.contains(&h) && !near.contains(&h) && attack_target_of(state, h) != target {
            captain_member_recalled(state, key, h, second, true);
        }
    }
}

/// The outer check of attack captain `owner` at the whole second `second`: a
/// member that left the outer range of one on its way without a target is called
/// back: the order it has already moves the agent's walk alone (c-SEA-4:
/// headhunter 43593 at 250.000000, 102978 .. 102981).
/// PROVISIONAL: one on another order gets nothing here.
fn captain_outer_left(state: &mut super::State, owner: i32, second: u32) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(agent) = state.captain_agents.get(&owner) else {
        return;
    };
    let point = super::movement::absolute(agent.place_at(second), min);
    let members: Vec<u32> = state
        .table
        .captain_members
        .get(&owner)
        .into_iter()
        .flatten()
        .copied()
        .filter(|&h| state.unit(Some(h)).is_some())
        .collect();
    if members.is_empty() || state.captains_retreating.contains(&owner) {
        return;
    }
    let targeted = state
        .table
        .attack_targets
        .get(&owner)
        .is_some_and(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
    // (`captain_outer_called`.)
    if targeted {
        return;
    }
    let range = 800.0 + 25.0 * members.len() as f32 + 200.0;
    let before = state.captain_second.replace(second);
    let near = members_within(state, owner, point, range);
    state.captain_second = before;
    captain_listed(state, owner, true, point, range);
    let seen = state
        .captain_outer_seen
        .insert(owner, near.clone())
        .unwrap_or_default();
    for &h in &members {
        let left = seen.contains(&h) && !near.contains(&h);
        let on_it = state
            .unit(Some(h))
            .is_some_and(|u| u.alive && u.attack.is_none() && u.movement.is_some());
        if left && on_it {
            captain_order_repeated(state, owner);
        }
    }
}

/// The computer tail of a start wisp the melee AI sends to a tree at once
/// (`computer_tail`; c-SEA-4, wisp 43103 at load, 43122 .. 43189): two kept,
/// the AI's 3-record order, a run of 16 (the AI's wood decision, the 12 of
/// the order to the tree, a search helper freed at once, the walk's cluster
/// and path), the nine of the AI's second pass, and a second run of 16.
/// Their frees: the deferred run after the load in the game's order; the
/// first walk at 0.03; the second run's decision and first eight of its
/// order at 0.1001; its walk at 0.12.
/// PROVISIONAL: read on the start wisps of c-SEA-4 only; the frees by time,
/// not tied to their events.
fn ai_wisp_wood_tail(state: &mut super::State, h: u32, tree: u32) {
    let tick = state.table.now;
    let kept = state.table.take_n(tick, 2, "computer unit");
    let first = state.table.take_n(tick, 3, "computer unit");
    let run1 = state.table.take_n(tick, 16, "AI wood order");
    state.table.free(tick, run1[13], "AI wood order: helper");
    let nine = state.table.take_n(tick, 9, "computer unit");
    let run2 = state.table.take_n(tick, 16, "AI wood order");
    state.table.free(tick, run2[13], "AI wood order: helper");
    // The 12 of an order are a run's 1 .. 12.
    let order = |run: &[u32], i: usize| run[1 + i];
    let mut deferred = vec![first[1], first[2], first[0]];
    deferred.extend((7..12).rev().map(|i| order(&run1, i)));
    deferred.push(nine[1]);
    deferred.extend((0..7).rev().map(|i| order(&run1, i)));
    deferred.push(run1[0]);
    deferred.extend([6, 5, 4, 3, 2, 0, 8, 7].map(|k| nine[k]));
    deferred.extend((7..12).rev().map(|i| order(&run2, i)));
    for e in deferred {
        state.table.defer(e, "AI wood order");
    }
    // The rest of the second order stays with the wisp's order, freed by
    // the next (c-SEA-4: at the AI's re-orders of 0.1, the last wisp first).
    let rest: Vec<u32> = (0..7)
        .rev()
        .map(|i| order(&run2, i))
        .chain([run2[0]])
        .collect();
    state.table.computer_kept = kept;
    if let Some(super::Object::Destructable(d)) = state.objects.get(&tree) {
        let at = [d.x, d.y];
        super::movement::harvest_order(
            state,
            h,
            super::movement::Order::Gather { target: tree },
            851_971,
            at,
        );
        // Its walk is the second run's, its first search takes none; the
        // first run's walk is given up, freed at its first update (set with
        // its entries in `unit_made`).
        if let Some(given) = state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .map(|m| m.given)
        {
            for e in [run1[15], run1[14], run2[15], run2[14]] {
                state.table.walk_key.insert(e, given);
            }
        }
        state.table.wood_walk_ready.insert(
            h,
            (
                vec![run2[15], run2[14]],
                vec![(tick, run1[15]), (tick, run1[14])],
                rest,
            ),
        );
    }
}

/// The melee AI's wood pass finds wisp `h` on its order to a tree and gives
/// it again (c-SEA-4: wisp 43103 at 0.1, 44281 .. 44299): the AI's 3-record
/// order, then the 16 of the order to the tree (`ai_wisp_wood_tail`); its
/// three and five of the twelve go 0.0001 s later, the rest stays with its
/// order, its walk is the run's and the old one goes at its next update.
/// PROVISIONAL: read on this one.
pub(super) fn ai_wisp_wood_order(state: &mut super::State, h: u32, tree: u32) {
    let tick = state.table.now;
    let made = state.table.take_n(tick, 3, "AI wood assignment");
    let run = state.table.take_n(tick, 16, "AI wood order");
    state.table.free(tick, run[13], "AI wood order: helper");
    // The rest of its old wood order goes after the new order's target
    // (c-SEA-4: 43103's 44282, then 43181 .. 43174, then 44283, 44281 at
    // 0.100100).
    let old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    let Some(at) = (match state.objects.get(&tree) {
        Some(super::Object::Destructable(d)) => Some([d.x, d.y]),
        _ => None,
    }) else {
        return;
    };
    // A walking wisp stops where it is at the order and searches from there
    // at its next update (c-SEA-4: wisp 41930 at 30.095949, its search of
    // 30.115946 from (8501.61, -6301.67)).
    let walking = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .is_some_and(|m| m.velocity != [0, 0]);
    let clock = state.move_clock;
    if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        m.commit(clock);
        m.velocity = [0, 0];
    }
    super::movement::harvest_order(
        state,
        h,
        super::movement::Order::Gather { target: tree },
        851_971,
        at,
    );
    // One that was walking steps on at its search, losing no tick (c-SEA-4:
    // wisp 43612's order of 92.097595, its full step at 92.152565).
    if walking {
        super::movement::step_on(state, h);
    }
    let order = |i: usize| run[1 + i];
    for e in [made[1]]
        .into_iter()
        .chain(old)
        .chain([made[2], made[0]])
        .chain((7..12).rev().map(order))
    {
        state.table.defer(e, "AI wood order");
    }
    let given = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map(|m| m.given);
    if let Some(given) = given {
        state.table.walk_key.insert(run[15], given);
        state.table.walk_key.insert(run[14], given);
    }
    if let Some(e) = entries(state, h) {
        e.order = (0..7).rev().map(order).chain([run[0]]).collect();
        e.walk = vec![run[15], run[14]];
        e.walk_ready = true;
    }
}

/// Wisp `h` is put on its tree (`harvest::sit_on_tree`): four records, kept,
/// and the first record of its order's rest goes 0.0001 s later (c-SEA-4:
/// wisp 43103 at 1.049999, 44611 .. 44614; 44291 freed at 1.050099).
pub(super) fn wisp_sat(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let made = state.table.take_n(tick, 4, "wisp: in the tree");
    state.table.wisp_tree_records.insert(h, made);
    let first = entries(state, h).and_then(|e| (!e.order.is_empty()).then(|| e.order.remove(0)));
    if let Some(e) = first {
        state.table.defer(e, "order end");
    }
}

/// The units moved off a building's site walk on the walk of their move's
/// records, the last two (`movement::clear_site`).
pub(super) fn site_moves_taken(state: &mut super::State) {
    for (h, records) in std::mem::take(&mut state.table.site_moved) {
        let given = state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .map(|m| m.given);
        if let Some(given) = given {
            state.table.walk_key.insert(records[16], given);
            state.table.walk_key.insert(records[15], given);
        }
        if let Some(e) = entries(state, h) {
            e.walk = vec![records[16], records[15]];
            e.walk_ready = true;
            e.site_move = records[2..8]
                .iter()
                .rev()
                .copied()
                .chain([records[0]])
                .collect();
        }
    }
}

/// Unit `h`'s visit in the updates of a tick: the kept arrival records of
/// its recycled guard position go once their time has come.
pub(super) fn guard_retained_due(state: &mut super::State, h: u32) {
    let now = state.update_time;
    let due = entries(state, h).and_then(|e| {
        e.guard_retained
            .take_if(|(at, _)| f32::from_bits(*at) <= f32::from_bits(now))
    });
    if let Some((_, records)) = due {
        let tick = state.table.now;
        for entry in records {
            state.table.free(tick, entry, "recycled guard: retained");
        }
    }
}

/// The wood order of an AI's wisp out of the building it finished, with a
/// tree for it (c-SEA-4: wisp 43365 from the Altar of Elders at 61.499996,
/// 53849 .. 53864): a run of 16 as at the AI's wood pass, its helper freed
/// at once, the last five of its twelve 0.0001 s later; the rest stays with
/// its order. The building's own record before it is the order's first.
/// PROVISIONAL: read on this one.
pub(super) fn ai_wisp_released_wood(state: &mut super::State, h: u32, tree: u32) {
    let tick = state.table.now;
    let Some(at) = (match state.objects.get(&tree) {
        Some(super::Object::Destructable(d)) => Some([d.x, d.y]),
        _ => None,
    }) else {
        return;
    };
    let run = state.table.take_n(tick, 16, "AI wood order");
    state.table.free(tick, run[13], "AI wood order: helper");
    super::movement::harvest_order(
        state,
        h,
        super::movement::Order::Gather { target: tree },
        851_971,
        at,
    );
    let order = |i: usize| run[1 + i];
    for e in (7..12).rev().map(order) {
        state.table.defer(e, "AI wood order");
    }
    let given = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map(|m| m.given);
    if let Some(given) = given {
        state.table.walk_key.insert(run[15], given);
        state.table.walk_key.insert(run[14], given);
    }
    if let Some(e) = entries(state, h) {
        let mut kept = std::mem::take(&mut e.order);
        kept.extend((0..7).rev().map(order).chain([run[0]]));
        e.order = kept;
        e.walk = vec![run[15], run[14]];
        e.walk_ready = true;
    }
}

/// Worker `h` gives up the kept records of its order, the newest first, in
/// the deferred run (c-SEA-4: peasant 43689's 58440 .. 58433 at its
/// delivery of 85.676124).
pub(super) fn kept_given_up(state: &mut super::State, h: u32) {
    let mut kept = entries(state, h)
        .map(|e| {
            let mut all = std::mem::take(&mut e.order);
            all.extend(std::mem::take(&mut e.harvest_arrive));
            all
        })
        .unwrap_or_default();
    let table = &state.table;
    kept.sort_unstable_by_key(|&e| std::cmp::Reverse(table.creation_of(e)));
    for e in kept {
        state.table.defer(e, "harvest: order given up");
    }
}

/// Ghoul `h`, dropping its tree, gets no other: three objects of the order that ends it
/// all, freed with its wait and the kept parts 0.0001 s later (c-SEA-4: 43329 at
/// 289.066284, 115954 .. 115960).
pub(super) fn tree_given_up(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let head = state.table.take_n(tick, 3, "harvest: order head");
    let wait = entries(state, h).and_then(|e| e.tree_wait.take());
    let old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    state.table.defer(head[1], "harvest: order head");
    if let Some(o) = wait {
        state.table.defer(o, "harvest: wait for a tree");
    }
    for o in old {
        state.table.defer(o, "harvest: order");
    }
    state.table.defer(head[2], "harvest: order head");
    state.table.defer(head[0], "harvest: order head");
}

/// Worker `h` of a computer, dropping its tree, takes another at once
/// (`harvest::arrive_at_tree`; c-SEA-4: peasant 43733 at 117.173813,
/// 64574 .. 64593): three objects, the new order's object and its 12
/// parts, one more and the walk; the second of the three, its wait, the
/// old order's kept parts, the third and first of the three, the one more
/// and the parts 11 .. 8 go 0.0001 s later; part 7 at the arrival, 0 .. 6
/// and the object kept.
/// PROVISIONAL: what the four extra objects are is not read.
pub(super) fn tree_switched_at_once(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let head = state.table.take_n(tick, 3, "harvest: order head");
    let order = state.table.take(tick, "harvest: order");
    let parts = state.table.take_n(tick, 12, "harvest: order start");
    let tail = state.table.take(tick, "harvest: order tail");
    walk_made_at_order(state, h);
    let wait = entries(state, h).and_then(|e| e.tree_wait.take());
    let old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    state.table.defer(head[1], "harvest: order head");
    if let Some(o) = wait {
        state.table.defer(o, "harvest: wait for a tree");
    }
    for o in old {
        state.table.defer(o, "harvest: order");
    }
    state.table.defer(head[2], "harvest: order head");
    state.table.defer(head[0], "harvest: order head");
    state.table.defer(tail, "harvest: order tail");
    for &e in parts[8..].iter().rev() {
        state.table.defer(e, "harvest: order start");
    }
    if let Some(e) = entries(state, h) {
        e.harvest_arrive = vec![parts[7]];
        e.order = parts[..7].iter().rev().copied().chain([order]).collect();
    }
}

/// The walk records of a member arrived at its captain go at the update
/// after its group's last member arrives (c-SEA-4: the footman's 65044,
/// 65045 at 119.962280, after the Blood Mage's arrival of 119.932297); a
/// member alone, at its next update (c-SEA-2: the footman at 105.954979).
fn captain_walks_freed(
    state: &mut super::State,
    h: u32,
    owner: Option<i32>,
    walk: Vec<u32>,
    tick: u64,
) {
    let walk_len = walk.len();
    let left = owner.and_then(|o| {
        state.table.captain_group_left.get_mut(&o).map(|n| {
            *n = n.saturating_sub(1);
            *n
        })
    });
    let mut all = Vec::new();
    match (owner, left) {
        (Some(o), Some(n)) if n > 0 => {
            for &e in &walk {
                state.table.captain_group_walkers.insert(e, h);
            }
            state
                .table
                .captain_group_walks
                .entry(o)
                .or_default()
                .extend(walk);
            return;
        }
        (Some(o), Some(_)) => {
            state.table.captain_group_left.remove(&o);
            all.extend(
                state
                    .table
                    .captain_group_walks
                    .remove(&o)
                    .unwrap_or_default(),
            );
        }
        _ => {}
    }
    all.extend(walk);
    if all.len() > walk_len {
        // A group's at the start of that tick, before the walks freed at the
        // visits there (c-SEA-4: 65045, 65044 before peasant 43619's 64855,
        // 64854); after a newer walk visited there (c-SEA-4: troll 40642's
        // 79643, 79642 before the Orc captain's 78683, 78682 at 178.343170).
        for e in all {
            state.table.late_frees.push((tick + 6, e));
            state.table.cluster_walks.push(e);
        }
        return;
    }
    // One alone, at its visit in its next update, among the walks freed there
    // (c-SEA-4: 66508, 66507 before 66231, 66230 at 126.413734).
    let given = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map(|m| m.given);
    match given {
        Some(given) => {
            for &w in &all {
                state.table.walk_key.insert(w, given);
            }
            if let Some(e) = entries(state, h) {
                e.stale.extend(all.into_iter().map(|w| (tick, w)));
                e.stale_update = Some(tick + 6);
            }
        }
        None => {
            for e in all {
                state.table.defer_at(tick + 6, e, "AI captain: walk");
            }
        }
    }
}

/// A Graveyard makes a corpse (SPEC-0054, "Internal objects"; c-SEA-4: the
/// ghoul of 235.035278, 98185 .. 98211): 27 objects, ten of them freed
/// 0.0001 s later. Gives those kept with the corpse, in the order they go at
/// its end, and the one of the Graveyard's hold.
/// PROVISIONAL: the order at its end is not read, taken by a unit's.
pub(super) fn graveyard_corpse_made(state: &mut super::State) -> (Vec<u32>, u32) {
    let tick = state.table.now;
    let entries = state.table.take_n(tick, 27, "graveyard: corpse");
    for k in [20, 19, 22, 26, 25, 24, 11, 16, 12, 23] {
        state.table.defer(entries[k], "graveyard: corpse");
    }
    let kept = [18, 17, 15, 14, 13, 10, 8, 7, 6, 5, 4, 9, 2, 3, 1, 0]
        .map(|k| entries[k])
        .to_vec();
    (kept, entries[21])
}

/// A corpse let go by its Graveyard at queue time `q` goes `CORPSE_DECAY`
/// later (SPEC-0054, "Losing a corpse").
pub(super) fn graveyard_corpse_decays(state: &mut super::State, corpse: u32, q: u32) {
    let gone = ow3_math::add(q, CORPSE_DECAY.to_bits());
    let Some((at, list)) = entries(state, corpse).and_then(|e| e.dead_corpse.as_mut()) else {
        return;
    };
    *at = gone;
    let list = list.clone();
    for e in list {
        state.table.timed_w.push((gone, e, "unit death"));
    }
}

/// A graveyard's (Agyd) corpses kept, `DataA`: four objects each at its
/// making, after its ability's (c-SEA-4: the Graveyard of 140.032837, five
/// groups of four, each most likely a corpse place).
fn graveyard_corpses(state: &super::State, type_id: i32) -> usize {
    let graveyard = i32::from_be_bytes(*b"Agyd");
    state
        .data
        .units
        .get(&type_id)
        .filter(|t| t.abilities.contains(&graveyard))
        .and_then(|_| state.data.abilities.get(&graveyard))
        .map_or(0, |g| f32::from_bits(g.data[0]) as usize)
}

/// Where captain `key` sends its group: an attack captain's target point
/// once it has one (`AttackMoveKill`), else its home.
fn captain_point(state: &super::State, key: i32) -> Option<[u32; 2]> {
    state
        .captain_goal_override
        .get(&key)
        .or_else(|| state.ai_attack_points.get(&key))
        .or_else(|| state.ai_captains.get(&key))
        .copied()
}

/// A worker carrying a load that its AI's `AddAssault` takes is first sent
/// home with it (order 852660): a first record, a part, 12 tasks, its walk
/// and a last record; the part, its old order's kept parts (the newest
/// first) and tasks 12 .. 8 go at the end of the tick (c-SEA-4: ghoul
/// 42894's 74755 .. 74772 at 159.432495, freeing 74756, 73053 .. 73046,
/// 74768 .. 74764).
/// PROVISIONAL: what the kept ones are and when they go is not read.
pub(super) fn ai_assault_return(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let old_order = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    // Its old walk goes at its visit (c-SEA-4: 42894's 74585, 74584 at
    // 159.442474).
    let old_walk = entries(state, h)
        .map(|e| std::mem::take(&mut e.walk))
        .unwrap_or_default();
    if let Some(e) = entries(state, h) {
        let before = tick.saturating_sub(1);
        e.stale
            .extend(old_walk.into_iter().map(|entry| (before, entry)));
    }
    let first = state.table.take(tick, "AI assault: return record");
    let part = state.table.take(tick, "AI assault: return");
    let tasks = state.table.take_n(tick, 12, "AI assault: return task");
    walk_made_at_order(state, h);
    let last = state.table.take(tick, "AI assault: return record");
    state.table.defer(part, "AI assault: return");
    for e in old_order {
        state.table.defer(e, "AI assault: old order");
    }
    for &e in tasks[7..].iter().rev() {
        state.table.defer(e, "AI assault: return task");
    }
    // The rest go at its delivery (`harvest::deliver`; c-SEA-4: 42830's
    // 74837 .. 74831, 74829, 74846 at 160.580109).
    let kept = tasks[..7]
        .iter()
        .rev()
        .copied()
        .chain([first, last])
        .collect();
    state.assault_return_kept.insert(h, kept);
}

/// The home of captain `key`: a defense captain's own place.
pub(super) fn captain_home(state: &super::State, key: i32) -> Option<[u32; 2]> {
    if key < ATTACK_CAPTAIN {
        return state.ai_captains.get(&key).copied();
    }
    // One that met its town hall has it there (`captain_meets_hall`).
    if let Some(&moved) = state.captain_homes.get(&key) {
        return Some(moved);
    }
    captain_attack_home(state, key - ATTACK_CAPTAIN)
}

/// The square of the distance from its home up to which a captain is at home,
/// 2 * 500^2 + 5000 (SPEC-0027, "The retreat state": 710.63).
pub(super) const AT_HOME_SQUARED: f32 = 505_000.0;

/// Whether the agent of captain `key`, at its place at `at` (that of its last update
/// without one), is at its home.
pub(super) fn captain_at_home(state: &super::State, key: i32, at: Option<u32>) -> bool {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let (Some(home), Some(agent)) = (captain_home(state, key), state.captain_agents.get(&key))
    else {
        return false;
    };
    let place = super::movement::absolute(at.map_or(agent.origin, |t| agent.place_at(t)), min);
    let (dx, dy) = (
        f32::from_bits(place[0]) - f32::from_bits(home[0]),
        f32::from_bits(place[1]) - f32::from_bits(home[1]),
    );
    dx * dx + dy * dy <= AT_HOME_SQUARED
}

/// The test of the captains on their way home, at a whole second when a member came
/// into the inner range, at a home order, at a captain's arrival (`only` it) and at a
/// member's call at `at` (c-SEA-4: the Orc one at 307.739591, 599.7 from its home): at home
/// with at least half their members, rounded down, inside
/// the inner range, the retreat ends (SPEC-0027, "The retreat state"; c-SEA-4:
/// the Undead captain at 194.000000, the Crypt Lord inside, one of 3).
/// The members inside are those of the last inner check, wherever they stand
/// now (c-SEA-4: the Undead captain at 285.798126, the Crypt Lord counted at
/// 285.0 and found outside at 286.0).
/// PROVISIONAL: no siege unit is left out of the count.
/// Members count to the edge of the captain's checks (c-SEA-4: the Human
/// captain's at 220.000000, footman 41519 926 away with a range of 900).
pub(super) fn captain_retreats_end(state: &mut super::State, only: Option<i32>, at: Option<u32>) {
    let ended: Vec<i32> = state
        .captains_retreating
        .iter()
        .filter(|&&key| only.is_none_or(|k| k == key))
        .filter(|&&key| {
            if !state.captain_agents.contains_key(&key) {
                return true;
            }
            let members = state.table.captain_members.get(&key).map_or(0, |m| m.len());
            let inside = state.table.captain_members.get(&key).map_or(0, |m| {
                m.iter()
                    .filter(|h| state.table.captain_in_range.contains(h))
                    .count()
            });
            captain_at_home(state, key, at) && inside >= members / 2
        })
        .copied()
        .collect();
    for key in ended {
        state.captains_retreating.remove(&key);
    }
}

/// The inner range of captain `key`, by the members it has now (c-SEA-4: the
/// Undead's 900 at 244.0 .. 247.0 with 4 left of 8; 875 at 194.0 with 3, the
/// Crypt Lord, 32 in size, back in it from 893.4).
fn captain_inner(state: &super::State, key: i32) -> f32 {
    let members = state.table.captain_members.get(&key).map_or(0, |m| m.len());
    800.0 + 25.0 * members.min(7) as f32
}

/// The members of captain `key` within its outer range, 200 more than the
/// inner one (SPEC-0027: 1175 and 975).
fn captain_outer(state: &super::State, key: i32, inner: f32) -> std::collections::BTreeSet<u32> {
    captain_within(state, key, inner + 200.0)
}

/// The members of captain `key` within `range` of its agent, each by its
/// collision size more, both where they are at the check (SPEC-0027,
/// "Distances"; c-SEA-4: footman 41519 found at 220.000000 with a range of 900,
/// 935 away at its last update and 929 at the check).
/// PROVISIONAL: concluded from the members found and not found.
fn captain_within(state: &super::State, key: i32, range: f32) -> std::collections::BTreeSet<u32> {
    let Some(agent) = state.captain_agents.get(&key) else {
        return Default::default();
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let place = match state.captain_second {
        Some(second) => agent.place_at(second),
        None => agent.origin,
    };
    members_within(state, key, super::movement::absolute(place, min), range)
}

/// The members of captain `key` within `range` of `at`, each by its collision
/// size more, where they are at the check (`captain_within`).
fn members_within(
    state: &super::State,
    key: i32,
    at: [u32; 2],
    range: f32,
) -> std::collections::BTreeSet<u32> {
    let at = at.map(f32::from_bits);
    let members = state.table.captain_members.get(&key).into_iter().flatten();
    members
        .copied()
        // Nor one hidden (c-SEA-4: 43647 left both ranges at 275.000000).
        .filter(|&h| !super::cast::mirror_away(state, h))
        .filter(|&h| {
            let size = state
                .unit(Some(h))
                .and_then(|u| state.data.units.get(&u.type_id))
                .map_or(0.0, |d| f32::from_bits(d.collision));
            super::movement::position_at_order(state, h).is_some_and(|p| {
                let (dx, dy) = (f32::from_bits(p[0]) - at[0], f32::from_bits(p[1]) - at[1]);
                let d2 = dx * dx + dy * dy;
                let reach = range + size;
                d2 <= reach * reach
            })
        })
        .collect()
}

/// The home order of captain `key` to its member `h` on another order (SPEC-0027,
/// "While the group walks home"; c-SEA-4: the Blood Mage on her move to the
/// captain unit, 207.000000).
fn captain_home_again(state: &mut super::State, key: i32, h: u32) {
    if let Some(home) = captain_home(state, key) {
        captain_member_moved(state, h, home);
    }
}

/// Unit `h` gets the captain's `move` to `home` in full.
fn captain_member_moved(state: &mut super::State, h: u32, home: [u32; 2]) {
    let tick = state.table.now;
    let parts = state.table.take_n(tick, 14, "captain: home order");
    walk_dropped(state, h);
    super::movement::captain_home_move(state, h, home);
    walk_made_at_order(state, h);
    let old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    let frees = [parts[1]]
        .into_iter()
        .chain(old)
        .chain([parts[13]])
        .chain(parts[8..13].iter().rev().copied());
    for e in frees {
        state.table.defer(e, "captain: home order");
    }
    if let Some(e) = entries(state, h) {
        e.captain_attack = false;
        e.captain_point = false;
        e.order = [
            parts[7], parts[6], parts[5], parts[4], parts[3], parts[2], parts[0],
        ]
        .to_vec();
    }
}

/// Each attack captain's own event at the whole second calls its idle
/// members to it (c-SEA-4: the Undead attack captain's ghoul 43329,
/// idle since its move away, at queue 183.000000; the members on their
/// attacks not called).
/// A captain without a target that is where it was sent calls no one
/// (SPEC-0027, "A member without an order", case 4; c-SEA-4: the Crypt
/// Lord, idle at the home at 201.0).
/// PROVISIONAL: the event's tests are not read beyond this case.
/// It comes before the updates of its tick (c-SEA-4: footman 38520 turns at
/// 248.003311).
pub(super) fn captain_idle_called(state: &mut super::State, second: u32) {
    let keys: Vec<i32> = state.captain_agents.keys().copied().collect();
    for key in keys {
        let targeted = state
            .table
            .attack_targets
            .get(&key)
            .is_some_and(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
        if !targeted {
            continue;
        }
        let members = state
            .table
            .attack_members
            .get(&key)
            .cloned()
            .unwrap_or_default();
        for h in members {
            let idle = state.unit(Some(h)).is_some_and(|u| {
                u.alive
                    // Its last walk over, and no order left (c-SEA-4: footman 38520
                    // at 247.998322, its move away ended at 247.908508).
                    && u.movement
                        .is_none_or(|m| !m.ordered() && u.entries.order.is_empty())
                    && u.attack.is_none()
                    && u.casting.is_none()
                    && !u.entries.in_net(f32::from_bits(second))
            }) && super::harvest::target_of(state, h).is_none();
            if idle {
                captain_member_called(state, key, h, second, false);
                if super::movement::coming_update_time(state).is_some() {
                    super::movement::ordered_before_update(state, h);
                }
            }
        }
    }
}

/// The own 1.0 s timers of the attack captains on their way home, at whole
/// second `second`: while one is not at its home, each member
/// without an order gets `move` on the captain unit (SPEC-0027, "Idle members
/// on the captain's own 1.0 s timer"; c-SEA-4: beetle 39552 at 241.995804,
/// 100860 .. 100876).
pub(super) fn captain_idle_called_home(state: &mut super::State, second: u32) {
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let going: Vec<i32> = state.captains_retreating.iter().copied().collect();
    for key in going {
        let Some(home) = captain_home(state, key) else {
            continue;
        };
        let Some(place) = state
            .captain_agents
            .get(&key)
            .map(|a| super::movement::absolute(a.place_at(second), min))
        else {
            continue;
        };
        let (dx, dy) = (
            f32::from_bits(place[0]) - f32::from_bits(home[0]),
            f32::from_bits(place[1]) - f32::from_bits(home[1]),
        );
        if dx * dx + dy * dy <= AT_HOME_SQUARED {
            continue;
        }
        for h in state
            .table
            .captain_members
            .get(&key)
            .cloned()
            .unwrap_or_default()
        {
            let idle = state.unit(Some(h)).is_some_and(|u| {
                u.alive
                    && !u.hidden
                    && u.movement.is_none()
                    && u.attack.is_none()
                    && u.casting.is_none()
            }) && super::harvest::target_of(state, h).is_none();
            if !idle {
                continue;
            }
            captain_member_moved(state, h, place);
            if let Some(type_id) = state.unit(Some(h)).map(|u| u.type_id) {
                let reach = super::training::captain_reach(state, type_id);
                state.captain_walkers.insert(h, reach);
            }
            if super::movement::coming_update_time(state).is_some() {
                super::movement::ordered_before_update(state, h);
            }
        }
    }
}

/// How far member `h`'s `move` goes from `home`, squared.
fn home_order_off(state: &super::State, h: u32, home: [u32; 2]) -> Option<f32> {
    state
        .unit(Some(h))
        .and_then(|u| u.entries.home_point)
        .map(|p| {
            let [dx, dy] = [0, 1].map(|i| f32::from_bits(p[i]) - f32::from_bits(home[i]));
            dx * dx + dy * dy
        })
}

/// Whether member `h`'s `move` goes to a place 200 or more from `home`.
fn home_order_far(state: &super::State, h: u32, home: [u32; 2]) -> bool {
    home_order_off(state, h, home).is_some_and(|d| d >= 40000.0)
}

/// Whether member `h`'s `move` goes to a place less than 200 from `home`.
fn home_order_near(state: &super::State, h: u32, home: [u32; 2]) -> bool {
    home_order_off(state, h, home).is_some_and(|d| d < 40000.0)
}

/// The group order of captain `key` on its way home, its last member counted:
/// its last order again (SPEC-0027; c-SEA-4: the Human captain at 222.000000,
/// 93698 .. 93705). Its agent walks on to the home; the members have the order,
/// so each keeps its walk and takes one record, held to its next order.
fn captain_home_repeated(state: &mut super::State, key: i32) {
    let Some(home) = captain_home(state, key) else {
        return;
    };
    let members = state
        .table
        .attack_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    // An order to a place 200 or more from the new one is another order: the group
    // gets it in full (SPEC-0027, "When a member gets the order in full"; c-SEA-4: the
    // Human attack captain at 261.000000, 106987 .. 107068, its home moved with a hall).
    // PROVISIONAL: decided for the whole group by any such member.
    if key >= ATTACK_CAPTAIN && members.iter().any(|&h| home_order_far(state, h, home)) {
        home_group_order(state, key, true, members);
        return;
    }
    // So do the members that joined since, on their way to the captain (c-SEA-4:
    // footmen 38799 and 38346 at 263.000000, the three others one record each).
    let joined = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    if key >= ATTACK_CAPTAIN
        && joined
            .iter()
            .any(|h| !members.contains(h) && state.captain_walkers.contains_key(h))
    {
        state.table.attack_members.insert(key, joined.clone());
        home_group_order(state, key, true, joined);
        return;
    }
    let tick = state.table.now;
    let speed = super::attack_agent_speed(state, key, home);
    if let Some(agent) = state.captain_agents.get(&key) {
        let min = [state.world_bounds[0], state.world_bounds[1]];
        let owner = agent.owner;
        let from = super::movement::absolute(agent.origin, min);
        super::follow::agent_order(state, key, owner, from, home, speed);
        super::follow::agent_quiet(state, key);
        if let Some(agent) = state.captain_agents.get_mut(&key) {
            agent.homeward = true;
        }
    }
    let helper = state.table.take(tick, "walk: search helper");
    let walk = state.table.take_n(tick, 2, "captain: agent walk");
    state.table.free(tick, helper, "walk: search helper");
    if let Some(old) = state.table.agent_walks.insert(key, walk) {
        state.table.agent_walks_gone.push((key, old));
    }
    let group = state.table.take(tick, "captain: home group");
    let next = super::movement::next_update_tick(state);
    state.table.late_frees.push((next, group));
    for h in state
        .table
        .attack_members
        .get(&key)
        .cloned()
        .unwrap_or_default()
    {
        let record = state.table.take(tick, "captain: home order");
        if let Some(e) = entries(state, h) {
            e.order.insert(0, record);
            e.home_record = Some(record);
        }
    }
}

/// The outer checks of the captains on their way home, at a whole second:
/// each member that left the outer range, with more than a tenth of the
/// members outside the inner one, gives the home order again to the members
/// that do not have it (SPEC-0027, "While the group walks home"; c-SEA-4:
/// ghoul 42830 and beetle 39552 at 192.000000). One on Cannibalize keeps it
/// waiting as one record, the new one in the old one's place (84860, 84861).
/// One on its way to the captain unit gets it in full, 14 records and a walk
/// (the Blood Mage at 207.000000, 89546 .. 89562).
/// PROVISIONAL: members with other orders are left as they are.
fn captain_strays(state: &mut super::State) {
    let tick = state.table.now;
    let going: Vec<i32> = state.captains_retreating.iter().copied().collect();
    for key in going {
        let inner = captain_inner(state, key);
        let near = captain_outer(state, key, inner);
        captain_outer_listed(state, key, inner);
        let seen = state
            .captain_outer_seen
            .insert(key, near.clone())
            .unwrap_or_default();
        let members = state
            .table
            .captain_members
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let outside = members.len() - captain_within(state, key, inner).len();
        if outside <= members.len() / 10 {
            continue;
        }
        let left = members
            .iter()
            .filter(|h| seen.contains(h) && !near.contains(h))
            .count();
        for _ in 0..left {
            for &h in &members {
                let eats = state
                    .unit(Some(h))
                    .and_then(|u| u.casting)
                    .is_some_and(|c| c.order_id == super::cast::CANNIBALIZE_ORDER);
                // Not one with timed life (c-SEA-4: beetle 39552 at 244.000000).
                let timed = state
                    .unit(Some(h))
                    .is_some_and(|u| super::cast::is_summon_type(state, u.type_id));
                if !eats && !timed && state.captain_walkers.contains_key(&h) {
                    captain_home_again(state, key, h);
                }
                if !eats {
                    continue;
                }
                let record = state.table.take(tick, "captain: home order");
                let old = entries(state, h).and_then(|e| {
                    let old = e.order.pop();
                    e.home_waiting = Some(record);
                    e.order.push(record);
                    old
                });
                if let Some(old) = old {
                    state.table.defer(old, "captain: home order");
                }
            }
        }
    }
}

/// At a whole second, after the other checks: the retreats that end and the
/// outer checks of the captains on their way home.
pub(super) fn captain_home_checks(state: &mut super::State, second: u32) {
    if f32::from_bits(second).fract() == 0.0 {
        // Only a member coming in ends one (c-SEA-4: the Orc captain, 485.8 from its home
        // with 5 of 5 inside at 312.0, still retreating at 312.643793).
        for key in std::mem::take(&mut state.table.captains_entered) {
            captain_retreats_end(state, Some(key), Some(second));
        }
        captain_strays(state);
    }
}

/// The attack captains' small range checks at a whole second: the units
/// within 487.5 of each one's agent; one with an enemy new to it re-orders
/// its group to attack-move to its point (SPEC-0027, "The small range
/// check"; c-SEA-4: the Undead attack captain at 170.0, creeps 35748 and
/// 40672 new in range).
/// PROVISIONAL: read for one captain out with its group.
pub(super) fn captain_small_checks(state: &mut super::State, second: u32) {
    // The defense captains make them too (SPEC-0027, "An enemy at the base"; c-SEA-4:
    // the Human one meeting troll 39976 at 255.000000), without members too, so what
    // they saw then is not new after one joins (the Orc one handed ghoul 42460 at
    // 279.000000, headhunter 40122 joining at 279.265167).
    // PROVISIONAL: what one finds without members is not used.
    let defense = state
        .captain_agents
        .keys()
        .copied()
        .filter(|k| *k < ATTACK_CAPTAIN && state.bases.contains_key(k));
    let keys: std::collections::BTreeSet<i32> = state
        .ai_attack_points
        .keys()
        .copied()
        .chain(defense)
        .collect();
    let min = [state.world_bounds[0], state.world_bounds[1]];
    // The outer checks of a whole second go captain by captain with these (c-SEA-4:
    // the Orc captain's 102978 .. 102981 before the Blood Mage's item order at
    // 250.000000).
    // PROVISIONAL: only for a member that left; the other checks come after all.
    let whole = f32::from_bits(second).fract() == 0.0;
    let mut outer: std::collections::VecDeque<i32> = state
        .table
        .captain_members
        .keys()
        .copied()
        .filter(|&k| whole && k >= ATTACK_CAPTAIN)
        .collect();
    for key in keys.into_iter().map(Some).chain([None]) {
        while let Some(o) = outer.pop_front_if(|o| key.is_none_or(|k| *o < k)) {
            captain_outer_left(state, o, second);
        }
        let Some(key) = key else {
            break;
        };
        // Half the inner check's range of 800 + 25 per member (SPEC-0027,
        // "Timers"; c-SEA-4: the Undead attack captain's 487.5 with 7, the
        // Human one's 450 with 4).
        // PROVISIONAL: what sets the small range is not read; 487.5 without
        // members.
        let n = state.table.captain_members.get(&key).map_or(0, |m| m.len());
        let small = if n == 0 && key >= ATTACK_CAPTAIN {
            487.5
        } else {
            (800.0 + 25.0 * n as f32) * 0.5
        };
        let Some(agent) = state.captain_agents.get(&key) else {
            continue;
        };
        let centre = super::movement::absolute(agent.place_at(second), min);
        let player = key.rem_euclid(ATTACK_CAPTAIN);
        let mut list = state.captain_small_seen.remove(&key).unwrap_or_default();
        let found: std::collections::BTreeSet<u32> = state
            .units
            .iter()
            .copied()
            .filter(|&h| in_check(state, h, centre.map(f32::from_bits), small))
            .collect();
        // Every 10 s it hands everything in range, known or not (SPEC-0027,
        // "Every 10 s the small check hands everything"; c-SEA-4: murloc
        // 36758 to the Human captain at 190.0).
        // So does the first one after its target or its next one is gone (c-SEA-4:
        // troll 39946 to the Human captain at 241.500000).
        let gone = state.table.captain_hands_all.remove(&key);
        let all = gone || f32::from_bits(second) % 10.0 == 0.0;
        // Its list is kept as those of the other checks (c-SEA-4: 36818 before 36788 at
        // 180.5, 35748 before 40672 at 170.0).
        let new = newly_found(state, centre.map(f32::from_bits), small, &list, &found);
        list_updated(&mut list, &new, &found);
        // Handed from the end of the list back, or the new ones alone, the last first.
        let handed: Vec<u32> = if all { &list } else { &new }
            .iter()
            .rev()
            .copied()
            .collect();
        state.captain_small_seen.insert(key, list);
        // The items newly in range (SPEC-0027, "Heroes take items").
        let items: std::collections::BTreeSet<u32> = state
            .objects
            .iter()
            .filter_map(|(&o, obj)| match obj {
                super::Object::Item(i) if i.carried_by.is_none() && i.life != 0 => {
                    let (dx, dy) = (
                        f32::from_bits(i.x) - f32::from_bits(centre[0]),
                        f32::from_bits(i.y) - f32::from_bits(centre[1]),
                    );
                    (dx * dx + dy * dy <= small * small).then_some(o)
                }
                _ => None,
            })
            .collect();
        let old_items = state
            .captain_small_items
            .insert(key, items.clone())
            .unwrap_or_default();
        // All of them with the units (c-SEA-4: item 41419 to the Human captain at
        // 241.5 and again at 250.0).
        let fresh_items: Vec<u32> = items
            .iter()
            .copied()
            .filter(|i| all || !old_items.contains(i))
            .collect();
        if n == 0 && key < ATTACK_CAPTAIN {
            continue;
        }
        // PROVISIONAL: not by a defense captain.
        if key >= ATTACK_CAPTAIN {
            for &item in &fresh_items {
                captain_item_handed(state, key, item, false);
            }
            captain_outer_items(state, key, n, centre, second, !fresh_items.is_empty());
        }
        // At 190.0 the Human captain is handed murlocs 36720, 36788, 36818 and
        // 36758, at 230.0 the Undead one trolls 40034, 39916 and 35710 (c-SEA-4).
        let halls = super::ai_town_halls(state, player);
        let fresh: Vec<u32> = handed
            .into_iter()
            .filter(|&h| {
                halls.contains(&h)
                    || state
                        .unit(Some(h))
                        .is_some_and(|u| super::movement::enemies(state, player, u.owner))
            })
            .collect();
        // Each one handed, by the steps of SPEC-0027 ("What the captain does
        // with each enemy a check hands it").
        for enemy in fresh {
            if halls.contains(&enemy) {
                captain_meets_hall(state, key, centre);
                continue;
            }
            // Not built: the test 00 of SPEC-0027, an enemy invisible to the player, as nmrm
            // 36371 with Shadowmeld at 266.000000 of c-SEA-4 (asleep, it is refused anyway).
            if all {
                state.table.attack_offered.remove(&(key, enemy));
            }
            captain_enemy_step(state, key, enemy, second);
        }
    }
}

/// An own town hall handed by the small check of captain `key`, standing at
/// `place`: away from its home, its home moves there, and it walks to that place
/// unless it has a target or a unit to attack (SPEC-0027, "An own town hall
/// moves the home"; c-SEA-4: the Human attack captain at 259.500000, hall
/// 43438). Its members keep their walks to the old home.
/// PROVISIONAL: the group step of a captain that is not on its way home is not
/// built, and `SetCaptainChanges` is taken as on.
fn captain_meets_hall(state: &mut super::State, key: i32, place: [u32; 2]) {
    let Some(home) = captain_home(state, key) else {
        return;
    };
    let (dx, dy) = (
        f32::from_bits(place[0]) - f32::from_bits(home[0]),
        f32::from_bits(place[1]) - f32::from_bits(home[1]),
    );
    if dx * dx + dy * dy <= AT_HOME_SQUARED {
        return;
    }
    if key < ATTACK_CAPTAIN {
        state.ai_captains.insert(key, place);
    } else {
        state.captain_homes.insert(key, place);
    }
    let alive = |t: &u32| state.unit(Some(*t)).is_some_and(|u| u.alive);
    let named = state.ai_attack_targets.get(&key).copied().flatten();
    if state.table.attack_targets.get(&key).is_some_and(alive) || named.as_ref().is_some_and(alive)
    {
        return;
    }
    let Some((owner, speed)) = state.captain_agents.get(&key).map(|a| (a.owner, a.speed)) else {
        return;
    };
    let tick = state.table.now;
    super::follow::agent_order(state, key, owner, place, place, speed);
    super::follow::agent_goal_here(state, key);
    super::follow::agent_quiet(state, key);
    if let Some(agent) = state.captain_agents.get_mut(&key) {
        agent.homeward = true;
    }
    let group = state.table.take(tick, "captain: home group");
    let walk = state.table.take_n(tick, 2, "captain: agent walk");
    state.table.free(tick, group, "captain: home group");
    if let Some(old) = state.table.agent_walks.insert(key, walk) {
        state.table.agent_walks_gone.push((key, old));
    }
}

/// Unit `h` changes its captain: a new member record, the old one going after
/// the event (c-SEA-4: footman 38520's 106522 for 94133 at 259.762299).
pub(super) fn member_record_renewed(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let record = state.table.take(tick, "AI assault: kept");
    let old = entries(state, h)
        .map(|e| std::mem::replace(&mut e.assault_kept, vec![record]))
        .unwrap_or_default();
    for o in old {
        state.table.defer(o, "AI assault: kept");
    }
}

/// Whom unit `h` attacks: its attack's target, else that of its attack
/// order.
pub(super) fn attack_target_of(state: &super::State, h: u32) -> Option<u32> {
    let u = state.unit(Some(h))?;
    u.attack
        .map(|a| a.target)
        .or(match u.movement.map(|m| m.order) {
            Some(super::movement::Order::Attack { target }) => Some(target),
            _ => None,
        })
}

/// The attack captains' comparison of strengths at their 1.0 s timers, at whole
/// second `second` (SPEC-0027, "The weak group"; c-SEA-4: the Undead one weak at
/// 278.998169, 7.6054 to 12.7947).
/// A member hero that is an image does not keep the mark away (c-SEA-4: copy 40483 with
/// 238.2 of 550 life at 306.0, the Orc captain weak and gone home at 306.284697).
/// PROVISIONAL: a unit's size is not added to the range.
pub(super) fn captain_groups_weighed(state: &mut super::State, second: u32) {
    const RANGE: f32 = 1200.0;
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let captains: Vec<(i32, [u32; 2])> = state
        .captain_agents
        .iter()
        .filter(|(k, _)| **k >= ATTACK_CAPTAIN)
        .map(|(&k, a)| (k, super::movement::absolute(a.place_at(second), min)))
        .collect();
    let before = state.captain_second.replace(second);
    for (key, at) in captains {
        let player = key - ATTACK_CAPTAIN;
        let fights = [&state.table.attack_targets, &state.table.attack_next]
            .iter()
            .filter_map(|held| held.get(&key))
            .any(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
        if !fights {
            state.captains_weak.remove(&key);
            continue;
        }
        let (mut own, mut enemy, mut heroes) = (0.0f32, 0.0f32, 0.0f32);
        for (&h, object) in &state.objects {
            let super::Object::Unit(u) = object else {
                continue;
            };
            let max = f32::from_bits(u.life.max);
            if !u.alive || u.hidden || u.illusion.is_some() || max <= 0.0 {
                continue;
            }
            let near = super::movement::position_at_order(state, h).is_some_and(|p| {
                let (dx, dy) = (
                    f32::from_bits(p[0]) - f32::from_bits(at[0]),
                    f32::from_bits(p[1]) - f32::from_bits(at[1]),
                );
                dx * dx + dy * dy <= RANGE * RANGE
            });
            if !near {
                continue;
            }
            let hero = crate::data::is_hero(u.type_id).then_some(u.level as i32);
            let level = hero
                .or_else(|| state.data.units.get(&u.type_id).map(|d| d.level))
                .unwrap_or(0);
            let worth = level as f32 * (f32::from_bits(u.life.value()) / max);
            let friend = u.owner == player || state.setup.is_ally(player, u.owner);
            match (hero.is_some(), friend) {
                (true, true) => heroes += worth,
                (true, false) => heroes -= worth,
                (false, true) => own += worth,
                (false, false) if u.owner >= 12 => enemy += 0.9 * worth,
                (false, false) => enemy += worth,
            }
        }
        let healthy_hero = || {
            state
                .table
                .captain_members
                .get(&key)
                .into_iter()
                .flatten()
                .any(|&h| {
                    state.unit(Some(h)).is_some_and(|u| {
                        u.alive
                            && u.illusion.is_none()
                            && crate::data::is_hero(u.type_id)
                            && f32::from_bits(u.life.value()) > 0.4 * f32::from_bits(u.life.max)
                    })
                })
        };
        let weak = own <= 0.6 * enemy || heroes < 0.0 && own <= 1.5 * enemy && !healthy_hero();
        if weak {
            state.captains_weak.insert(key);
        } else {
            state.captains_weak.remove(&key);
        }
    }
    state.captain_second = before;
}

/// Attack captain `key`, told of an enemy by a member at queue time `at`, with its
/// group marked weak: with `SetGroupsFlee` on and away from its home it forgets its
/// targets and goes home with its members (SPEC-0027, "The weak group"; c-SEA-4: the
/// Undead one at 279.605042, 113135 .. 113222). Whether it does.
pub(super) fn captain_flees(state: &mut super::State, key: i32, at: u32) -> bool {
    let player = key - ATTACK_CAPTAIN;
    if key < ATTACK_CAPTAIN
        || !state.captains_weak.contains(&key)
        || !state.groups_flee.contains(&player)
    {
        return false;
    }
    // One on its way home already does nothing (c-SEA-4: the Orc one at copy 40483's hit of
    // 306.329693).
    if state.captains_retreating.contains(&key) {
        return false;
    }
    // The captain and its members stop at the tick's clock, as a unit moving away from
    // a hit does (c-SEA-4: ghoul 42460 at (9116.189, 8363.848), four ticks after its
    // update of 279.585144).
    let at = if state.impact_now {
        at
    } else {
        state.move_clock
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let (Some(home), Some((owner, from))) = (
        captain_home(state, key),
        state
            .captain_agents
            .get(&key)
            .map(|a| (a.owner, super::movement::absolute(a.place_at(at), min))),
    ) else {
        return false;
    };
    let (dx, dy) = (
        f32::from_bits(from[0]) - f32::from_bits(home[0]),
        f32::from_bits(from[1]) - f32::from_bits(home[1]),
    );
    if dx * dx + dy * dy <= AT_HOME_SQUARED {
        return false;
    }
    state.table.attack_targets.remove(&key);
    state.table.attack_next.remove(&key);
    state.ai_attack_targets.remove(&key);
    state.ai_attack_held.remove(&key);
    state.table.captain_hands_all.remove(&key);
    state.captains_retreating.insert(key);
    let inner = captain_inner(state, key);
    let near = captain_outer(state, key, inner);
    captain_outer_listed(state, key, inner);
    state.captain_outer_seen.insert(key, near);
    super::follow::agent_order(state, key, owner, from, home, CAPTAIN_HOME_SPEED.to_bits());
    super::follow::agent_home(state, key);
    let old = captain_agent_walk(state, key);
    if !old.is_empty() {
        state.table.agent_walks_gone.push((key, old));
    }
    for h in state
        .table
        .attack_members
        .get(&key)
        .cloned()
        .unwrap_or_default()
    {
        // A summon keeps its order and its target (c-SEA-4: beetle 39552), an image as well
        // (40483 at 306.284697).
        // PROVISIONAL: a member casting keeps its order too.
        // Nor does the one that moves away from the hit of this very call take the order:
        // it goes on to its own place (43647 to (8993.57, 8493.04) at 308.684458 and to
        // (9614.49, 7767.02) at 309.689289).
        let away = state.table.fled_at == Some((h, state.ticks));
        let goes = !away
            && state.unit(Some(h)).is_some_and(|u| {
                u.alive
                    && u.casting.is_none()
                    && u.illusion.is_none()
                    && !super::cast::is_summon_type(state, u.type_id)
            });
        if goes {
            super::movement::attack_given_up(state, h);
            captain_member_sent(state, key, h, at, true, home, true);
        }
    }
    true
}

/// What attack captain `key` does with `enemy` handed by a check or by a
/// member's call for help (SPEC-0027, "What the captain does with each
/// enemy a check hands it"); whether its target switched (step 1a).
pub(super) fn captain_enemy_step(
    state: &mut super::State,
    key: i32,
    enemy: u32,
    second: u32,
) -> bool {
    let alive = |state: &super::State, t: Option<u32>| {
        t.is_some_and(|t| state.unit(Some(t)).is_some_and(|u| u.alive))
    };
    // 0: a captain on its way home does nothing; 0a: nor does one with a creep
    // asleep that its walk does not go to: the enemy its AI keeps, else the unit its
    // script named (c-SEA-4: trolls 39976 and 39946 at 234.000000, nmrr 36439 at
    // 266.000000, beetle 39552 kept since 260.873474).
    if state.captains_retreating.contains(&key) {
        return false;
    }
    let creep = state.unit(Some(enemy)).is_some_and(|u| u.owner >= 12);
    let goes_to = super::base::kept_by(state, key.rem_euclid(ATTACK_CAPTAIN))
        .or_else(|| state.ai_attack_targets.get(&key).copied().flatten());
    if creep && super::creeps::sleeping(state, enemy) && goes_to != Some(enemy) {
        return false;
    }
    // A defense captain's may be the one it took from its AI (c-SEA-4: the Orc one on
    // beetle 39552 from 260.873474 on).
    let target = state
        .table
        .attack_targets
        .get(&key)
        .copied()
        .or_else(|| super::base::target_of(state, key));
    let next = state.table.attack_next.get(&key).copied();
    if target == Some(enemy) && alive(state, target) {
        return false;
    }
    // 1a: a target that cannot attack gives way to any enemy, another one to a nearer
    // enemy that can (c-SEA-4: murloc 36818 at 181.102432, 413 against 36720's 654).
    if alive(state, target)
        && let Some(t) = target
        && let Some(agent) = state.captain_agents.get(&key)
    {
        let min = [state.world_bounds[0], state.world_bounds[1]];
        let point = super::movement::absolute(
            state
                .captain_second
                .map_or(agent.origin, |s| agent.place_at(s)),
            min,
        );
        let far = |state: &super::State, h: u32| {
            super::movement::position_at_order(state, h).map_or(f32::INFINITY, |at| {
                let (dx, dy) = (
                    f32::from_bits(at[0]) - f32::from_bits(point[0]),
                    f32::from_bits(at[1]) - f32::from_bits(point[1]),
                );
                dx * dx + dy * dy
            })
        };
        // Their orders and targets play no part (c-SEA-4: burrow 41919, just empty, to
        // peon 42416 and he to the nearer 41863, not to 42019 and 42626, at 271.000000;
        // hero 43647 at 401.9 to peons 42626, 42416 and 42556 at 277.000000).
        let can = |state: &super::State, h: u32| {
            state.arriving != Some(h)
                && !super::burrow::is_unarmed(state, h)
                && state.unit(Some(h)).is_some_and(|u| {
                    !u.attack_removed
                        && state
                            .data
                            .units
                            .get(&u.type_id)
                            .is_some_and(|d| d.weapon.is_some())
                })
        };
        if !can(state, t) || can(state, enemy) && far(state, enemy) < far(state, t) {
            state.table.attack_targets.insert(key, enemy);
            super::base::target_changed(state, key);
            // The old target becomes the next one (SPEC-0027; c-SEA-4: 36720
            // next at 181.102432).
            state.table.attack_next.insert(key, t);
            members_told(state, key, second);
            if captain_near(state, key) {
                captain_retargeted(state, key);
            } else {
                captain_group_step(state, key, &mut Vec::new());
            }
            return true;
        }
    }
    if next == Some(enemy) {
        return false;
    }
    if !state.table.attack_members.contains_key(&key) && target.is_some() {
        return false;
    }
    if !alive(state, target) {
        // A group on its way to its captain, or to the unit its script named, is
        // ordered in formation (SPEC-0027, "The small range check"; c-SEA-4:
        // the Undead one onto troll 35710 at 217.500000); one that walks in
        // formation already takes the enemy at once.
        // So is one all of whose members are far from the enemy (the Orc one, 6000
        // from beetle 39552, at 268.500000).
        // PROVISIONAL: which of the two comes is concluded from the cases read.
        let walking = state.clusters.iter().any(|c| {
            c.members
                .iter()
                .any(|&h| captain_key(state, h) == Some(key))
                && c.members.iter().any(|&h| in_offer_range(state, h, enemy))
        });
        if walking {
            attack_move_reorder(state, key, enemy, second);
        } else {
            attack_formation(state, key, enemy, second);
        }
        if !(creep && super::creeps::sleeping(state, enemy)) {
            members_told(state, key, second);
        }
    } else if !alive(state, next) {
        // The next target (SPEC-0027, "The next target"; c-SEA-4: 40672 at
        // 170.0, 36788 at 180.5).
        state.table.attack_next.insert(key, enemy);
    } else {
        members_told(state, key, second);
        captain_offers_enemy(state, key, enemy);
    }
    false
}

/// The queue time of a captain's step made now.
fn step_time(state: &super::State) -> u32 {
    state
        .event_time
        .or(state.captain_second)
        .unwrap_or_else(|| state.timers.time())
}

/// Attack captain `key` tells its members of an enemy at queue time `at`, taken or
/// not (SPEC-0025, "Alerted"; c-SEA-4: the Orc group at 268.5, told of 39552, 43414,
/// 42894 and 43213).
fn members_told(state: &mut super::State, key: i32, at: u32) {
    for h in state
        .table
        .attack_members
        .get(&key)
        .cloned()
        .unwrap_or_default()
    {
        super::movement::alert(state, h, at);
    }
}

/// Whether captain `key`'s agent stands within 200 of its target, with the
/// target's collision size added: the group step then has its members first
/// and its agent's walk last (SPEC-0027, "The group step: walk first or
/// members first"; c-SEA-4: 190.248413, 84362 .. 84369).
fn captain_near(state: &super::State, key: i32) -> bool {
    state
        .table
        .attack_targets
        .get(&key)
        .is_some_and(|&t| agent_near(state, key, t))
}

/// The same with unit `unit`.
fn agent_near(state: &super::State, key: i32, unit: u32) -> bool {
    let (Some(agent), Some(t)) = (state.captain_agents.get(&key), state.unit(Some(unit))) else {
        return false;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let at = super::movement::absolute(agent.origin, min).map(f32::from_bits);
    let (dx, dy) = (f32::from_bits(t.x) - at[0], f32::from_bits(t.y) - at[1]);
    let size = state
        .data
        .units
        .get(&t.type_id)
        .map_or(0.0, |d| f32::from_bits(d.collision));
    let reach = 200.0 + size;
    dx * dx + dy * dy <= reach * reach
}

/// The members of attack captain `key`'s group with no unit to attack
/// whose order is not the group's current attack (moving away, on the AI
/// move to the captain, held by an Ensnare on an older point): a re-order
/// gives them the attack again in full (SPEC-0027; c-SEA-4: 43329 and
/// 42460 at 183.108261, footmen 43219 and 41519 at 183.352753). So does one
/// whose attack goes to a place far from `goal` (c-SEA-4: ghoul 42830, held by an
/// Ensnare with no target, 312 at both steps of 230.000000; footman 41519, held
/// too, keeps its order at 66 .. 189 at the steps of 190.0 .. 191.6; ghoul 42460 gets
/// none at 141 at 177.569778 and one at 242 at 183.108261, beetle 39552 none
/// at 116).
/// PROVISIONAL: the limit is not read, taken as that of `captain_near`.
fn off_attack(state: &super::State, key: i32, target: u32, goal: [u32; 2]) -> Vec<u32> {
    let point = state.ai_attack_points.get(&key).copied();
    let size = state
        .unit(Some(target))
        .and_then(|u| state.data.units.get(&u.type_id))
        .map_or(0.0, |d| f32::from_bits(d.collision));
    let far = |at: [u32; 2]| {
        let (dx, dy) = (
            f32::from_bits(at[0]) - f32::from_bits(goal[0]),
            f32::from_bits(at[1]) - f32::from_bits(goal[1]),
        );
        let reach = 200.0 + size;
        dx * dx + dy * dy > reach * reach
    };
    state
        .table
        .attack_members
        .get(&key)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|&h| {
            state.unit(Some(h)).is_some_and(|u| {
                u.alive
                    && u.attack.is_none()
                    && u.casting.is_none()
                    && u.movement
                        .is_none_or(|m| !matches!(m.order, super::movement::Order::Attack { .. }))
                    && (u.entries.flee_order
                        // Sent to an item too (c-SEA-4: the Blood Mage at
                        // 241.500000, 100754 .. 100769).
                        || u.entries.captain_item.is_some()
                        || u.attack_move.map_or(u.entries.group_point != point, |a| {
                            // One on its attack walk keeps it, wherever it goes
                            // (c-SEA-4: 42460, 39552 and 43213 at 276.575653).
                            super::attack::held(state, h) && far(a.point)
                        }))
            })
        })
        .collect()
}

/// Attack captain `key` changes its target (step 5's hero part) while
/// members are off its attack (SPEC-0027; c-SEA-4: the Human captain onto
/// murloc 36720 at 183.352753, 81531 .. 81586): a movement group; a walk
/// helper; each member in turn, one off the attack first given the attack
/// to the new target's place in full (order target, a task action, five
/// kept, six transients; the group's cluster and path after the last of
/// them), then its record; then their acquisitions of the target (four
/// records and a walk), one on another target switching (two and a walk);
/// last the agent's walk. At the end of the tick each full order's old
/// records and transients, the arrival records replaced, the
/// acquisitions' transients and a switch's old target object go.
/// A member on another target switches only by its rating of the two
/// (SPEC-0048; c-SEA-4: none at 190.248413).
/// PROVISIONAL: read on this one re-order; the frees of the kept ones are
/// not built.
fn captain_retargeted(state: &mut super::State, key: i32) {
    captain_step(state, key, true, Vec::new());
}

/// Record `e` of a captain's step goes `later` ticks after the next update; a
/// walk at its place among the walks freed there, the newest first. A check
/// before the update of its own tick has that one as its next (c-SEA-4: the
/// Undead step of 230.000000, its walks freed at 230.000748).
fn captain_late(state: &mut super::State, e: u32, walk: bool, later: u64) {
    let coming = captain_before_update(state);
    if walk {
        state.table.cluster_walks.push(e);
    }
    if !coming {
        let next = super::movement::next_update_tick(state);
        let made = state.table.creation_of(e);
        let older = walk.then(|| {
            state.table.late_frees.iter().position(|&(t, o)| {
                t == next + later
                    && state.table.cluster_walks.contains(&o)
                    && state.table.creation_of(o) < made
            })
        });
        // (109011, 109010 of the agent, then 108955, 108954 of 38423 at 275.207703.)
        let at = older.flatten().unwrap_or(state.table.late_frees.len());
        state.table.late_frees.insert(at, (next + later, e));
    } else if later > 0 {
        state.table.late_frees.push((state.ticks + later, e));
    } else {
        state.late_due.push(e);
        late_due_sorted(state);
    }
}

/// Whether a captain's check of a whole or half second runs now with the update
/// of its tick still to come.
pub(super) fn captain_before_update(state: &super::State) -> bool {
    state.captain_second.is_some() && super::movement::coming_update_time(state).is_some()
}

/// The group step of attack captain `key` on its target: `near`, the members
/// first and the agent's walk last (`captain_retargeted`), else the agent's
/// walk first (`captain_group_step`).
fn captain_step(state: &mut super::State, key: i32, near: bool, end_frees: Vec<u32>) {
    captain_step_after(state, key, near, end_frees, &AfterDeath::default());
}

/// The members of an attack captain at its target's death (SPEC-0027, "The
/// target dies").
#[derive(Default)]
struct AfterDeath {
    /// Given the attack anew: they take the new target with a record only.
    again: Vec<u32>,
    /// Without an order: they get it in full.
    stopped: Vec<u32>,
    /// On their own order again, their attack over before the captain was told:
    /// they take the new target, their record replaced as the others'.
    walking: Vec<u32>,
    /// The same in their backswing: they take nothing.
    swinging: Vec<u32>,
    /// The dead target itself, the enemy the AI keeps: the agent goes to its place
    /// and follows nothing (c-SEA-4: troll 39946 at 249.939285).
    gone: Option<u32>,
    /// Where the dead target stood.
    at: [u32; 2],
}

/// The group step of attack captain `key` (`captain_step`) after its target's
/// death.
fn captain_step_after(
    state: &mut super::State,
    key: i32,
    near: bool,
    end_frees: Vec<u32>,
    dead: &AfterDeath,
) {
    let AfterDeath {
        again,
        stopped,
        walking,
        swinging,
        gone,
        at,
    } = dead;
    // The backswing of one stopped goes on under its new order (c-SEA-4: beetle
    // 39552 at 232.360840, its backswing's end and new walk at 232.500549).
    let swings: Vec<(u32, super::attack::Attacking)> = stopped
        .iter()
        .filter_map(|&h| {
            let a = state.unit(Some(h))?.attack?;
            a.resume.is_some_and(|r| r > state.ticks).then_some((h, a))
        })
        .collect();
    for &h in stopped {
        if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
            u.attack = None;
        }
    }
    let tick = state.table.now;
    let Some(new) = state.table.attack_targets.get(&key).copied() else {
        return;
    };
    let Some(point) = super::movement::position_at_order(state, new) else {
        return;
    };
    // The captain offers its target to every member at each step on it (c-SEA-4: the Orc
    // group's 42894 at 295.264343, the Undead one's 43647 at 297.995270).
    let told_at = step_time(state);
    members_told(state, key, told_at);
    // One casting, or eating a corpse, is left out: no record and no order
    // (c-SEA-4: ghoul 42460 at 253.392105, 254.429947 and 254.998764).
    // PROVISIONAL: one still on its way to the cast is not.
    let casts = |h: u32| {
        state
            .unit(Some(h))
            .and_then(|u| u.casting)
            .is_some_and(|c| c.effect_at.is_some())
    };
    let members: Vec<u32> = state
        .table
        .attack_members
        .get(&key)
        .into_iter()
        .flatten()
        .copied()
        // Nor has a dead one a record (c-SEA-4: beetle 43808 at 271.000000).
        .filter(|&h| !casts(h) && state.unit(Some(h)).is_some_and(|u| u.alive))
        .collect();
    let gone = gone.and_then(|d| super::movement::position_at_order(state, d));
    let goal = gone.unwrap_or(point);
    let held_before = state.table.captain_group_late.contains_key(&key)
        && members.iter().any(|&m| holds_group_walk(state, key, m));
    let off = off_attack(state, key, new, point);
    let full: Vec<u32> = members
        .iter()
        .copied()
        .filter(|h| {
            stopped.contains(h)
                || (off.contains(h) && ![again, walking, swinging].iter().any(|l| l.contains(h)))
        })
        .collect();
    // One an Ensnare holds is not in the group: it gets its order with a walk of
    // its own (c-SEA-4: ghoul 42830 at 230.000000, 95950 .. 95965).
    let alone: Vec<u32> = full
        .iter()
        .copied()
        .filter(|&h| super::attack::held(state, h))
        .collect();
    let grouped = full.len() > alone.len();
    // Those too far to take the target walk there in formation (c-SEA-4: ghouls
    // 42830, 43414 and 42894 at 254.429947, no search of their own to
    // 254.998764).
    // PROVISIONAL: read on this one, none of the group near.
    let far: Vec<u32> = full
        .iter()
        .copied()
        .filter(|h| !alone.contains(h) && !in_offer_range(state, *h, new))
        .collect();
    let formed = grouped && far.len() + alone.len() == full.len();
    // With some near and some far the request splits by the cost of the ways, a walk for
    // each cluster; the far ones keep theirs (SPEC-0025, "Clusters"; c-SEA-4: 37960, then
    // 43593, 43590 and 38455 at 275.197754).
    // PROVISIONAL: the limit of a request with nobody in the captain's inner range.
    let parts: Vec<Vec<u32>> = if !formed && !far.is_empty() {
        let request: Vec<u32> = full
            .iter()
            .copied()
            .filter(|h| !alone.contains(h))
            .collect();
        super::movement::walk_clusters(state, &request, (40, 60))
    } else {
        Vec::new()
    };
    let split = parts.len() > 1;
    let stays = |part: &Vec<u32>| part.iter().all(|h| far.contains(h));
    // The group goes ahead of the agent's old walk (c-SEA-4: 80428, 80400,
    // 80399 at 181.132370).
    let group_at = state.table.late_frees.len();
    if !near {
        captain_step_agent(state, key, goal);
        let before = captain_agent_walk(state, key);
        let pair = state.table.attack_pairs.remove(&key).unwrap_or_default();
        // With one given up by an order of the same moment it goes among those (c-SEA-4:
        // 112313, 112312, then 112303 .. 112097 at 277.008423).
        let among = state.table.agent_walks_gone.iter().any(|(k, _)| *k == key);
        let before = if among && !before.is_empty() {
            state.table.agent_walks_gone.push((key, before));
            Vec::new()
        } else {
            before
        };
        for e in before.into_iter().rev().chain(pair.into_iter().rev()) {
            captain_late(state, e, true, 0);
        }
    }
    let group = state.table.take(tick, "captain: movement group");
    let helper = (!full.is_empty()).then(|| state.table.take(tick, "walk: search helper"));
    if !grouped {
        // With no walk of the group it goes at the next update (c-SEA-4:
        // 84362 at 190.278351, 95976 at 230.000748).
        if captain_before_update(state) {
            captain_late(state, group, false, 0);
        } else {
            let next = super::movement::next_update_tick(state);
            // Ahead of the walks told to go there by an order just before as well
            // (c-SEA-4: the Orc 109004, then 109003, 109002, 108904, 108903 at
            // 268.517181).
            let walks = &state.table.cluster_walks;
            let frees = &state.table.late_frees;
            // And ahead of the group of a step just before (c-SEA-4: 109869, 109844 of
            // the Undead captain's two steps of 271.000000).
            let groups = &state.table.step_groups;
            let first = frees
                .iter()
                .position(|&(t, e)| t == next && (walks.contains(&e) || groups.contains(&e)));
            let at = first.map_or(group_at, |i| i.min(group_at));
            state.table.late_frees.insert(at, (next, group));
            let told: std::collections::BTreeSet<u32> =
                state.table.late_frees.iter().map(|&(_, e)| e).collect();
            state.table.step_groups.retain(|e| told.contains(e));
            state.table.step_groups.push(group);
        }
    }
    let last_full = full.last().copied();
    let mut fresh = Vec::new();
    let mut frees = end_frees;
    let before_update = captain_before_update(state);
    // Those told at the death had their orders before this step, so they check before one
    // given a full order in it (c-SEA-4: ghoul 42830 ahead of beetle 39552 at 276.575653).
    let told_before: Vec<(u32, u64)> = members
        .iter()
        .filter(|h| again.contains(h))
        .map(|&h| {
            state.acquire_starts += 1;
            (h, state.acquire_starts)
        })
        .collect();
    for &h in &members {
        let solo = alone.contains(&h);
        if full.contains(&h) {
            let order_target = state.table.take(tick, "captain: full order target");
            let first = state.table.take(tick, "captain: full order");
            let kept = state.table.take_n(tick, 5, "captain: full order kept");
            let transient =
                state
                    .table
                    .take_n(tick, if solo { 5 } else { 6 }, "captain: full order");
            // A walking one stops at the order (c-SEA-4: footman 43219 at
            // 183.352753, no step at its update of 183.382690).
            let clock = super::movement::order_clock(state);
            super::movement::halt_at(state, h, clock);
            super::movement::captain_attack_point(state, h, point);
            // (c-SEA-4: ghouls 42830, 43414 and 42894, ordered at 254.429947,
            // answering beetle 39552's call at 261.975891.)
            if gone.is_none()
                && let Some(e) = entries(state, h)
            {
                e.target_attack = true;
            }
            if solo {
                walk_made_at_order(state, h);
            }
            if before_update {
                super::movement::ordered_before_update(state, h);
            }
            if Some(h) == last_full && !solo && split {
                let mut left = Vec::new();
                for part in &parts {
                    let walk = state.table.take_n(tick, 2, "captain: group walk");
                    if stays(part) {
                        for &w in &walk {
                            let made = state.table.creation_of(w);
                            state.table.formed_walks.insert(made);
                        }
                        if let Some(en) = part.last().and_then(|&m| entries(state, m)) {
                            en.captain_walk = walk.iter().rev().copied().collect();
                        }
                    } else {
                        left.extend(walk.into_iter().rev());
                    }
                }
                if let Some(helper) = helper {
                    state.table.free(tick, helper, "walk: search helper");
                }
                let next = if before_update {
                    state.ticks
                } else {
                    super::movement::next_update_tick(state)
                };
                if before_update {
                    state.table.late_frees.insert(group_at, (next, group));
                    for e in left {
                        captain_late(state, e, true, 0);
                    }
                } else {
                    // The group, then these, ahead of the walks told to go before
                    // (111360, 111419, 111418, then the stand-in's 111252 at 275.207703).
                    let walks = &state.table.cluster_walks;
                    let first = state
                        .table
                        .late_frees
                        .iter()
                        .position(|&(t, e)| t == next && walks.contains(&e));
                    let at = first.map_or(group_at, |i| i.min(group_at));
                    state.table.cluster_walks.extend(&left);
                    let gone = std::iter::once(group).chain(left).map(|e| (next, e));
                    state.table.late_frees.splice(at..at, gone);
                }
            } else if Some(h) == last_full && !solo {
                let walk = state.table.take_n(tick, 2, "captain: group walk");
                if let Some(helper) = helper {
                    state.table.free(tick, helper, "walk: search helper");
                }
                // At the member's next update, at its place among the walks given
                // up (c-SEA-4: 81561, 81560 at 183.382690; 84758, 84757 at
                // 191.630539 after its newer 84769, 84768).
                let next = state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .map(|m| m.next_update)
                    .filter(|&t| t > state.ticks && t != u64::MAX)
                    .unwrap_or_else(|| super::movement::next_update_after(state.ticks));
                let given = state.orders_given;
                if formed {
                    // The group keeps it.
                    let made = state.table.creation_of(walk[0]);
                    let made = made.max(state.table.creation_of(walk[1]));
                    state.table.formed_walks.insert(made);
                    let made = state.table.creation_of(walk[0]);
                    state.table.formed_walks.insert(made);
                    if let Some(en) = entries(state, h) {
                        en.captain_walk = walk.iter().rev().copied().collect();
                    }
                } else if before_update {
                    for &e in walk.iter().rev() {
                        captain_late(state, e, true, 0);
                    }
                } else {
                    for &e in &walk {
                        state.table.walk_key.insert(e, given);
                    }
                    if let Some(en) = entries(state, h) {
                        en.stale.extend(walk.iter().rev().map(|&w| (tick, w)));
                    }
                }
                // The group goes an update after the walk (c-SEA-4: 81531 at
                // 183.412628).
                // PROVISIONAL: read on this one.
                // With that walk kept, at the update (c-SEA-4: 104430 at
                // 254.449905).
                let next = if before_update { state.ticks } else { next };
                let next = if formed { next } else { next + 6 };
                state.table.late_frees.insert(group_at, (next, group));
            }
            let old = entries(state, h)
                .map(|e| {
                    let mut was_flee = std::mem::take(&mut e.flee_order);
                    let mut order = std::mem::take(&mut e.order);
                    // An order on an item goes like a move away: what waits behind
                    // it, its kept parts from the last, its target (c-SEA-4: the
                    // Blood Mage's 100743, 100734 .. 100730, 100728 at 241.500092).
                    if let Some((target, waiting)) = e.captain_item.take() {
                        order = std::iter::once(target)
                            .chain(order.into_iter().rev())
                            .chain(waiting)
                            .collect();
                        was_flee = true;
                    }
                    e.order = std::iter::once(order_target).chain(kept).collect();
                    e.group_point = Some(point);
                    (was_flee, order)
                })
                .unwrap_or_default();
            // The record of an earlier step of one on the attack (c-SEA-4: 93683
            // of ghoul 42830 before its 95951).
            if solo
                && let Some(record) = entries(state, h).and_then(|e| {
                    (!e.captain_cleanup.is_empty()).then(|| e.captain_cleanup.remove(0))
                })
            {
                frees.push(record);
            }
            // A move away's record first, then the order's, its kept ones
            // from the last and its target (c-SEA-4: 43219's 81443, 81534,
            // 81433 .. 81428, 81426).
            let (was_flee, order) = old;
            match (was_flee, order.as_slice()) {
                (true, [t, k @ .., r]) => {
                    frees.push(*r);
                    frees.push(first);
                    frees.extend(k.iter().rev());
                    frees.push(*t);
                }
                _ => {
                    frees.push(first);
                    if !solo {
                        // The newest first; an AI's own order is kept that way
                        // round already (c-SEA-4: 104417 .. 104411 of ghoul
                        // 42830, joined at 254.429947).
                        let made = |e: Option<&u32>| e.map(|&e| state.table.creation_of(e));
                        if made(order.first()) > made(order.last()) {
                            frees.extend(order.iter());
                        } else {
                            frees.extend(order.iter().rev());
                        }
                    }
                }
            }
            // The order of its Ensnare, from the last, then what it had before; that
            // order's walk at the next update (c-SEA-4: 95398 .. 95394, 92294,
            // and 95406, 95405 of ghoul 42830).
            if solo {
                let (kept, walk) = entries(state, h)
                    .filter(|e| e.ensnare.len() >= 16)
                    .map(|e| {
                        let walk: Vec<u32> = e.ensnare.drain(14..16).collect();
                        (e.ensnare.drain(9..14).collect::<Vec<u32>>(), walk)
                    })
                    .unwrap_or_default();
                frees.extend(kept.iter().rev());
                // Its order before that (c-SEA-4: footman 38520's 102824 .. 102820,
                // then 102364 at 249.939377).
                if !was_flee {
                    frees.extend(order.iter().rev());
                }
                let rest = entries(state, h)
                    .map(|e| std::mem::take(&mut e.captain_cleanup))
                    .unwrap_or_default();
                frees.extend(rest);
                for e in walk.into_iter().rev() {
                    captain_late(state, e, true, 0);
                }
            }
            frees.extend(transient.iter().rev());
        }
        let e = state.table.take(tick, "captain: member record");
        // Freed in the order of the members (c-SEA-4: beetle 39552's 93682 after
        // ghoul 42460's old order at 230.000092).
        if again.contains(&h) {
            // Before what its new order keeps.
            if let Some(en) = entries(state, h) {
                en.captain_cleanup.insert(0, e);
            }
        } else if !full.contains(&h)
            && let Some(old) = entries(state, h).and_then(|en| en.captain_cleanup.first_mut())
        {
            frees.push(std::mem::replace(old, e));
            // Then what its Ensnare's end kept (c-SEA-4: beetle 39552's 96318
            // after its 96194 at 231.717270).
            // PROVISIONAL: a full order's place for it is not read.
            frees.extend(entries(state, h).and_then(|en| en.ensnare_kept.take()));
        } else {
            fresh.push((h, e));
        }
        if let Some(en) = entries(state, h) {
            en.group_point = Some(point);
        }
        if Some(h) == last_full && solo {
            if grouped {
                // The walk of the group's others comes after its record
                // (c-SEA-4: 95966, 95967).
                for e in state
                    .table
                    .take_n(tick, 2, "captain: group walk")
                    .into_iter()
                    .rev()
                {
                    captain_late(state, e, true, 0);
                }
                let next = if before_update {
                    state.ticks
                } else {
                    super::movement::next_update_tick(state)
                };
                state.table.late_frees.insert(group_at, (next + 6, group));
            }
            if let Some(helper) = helper {
                state.table.free(tick, helper, "walk: search helper");
            }
        }
    }
    state.ai_attack_points.insert(key, point);
    if split {
        let first = if before_update {
            state.ticks
        } else {
            super::movement::next_update_tick(state)
        };
        for part in parts.iter().filter(|p| stays(p)) {
            super::movement::form_clusters_of(state, vec![part.clone()], point, first, true);
            for &h in part {
                if let Some(en) = entries(state, h) {
                    en.group_walk = true;
                }
            }
        }
    }
    if formed {
        let first = if before_update {
            state.ticks
        } else {
            super::movement::next_update_tick(state)
        };
        super::movement::form_clusters(state, &far, point, first);
        for &h in &far {
            if let Some(en) = entries(state, h) {
                en.group_walk = true;
            }
        }
    }
    let mut late = Vec::new();
    for (h, e) in fresh {
        if let Some(en) = entries(state, h) {
            // One on the attack counts as on its new point (c-SEA-4: footman
            // 41519 of 190.0 gets its record only at 190.248413).
            en.group_point = Some(point);
            if full.contains(&h) {
                en.captain_cleanup.insert(0, e);
            } else if let Some(first) = en.captain_cleanup.first_mut() {
                frees.push(std::mem::replace(first, e));
            } else {
                en.captain_cleanup.push(e);
            }
        }
    }
    // Nobody takes one its player does not see: they go on with their orders, to where
    // the dead one stood or here (SPEC-0027, "The target dies"; c-SEA-4: peon 42019 at
    // 276.565704).
    // PROVISIONAL: read at a target's death only.
    let died = [again, stopped, walking, swinging]
        .iter()
        .any(|l| !l.is_empty());
    let hidden = died && !super::fog::unit_visible(state, new, key % ATTACK_CAPTAIN);
    for &h in &members {
        let current = state.unit(Some(h)).and_then(|u| u.attack.map(|a| a.target));
        if hidden {
            if again.contains(&h) {
                // It stops where the order finds it (c-SEA-4: ghoul 43414 at (8416.025,
                // 7136.711) at 297.995270).
                let clock = super::movement::order_clock(state);
                super::movement::halt_at(state, h, clock);
                super::movement::captain_attack_point(state, h, *at);
                if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
                    u.attack = None;
                    if let Some(&(_, seq)) = told_before.iter().find(|t| t.0 == h) {
                        u.entries.order_check_seq = seq;
                    }
                }
            }
            if again.contains(&h) || full.contains(&h) || walking.contains(&h) {
                super::movement::captain_check_after(state, h);
            }
            continue;
        }
        if alone.contains(&h) {
            // Held, it takes only what it reaches.
            // PROVISIONAL: its taking then is not built.
        } else if full.contains(&h) && !in_offer_range(state, h, new) {
            // Too far it walks on its order alone (c-SEA-4: ghouls 42830, 43414
            // and 42894 at 254.429947, 42830 2434 from burrow 41919).
            super::movement::captain_check_after(state, h);
        } else if swinging.contains(&h) {
            // It refuses the offer (c-SEA-4: footman 42456 at 249.939285).
        } else if full.contains(&h) || again.contains(&h) || walking.contains(&h) {
            if let Some(&(_, a)) = swings.iter().find(|&&(s, _)| s == h)
                && let Some(super::Object::Unit(u)) = state.objects.get_mut(&h)
            {
                u.attack = Some(a);
            }
            super::movement::captain_target_retaken(state, h, point, Some(new));
            if before_update {
                super::movement::ordered_before_update(state, h);
            }
            // Its order's check comes 0.01 s later and may switch it (c-SEA-4:
            // footman 43219 at 191.610580, 84790 .. 84794).
            super::movement::captain_check_after(state, h);
            let parts = state.table.take_n(tick, 4, "captain: acquisition");
            walk_made_at_order(state, h);
            frees.push(parts[3]);
            if let Some(e) = entries(state, h) {
                e.captain_point = false;
                e.captain_tasks = parts[..3].to_vec();
            }
        } else if current
            .is_some_and(|c| c != new && super::movement::notice_takes(state, h, c, new))
            && state.unit(Some(h)).is_some_and(|u| u.casting.is_none())
        {
            // On another target it switches (c-SEA-4: footman 42667 from
            // 36788, 81579, 81580; its old object 80251 goes).
            super::movement::captain_target_retaken(state, h, point, Some(new));
            let a = state.table.take_n(tick, 2, "acquisition: extra object");
            walk_made_at_order(state, h);
            // The third task of its captain's order stands for the old target's object
            // (c-SEA-4: 107309, 107316, 107302 of the burrow at 271.000092).
            let old = entries(state, h).and_then(|e| {
                let task = (e.current.is_none() && e.captain_tasks.len() == 3)
                    .then(|| e.captain_tasks.pop())
                    .flatten();
                e.current.replace(a[0]).or(task)
            });
            late.extend(old);
            late.push(a[1]);
        } else if current.is_none()
            && attack_target_of(state, h)
                .is_some_and(|c| c != new && super::movement::notice_takes(state, h, c, new))
            && state
                .unit(Some(h))
                .is_some_and(|u| u.entries.captain_attack && u.casting.is_none())
        {
            // One still walking to another target too (c-SEA-4: ghoul 42830,
            // out of the call's radius, from 39916 to troll 35710 at 221.967453,
            // 93685 .. 93689; 93558, 93686 go last).
            late.extend(captain_member_switched(state, h, new, point));
        } else if offer_starts(state, h, new) {
            late.push(offer_started(state, h, new, point));
        }
    }
    // Those orders came before the group's step: the agent's walk is newer (c-SEA-4: the
    // Undead agent's search of 298.005219 ahead of ghoul 43414's, so with no hold).
    if hidden
        && !again.is_empty()
        && !near
        && let given = state.orders_given
        && let Some(agent) = state.captain_agents.get_mut(&key)
    {
        agent.given = given;
    }
    // The group record of the order whose last walks went here goes an update after them
    // (c-SEA-4: 117195 of 292.200134 at 298.064911, after ghoul 43329's 117256, 117255 and
    // the Crypt Lord's 117273, 117272; ghoul 38997 on the walk of a later order).
    if held_before
        && let list = state
            .table
            .captain_members
            .get(&key)
            .cloned()
            .unwrap_or_default()
        && !list
            .iter()
            .chain(&members)
            .any(|&m| holds_group_walk(state, key, m))
        && let Some((_, group)) = state.table.captain_group_late.remove(&key)
    {
        let next = super::movement::next_update_tick(state);
        state.table.late_frees.push((next + 6, group));
    }
    // Last the agent's walk to the target (c-SEA-4: 81584 .. 81586).
    if near {
        captain_step_agent(state, key, goal);
        // Its arrival posts no event: every member holds the attack already
        // (c-SEA-4: the Human agent passing its test at 183.412628 with no
        // record).
        // PROVISIONAL: the reason is a guess.
        super::follow::agent_quiet(state, key);
        super::follow::agent_chases(state, key, new);
        if gone.is_some() {
            super::follow::agent_follows_nothing(state, key);
        }
        let before = captain_agent_walk(state, key);
        // The walk of a group order given just before is its old one too (c-SEA-4:
        // the Orc 109003, 109002 of 268.5, two targets taken at that second).
        let pair = state.table.attack_pairs.remove(&key).unwrap_or_default();
        if !pair.is_empty() {
            let next = super::movement::next_update_tick(state);
            let at = state
                .table
                .late_frees
                .iter()
                .position(|&(t, e)| t == next && state.table.cluster_walks.contains(&e))
                .unwrap_or(state.table.late_frees.len());
            if before_update {
                for &e in pair.iter().rev() {
                    captain_late(state, e, true, 0);
                }
            } else {
                state.table.cluster_walks.extend(pair.iter().copied());
                let pair = pair.into_iter().rev().map(|e| (next, e));
                state.table.late_frees.splice(at..at, pair);
                // All the walks from there on the newest first (c-SEA-4: 109003, 109002,
                // 108904, 108903, 105393, 105392 at 268.517181).
                let mut rest = state.table.late_frees.split_off(at);
                let (mut walks, others): (Vec<_>, Vec<_>) = rest
                    .drain(..)
                    .partition(|&(t, e)| t == next && state.table.cluster_walks.contains(&e));
                walks.sort_by_key(|&(_, e)| std::cmp::Reverse(state.table.creation_of(e)));
                state
                    .table
                    .late_frees
                    .extend(walks.into_iter().chain(others));
            }
        }
        if before_update {
            for &e in before.iter().rev() {
                captain_late(state, e, true, 0);
            }
        } else if !before.is_empty() {
            state.table.agent_walks_gone.push((key, before));
        }
    }
    for e in frees.into_iter().chain(late) {
        state.table.defer(e, "captain: retarget");
    }
}

/// Captain `key`'s agent is sent to `goal`.
fn captain_step_agent(state: &mut super::State, key: i32, goal: [u32; 2]) {
    if let Some(agent) = state.captain_agents.get(&key) {
        let min = [state.world_bounds[0], state.world_bounds[1]];
        let (owner, speed) = (agent.owner, agent.speed);
        let from = super::movement::absolute(agent.origin, min);
        super::follow::agent_order(state, key, owner, from, goal, speed);
    }
}

/// The walk of captain `key`'s agent is made; the one before it.
pub(super) fn captain_agent_walk(state: &mut super::State, key: i32) -> Vec<u32> {
    let tick = state.table.now;
    let helper = state.table.take(tick, "walk: search helper");
    let walk = state.table.take_n(tick, 2, "captain: agent walk");
    state.table.free(tick, helper, "walk: search helper");
    state
        .table
        .agent_walks
        .insert(key, walk)
        .unwrap_or_default()
}

/// Captain `key`'s group step without a new order: its agent's walk, a
/// cluster group, one record per member holding its current order; the
/// old records go at the end of the tick after `end_frees` (SPEC-0027;
/// c-SEA-4: the Human captain at 181.000000 and 181.102432).
/// The agent walks to the captain's target's place (c-SEA-4: the Human
/// agent at 181.102432 to murloc 36818, arriving at 181.671249).
fn captain_group_step(state: &mut super::State, key: i32, end_frees: &mut Vec<u32>) {
    captain_step(state, key, false, std::mem::take(end_frees));
}

/// The AI's script gives attack captain `key` another target while it is on one
/// that lives: it keeps its own and gives its group a step on it, those joined
/// since in full, the others a record each (c-SEA-4: the Undead captain on
/// burrow 41919, called on nmrm 36014 at 254.429947: ghouls 42830, 43414 and
/// 42894 in full, then beetles 43808, 39552 and the Crypt Lord). Whether it is.
/// PROVISIONAL: read on this one call.
pub(super) fn captain_called_on_target(state: &mut super::State, key: i32) -> bool {
    let target = state.table.attack_targets.get(&key).copied();
    if !target.is_some_and(|t| state.unit(Some(t)).is_some_and(|u| u.alive)) {
        return false;
    }
    let members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    for h in &members {
        state.captain_walkers.remove(h);
        state.table.ai_captain_moves.retain(|&(_, m)| m != *h);
    }
    state.table.attack_members.insert(key, members);
    captain_group_step(state, key, &mut Vec::new());
    true
}

/// Step 5 of what attack captain `key` does with `enemy` its check hands
/// it, with a target and a next target (SPEC-0027, "What the captain does
/// with each enemy a check hands it"; c-SEA-4: the Human captain and nmrm
/// 36720 at 181.000000): with the enemy attacking a unit, each member that
/// takes it as its attack target makes two task targets, the second freed
/// at the end of the tick, and a walk; then, a hero member's target
/// differing from the captain's, the captain takes it: its agent's walk, a
/// cluster group, each member a record holding its order, the old ones
/// freed at the end of the tick.
/// PROVISIONAL: the agent's goal is kept.
fn captain_offers_enemy(state: &mut super::State, key: i32, enemy: u32) {
    // Offered once (c-SEA-4: troll 40642 at 171.0, attacking nothing, not
    // offered again at the calls of 175.129852).
    // PROVISIONAL: read as "new units only" for the checks.
    if !state.table.attack_offered.insert((key, enemy)) {
        return;
    }
    let members = state
        .table
        .attack_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let attacked = state.unit(Some(enemy)).and_then(|u| {
        u.attack
            .map(|a| a.target)
            .or(match u.movement.map(|m| m.order) {
                Some(super::movement::Order::Attack { target }) => Some(target),
                _ => None,
            })
    });
    if attacked.is_none() {
        return;
    }
    let Some(at) = super::movement::position_of(state, enemy) else {
        return;
    };
    let mut end_frees = Vec::new();
    // Every member's attack is told, in group order, and takes the enemy
    // by its own rating (c-SEA-4: footman 41519 taking nmrm 36720 at
    // 181.000000; nmrr 36758 taken by none at 181.501602, 41519 keeping
    // 36720).
    // PROVISIONAL: the attack's rule is not read; a member casting or
    // without a target does not take it.
    for &h in &members {
        let takes = state
            .unit(Some(h))
            .is_some_and(|u| u.alive && u.casting.is_none())
            && attack_target_of(state, h)
                .is_some_and(|c| c != enemy && super::movement::notice_takes(state, h, c, enemy));
        if !takes {
            if offer_starts(state, h, enemy) {
                end_frees.push(offer_started(state, h, enemy, at));
            }
            continue;
        }
        end_frees.extend(captain_member_switched(state, h, enemy, at));
    }
    // A hero member on another target than the captain's gives it its own.
    let target = state.table.attack_targets.get(&key).copied();
    let hero_target = members.iter().find_map(|&h| {
        let u = state
            .unit(Some(h))
            .filter(|u| u.alive && u.illusion.is_none() && crate::data::is_hero(u.type_id))?;
        let t = u
            .attack
            .map(|a| a.target)
            .or(match u.movement.map(|m| m.order) {
                Some(super::movement::Order::Attack { target }) => Some(target),
                _ => None,
            })?;
        (Some(t) != target).then_some(t)
    });
    if let Some(t) = hero_target {
        state.table.attack_targets.insert(key, t);
        // The old target becomes the next one (SPEC-0027; c-SEA-4: 36818
        // next at 181.0 and at 183.352753).
        if let Some(old) = target {
            state.table.attack_next.insert(key, old);
        }
    }
    if hero_target.is_some() && captain_near(state, key) {
        for e in end_frees {
            state.table.defer(e, "captain: offer");
        }
        captain_retargeted(state, key);
    } else if hero_target.is_some() {
        captain_group_step(state, key, &mut end_frees);
    } else {
        for e in end_frees {
            state.table.defer(e, "captain: offer");
        }
    }
}

/// Whether member `h`, on its captain's attack to a point with no target, takes `enemy`
/// that the captain offers it.
fn offer_starts(state: &super::State, h: u32, enemy: u32) -> bool {
    attack_target_of(state, h).is_none()
        && in_offer_range(state, h, enemy)
        && !super::attack::held(state, h)
        && state.unit(Some(h)).is_some_and(|u| {
            u.alive
                && u.entries.captain_attack
                && u.entries.captain_point
                && u.attack_move.is_some()
                && u.casting.is_none()
        })
}

/// It takes it, its own checks running on (c-SEA-4: ghoul 42460 at 271.884827, 110252 ..
/// 110258; headhunter 38423 at 275.197754, 111350 .. 111356, 2054 away): the record that
/// goes at the end of the tick.
fn offer_started(state: &mut super::State, h: u32, enemy: u32, at: [u32; 2]) -> u32 {
    let tick = state.table.now;
    // The walk of its group's order goes at the next update (108955, 108954 of 38423 at
    // 275.207703), with the last of the cluster walking on it (111421, 111420 of 38455,
    // left to headhunter 43593 at 281.445557, freed at 284.146637).
    let mut left = entries(state, h)
        .map(|e| {
            e.group_walk = false;
            std::mem::take(&mut e.captain_walk)
        })
        .unwrap_or_default();
    let mate = state
        .clusters
        .iter()
        .find(|c| c.members.contains(&h))
        .into_iter()
        .flat_map(|c| &c.members)
        .copied()
        .find(|&m| {
            m != h
                && state.unit(Some(m)).is_some_and(|u| {
                    u.alive && u.entries.group_walk && u.entries.captain_walk.is_empty()
                })
        });
    if !left.is_empty()
        && let Some(e) = mate.and_then(|m| entries(state, m))
    {
        e.captain_walk = std::mem::take(&mut left);
    }
    for e in left {
        captain_late(state, e, true, 0);
    }
    let check = super::movement::attack_check_due(state, h);
    super::movement::captain_target_retaken(state, h, at, Some(enemy));
    super::movement::checks_at(state, h, check);
    let parts = state.table.take_n(tick, 4, "captain: acquisition");
    walk_made_at_order(state, h);
    if let Some(e) = entries(state, h) {
        e.captain_point = false;
        e.captain_tasks = parts[..3].to_vec();
    }
    parts[3]
}

/// Member `h` of an attack captain's group takes `enemy`, at `at`, as its
/// attack target: two task targets and a walk; the records that go at the
/// end of the tick, its old target's and the second one.
fn captain_member_switched(state: &mut super::State, h: u32, enemy: u32, at: [u32; 2]) -> Vec<u32> {
    let tick = state.table.now;
    let kept = state.table.take(tick, "captain: offer task target");
    let transient = state.table.take(tick, "captain: offer task target");
    let old = entries(state, h).and_then(|e| {
        let old = e.current.take().or_else(|| {
            (e.captain_tasks.len() == 3)
                .then(|| e.captain_tasks.pop())
                .flatten()
        });
        e.captain_tasks.push(kept);
        old
    });
    // Its checks go on as they were due (c-SEA-4: Blademaster 43647, onto ghoul 42830 at
    // 288.867310, checks at 288.936951 and 289.936798).
    let check = super::movement::attack_check_due(state, h);
    super::movement::captain_target_retaken(state, h, at, Some(enemy));
    super::movement::checks_at(state, h, check);
    walk_made_at_order(state, h);
    old.into_iter().chain([transient]).collect()
}

/// Whether member `h` of an attack captain's group, on the captain's attack
/// with a target, leaves it for `enemy` that a call for help offers it, by
/// its rating, also in its backswing (SPEC-0048; c-SEA-4: footman 43219 at
/// 192.588547, from murloc 36788 in range to 36758, which hit the Blood
/// Mage, 0.34 s after its own hit).
/// A defense captain's member too (c-SEA-4: headhunter 40122 at 281.162018, from beetle
/// 39552 to the Crypt Lord).
pub(super) fn captain_member_call_takes(state: &super::State, h: u32, enemy: u32) -> bool {
    captain_key(state, h).is_some_and(|key| {
        let members = if key < ATTACK_CAPTAIN {
            &state.table.captain_members
        } else {
            &state.table.attack_members
        };
        members.get(&key).is_some_and(|m| m.contains(&h))
    }) && state.unit(Some(h)).is_some_and(|u| {
        u.alive
            && u.casting.is_none()
            && !u.paused
            && u.stunned_until.is_none_or(|t| state.ticks >= t)
            && !u.entries.in_net(f32::from_bits(state.move_clock))
    }) && attack_target_of(state, h).is_some_and(|c| {
        c != enemy
            && state.unit(Some(c)).is_some_and(|t| t.alive)
            && super::movement::notice_takes(state, h, c, enemy)
    })
}

/// That member takes it (c-SEA-4: 84925 .. 84929; 84790 and 84926 go).
pub(super) fn captain_member_call_answered(state: &mut super::State, h: u32, enemy: u32) {
    let Some(at) = super::movement::position_of(state, enemy) else {
        return;
    };
    for e in captain_member_switched(state, h, enemy, at) {
        state.table.defer(e, "captain: call answered");
    }
}

/// Whether member `m` still holds a walk of the group order whose group record captain
/// `key` keeps, not one of an order since.
fn holds_group_walk(state: &super::State, key: i32, m: u32) -> bool {
    let end = state
        .table
        .captain_group_at
        .get(&key)
        .map_or(u32::MAX, |&(_, end)| end);
    state
        .unit(Some(m))
        .filter(|u| u.alive && !u.entries.captain_walk_gone)
        .and_then(|u| u.entries.captain_walk.first())
        .is_some_and(|&e| state.table.creation_of(e) < end)
}

/// Attack captain `key` takes `enemy` as its target and orders its whole group
/// there in formation, the ready ones and the others (`ai_captain_reorders`).
fn attack_formation(state: &mut super::State, key: i32, enemy: u32, second: u32) {
    let mut members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    // A defense captain's go newest first (`ai_captain_reorders`).
    if key < ATTACK_CAPTAIN {
        members.sort_by_key(|&h| std::cmp::Reverse(h));
    }
    let Some(point) = super::movement::position_of(state, enemy) else {
        return;
    };
    if members.is_empty() {
        return;
    }
    state.table.attack_members.insert(key, members.clone());
    state.table.attack_targets.insert(key, enemy);
    state.captains_retreating.remove(&key);
    state.ai_attack_points.insert(key, point);
    // Out of a second's check the members stop at the tick's end, also before its step
    // (c-SEA-4: ghouls 42830 and 43329 at 292.200134, 0.014923 s after their updates).
    let second = if state.captain_second.is_some() {
        second
    } else {
        super::movement::order_tick_end(state)
    };
    super::attack_group_ordered(state, key, point, Some(second));
    formation_offered(state, key, enemy, point, members);
}

/// Captain `key`'s target `enemy` at `point` is offered to its `members` after their group
/// order, by the AI's report of an attack too (SPEC-0027, "The members' attack targets";
/// c-SEA-4: headhunter 40122 onto ghoul 43414 at 304.224846, 121429 .. 121435).
pub(super) fn formation_offered(
    state: &mut super::State,
    key: i32,
    enemy: u32,
    point: [u32; 2],
    members: Vec<u32>,
) {
    // The target is offered to each member in group order: one near enough
    // takes it at once (SPEC-0027, "The members' attack targets"; c-SEA-4: beetle
    // 43808 at 253.392105, 104003 .. 104009).
    let tick = state.table.now;
    // One without a target of its own too (footmen 38346 and 38799 on troll 39976
    // at 255.000000, 104648 .. 104661).
    // PROVISIONAL: not a creep asleep (troll 35710 at 217.500000 was taken by none
    // of the seven).
    // One that attacks already refuses the offer and keeps its checks' times (c-SEA-4:
    // headhunter 40122, offered 39552 at 284.116791, 292.518494 and 292.548340).
    let attacking: Vec<u32> = members
        .iter()
        .copied()
        .filter(|&h| attack_target_of(state, h).is_some())
        .collect();
    let starts = if super::creeps::sleeping(state, enemy) {
        Vec::new()
    } else {
        offer_starts_among(state, enemy, &members)
    };
    // With nobody left in the formation its group goes an update after its walks
    // (c-SEA-4: 104613 at 255.048660).
    // One off that order's walk before does not hold it. An order of this very tick stays
    // (c-SEA-4: 117195 at its order of 292.200134; 103954 of 253.392105 at 261.946045).
    let fresh = state
        .table
        .captain_group_at
        .get(&key)
        .is_some_and(|&(t, _)| t == state.ticks);
    let holds = members
        .iter()
        .any(|&m| !starts.contains(&m) && holds_group_walk(state, key, m));
    // Nor does one that attacks hold the walk of an order of this very tick (c-SEA-4:
    // 122805 of 307.739591 at 307.784588, five on walks of their own, image 40483
    // attacking).
    let all_off = !starts.is_empty()
        && members
            .iter()
            .all(|m| starts.contains(m) || attacking.contains(m));
    let left = all_off || (!starts.is_empty() && !fresh && !holds);
    if left && let Some((_, group)) = state.table.captain_group_late.remove(&key) {
        let next = super::movement::next_update_tick(state);
        state.table.late_frees.push((next + 6, group));
    }
    for h in starts {
        // The group record of one ordered alone goes with it (c-SEA-4: 121411 at
        // 304.274842).
        if let Some(group) = entries(state, h).and_then(|e| e.captain_late.take()) {
            let next = super::movement::next_update_tick(state);
            state.table.late_frees.push((next + 6, group));
        }
        let walk = entries(state, h).map(|e| {
            e.group_walk = false;
            std::mem::take(&mut e.captain_walk)
        });
        super::movement::captain_target_retaken(state, h, point, Some(enemy));
        let parts = state.table.take_n(tick, 4, "captain: acquisition");
        walk_made_at_order(state, h);
        if let Some(e) = entries(state, h) {
            e.captain_tasks = parts[..3].to_vec();
            e.captain_point = false;
            // The group's walk it had goes at its next update, before the older ones.
            let gone = walk.into_iter().flatten().map(|w| (tick, w));
            e.stale.splice(0..0, gone);
        }
        state.table.defer(parts[3], "captain: acquisition");
    }
    // Their target checks start again 0.01 s on, in group order (SPEC-0027;
    // c-SEA-4: six Undead members ordered at q 217.501740, checking at
    // 221.011734 and 220.511734).
    for h in members.into_iter().filter(|h| !attacking.contains(h)) {
        super::movement::checks_restarted(state, h);
    }
}

/// Attack captain `key` re-orders its group to attack-move to `point`, with
/// the records of SPEC-0027 ("Records of the attack-move re-order"; c-SEA-4:
/// the Undead group at 170.0, 77223 .. 77376).
fn attack_move_reorder(state: &mut super::State, key: i32, enemy: u32, second: u32) {
    // Out of a second's check its members and its agent stop at the tick's clock, as in
    // `attack_formation` (c-SEA-4: the Orc agent at 299.134399, the queue time being
    // 299.134491).
    let second = if state.captain_second.is_some() {
        second
    } else {
        super::movement::order_tick_end(state)
    };
    let tick = state.table.now;
    let members: Vec<u32> = state
        .clusters
        .iter()
        .find(|c| {
            c.members
                .iter()
                .any(|&h| captain_key(state, h) == Some(key))
        })
        .map(|c| c.members.clone())
        .unwrap_or_default();
    if members.is_empty() {
        return;
    }
    // The captain: its walk helper (freed at once), cluster, path and
    // cluster group.
    let helper = state.table.take(tick, "AI captain: attack-move walk");
    let pair = state.table.take_n(tick, 2, "AI captain: attack-move walk");
    state
        .table
        .free(tick, helper, "AI captain: attack-move walk");
    let group = state.table.take(tick, "AI captain: attack-move group");
    let old_pair = state
        .table
        .attack_pairs
        .insert(key, pair)
        .unwrap_or_default();
    let record = state.table.take(tick, "AI captain: order record");
    let n = members.len();
    let mut frees = Vec::new();
    let mut late = old_pair;
    // One off the formation on a target of its own keeps what it does and takes the one
    // record, in its place among the others (SPEC-0027, "An attacking member keeps what it
    // does"; c-SEA-4: image 37960's 119736 at 299.134399, before headhunter 38423's).
    let list = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let mut busy: Vec<(usize, u32)> = Vec::new();
    let mut before = 0;
    for h in list {
        if members.contains(&h) {
            before += 1;
        } else if state.unit(Some(h)).is_some_and(|u| u.alive)
            && attack_target_of(state, h).is_some()
        {
            busy.push((before, h));
        }
    }
    for (i, &h) in members.iter().enumerate() {
        let last = i + 1 == n;
        for &(_, h) in busy.iter().filter(|&&(at, _)| at == i) {
            frees.extend(captain_order_renewed(state, h));
        }
        let target = state.table.take(tick, "AI captain: order target");
        let task = state.table.take(tick, "AI captain: task");
        let run = state.table.take_n(tick, 11, "AI captain: search");
        if last {
            let new_pair = state.table.take_n(tick, 2, "AI captain: attack-move walk");
            let old_walk = entries(state, h)
                .map(|e| std::mem::take(&mut e.captain_walk))
                .unwrap_or_default();
            late.extend(old_walk.into_iter().rev());
            late.extend(new_pair);
            state.table.free(tick, record, "AI captain: order record");
        }
        let order = state.table.take(tick, "AI captain: order");
        let old_cleanup = entries(state, h)
            .map(|e| std::mem::take(&mut e.captain_cleanup))
            .unwrap_or_default();
        let front = if old_cleanup.len() > 7 { 2 } else { 1 }.min(old_cleanup.len());
        frees.extend(old_cleanup[..front].iter().copied());
        frees.push(task);
        frees.extend(old_cleanup[front..].iter().copied());
        frees.extend(run[5..].iter().rev().copied());
        if let Some(e) = entries(state, h) {
            e.captain_cleanup = std::iter::once(order)
                .chain(run[..5].iter().rev().copied())
                .chain([target])
                .collect();
        }
    }
    for &(_, h) in busy.iter().filter(|&&(at, _)| at == n) {
        frees.extend(captain_order_renewed(state, h));
    }
    // Each member's order started: two tasks, a task target, a transient,
    // and its walk (helper freed at once, cluster, path). A walking member
    // stops where it is at the whole second itself (c-SEA-4: ghoul 42460,
    // 0.029419 s after its update at 169.970581).
    let at = second;
    // The busy ones stay of the group (c-SEA-4: 37960 given 120457 at 301.394912).
    let mut all = members.clone();
    for &(i, h) in busy.iter().rev() {
        all.insert(i, h);
    }
    state.table.attack_members.insert(key, all);
    state.table.attack_targets.insert(key, enemy);
    // A new target ends a retreat (SPEC-0027, "The retreat state").
    state.captains_retreating.remove(&key);
    // So does the captain's agent (c-SEA-4: standing at (10596.498, 5698.975)
    // in the Crypt Lord's search of 170.000519).
    super::follow::agent_reordered(state, key, second);
    if let Some(at) = super::movement::position_of(state, enemy) {
        super::follow::agent_goal(state, key, at);
    }
    let mut transients = Vec::new();
    for &h in &members {
        super::movement::captain_attack_moved(state, h, at, enemy);
        let tasks = state.table.take_n(tick, 3, "AI captain: attack-move task");
        if let Some(e) = entries(state, h) {
            e.captain_tasks = tasks;
            e.captain_point = false;
        }
        transients.push(state.table.take(tick, "AI captain: attack-move task"));
        let helper = state.table.take(tick, "walk: search helper");
        let walk = state.table.take_n(tick, 2, "walk: cluster and path");
        state.table.free(tick, helper, "walk: search helper");
        if let Some(e) = entries(state, h) {
            e.captain_walk = walk.iter().rev().copied().collect();
            e.walk_ready = true;
        }
    }
    for e in frees.into_iter().chain(transients) {
        state.table.defer(e, "AI captain: attack-move order");
    }
    // At the next update, the last first (c-SEA-4: 77326, 77325, 75883,
    // 75882, 75782, 75781 at 170.000519; 80205, 80204, 74350 .. 74290 at
    // 180.528625 after the re-order of 180.500000).
    // At their clusters' updates, after the newer walks visited there
    // (c-SEA-4: after the members' start walks 80234 .. 80226 at 180.528625).
    let next = super::movement::next_update_tick(state);
    for e in late.into_iter().rev() {
        state.table.late_frees.push((next, e));
        state.table.cluster_walks.push(e);
    }
    // Its cluster group goes a cycle after the last member's move request
    // ends there, before the one of its order before (SPEC-0027, "When the
    // cluster group is freed"; c-SEA-4: 77226, then 75783 of 163.0, at
    // 170.030457; 80147, 74292 at 180.558563).
    let group_at = next + 6;
    state.table.late_frees.push((group_at, group));
    if let Some((_, old)) = state.table.captain_group_late.remove(&key) {
        state.table.late_frees.push((group_at, old));
    }
    // Each member walks alone, with a cluster of one, its own order the
    // newest of the walks made so far: the last member searches first
    // (SPEC-0025, "Members in each other's searches").
    let given = state.orders_given;
    state.ai_group_orders.insert(given);
}

/// The arrival events of the captains' agents near their targets due in
/// this tick: the captain takes a new cluster group, one record per member
/// in group order holding its current order, and a walk for its agent
/// (helper freed at once, cluster, path) (SPEC-0027, "Arrival near the
/// target"; c-SEA-4: the Undead captain at 170.928589, 77549 .. 77559).
/// PROVISIONAL: when these are freed is not read.
pub(super) fn captain_agent_arrivals(state: &mut super::State) {
    let now = state.ticks;
    let due: Vec<i32> = state
        .agent_arrivals
        .iter()
        .filter(|&&(t, _)| t <= now)
        .map(|&(_, k)| k)
        .collect();
    if due.is_empty() {
        return;
    }
    state.agent_arrivals.retain(|&(t, _)| t > now);
    for key in due {
        captain_agent_arrived(state, key);
    }
}

/// Whether member `h` walks in a formation of captain `key` onto the captain's
/// target.
fn walks_in_formation(state: &super::State, key: i32, h: u32) -> bool {
    formation_onto_target(state, key)
        && state
            .unit(Some(h))
            .and_then(|u| u.movement)
            .is_some_and(|m| state.group_orders.contains(&m.given))
}

/// Whether attack captain `key`'s last order in formation goes to its living
/// target.
fn formation_onto_target(state: &super::State, key: i32) -> bool {
    let target = state
        .table
        .attack_targets
        .get(&key)
        .and_then(|&t| state.unit(Some(t)).filter(|u| u.alive).map(|u| [u.x, u.y]));
    target.is_some() && state.table.captain_formations.get(&key) == target.as_ref()
}

/// Whether member `h` of an attack captain's group is near enough to `target` to
/// take it when the captain offers it (`formation_starts`).
fn in_offer_range(state: &super::State, h: u32, target: u32) -> bool {
    let (Some(u), Some(t)) = (state.unit(Some(h)), state.unit(Some(target))) else {
        return false;
    };
    let size = |u: &super::Unit| {
        state
            .data
            .units
            .get(&u.type_id)
            .map_or(0.0, |d| f32::from_bits(d.collision))
    };
    let (dx, dy) = (
        f32::from_bits(u.x) - f32::from_bits(t.x),
        f32::from_bits(u.y) - f32::from_bits(t.y),
    );
    let reach = 2000.0 + size(u) + size(t);
    dx * dx + dy * dy <= reach * reach
}

/// The members of attack captain `key` on a group order in formation, without
/// a target, that take the captain's target at its agent's arrival
/// (`captain_agent_arrived`): those within 2000 of it with both collision
/// sizes added (SPEC-0027; c-SEA-4: ghoul 42830 not at 2182.9, but at 1991.7
/// at 221.418594).
/// PROVISIONAL: the limit lies between these two.
fn formation_starts(state: &super::State, key: i32, members: &[u32]) -> Vec<u32> {
    let Some(target) = state
        .table
        .attack_targets
        .get(&key)
        .copied()
        .filter(|&t| state.unit(Some(t)).is_some_and(|u| u.alive))
    else {
        return Vec::new();
    };
    offer_starts_among(state, target, members)
}

/// Those of `members` on their group order in formation, without a target, that take
/// `target` when their captain offers it.
fn offer_starts_among(state: &super::State, target: u32, members: &[u32]) -> Vec<u32> {
    members
        .iter()
        .copied()
        .filter(|&h| {
            state.unit(Some(h)).is_some_and(|u| {
                u.alive
                    && u.casting.is_none()
                    && in_offer_range(state, h, target)
                    // A group of one walks by itself, without a cluster (c-SEA-4: headhunter
                    // 40122 at 304.224846).
                    && u.movement.is_some_and(|m| {
                        state.group_orders.contains(&m.given)
                            || members.len() == 1 && u.entries.group_point.is_some()
                    })
            }) && attack_target_of(state, h).is_none()
        })
        .collect()
}

/// Whether captain `key`'s agent stands within 200 of the enemy its AI keeps, with
/// that one's collision size added.
fn kept_near(state: &super::State, key: i32) -> bool {
    super::base::kept_by(state, key % ATTACK_CAPTAIN).is_some_and(|h| agent_near(state, key, h))
}

/// The group step of attack captain `key` near the enemy at `at` its AI keeps, its group
/// not ready: the cluster group, one record for each member on a cast, then the agent's
/// walk, which only keeps watch (SPEC-0027, "The group step: walk first or members
/// first"; c-SEA-4: 108900 .. 108904 at 268.248566, the Blademaster on its scroll).
fn captain_kept_step(state: &mut super::State, key: i32, at: [u32; 2]) {
    let tick = state.table.now;
    let next = super::movement::next_update_tick(state);
    let group = state.table.take(tick, "AI captain: cluster group");
    state.table.late_frees.push((next, group));
    let members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    for h in members {
        if state
            .unit(Some(h))
            .is_none_or(|u| !u.alive || u.casting.is_none())
        {
            continue;
        }
        let record = state.table.take(tick, "captain: member record");
        let old = entries(state, h).and_then(|e| match e.captain_cleanup.first_mut() {
            Some(first) => Some(std::mem::replace(first, record)),
            None => {
                e.captain_cleanup.push(record);
                None
            }
        });
        if let Some(e) = old {
            state.table.defer(e, "captain: member record");
        }
    }
    let helper = state.table.take(tick, "AI captain: agent walk");
    let pair = state.table.take_n(tick, 2, "AI captain: agent walk");
    state.table.free(tick, helper, "AI captain: agent walk");
    let old = state
        .table
        .attack_pairs
        .insert(key, pair)
        .unwrap_or_default();
    state.table.cluster_walks.extend(old.iter().copied());
    for e in old.into_iter().rev() {
        state.table.late_frees.push((next, e));
    }
    super::follow::agent_goal(state, key, at);
    super::follow::agent_group_walk(state, key);
}

/// The agent of defense captain `key` arrived: with a living target and members it makes
/// the group step as an attack captain does (SPEC-0027, "Arrival near the target"; c-SEA-4:
/// Orc at 287.986847, 115670 .. 115674 for headhunter 40122 on beetle 39552). Whether it did.
pub(super) fn defense_agent_arrived(state: &mut super::State, key: i32) -> bool {
    let own = state.table.attack_targets.get(&key).copied();
    let target = own.or_else(|| super::base::target_of(state, key));
    let members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let Some(target) = target.filter(|&t| state.unit(Some(t)).is_some_and(|u| u.alive)) else {
        return false;
    };
    if members.is_empty() {
        return false;
    }
    state.table.attack_members.insert(key, members);
    // The one it took from what its AI knows is held by the base (`base::defense_timers`).
    state.table.attack_targets.insert(key, target);
    captain_agent_arrived(state, key);
    if own.is_none() {
        state.table.attack_targets.remove(&key);
    }
    true
}

/// The arrival event of captain `key`'s agent near its target
/// (`captain_agent_arrivals`; `follow::agent_arrivals_due`).
pub(super) fn captain_agent_arrived(state: &mut super::State, key: i32) {
    let tick = state.table.now;
    // Without a target of its own the captain goes to the enemy its AI keeps: a
    // group order to its place, the agent's walk first (SPEC-0027, "The target is
    // gone while the captain is at its home" and "The group step: walk first or
    // members first"; c-SEA-4: the Orc captain on beetle 39552 at 267.348206,
    // 108791 .. 108794).
    let targeted = state
        .table
        .attack_targets
        .get(&key)
        .is_some_and(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
    if key >= ATTACK_CAPTAIN
        && !targeted
        && !state.captains_retreating.contains(&key)
        && let Some(at) = super::base::kept_by(state, key % ATTACK_CAPTAIN)
            .and_then(|h| state.unit(Some(h)))
            .filter(|u| u.alive)
            .map(|u| [u.x, u.y])
    {
        if kept_near(state, key) {
            captain_kept_step(state, key, at);
            return;
        }
        super::attack_group_ordered(state, key, at, None);
        return;
    }
    // Its target is out of its reach by now: the group step with the agent's walk first
    // (c-SEA-4: the Orc captain at 281.445557, the Crypt Lord 467 off, 113782 .. 113805).
    // PROVISIONAL: with a member on its way to the captain or on a move away not read.
    if key >= ATTACK_CAPTAIN && targeted && !captain_near(state, key) {
        captain_step(state, key, false, Vec::new());
        return;
    }
    super::follow::agent_group_walk(state, key);
    super::follow::agent_watch(state, key);
    {
        let members = state
            .table
            .attack_members
            .get(&key)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            // The dead have no record (c-SEA-4: beetle 43808 at 266.567230).
            .filter(|&h| state.unit(Some(h)).is_some_and(|u| u.alive))
            .collect::<Vec<u32>>();
        let group = state.table.take(tick, "AI captain: arrival group");
        // A member on a move away is given the group's attack again in full
        // (SPEC-0027, "The captain's agent arrives: the group order again";
        // c-SEA-4: ghoul 43329 at 179.480804): the helper of its move
        // request first, freed at once.
        let away: Vec<u32> = members
            .iter()
            .copied()
            .filter(|&h| {
                state
                    .unit(Some(h))
                    .and_then(|u| u.movement)
                    .is_some_and(|m| {
                        m.order_id() == super::movement::ORDER_MOVE
                            && !state.group_orders.contains(&m.given)
                    })
            })
            .collect();
        let frees_from = state.table.late_frees.len();
        // One on its way to the captain.
        let to_captain = away.iter().any(|h| state.captain_walkers.contains_key(h));
        // On a group order in formation onto the captain's target, the members
        // within the outer range of the agent start their attack here, each on
        // its own walk (SPEC-0027, "Arrival near the target"; c-SEA-4: six
        // Undead members at 218.629395; 42830, 2140 away, walks on).
        // PROVISIONAL: which test leaves 42830 out is not read.
        let started = formation_starts(state, key, &members);
        // (Freed after that member's walk is taken.)
        let mut helper =
            (!away.is_empty()).then(|| state.table.take(tick, "captain: move request helper"));
        // Each member's new record replaces the one of its order, freed
        // after the event (c-SEA-4: 77241 .. 77327 at 170.928680).
        let mut old = Vec::new();
        for &h in &members {
            if away.contains(&h) {
                let target = state.table.take(tick, "captain: order target");
                let order = state.table.take(tick, "captain: attack order");
                let kept = state.table.take_n(tick, 5, "captain: attack order parts");
                let transient = state.table.take_n(tick, 6, "captain: attack order parts");
                let walk = state.table.take_n(tick, 2, "captain: move request walk");
                if let Some(e) = helper.take() {
                    state.table.free(tick, e, "captain: move request helper");
                }
                let record = state.table.take(tick, "AI captain: arrival member order");
                // Its move away goes at the end of the tick: its record, the
                // new order, its parts from the last, then the new transients.
                let flee = entries(state, h)
                    .map(|e| std::mem::take(&mut e.order))
                    .unwrap_or_default();
                if state.captain_walkers.contains_key(&h) {
                    // A walk to the captain: the new order first, then its own
                    // from the last (c-SEA-4: ghoul 42460 at 266.567322,
                    // 108599, 108353 .. 108347).
                    old.push(order);
                    old.extend(flee);
                } else if let Some((&last, rest)) = flee.split_last() {
                    old.push(last);
                    old.push(order);
                    old.extend(rest.iter().rev());
                } else {
                    old.push(order);
                }
                old.extend(transient.iter().rev());
                for &e in walk.iter().rev() {
                    state.table.late_frees.push((state.ticks + 6, e));
                }
                // Its walk away goes after it (c-SEA-4: 79538, 79537 at
                // 179.510742).
                let away_walk = entries(state, h)
                    .map(|e| std::mem::take(&mut e.walk))
                    .unwrap_or_default();
                for &e in &away_walk {
                    state.table.late_frees.push((state.ticks + 6, e));
                }
                if to_captain {
                    // Among the walks freed there, after the group.
                    state
                        .table
                        .cluster_walks
                        .extend(walk.iter().chain(&away_walk));
                }
                if let Some(e) = entries(state, h) {
                    e.captain_cleanup = std::iter::once(record)
                        .chain([target])
                        .chain(kept)
                        .collect();
                }
                continue;
            }
            // A member casting gets none (c-SEA-4: the Blood Mage on its Flame
            // Strike at 181.671249).
            if state.unit(Some(h)).is_some_and(|u| u.casting.is_some()) {
                continue;
            }
            let e = state.table.take(tick, "AI captain: arrival member order");
            // One whose record went with its pick-up keeps what it has
            // (c-SEA-4: the Crypt Lord's 79542 at 179.480804).
            if let Some(entries) = entries(state, h)
                && std::mem::take(&mut entries.captain_no_record)
            {
                entries.captain_cleanup.insert(0, e);
                continue;
            }
            if let Some(entries) = entries(state, h) {
                match entries.captain_cleanup.first_mut() {
                    Some(first) => old.push(std::mem::replace(first, e)),
                    // One with no record of its own takes its first (c-SEA-4: ghoul
                    // 43414's 120393 of 301.094912, freed at 301.470012).
                    None => entries.captain_cleanup.push(e),
                }
            }
        }
        // Then each such member takes the captain's target at once.
        let target = state.table.attack_targets.get(&key).copied();
        let at = target
            .and_then(|t| super::movement::position_of(state, t))
            .unwrap_or_default();
        let mut formation_walks = Vec::new();
        let mut alone_walks = Vec::new();
        // One left alone in its cluster steps in this tick still, and its
        // walk goes there (c-SEA-4: ghoul 42830's 92324, 92323 at
        // 221.418594); those of a cluster of several go at the next update.
        let alone: Vec<u32> = started
            .iter()
            .copied()
            .filter(|h| {
                state
                    .clusters
                    .iter()
                    .find(|c| c.members.contains(h))
                    .is_none_or(|c| c.members.len() == 1)
                    && state
                        .unit(Some(*h))
                        .and_then(|u| u.movement)
                        .is_some_and(|m| m.next_update <= state.ticks)
            })
            .collect();
        for &h in members
            .iter()
            .filter(|h| away.contains(h) || started.contains(h))
        {
            if started.contains(&h)
                && let Some(e) = entries(state, h)
            {
                let walk = std::mem::take(&mut e.captain_walk);
                if alone.contains(&h) {
                    alone_walks.push(walk);
                } else {
                    formation_walks.push(walk);
                }
                e.group_walk = false;
            }
            // Its update in this tick, if still to come, steps on its old walk,
            // aiming as before, and then stands (c-SEA-4: ghoul 43329 at
            // 179.480804, heading 404AFB9D).
            if let Some(m) = state.unit(Some(h)).and_then(|u| u.movement)
                && m.next_update <= state.ticks
            {
                state.order_rests.insert(h, (state.ticks, m.aim));
            }
            super::movement::captain_target_retaken(state, h, at, target);
            // The order given again in full starts its check timer anew with 0.01 s
            // (c-SEA-4: ghoul 42460, ordered at 266.567230, checks at 266.577179 and
            // every 1.0 s from there); that of one walking in the formation runs on
            // (221.418594).
            if away.contains(&h) {
                super::movement::update_check_after(state, h);
            }
            let parts = state.table.take_n(tick, 4, "captain: acquisition");
            walk_made_at_order(state, h);
            if let Some(e) = entries(state, h) {
                e.captain_tasks = parts[..3].to_vec();
                e.captain_point = false;
            }
            old.push(parts[3]);
        }
        let helper = state.table.take(tick, "walk: search helper");
        let walk = state.table.take_n(tick, 2, "walk: cluster and path");
        state.table.free(tick, helper, "walk: search helper");
        // Its walk before goes at its next update, after a group freed there
        // (c-SEA-4: 79294, 79293 at 179.510742; 80623, then 80427, 80426 at
        // 181.701187).
        let next_cycle = super::movement::next_update_tick(state) + 1;
        if away.is_empty() || to_captain {
            // PROVISIONAL: the walk of a member that was on its way to the
            // captain does not hold the group (c-SEA-4: 108593, then ghoul
            // 42460's 108612, 108611 at 266.597076).
            let frees = &mut state.table.late_frees;
            if to_captain {
                // Told with that walk, which is told a tick before the cycle.
                frees.insert(frees_from, (state.ticks + 6, group));
            } else {
                frees.push((next_cycle, group));
            }
        }
        // The group record of that order goes at the second update (c-SEA-4:
        // 92219 at 218.689270).
        // PROVISIONAL: the ready request's group; a member that walks on in the
        // other one does not hold it.
        if !started.is_empty()
            && let Some((_, old)) = state.table.captain_group_late.remove(&key)
        {
            state.table.group_sweeps.push((old, 2));
        }
        for e in alone_walks.into_iter().flatten() {
            state.table.free(tick, e, "AI captain: attack walk");
        }
        // The clusters' walks of that order go there too, the newest first.
        for e in formation_walks.into_iter().rev().flatten() {
            state.table.late_frees.push((next_cycle, e));
        }
        // They take their place among the walks freed there, the newest first
        // (c-SEA-4: 96968, 96967 after ghoul 43414's 98001, 98000 at
        // 234.740891).
        if let Some(before) = state.table.agent_walks.insert(key, walk) {
            // One a defense captain's order since has replaced already goes now (c-SEA-4:
            // the Orc one's 115674, 115673 at 292.548340, its order of 292.518494).
            // PROVISIONAL: read on this one.
            let made = |w: &[u32]| w.first().map(|&e| state.table.creation_of(e));
            let replaced = key < ATTACK_CAPTAIN
                && state
                    .table
                    .attack_pairs
                    .get(&key)
                    .is_some_and(|p| made(p) > made(&before));
            for &e in before.iter().rev() {
                if replaced {
                    state.table.free(tick, e, "captain: agent walk");
                    continue;
                }
                state.table.cluster_walks.push(e);
                state.table.late_frees.push((state.ticks + 6, e));
            }
        }
        for e in old {
            state.table.defer(e, "AI captain: order");
        }
        // At the next update cycle that group goes, then the walk the captain
        // gave up, path first (c-SEA-4: 77549, 77225, 77224 at 170.963516).
        // Holding a member's move request, one cycle after that ends, at the
        // next update (SPEC-0027, "When the cluster group is freed"; c-SEA-4:
        // 79809 at 179.540680).
        // PROVISIONAL: the move request's case counted as 12 ticks.
        let later = next_cycle;
        if !away.is_empty() && !to_captain {
            state.table.late_frees.push((state.ticks + 12, group));
        }
        let walk = state.table.attack_pairs.remove(&key).unwrap_or_default();
        for e in walk.into_iter().rev() {
            state.table.cluster_walks.push(e);
            state.table.late_frees.push((later, e));
        }
    }
}

/// The records of unit `h`'s attack of its own and of its order go at the end of
/// the tick, for a new order.
fn own_attack_over(state: &mut super::State, h: u32) {
    let old = entries(state, h).map(|e| {
        let mut old: Vec<u32> = Vec::new();
        if std::mem::take(&mut e.own_attack) {
            old.extend(e.current.take());
            old.extend(
                std::mem::take(&mut e.target_death)
                    .into_iter()
                    .map(|(_, o)| o),
            );
        }
        old.extend(std::mem::take(&mut e.order));
        old
    });
    for e in old.unwrap_or_default() {
        state.table.defer(e, "acquisition: attack object");
    }
}

/// Creep `h`'s Ensnare order on a hero ends at its start (SPEC-0050; c-SEA-4:
/// troll 40034 at 221.857681, 93618, 93619): the order target and a task
/// action; the action, the old attack's records and the order target go at
/// the end of the tick.
pub(super) fn creep_ensnare_refused(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "ensnare order: target");
    let action = state.table.take(tick, "ensnare order: task action");
    state.table.defer(action, "ensnare order: task action");
    own_attack_over(state, h);
    state.table.defer(order, "ensnare order: target");
}

/// The record a member that attacks takes at its group's order, the one of the order before
/// going at the end of the tick.
pub(super) fn busy_member_record(state: &mut super::State, h: u32) {
    let record = state.table.take(state.table.now, "captain: member record");
    // The records of an order without one stay behind it.
    let old = entries(state, h).and_then(|e| {
        let without = std::mem::take(&mut e.captain_no_record) || e.captain_cleanup.is_empty();
        let old = (!without).then(|| e.captain_cleanup.remove(0));
        e.captain_cleanup.insert(0, record);
        old
    });
    if let Some(e) = old {
        state.table.defer(e, "captain: member record");
    }
}

/// Hero `h` is ordered to use its Town Portal scroll: the records of an order on a
/// unit, as `creep_ensnare_ordered`, then the hero's record of its captain's order
/// (c-SEA-4: Blademaster 43647 at 268.119232, 108878 .. 108895; freed 105394, 108879,
/// 105385 .. 105381, 105379, 108891 .. 108886).
pub(super) fn portal_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "portal order: target");
    let action = state.table.take(tick, "portal order: task action");
    let ability = state.table.take_n(tick, 3, "portal order: ability tasks");
    let targets = state.table.take_n(tick, 3, "portal order: target records");
    let rest = state.table.take_n(tick, 6, "portal order: tasks");
    walk_made_at_order(state, h);
    let record = state.table.take(tick, "captain: member record");
    let old = entries(state, h).map(|e| {
        let old = std::mem::replace(&mut e.captain_cleanup, vec![record]);
        (old, std::mem::take(&mut e.order))
    });
    let (cleanup, before) = old.unwrap_or_default();
    let mut cleanup = cleanup.into_iter();
    if let Some(e) = cleanup.next() {
        state.table.defer(e, "captain: member record");
    }
    state.table.defer(action, "portal order: task action");
    for e in before.into_iter().chain(cleanup) {
        state.table.defer(e, "portal order: old order");
    }
    for &e in rest.iter().rev() {
        state.table.defer(e, "portal order: tasks");
    }
    if let Some(e) = entries(state, h) {
        e.cast_start = vec![targets[1]];
        e.order = vec![
            targets[2], targets[0], ability[2], ability[1], ability[0], order,
        ];
    }
}

/// Hero `h` arrives by its Town Portal: its order's first record goes; gives the rest,
/// which go after the enemies' records and the scroll's watch (c-SEA-4: 108885, then
/// 108883 .. 108880, 108878 at 273.277740).
pub(super) fn portal_order_over(state: &mut super::State, h: u32) -> Vec<u32> {
    let mut order = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default()
        .into_iter();
    if let Some(e) = order.next() {
        state.table.defer(e, "portal: order end");
    }
    order.collect()
}

/// The watches of hero `h` that went at its cast's start are made again (c-SEA-4:
/// 110522, 110523 at 273.277649).
pub(super) fn portal_watches(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let mana = state
        .unit(Some(h))
        .map_or(0.0, |u| f32::from_bits(u.mana.value()));
    let costs = entries(state, h)
        .map(|e| std::mem::take(&mut e.portal_costs))
        .unwrap_or_default();
    for cost in costs {
        let watch = state.table.take(tick, "portal: watch");
        let above = mana >= cost as f32;
        if let Some(e) = entries(state, h) {
            e.mana_watches.push((cost, watch, above));
        }
        if !above {
            watch_scheduled(state, h, watch);
        }
    }
    let kept = state.table.take(tick, "portal: watch");
    if let Some(e) = entries(state, h) {
        e.made_kept = Some(kept);
    }
}

/// The order that waited behind hero `h`'s Town Portal starts, a walk to its captain
/// (`captain_member_called`), its own record made when it was given (c-SEA-4: 110524 ..
/// 110538 at 273.277649).
/// PROVISIONAL: the order 851988 is taken to be the same with one record less.
pub(super) fn portal_order_starts(state: &mut super::State, h: u32) {
    let Some((key, left)) = state.portal_waiting.remove(&h) else {
        return;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let clock = state.move_clock;
    let Some(place) = state
        .captain_agents
        .get(&key)
        .map(|a| super::movement::absolute(a.place_at(clock), min))
    else {
        return;
    };
    let tick = state.table.now;
    let kept = state
        .table
        .take_n(tick, 5 + usize::from(left), "captain call: kept");
    let transient = state.table.take_n(tick, 6, "captain call");
    super::movement::captain_reordered(state, h, clock, place, false);
    if left && let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
        u.shown_order = Some((super::movement::ORDER_MOVE, state.ticks));
    }
    if let Some(type_id) = state.unit(Some(h)).map(|u| u.type_id) {
        let reach = super::training::captain_reach(state, type_id);
        state.captain_walkers.insert(h, reach);
    }
    walk_made_at_order(state, h);
    if let Some(e) = entries(state, h) {
        e.captain_attack = false;
        e.captain_point = false;
        e.group_point = None;
        e.group_walk = false;
        e.order = kept;
    }
    for &e in transient.iter().rev() {
        state.table.defer(e, "captain call");
    }
}

/// A computer player's ghoul on wood stops at the sight of an enemy (SPEC-0029; c-SEA-4:
/// 114063 .. 114069 of 42460 at 282.097198): the order, a task action, four tasks and a
/// task action, freed at the end of the tick round the records of its wood order.
pub(super) fn ghoul_stopped(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "ghoul stop: order");
    let first = state.table.take(tick, "ghoul stop: task action");
    let rest = state.table.take_n(tick, 5, "ghoul stop: tasks");
    state.table.defer(first, "ghoul stop: task action");
    // The part of its order that a walk ends with is the newest.
    harvest_arrived(state, h);
    order_ended(state, h);
    for &e in rest.iter().rev() {
        state.table.defer(e, "ghoul stop: tasks");
    }
    state.table.defer(order, "ghoul stop: order");
}

/// A used-up scroll goes: the hero's ability and its four objects, its watch on the hero
/// before (`portal::arrived`; c-SEA-4: 66334, later 66333, 66331, 66332, 66330, 66329 at
/// 273.277740).
pub(super) fn scroll_used(state: &mut super::State, held: Vec<u32>, objects: Vec<u32>) {
    for o in held.into_iter().rev() {
        state.table.defer(o, "item ability");
    }
    for k in [2, 3, 1, 0] {
        if let Some(&o) = objects.get(k) {
            state.table.defer(o, "item");
        }
    }
}

/// Creep `h` is ordered to cast Ensnare (SPEC-0050, "The cast"; c-SEA-4:
/// troll 40642 at 171.502396, 77743 .. 77759): the order target, a task
/// action, the ability's task action and two tasks, a task order parameter,
/// a task target and the ability target, six more and a walk. The task
/// action, then its old attack order's records and the six (from the last)
/// go at the end of the tick.
/// A cast that starts with the order (`at_once`) has no task target and no walk
/// (c-SEA-4: 93206 .. 93218 of 35710 at 220.360794).
pub(super) fn creep_ensnare_ordered(state: &mut super::State, h: u32, at_once: bool) {
    let tick = state.table.now;
    let order = state.table.take(tick, "ensnare order: target");
    let action = state.table.take(tick, "ensnare order: task action");
    let ability = state.table.take_n(tick, 3, "ensnare order: ability tasks");
    // The ability target is one per target unit: a cast on a unit another
    // cast is already on takes over that one, freed with its own order
    // (c-SEA-4: murloc 36758's 83227 on footman 41519, kept over its end at
    // 189.539978 to the end of 36788's order at 191.969925).
    // PROVISIONAL: the later cast is taken to end last.
    let target = super::cast::cast_target(state, h);
    let other = state.units.iter().copied().find(|&o| {
        o != h
            && target.is_some()
            && super::cast::cast_target(state, o) == target
            && state
                .unit(Some(o))
                .is_some_and(|u| u.entries.ability_target.is_some())
    });
    let shared = other.and_then(|o| entries(state, o)).and_then(|e| {
        let shared = e.ability_target.take()?;
        e.order.retain(|&x| x != shared);
        Some(shared)
    });
    let n = 3 - usize::from(shared.is_some()) - usize::from(at_once);
    let mut targets = state.table.take_n(tick, n, "ensnare order: target records");
    targets.extend(shared);
    let rest = state.table.take_n(tick, 6, "ensnare order: tasks");
    if !at_once {
        walk_made_at_order(state, h);
    }
    state.table.defer(action, "ensnare order: task action");
    own_attack_over(state, h);
    for &e in rest.iter().rev() {
        state.table.defer(e, "ensnare order: tasks");
    }
    // The task target goes at the cast's start, the others with the order,
    // the ability target first (c-SEA-4: 77749 at 172.699997; 77750, 77748,
    // 77747 .. 77745, 77743 at 173.712891).
    if let Some(e) = entries(state, h) {
        if !at_once {
            e.cast_start = vec![targets.remove(1)];
        }
        e.ability_target = Some(targets[1]);
        e.order = [
            targets[1], targets[0], ability[2], ability[1], ability[0], order,
        ]
        .to_vec();
    }
}

/// Member `h` leaves its captain's order for a target of its own: the walk it holds
/// for the group is given up and, with no other member holding one of that order,
/// the order's group record goes at the second update.
/// PROVISIONAL: a walk is held by the member that took it, whoever else is on it.
fn captain_order_left(state: &mut super::State, h: u32) {
    let held = |state: &super::State, m: u32| {
        state
            .unit(Some(m))
            .filter(|u| u.alive && !u.entries.captain_walk_gone)
            .and_then(|u| u.entries.captain_walk.first().copied())
            .map(|e| state.table.creation_of(e))
    };
    let Some(walk) = held(state, h) else {
        return;
    };
    // The walk goes at the next update among those the visits free, the newest
    // first (c-SEA-4: 104001, 104000 after nsea 41006's 106556, 106555 at
    // 261.916199).
    let gone = entries(state, h)
        .map(|e| {
            e.group_walk = false;
            std::mem::take(&mut e.captain_walk)
        })
        .unwrap_or_default();
    // Before the update of its own tick that one is the next (ghoul 42894's
    // 104474, 104473 at 261.975891).
    let coming = super::movement::coming_update_time(state).is_some();
    let next = super::movement::next_update_tick(state);
    state.table.cluster_walks.extend(&gone);
    for e in gone {
        if coming {
            state.late_due.push(e);
        } else {
            state.table.late_frees.push((next, e));
        }
    }
    if coming {
        late_due_sorted(state);
    }
    if state.table.formed_walks.contains(&walk) {
        return;
    }
    let mut group = entries(state, h).and_then(|e| e.captain_late.take());
    if group.is_none()
        && let Some(key) = captain_key(state, h)
        && let Some(&(_, kept)) = state.table.captain_group_late.get(&key)
        && walk > state.table.creation_of(kept)
    {
        let members = state
            .table
            .captain_members
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let on = members
            .into_iter()
            .any(|m| held(state, m).is_some_and(|w| !state.table.formed_walks.contains(&w)));
        if !on {
            state.table.captain_group_late.remove(&key);
            group = Some(kept);
        }
    }
    if let Some(e) = group {
        state.table.group_sweeps.push((e, 2));
    }
}

/// Member `h` of a captain's attack starts its attack: the walk of that
/// order goes at its next update (`captain_walk_freed`).
pub(super) fn captain_walk_given_up(state: &mut super::State, h: u32) {
    if let Some(e) = entries(state, h)
        && !e.captain_walk.is_empty()
    {
        e.captain_walk_gone = true;
        // Its walks from here are its attack's own (c-SEA-4: ghoul 43329's
        // walk of 172.300735 freed at 172.340652).
        e.group_walk = false;
    }
}

/// The captain's walk member `h` gave up goes at the place of its movement
/// now, before a new order (c-SEA-4: ghoul 42460's 77376, 77375 at 173.513214,
/// after the net's new order of 173.498245).
pub(super) fn captain_walk_keeps_place(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let Some(given) = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map(|m| m.given)
    else {
        return;
    };
    let walk = entries(state, h)
        .filter(|e| e.captain_walk_gone)
        .map(|e| {
            e.captain_walk_gone = false;
            std::mem::take(&mut e.captain_walk)
        })
        .unwrap_or_default();
    for &w in &walk {
        state.table.walk_key.insert(w, given);
    }
    if let Some(e) = entries(state, h) {
        e.stale.extend(walk.into_iter().map(|w| (tick, w)));
    }
}

/// At the update after member `h` gave up its captain's walk, the walk
/// goes, path first (c-SEA-4: ghoul 43329's 77348, 77347 at 171.502396,
/// ghoul 33702's 77369, 77368 at 172.011337).
pub(super) fn captain_walk_freed(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let walk = entries(state, h)
        .filter(|e| e.captain_walk_gone)
        .map(|e| {
            e.captain_walk_gone = false;
            std::mem::take(&mut e.captain_walk)
        })
        .unwrap_or_default();
    if let Some(c) = walk.iter().map(|&e| state.table.creation_of(e)).min() {
        cluster_walks_flushed(state, Some(c));
    }
    for e in walk {
        state.table.free(tick, e, "AI captain: attack walk");
    }
}

/// Enemy `attacker` attacks `target`, a member of an attack captain's
/// group, with a spell missile (SPEC-0027, step 5; c-SEA-4: troll 40672's
/// Ensnare on the carrion beetle at 182.634247, the Crypt Lord's 80935 ..
/// 80941 before the hit's own records): each other member on its
/// captain's attack walk with no target takes the attacker: two tasks and a
/// task target kept, a second task target freed at the end of the tick,
/// and a walk.
/// PROVISIONAL: a member with a target is not told; the kept records'
/// frees (183.108353) are not built.
pub(super) fn member_attacked(state: &mut super::State, target: u32, attacker: u32) {
    let Some(key) = captain_key(state, target).filter(|&k| k >= ATTACK_CAPTAIN) else {
        return;
    };
    let Some(at) = super::movement::position_of(state, attacker) else {
        return;
    };
    let tick = state.table.now;
    let members = state
        .table
        .attack_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    for h in members {
        // Not one off the captain's attack walk (c-SEA-4: ghoul 43329, a worker
        // again, at 182.634247), nor one an Ensnare holds out of its reach (ghoul
        // 42460 there).
        let takes = h != target
            && (!super::attack::held(state, h) || super::movement::within_range(state, h, attacker))
            && state.unit(Some(h)).is_some_and(|u| {
                u.alive && u.casting.is_none() && u.attack_move.is_some()
            })
            // Nor one too far for an offer.
            && in_offer_range(state, h, attacker)
            && attack_target_of(state, h).is_none();
        if !takes {
            continue;
        }
        let kept = state.table.take_n(tick, 3, "member attacked: tasks");
        let transient = state.table.take(tick, "member attacked: task target");
        state.table.defer(transient, "member attacked: task target");
        if let Some(e) = entries(state, h) {
            e.captain_tasks = kept;
            e.captain_point = false;
        }
        super::movement::captain_target_retaken(state, h, at, Some(attacker));
        walk_made_at_order(state, h);
    }
}

/// The detection and shared-vision records of `target`'s Ensnare, made at its
/// first one (SPEC-0050, "The buff"; c-SEA-4: beetle 39552's of 182.634247
/// still there at 220.864746).
fn ensnare_seen(state: &mut super::State, target: u32) -> Vec<u32> {
    if let Some(e) = entries(state, target)
        && !e.ensnare_seen.is_empty()
    {
        return e.ensnare_seen.clone();
    }
    let tick = state.table.now;
    let seen = state.table.take_n(tick, 2, "ensnare: detection and vision");
    if let Some(e) = entries(state, target) {
        e.ensnare_seen.clone_from(&seen);
    }
    seen
}

/// An Ensnare hits `target`, held by one already: the net's missile parts go
/// 5.0 s later, and the buff ends 10.0 s after this hit.
pub(super) fn ensnared_again(state: &mut super::State, target: u32, missile: &[u32], at: u32) {
    for &e in missile {
        state
            .table
            .free_at_q(ow3_math::add(at, 5.0f32.to_bits()), e, "missile");
    }
    if let Some(e) = entries(state, target) {
        e.ensnare_until = ow3_math::add(at, 10.0f32.to_bits());
    }
    // Its image stays with the longer time.
    let images = entries(state, target)
        .map(|e| std::mem::take(&mut e.ensnare_images))
        .unwrap_or_default();
    state.table.timed_q.retain(|t| !images.contains(&t.1));
    ensnare_images_kept(state, target, images, at);
}

/// Ensnare's missile of `caster` arrives at `target` (SPEC-0050, "The
/// buff"; c-SEA-4: ghoul 42460 at 173.498245, 78300 .. 78335): the buff
/// and its two timing parts, a walk given up at once, two effect images,
/// detection and shared vision, a short order made and ended, the new
/// order (its records, the walk); at the end of the tick the first image,
/// the short order, the target's previous order and the new order's
/// transients go. The missile's records go 5.0 s on.
/// PROVISIONAL: the frees at the buff's end and of the kept records
/// (183.1 .. 183.5) are not built.
pub(super) fn ensnared(state: &mut super::State, target: u32, missile: &[u32], at: u32) {
    for &e in missile {
        state
            .table
            .free_at_q(ow3_math::add(at, 5.0f32.to_bits()), e, "missile");
    }
    if super::cast::cannibalize_corpse(state, target, false).is_some() {
        ensnared_cannibalizing(state, target, at);
        return;
    }
    let tick = state.table.now;
    let buff = state.table.take_n(tick, 3, "ensnare: buff");
    // Only a target with a walk gets one more, given up at once (c-SEA-4: none
    // for beetle 39552, standing at its target at 220.864746).
    let walks =
        entries(state, target).is_some_and(|e| !e.captain_walk.is_empty() || !e.walk.is_empty());
    let mut given_up = Vec::new();
    if walks {
        let helper = state.table.take(tick, "search: helper");
        given_up = state.table.take_n(tick, 2, "walk: cluster and path");
        state.table.free(tick, helper, "search: helper");
    }
    let images = state.table.take_n(tick, 8, "ensnare: effect images");
    let seen = ensnare_seen(state, target);
    let short = state.table.take_n(tick, 7, "ensnare: short order");
    // A move away from its attacker given again has six of each
    // (`ai_flee_ordered`; c-SEA-4: footman 42667 at 235.898483).
    let away = entries(state, target).is_some_and(|e| e.flee_order && e.order.len() == 8);
    let n = if away { 6 } else { 5 };
    let order = state.table.take_n(tick, n, "ensnare: order");
    // A call to its captain given again has one task more (c-SEA-4: footman
    // 38520's 102825 .. 102830 at 249.540115).
    let called = state.captain_walkers.contains_key(&target)
        && entries(state, target)
            .is_some_and(|e| e.captain_cleanup.is_empty() && e.order.len() == 6);
    let transient = state
        .table
        .take_n(tick, n + usize::from(called), "ensnare: order tasks");
    let helper = state.table.take(tick, "search: helper");
    let walk = state.table.take_n(tick, 2, "walk: cluster and path");
    state.table.free(tick, helper, "search: helper");
    for k in [2, 3, 1, 0] {
        state.table.defer(images[k], "ensnare: effect images");
    }
    ensnare_images_kept(
        state,
        target,
        vec![images[6], images[7], images[5], images[4]],
        at,
    );
    state.table.defer(short[1], "ensnare: short order");
    let old = entries(state, target).map(|e| {
        // Its last target's object first (c-SEA-4: footman 41519's 83740 at
        // 189.295486).
        let mut old: Vec<u32> = e.current.take().into_iter().collect();
        old.extend(std::mem::take(&mut e.captain_tasks).into_iter().rev());
        // A move away: its six from the last; its order target and record stay
        // for the order given again (98468 .. 98463, 98461 and 98478 to
        // 241.117722).
        if away {
            old.extend(e.order.splice(1..7, order.iter().copied()).rev());
        }
        // An attack its captain gave again: its kept parts from the last, the
        // order target kept (83086 .. 83082, 83081 to 202.418198).
        if e.captain_cleanup.is_empty() && e.order.len() == 6 {
            old.extend(e.order.drain(1..).rev());
        }
        let cleanup = std::mem::take(&mut e.captain_cleanup);
        old.extend(cleanup.iter().skip(1).take(5).copied());
        // Its first and its order target stay (c-SEA-4: 42460's 77312 to
        // 183.108353).
        e.captain_cleanup = cleanup
            .iter()
            .take(1)
            .chain(cleanup.iter().skip(6))
            .copied()
            .collect();
        e.captain_walk_gone = !e.captain_walk.is_empty();
        // A summon's order of its joining (`captain_member_joins`): its attack
        // tasks and order records from the last, the order target kept
        // (c-SEA-4: beetle 39552's 80716 .. 80714, 80704 .. 80700 at
        // 182.634338, 80698 kept).
        if old.is_empty() && e.order.len() == 9 {
            let order = std::mem::take(&mut e.order);
            old.extend(order[6..].iter().rev().chain(order[1..6].iter().rev()));
            e.order = order[..1].to_vec();
        }
        old
    });
    for e in old.unwrap_or_default() {
        state.table.defer(e, "AI captain: order");
    }
    for &e in short[2..].iter().rev().chain(&short[..1]) {
        state.table.defer(e, "ensnare: short order");
    }
    for &e in transient.iter().rev() {
        state.table.defer(e, "ensnare: order tasks");
    }
    // The walk given up goes at the target's next cluster update, before
    // the units' updates of that tick (c-SEA-4: 78305, 78304 at 173.513214).
    let next = state
        .unit(Some(target))
        .and_then(|u| u.movement)
        .map_or(state.ticks + 6, |m| m.next_update.max(state.ticks + 1));
    for e in given_up.into_iter().rev() {
        state.table.late_frees.push((next, e));
    }
    if let Some(e) = entries(state, target) {
        e.ensnare_until = ow3_math::add(at, 10.0f32.to_bits());
    }
    // The captain's attack it gives again here checks 0.01 s on, then every
    // 0.5 s (c-SEA-4: footman 41519, hit at 189.295395, checks at q x.305389).
    super::movement::attack_check_after(state, target, at);
    // An attack to the group's point: its first target takes the seven records
    // of one (c-SEA-4: 86068 .. 86074 at 196.300827).
    let to_point = state
        .unit(Some(target))
        .is_some_and(|u| u.attack_move.is_some());
    if to_point
        && let Some(e) = entries(state, target)
        && e.captain_attack
    {
        e.captain_point = true;
        e.order_check = true;
    }
    // The place its captain's attack had then (c-SEA-4: beetle 39552's
    // (11055.54, 6013.12), troll 40672's at 182.634).
    let point = captain_attack_place(state, target);
    // That walk's place among the updates, by its creation (`held_order_resumed`).
    state.orders_given += 1;
    for &w in &walk {
        state.table.walk_key.insert(w, state.orders_given);
    }
    if let Some(e) = entries(state, target) {
        e.ensnare_point = point;
        e.ensnare = buff
            .into_iter()
            .chain(images[4..].iter().copied())
            .chain(seen)
            .chain(order.into_iter().filter(|_| !away))
            .chain(walk)
            .collect();
    }
}

/// The walk made at the hit is that of unit `h`'s move away given again under
/// the net.
pub(super) fn ensnared_away_walk(state: &mut super::State, h: u32) {
    let given = state
        .unit(Some(h))
        .and_then(|u| u.movement)
        .map(|m| m.given);
    let walk: Vec<u32> = entries(state, h)
        .map(|e| {
            let at = e.ensnare.len().saturating_sub(2);
            e.walk = e.ensnare.split_off(at).into_iter().rev().collect();
            e.walk_ready = true;
            e.walk.clone()
        })
        .unwrap_or_default();
    for w in walk {
        if let Some(given) = given {
            state.table.walk_key.insert(w, given);
        }
    }
}

/// The old order of a captain's member that a self-order replaces: its
/// captain's first record, then the rest (its tasks, order records and the
/// captain's kept records) from the last made (c-SEA-4: ghoul 42830's
/// 81521, then 81303 .. 81301, 81176 .. 81171 at 187.134888; ghoul 43329's
/// 81523, then 81317 .. 81315, 81272 .. 81266 at 186.246735).
fn old_order_frees(
    state: &super::State,
    (cleanup, tasks, order): (Vec<u32>, Vec<u32>, Vec<u32>),
) -> (Option<u32>, Vec<u32>) {
    let first = cleanup.first().copied();
    let mut rest: Vec<u32> = cleanup
        .into_iter()
        .skip(1)
        .chain(tasks)
        .chain(order)
        .collect();
    rest.sort_by_key(|&x| std::cmp::Reverse(state.table.creation_of(x)));
    (first, rest)
}

/// `ensnared` for a unit that orders itself to Cannibalize at the missile's
/// arrival (SPEC-0051, "Records at the order"; c-SEA-4: ghoul 43329 at
/// 186.246735, 82478 .. 82534): the Cannibalize order (an order and a task
/// action, 13 parts, a walk), then the buff (an order record, the buff and
/// its two timing parts, a walk given up at once, eight effect images,
/// detection and vision), the buff's stop (eight), and the captain's attack
/// again (six kept, five transients, a walk). At the end of the tick the
/// old order's records, the Cannibalize order's, the stop's and the
/// transients go, in the game's order.
fn ensnared_cannibalizing(state: &mut super::State, target: u32, at: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "cannibalize: order");
    let action = state.table.take(tick, "cannibalize: task action");
    let parts = state.table.take_n(tick, 13, "cannibalize: order parts");
    let helper = state.table.take(tick, "search: helper");
    let eat_walk = state.table.take_n(tick, 2, "walk: cluster and path");
    state.table.free(tick, helper, "search: helper");
    let record = state.table.take(tick, "ensnare: order record");
    let buff = state.table.take_n(tick, 3, "ensnare: buff");
    let helper = state.table.take(tick, "search: helper");
    let given_up = state.table.take_n(tick, 2, "walk: cluster and path");
    state.table.free(tick, helper, "search: helper");
    let images = state.table.take_n(tick, 8, "ensnare: effect images");
    let seen = ensnare_seen(state, target);
    let stop = state.table.take_n(tick, 8, "ensnare: stop");
    let kept = state.table.take_n(tick, 6, "ensnare: order");
    let transient = state.table.take_n(tick, 5, "ensnare: order tasks");
    let helper = state.table.take(tick, "search: helper");
    let walk = state.table.take_n(tick, 2, "walk: cluster and path");
    state.table.free(tick, helper, "search: helper");
    let old = entries(state, target)
        .map(|e| {
            e.captain_walk_gone = !e.captain_walk.is_empty();
            (
                std::mem::take(&mut e.captain_cleanup),
                std::mem::take(&mut e.captain_tasks),
                std::mem::take(&mut e.order),
            )
        })
        .unwrap_or_default();
    let (first, rest) = old_order_frees(state, old);
    let mut frees: Vec<u32> = Vec::new();
    frees.extend(first);
    frees.push(action);
    frees.extend(rest);
    frees.extend(parts[6..].iter().rev());
    frees.extend([images[2], images[3], images[1], images[0]]);
    ensnare_images_kept(
        state,
        target,
        vec![images[6], images[7], images[5], images[4]],
        at,
    );
    frees.push(parts[5]);
    frees.push(stop[1]);
    frees.extend(parts[..5].iter().rev());
    frees.extend(stop[2..7].iter().rev());
    frees.push(stop[0]);
    frees.push(order);
    frees.push(stop[7]);
    frees.push(record);
    frees.extend(transient.iter().rev());
    for e in frees {
        state.table.defer(e, "ensnare: cannibalize stopped");
    }
    // Both walks go at the target's next cluster update.
    // PROVISIONAL: the Cannibalize walk's free is not read.
    let next = state
        .unit(Some(target))
        .and_then(|u| u.movement)
        .map_or(state.ticks + 6, |m| m.next_update.max(state.ticks + 1));
    for e in [given_up[1], given_up[0], eat_walk[1], eat_walk[0]] {
        state.table.late_frees.push((next, e));
    }
    if let Some(e) = entries(state, target) {
        e.ensnare_until = ow3_math::add(at, 10.0f32.to_bits());
        e.ensnare = buff
            .into_iter()
            .chain(images[4..].iter().copied())
            .chain(seen)
            .chain(kept)
            .chain(walk)
            .collect();
    }
}

/// Unit `h` orders itself to Cannibalize at a missile's arrival (SPEC-0051,
/// "Records at the order"; c-SEA-4: ghoul 42830 at 187.134888, 82942 ..
/// 82960): an order and a task action, 13 parts, a walk and an order
/// record. At the end of the tick the old order's records, the task action
/// and the last seven parts go; the order, the first six parts and the
/// record stay with the new order.
pub(super) fn cannibalize_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let order = state.table.take(tick, "cannibalize: order");
    let action = state.table.take(tick, "cannibalize: task action");
    let parts = state.table.take_n(tick, 13, "cannibalize: order parts");
    walk_made_at_order(state, h);
    let record = state.table.take(tick, "cannibalize: order record");
    let old = entries(state, h)
        .map(|e| {
            e.captain_walk_gone = !e.captain_walk.is_empty();
            e.captain_attack = false;
            // An attack of its own ends with all its records (c-SEA-4: ghoul 42894's 117728
            // .. 117722 at 293.911316).
            let mut tasks = std::mem::take(&mut e.captain_tasks);
            if std::mem::take(&mut e.own_attack) {
                tasks.extend(e.current.take());
                tasks.extend(
                    std::mem::take(&mut e.target_death)
                        .into_iter()
                        .map(|(_, o)| o),
                );
            }
            // A harvest given up short of its tree has the part of its arrival still
            // (c-SEA-4: ghoul 42830's 117926 at 302.000011).
            tasks.extend(std::mem::take(&mut e.harvest_arrive));
            (
                std::mem::take(&mut e.captain_cleanup),
                tasks,
                std::mem::take(&mut e.order),
            )
        })
        .unwrap_or_default();
    let (first, rest) = old_order_frees(state, old);
    let frees: Vec<u32> = first
        .into_iter()
        .chain([action])
        .chain(rest)
        .chain(parts[6..].iter().rev().copied())
        .collect();
    for e in frees {
        state.table.defer(e, "cannibalize: old order");
    }
    if let Some(e) = entries(state, h) {
        // The task target goes at the cast's start (c-SEA-4: 82948 at
        // 187.728653).
        e.cast_start = vec![parts[4]];
        e.order = std::iter::once(order)
            .chain(parts[..4].iter().copied())
            .chain([parts[5], record])
            .collect();
    }
}

/// The corpse `corpse` unit `h` ate is used up (SPEC-0051, "The end at full
/// life"; c-SEA-4: 89963 and 89964 at 208.528641): the watch for full life
/// and the heal go (83169, 83168), then the corpse with its order's ability
/// target (82949), as at a removal by beetles.
pub(super) fn cannibalize_corpse_removed(state: &mut super::State, h: u32, corpse: u32) {
    let channel = entries(state, h).map(|e| {
        // The order's records: the order, four parts, the ability target, what
        // waits behind it (`cannibalize_ordered`).
        if e.order.len() == 7 {
            e.impact = vec![e.order.remove(5)];
        }
        std::mem::take(&mut e.eating)
    });
    for e in channel.unwrap_or_default() {
        state.table.defer(e, "cannibalize: channel");
    }
    beetles_corpse_removed(state, h, corpse);
}

/// Whether captain `key` gives its member `h`, without an order now, `move` on
/// itself (SPEC-0027, "A member without an order"): outside the inner range
/// always (c-SEA-4: ghoul 42830 at 208.540375), inside it while the captain
/// is on its way home.
/// PROVISIONAL: the order for the captain's target to one inside is not given.
fn captain_calls_idle(state: &super::State, key: i32, h: u32) -> bool {
    let Some(members) = state.table.captain_members.get(&key) else {
        return false;
    };
    let inner = 800.0 + 25.0 * members.len().min(7) as f32;
    members.contains(&h)
        && (!captain_within(state, key, inner).contains(&h)
            || (state.captains_retreating.contains(&key)
                && !super::follow::agent_at_goal(state, key)))
}

/// The Cannibalize order of unit `h` ends (SPEC-0051, "The end at full life";
/// c-SEA-4: ghoul 42830 at 208.540375, 89965 .. 90000): the order waiting
/// behind it is over at once, one task; then the ability's 851974, three
/// records. Each time its captain may give it `move` (`captain_calls_idle`). At the end of the tick go the old order's parts from the last
/// and its order, the first task, the waiting order, the first move's records,
/// the second order's between them, and the second move's transient ones.
pub(super) fn cannibalize_order_ended(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let place = captain_key(state, h)
        .filter(|&k| captain_calls_idle(state, k, h))
        .and_then(|k| state.captain_agents.get(&k))
        .map(|a| super::movement::absolute(a.origin, min));
    let mut old = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    let waiting = if old.len() > 1 { old.pop() } else { None };
    walk_dropped(state, h);
    // A home order that waited starts in full, with its own record as the first,
    // and the ability's 851974 takes its place: the captain calls once (c-SEA-4:
    // ghoul 42460 at 265.532562, 108329 .. 108362, its record 102159).
    let home = entries(state, h).and_then(|e| e.home_waiting.take());
    let home = waiting.filter(|&w| home == Some(w));
    let captain_move = |state: &mut super::State| -> Vec<u32> {
        let Some(place) = place else {
            return Vec::new();
        };
        let parts = state.table.take_n(tick, 13, "captain: member's move");
        super::movement::captain_home_move(state, h, place);
        if let Some(type_id) = state.unit(Some(h)).map(|u| u.type_id) {
            let reach = super::training::captain_reach(state, type_id);
            state.captain_walkers.insert(h, reach);
        }
        walk_made_at_order(state, h);
        parts
    };
    let (idle, waiting, first) = if let Some(record) = home {
        let parts = state.table.take_n(tick, 12, "cannibalize: home order");
        let at = captain_key(state, h)
            .and_then(|k| captain_home(state, k))
            .or(place);
        if let Some(at) = at {
            super::movement::captain_home_move(state, h, at);
            walk_made_at_order(state, h);
        }
        (None, None, std::iter::once(record).chain(parts).collect())
    } else {
        let idle = state.table.take(tick, "cannibalize: idle");
        (Some(idle), waiting, captain_move(state))
    };
    walk_dropped(state, h);
    let again = state.table.take_n(tick, 3, "cannibalize: second order");
    let second = captain_move(state);
    let mut ended: Vec<u32> = old.into_iter().rev().chain(idle).chain(waiting).collect();
    if first.is_empty() {
        ended.extend([again[1], again[2], again[0]]);
    } else {
        ended.extend(first[7..].iter().rev());
        ended.push(again[1]);
        ended.extend(first[..7].iter().rev());
        ended.extend([again[2], again[0]]);
        ended.extend(second[7..].iter().rev());
    }
    for e in ended {
        state.table.defer(e, "cannibalize: order ended");
    }
    if let Some(e) = entries(state, h) {
        e.captain_attack = false;
        e.captain_point = false;
        e.order = second.into_iter().take(7).rev().collect();
    }
}

/// Unit `h`'s order ends with nothing after it: its kept records go, in the
/// order they are stored. A home order given to the group in full has one more
/// record for the arrival, given up at once before the order's own (c-SEA-4:
/// footman 38346's 107598 .. 107593, 107591, 107818, 107607 at 263.836395).
/// One whose walk gave up short of its place (`gave_up`) makes the three-object
/// order for each of the two: after the first of the order's records, and after
/// its own (SPEC-0025, "Blocked units"; c-SEA-4: footman 42667's 108814 .. 108820
/// at 267.586975, freed 107623, 108816 .. 108814, 107622 .. 107616, 108817,
/// 107630, 108819, 108820, 108818; footman 41519 at 270.496979).
pub(super) fn order_let_go(state: &mut super::State, h: u32, gave_up: bool) {
    let tick = state.table.now;
    let (mut order, own) = entries(state, h)
        .map(|e| {
            let own = e
                .home_record
                .take()
                .filter(|&o| e.order.first() == Some(&o));
            (std::mem::take(&mut e.order), own)
        })
        .unwrap_or_default();
    if own.is_some() {
        order.remove(0);
        let first = if gave_up {
            state.table.take_n(tick, 3, "captain: at home")
        } else {
            Vec::new()
        };
        let at = order.len().min(1);
        order.splice(at..at, first.into_iter().rev());
        order.push(state.table.take(tick, "captain: at home"));
        order.extend(own);
        if gave_up {
            let second = state.table.take_n(tick, 3, "captain: at home");
            order.extend([second[1], second[2], second[0]]);
        }
    } else if order.first().map(|&e| state.table.creation_of(e))
        < order.last().map(|&e| state.table.creation_of(e))
    {
        // Without that arrival they go from the last (c-SEA-4: the Crypt Lord's 113213 ..
        // 113208, 113206 at 291.528687).
        order.reverse();
    }
    for e in order {
        state.table.defer(e, "order let go");
    }
}

/// Unit `h`, sent home by its captain, gave up its walk short of the place: the end of
/// the move and the giving up each make the three-object order, the first freed after the
/// first of the order's records, the second after the last (c-SEA-4: headhunter 40122 at
/// 298.517578, 118774, 119558 .. 119556, 118773 .. 118767, 119560, 119561, 119559).
pub(super) fn home_walk_given_up(state: &mut super::State, h: u32) {
    let sent = entries(state, h).is_some_and(|e| !e.order.is_empty() && e.home_record.is_none());
    let computer = state.unit(Some(h)).is_some_and(|u| {
        state
            .setup
            .slots
            .get(u.owner as usize)
            .is_some_and(|s| s.controller == super::players::CONTROL_COMPUTER)
    });
    if !sent || !computer {
        return;
    }
    let tick = state.table.now;
    let first = state.table.take_n(tick, 3, "captain: at home");
    let second = state.table.take_n(tick, 3, "captain: at home");
    if let Some(e) = entries(state, h) {
        e.order.splice(1..1, first.into_iter().rev());
        e.order.extend([second[1], second[2], second[0]]);
    }
}

/// The target `dead` that members took themselves dies while their captain's
/// lives (SPEC-0027, "A member without an order", case 2; c-SEA-4: murloc
/// 36758, the Blood Mage's, at 199.908325, 87288 .. 87305): each is given its
/// captain's attack again, 15 records and a walk. At the end of the tick go
/// the order's record, its target's object, its old order's records from the
/// last, the task, the notice and the last six parts.
/// PROVISIONAL: a member outside the inner range is left out (case 1).
pub(super) fn captain_member_target_died(state: &mut super::State, dead: u32) {
    let alive = |state: &super::State, t: u32| state.unit(Some(t)).is_some_and(|u| u.alive);
    let mut members = Vec::new();
    for (key, list) in &state.table.attack_members {
        let other = state
            .table
            .attack_targets
            .get(key)
            .is_some_and(|&t| t != dead && alive(state, t));
        // A captain whose next target it was is told in its own turn
        // (`captain_next_died`).
        let other = other && state.table.attack_next.get(key) != Some(&dead);
        if other && !state.captains_retreating.contains(key) {
            members.extend(list.iter().copied());
        }
    }
    members.retain(|&h| {
        attack_target_of(state, h) == Some(dead)
            && state.table.captain_in_range.contains(&h)
            && state
                .unit(Some(h))
                .is_some_and(|u| u.alive && u.casting.is_none() && u.entries.captain_attack)
    });
    for h in members {
        if let Some(point) = captain_attack_place(state, h) {
            member_ordered_again(state, h, dead, point);
        }
    }
}

/// The next target `dead` of captain `key` dies while its target lives (SPEC-0027,
/// "The dead unit was only the next target"; c-SEA-4: the Orc defense captain at
/// 291.906647, ghoul 42460 its next target, beetle 39552 its target): its members
/// on the dead unit are given the attack to the place of the captain's target, and
/// the slot is emptied. Whether it is such a captain.
fn captain_next_died(state: &mut super::State, key: i32, members: &[u32], dead: u32) -> bool {
    if state.table.attack_next.get(&key) != Some(&dead) || state.captains_retreating.contains(&key)
    {
        return false;
    }
    let target = state
        .table
        .attack_targets
        .get(&key)
        .copied()
        .or_else(|| super::base::target_of(state, key));
    let Some(point) = target
        .filter(|&t| t != dead && state.unit(Some(t)).is_some_and(|u| u.alive))
        .and_then(|t| super::movement::position_of(state, t))
    else {
        return false;
    };
    for &h in members {
        // PROVISIONAL: a member of an attack captain outside the inner range is left
        // out, as in `captain_member_target_died`.
        let goes = attack_target_of(state, h) == Some(dead)
            && (key < ATTACK_CAPTAIN || state.table.captain_in_range.contains(&h))
            && state
                .unit(Some(h))
                .is_some_and(|u| u.alive && u.casting.is_none() && u.entries.captain_attack);
        if goes {
            member_ordered_again(state, h, dead, point);
        }
    }
    state.table.attack_next.remove(&key);
    true
}

/// The target `dead` of the defense captain `key`, taken from what its AI knows, dies
/// with a next target alive: the captain takes that one, and its group gets the step,
/// near by the place of the enemy its AI keeps, the dead one too; the AI forgets it
/// then, before the captains told later (SPEC-0027, "Which unit the agent goes to";
/// c-SEA-4: the Orc one at 294.145111, beetle 39552, then ghoul 42894, 117985 ..
/// 117989, the attack captain's step after it with its agent's walk first). Whether it
/// did.
/// PROVISIONAL: read on this one, its only member on the next target already.
fn defense_takes_next(state: &mut super::State, key: i32, dead: u32, at: [u32; 2]) -> bool {
    if key >= ATTACK_CAPTAIN || super::base::target_of(state, key) != Some(dead) {
        return false;
    }
    let members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let next = state
        .table
        .attack_next
        .get(&key)
        .copied()
        .filter(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
    let Some(next) = next.filter(|_| !members.is_empty()) else {
        return false;
    };
    if members
        .iter()
        .any(|&h| attack_target_of(state, h) == Some(dead))
    {
        return false;
    }
    state.table.attack_members.insert(key, members);
    state.table.attack_next.remove(&key);
    state.table.attack_targets.insert(key, next);
    let gone = (super::base::kept_by(state, key) == Some(dead)).then_some(dead);
    let near = agent_near(state, key, gone.unwrap_or(next));
    let after = AfterDeath {
        gone,
        at,
        ..AfterDeath::default()
    };
    captain_step_after(state, key, near, Vec::new(), &after);
    super::base::target_forgotten(state, key, dead);
    true
}

/// Member `h`, whose target `dead` died, is given its captain's attack to `point`
/// again (`captain_member_target_died`).
fn member_ordered_again(state: &mut super::State, h: u32, dead: u32, point: [u32; 2]) {
    let tick = state.table.now;
    let notice = state.table.take(tick, "captain: own target died");
    let order = state.table.take(tick, "captain: own target died");
    let task = state.table.take(tick, "captain: own target died");
    let parts = state.table.take_n(tick, 12, "captain: attack order parts");
    // A swing whose damage point is due keeps its cooldown, as at any death
    // (SPEC-0016; c-SEA-4: ghoul 42460 on peon 42556 at 271.874878, its next swing
    // at 272.789).
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    super::attack::swing_cut(state, h, now);
    super::movement::captain_attack_point(state, h, point);
    walk_made_at_order(state, h);
    // The record of its captain's step goes first, made after its order's parts
    // (c-SEA-4: 109872 and 109873 of 271.0 at 271.874969).
    let made = entries(state, h).and_then(|e| {
        Some((
            e.captain_cleanup.first().copied()?,
            e.captain_cleanup.last().copied()?,
        ))
    });
    if let Some((first, last)) = made
        && (first == last || state.table.creation_of(first) > state.table.creation_of(last))
        && let Some(e) = entries(state, h)
    {
        let record = e.captain_cleanup.remove(0);
        state.table.defer(record, "captain: own target died");
    }
    let old = entries(state, h)
        .map(|e| {
            let mut old: Vec<u32> = e.current.take().into_iter().collect();
            let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut e.target_death)
                .into_iter()
                .partition(|d| d.0 == dead);
            e.target_death = kept;
            old.extend(gone.into_iter().map(|d| d.1));
            old.extend(std::mem::take(&mut e.captain_tasks).into_iter().rev());
            old.extend(
                std::mem::replace(&mut e.order, parts[..6].to_vec())
                    .into_iter()
                    .rev(),
            );
            old.extend(std::mem::take(&mut e.captain_cleanup).into_iter().rev());
            old
        })
        .unwrap_or_default();
    state.table.defer(order, "captain: own target died");
    for e in old {
        state.table.defer(e, "captain: own target died");
    }
    state.table.defer(task, "captain: own target died");
    state.table.defer(notice, "captain: own target died");
    for &e in parts[6..].iter().rev() {
        state.table.defer(e, "captain: attack order parts");
    }
}

/// The target `dead` of the defense captain of `player`, taken from what its AI
/// knows, dies: each member on it gets the stop of an attack captain's
/// (`captain_target_died`) before the group order (c-SEA-4: headhunter 38423 at
/// 256.170807, 105264 .. 105281).
pub(super) fn defense_members_stopped(state: &mut super::State, player: i32, dead: u32) {
    let tick = state.table.now;
    let Some(point) = super::movement::position_of(state, dead) else {
        return;
    };
    let mut members = state
        .table
        .captain_members
        .get(&player)
        .cloned()
        .unwrap_or_default();
    members.retain(|&h| {
        attack_target_of(state, h) == Some(dead)
            && state
                .unit(Some(h))
                .is_some_and(|u| u.alive && u.casting.is_none())
    });
    // They stop where they are at the death and search at their next update
    // (c-SEA-4: 38423 at (8638.15, 8324.49), 0.014923 s after its update of
    // 256.155884, searching at 256.185730).
    let at = state.event_time.unwrap_or_else(|| state.timers.time());
    for h in members {
        super::movement::stop_at(state, h, at);
        let notice = state.table.take(tick, "captain: death notice");
        let order = state.table.take(tick, "captain: attack order");
        let task = state.table.take(tick, "captain: attack order task");
        // One with a life of 100 or less gets no attack after its stop.
        let low = state
            .unit(Some(h))
            .is_some_and(|u| f32::from_bits(u.life.value()) <= 100.0);
        let parts = if low {
            Vec::new()
        } else {
            state.table.take_n(tick, 12, "captain: attack order parts")
        };
        let kept = parts.len() / 2;
        if !low {
            super::movement::captain_attack_point(state, h, point);
            walk_made_at_order(state, h);
        }
        let old = entries(state, h)
            .map(|e| {
                let mut old: Vec<u32> = e.current.take().into_iter().collect();
                old.extend(std::mem::take(&mut e.captain_tasks).into_iter().rev());
                let kept: Vec<u32> = parts[..kept].iter().rev().copied().collect();
                old.extend(std::mem::replace(&mut e.order, kept).into_iter().rev());
                old.extend(std::mem::take(&mut e.captain_cleanup).into_iter().rev());
                old
            })
            .unwrap_or_default();
        state.table.defer(order, "captain: attack order");
        for e in old {
            state.table.defer(e, "captain: attack order");
        }
        state.table.defer(task, "captain: attack order task");
        state.table.defer(notice, "captain: death notice");
        for &e in parts[kept..].iter().rev() {
            state.table.defer(e, "captain: attack order parts");
        }
    }
}

/// Notes the units the captains hold as target or next target, at the start of
/// each tick: a new one counts as taken before the last tick's orders.
pub(super) fn captain_watches_noted(state: &mut super::State) {
    let before = std::mem::replace(&mut state.table.orders_noted, state.orders_given);
    let based = super::base::with_target(state);
    // The target a defense captain took from what its AI knows is watched as well.
    let taken: Vec<(i32, u32)> = based
        .iter()
        .filter_map(|&p| Some((p, super::base::target_of(state, p)?)))
        .collect();
    let t = &mut state.table;
    let held: std::collections::BTreeSet<(i32, u32)> = t
        .attack_targets
        .iter()
        .chain(&t.attack_next)
        .map(|(&key, &unit)| (key, unit))
        .chain(taken)
        .collect();
    // A captain keeps its place among those who watch a unit when it replaces it in
    // both slots, and when it takes it again (SPEC-0027, "A captain keeps its place,
    // a member loses it"; c-SEA-4: the Orc attack captain on ghoul 42460 from 280.0).
    // PROVISIONAL: one left without any target watches none.
    let holds: std::collections::BTreeSet<i32> = held.iter().map(|k| k.0).chain(based).collect();
    let objects = &state.objects;
    t.captain_watches.retain(|k, _| {
        holds.contains(&k.0) && matches!(objects.get(&k.1), Some(super::Object::Unit(u)) if u.alive)
    });
    // A new target starts its captain's count (SPEC-0027, "In combat").
    let targets = &t.attack_targets;
    t.captain_runs.retain(|k, _| targets.contains_key(k));
    for &k in targets.keys().filter(|&&k| k >= ATTACK_CAPTAIN) {
        t.captain_runs.entry(k).or_insert(NEW_TARGET_RUNS);
    }
    for k in held {
        t.captain_watches.entry(k).or_insert(before);
    }
}

/// The members among `hit` that took `dead` as their target before their captain
/// `key` did, in the order they took it: one goes on with its order at once, with
/// a walk, its swing and cooldown lost; one in its backswing at the end of that
/// (`movement::target_died`). Those that walk and those that swing back.
fn told_first(
    state: &mut super::State,
    key: i32,
    dead: u32,
    hit: &[u32],
    end_frees: &mut Vec<u32>,
    walks: &mut Vec<(u32, Vec<u32>)>,
) -> (Vec<u32>, Vec<u32>) {
    let (mut walking, mut swinging) = (Vec::new(), Vec::new());
    let Some(&captain) = state.table.captain_watches.get(&(key, dead)) else {
        return (walking, swinging);
    };
    let mut first: Vec<(u64, u32, [u32; 2])> = hit
        .iter()
        .filter_map(|&h| {
            let u = state.unit(Some(h))?;
            let (target, taken) = u.target_taken?;
            let point = u.entries.captain_order_point.or(u.entries.group_point)?;
            (target == dead && taken <= captain).then_some((taken, h, point))
        })
        .collect();
    first.sort_unstable();
    let tick = state.table.now;
    let now = state.event_time.unwrap_or_else(|| state.timers.time());
    for (_, h, point) in first {
        let back = state
            .unit(Some(h))
            .is_some_and(|u| f32::from_bits(u.backswing_end) > f32::from_bits(now));
        let tasks: Vec<u32> = entries(state, h)
            .map(|e| {
                end_frees.extend(e.current.take());
                std::mem::take(&mut e.captain_tasks)
                    .into_iter()
                    .rev()
                    .collect()
            })
            .unwrap_or_default();
        if back {
            if let Some(e) = entries(state, h) {
                e.acquisition.extend(tasks);
            }
            super::movement::captain_order_waits(state, h, point);
            swinging.push(h);
            continue;
        }
        end_frees.extend(tasks);
        let helper = state.table.take(tick, "walk: search helper");
        let walk = state.table.take_n(tick, 2, "walk: cluster and path");
        state.table.free(tick, helper, "walk: search helper");
        walks.push((h, walk));
        if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h) {
            u.attack = None;
        }
        super::movement::captain_attack_point(state, h, point);
        walking.push(h);
    }
    (walking, swinging)
}

/// Attack captain `key` lost its target `dead` at its home, with no next one: its
/// group is ordered to `goal` on the AI move (SPEC-0027, "The target is gone while the
/// captain is at its home"; c-SEA-4: the Orc captain to troll 35672 at 295.622498,
/// 118671 .. 118760). `walks` are those of the attack given again just before.
fn captain_goes_on(
    state: &mut super::State,
    key: i32,
    dead: u32,
    goal: [u32; 2],
    walks: &[(u32, Vec<u32>)],
) {
    state.table.captain_hands_all.remove(&key);
    state.table.attack_targets.remove(&key);
    state.table.attack_next.remove(&key);
    state.ai_attack_points.insert(key, goal);
    // The walks go with the agent's old one at its next update, the newest first
    // (c-SEA-4: 118670, 118669 .. 118579, 118283, 118282 at 295.637421).
    let mut gone: Vec<Vec<u32>> = walks.iter().map(|(_, w)| w.clone()).collect();
    let members = state
        .table
        .captain_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    for h in members.iter().copied().chain([dead]) {
        let Some(e) = entries(state, h) else { continue };
        let mut stale: Vec<u32> = std::mem::take(&mut e.stale)
            .into_iter()
            .map(|(_, x)| x)
            .collect();
        if h == dead {
            stale.extend(std::mem::take(&mut e.walk));
        }
        gone.extend(stale.chunks(2).map(<[u32]>::to_vec));
        // What the attack given again keeps goes after the new order's task, from the
        // last (118677, then 118571 .. 118566).
        if h != dead {
            let kept = std::mem::take(&mut e.captain_cleanup);
            e.order.extend(kept.into_iter().rev());
            e.captain_attack = false;
            e.captain_point = false;
            e.formation_attack = false;
        }
    }
    for h in members {
        super::movement::attack_dropped(state, h);
    }
    gone.extend(state.table.agent_walks.remove(&key));
    gone.extend(state.table.attack_pairs.remove(&key));
    for w in &mut gone {
        w.sort_by_key(|&e| state.table.creation_of(e));
    }
    gone.retain(|w| !w.is_empty());
    let (old, mut all): (Vec<_>, Vec<_>) = std::mem::take(&mut state.table.agent_walks_gone)
        .into_iter()
        .partition(|(k, _)| *k == key);
    gone.extend(old.into_iter().map(|(_, w)| w));
    gone.sort_by_key(|w| std::cmp::Reverse(w.last().map(|&e| state.table.creation_of(e))));
    all.extend(gone.into_iter().map(|w| (key, w)));
    state.table.agent_walks_gone = all;
    let end = super::movement::order_tick_end(state);
    super::attack_group_ordered(state, key, goal, Some(end));
}

/// The target `dead` of a captain's attack members dies (SPEC-0027; c-SEA-4:
/// creep 35748 at 177.569778, 79202 .. 79337): before the death's own
/// records, each member on its captain's attack on it, in member order, is
/// given the attack order again (a notice, the order and its task, 12
/// parts, a walk); then the captain's agent walk, a movement group and one
/// record per member; then each of those members takes its new target at
/// once (4 records, a walk). At the end of the tick each member's notice,
/// order and task, its old order's records and the new order's last six
/// parts go, and every member's record of its captain's arrival.
/// A member that took it before its captain did is told of the death first: its
/// attack is over by then, and it goes on with its order (SPEC-0027, "Who is told
/// of the death first"; c-SEA-4: footmen 42456 and 41519 at 249.939285).
/// PROVISIONAL: the later frees of the kept records are not built.
pub(super) fn captain_target_died(state: &mut super::State, dead: u32) {
    let mut groups: Vec<(i32, Vec<u32>)> = state
        .table
        .attack_members
        .iter()
        .map(|(&k, m)| (k, m.clone()))
        .collect();
    for player in super::base::with_target(state) {
        if super::base::target_of(state, player) == Some(dead)
            && !groups.iter().any(|&(k, _)| k == player)
        {
            groups.push((player, Vec::new()));
        }
    }
    // The captain that took it first is told first (c-SEA-4: troll 39976 at
    // 255.213318, the Human attack captain, then the defense captain).
    groups.sort_by_key(|&(k, _)| {
        state
            .table
            .captain_watches
            .get(&(k, dead))
            .copied()
            .unwrap_or(u64::MAX)
    });
    captain_targets_gone(state, dead, groups, false);
}

/// Hero `hidden`, away in its Mirror Image, is lost to the captains that have it as their
/// target, as at its death (`captain_target_died`).
/// PROVISIONAL: read on an attack captain with a next target; one with the hero as its
/// next target only is not told.
pub(super) fn captain_target_hidden(state: &mut super::State, hidden: u32) {
    let groups: Vec<(i32, Vec<u32>)> = state
        .table
        .attack_members
        .iter()
        .filter(|(k, _)| state.table.attack_targets.get(k) == Some(&hidden))
        .map(|(&k, m)| (k, m.clone()))
        .collect();
    captain_targets_gone(state, hidden, groups, false);
}

/// The runs of an attack captain's timer after which it drops its target, and the
/// count a new target starts with (SPEC-0027, "In combat").
const TARGET_RUNS: i32 = 3;
const NEW_TARGET_RUNS: i32 = -3;

/// The attack captains' own 1.0 s timers at whole second `second`: a run counts while the
/// target can move and either walks without a target of its own or is more than 800 from
/// the captain; above 0 a member's running cooldown sets the count to 0 again, and at 3
/// the target is treated as gone (SPEC-0027, "In combat"; c-SEA-4: the Undead captain's
/// headhunter 38423 at 298.000000, 119422 .. 119451, the count from Blademaster 43647
/// taken at 292.200134).
pub(super) fn captain_targets_timed(state: &mut super::State, second: u32) {
    let targets: Vec<(i32, u32)> = state
        .table
        .attack_targets
        .iter()
        .filter(|&(&k, _)| k >= ATTACK_CAPTAIN)
        .map(|(&k, &t)| (k, t))
        .collect();
    for (key, target) in targets {
        let Some(u) = state.unit(Some(target)).filter(|u| u.alive) else {
            continue;
        };
        let moves = state
            .data
            .units
            .get(&u.type_id)
            .is_some_and(|d| f32::from_bits(d.speed) > 0.0);
        let free = u
            .movement
            .is_some_and(|m| !matches!(m.order, super::movement::Order::Attack { .. }));
        let far = state.captain_agents.get(&key).is_some_and(|agent| {
            let min = [state.world_bounds[0], state.world_bounds[1]];
            let at = super::movement::absolute(agent.place_at(second), min);
            super::movement::position_at_order(state, target).is_some_and(|p| {
                let (dx, dy) = (
                    f32::from_bits(p[0]) - f32::from_bits(at[0]),
                    f32::from_bits(p[1]) - f32::from_bits(at[1]),
                );
                dx * dx + dy * dy > 800.0 * 800.0
            })
        });
        if !moves || !(free || far) {
            continue;
        }
        let members = state
            .table
            .attack_members
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let cooling = members.iter().any(|&h| {
            state
                .unit(Some(h))
                .is_some_and(|u| u.alive && f32::from_bits(u.cooldown_end) > f32::from_bits(second))
        });
        let runs = state
            .table
            .captain_runs
            .entry(key)
            .or_insert(NEW_TARGET_RUNS);
        *runs += 1;
        if *runs > 0 && cooling {
            *runs = 0;
        }
        if *runs >= TARGET_RUNS {
            state.table.captain_runs.remove(&key);
            // The queue stands at the second itself (c-SEA-4: ghoul 43414's check at q
            // 298.009979, after the updates of q 298.008392).
            let before = state.event_time.replace(second);
            captain_targets_gone(state, target, vec![(key, members)], true);
            state.event_time = before;
        }
    }
}

/// The captains of `groups`, each with its members, lose `dead`: it died
/// (`captain_target_died`; it can be marked as living still), or one of them `dropped` it
/// (`captain_targets_timed`).
fn captain_targets_gone(
    state: &mut super::State,
    dead: u32,
    groups: Vec<(i32, Vec<u32>)>,
    dropped: bool,
) {
    let tick = state.table.now;
    let at = super::movement::position_of(state, dead).unwrap_or_default();
    for (key, members) in groups {
        if [&state.table.attack_targets, &state.table.attack_next]
            .iter()
            .any(|held| held.get(&key) == Some(&dead))
        {
            state.table.captain_hands_all.insert(key);
        }
        if captain_next_died(state, key, &members, dead) {
            continue;
        }
        if defense_takes_next(state, key, dead, at) {
            continue;
        }
        let hit: Vec<u32> = members
            .iter()
            .copied()
            .filter(|&h| {
                // Standing on it too, not one held out of reach (c-SEA-4: ghoul
                // 42894 standing on 40672 at 183.108261 is, beetle 39552, held
                // from 182.633453, is not); one handed the target in the inner range as well
                // (footmen 43219, 42667 at 202.418106).
                state.unit(Some(h)).is_some_and(|u| {
                    u.alive
                        && u.entries.captain_attack
                        && (u.attack.is_some_and(|a| a.target == dead)
                            || (u.movement.is_some_and(|m| {
                                m.order == super::movement::Order::Attack { target: dead }
                            }) && !super::attack::held(state, h)))
                })
            })
            .collect();
        if hit.is_empty() && !dropped {
            continue;
        }
        let mut end_frees: Vec<u32> = Vec::new();
        let mut walks: Vec<(u32, Vec<u32>)> = Vec::new();
        let mut stopped: Vec<u32> = Vec::new();
        let (walking, swinging) = told_first(state, key, dead, &hit, &mut end_frees, &mut walks);
        let hit: Vec<u32> = hit
            .into_iter()
            .filter(|h| !walking.contains(h) && !swinging.contains(h))
            .collect();
        // One outside the inner range gets the move to the captain unit, a part more
        // (SPEC-0027, "A member without an order", case 1; c-SEA-4: footman 38346 at
        // 255.213318, 104908 .. 104926).
        // PROVISIONAL: with a next target it is given the attack too.
        let last = !state
            .table
            .attack_next
            .get(&key)
            .is_some_and(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
        let told_at = step_time(state);
        for &h in &hit {
            // Its captain's target is offered to it once more (c-SEA-4: grunt 38455
            // at 295.622498, alerted to 298.622040).
            super::movement::alert(state, h, told_at);
            let notice = state.table.take(tick, "captain: death notice");
            let order = state.table.take(tick, "captain: attack order");
            let task = state.table.take(tick, "captain: attack order task");
            // Those three are its stop; one with a life of 100 or less gets no
            // attack after it (SPEC-0027, "The target dies"; c-SEA-4: ghoul 42460
            // at 55 and beetle 39552 at 95 at 232.360840).
            let low = state
                .unit(Some(h))
                .is_some_and(|u| f32::from_bits(u.life.value()) <= 100.0);
            let parts = if low {
                stopped.push(h);
                Vec::new()
            } else {
                let outside = last && !state.table.captain_in_range.contains(&h);
                let parts = state.table.take_n(
                    tick,
                    if outside { 13 } else { 12 },
                    "captain: attack order parts",
                );
                let helper = state.table.take(tick, "walk: search helper");
                let walk = state.table.take_n(tick, 2, "walk: cluster and path");
                state.table.free(tick, helper, "walk: search helper");
                walks.push((h, walk));
                parts
            };
            let kept_parts = parts.len().saturating_sub(6);
            let mut reorder_parts = std::mem::take(&mut state.table.reorder_parts);
            let made: std::collections::BTreeMap<u32, u64> = entries(state, h)
                .map(|e| e.captain_cleanup.clone())
                .unwrap_or_default()
                .into_iter()
                .map(|e| (e, u64::from(state.table.creation_of(e))))
                .collect();
            #[allow(clippy::type_complexity)]
            let (arrival, arrival_kept, old, order_kept, rest): (
                Option<u32>,
                Option<u32>,
                Vec<u32>,
                Vec<u32>,
                Vec<u32>,
            ) = entries(state, h)
                .map(|e| {
                    let tasks: Vec<u32> = std::mem::take(&mut e.captain_tasks)
                        .into_iter()
                        .rev()
                        .collect();
                    let mut cleanup = std::mem::take(&mut e.captain_cleanup);
                    // A computer tail's last, first in the list, stays (c-SEA-4:
                    // footman 38346's 103479 at 255.213409).
                    if cleanup.len() > 7 {
                        e.computer_kept.push(cleanup.remove(0));
                    }
                    // One given its attack alone has no member record, only its
                    // order's parts (c-SEA-4: the Blood Mage's 103344 .. 103339).
                    let parts_only = cleanup.len() > 1
                        && made.get(&cleanup[0]) < cleanup.last().and_then(|c| made.get(c));
                    let arrival = (!parts_only).then(|| cleanup.first().copied()).flatten();
                    // A re-order's parts kept from the one before go from the
                    // last (c-SEA-4: 79210 .. 79205 at 183.108353).
                    let rest: Vec<u32> =
                        cleanup.into_iter().skip(usize::from(!parts_only)).collect();
                    if !rest.is_empty() && rest.iter().all(|r| reorder_parts.contains(r)) {
                        for r in &rest {
                            reorder_parts.remove(r);
                        }
                    }
                    // An Ensnare's end record kept follows the arrival (c-SEA-4:
                    // 42460's 81621 at 188.502136).
                    let arrival_kept = e.ensnare_kept.take();
                    // Its target's object first (c-SEA-4: 43414's 78866 at
                    // 183.108353).
                    // A resumed order's kept records after its tasks (c-SEA-4: the
                    // Crypt Lord's 80925 .. 80921).
                    let order = std::mem::take(&mut e.order);
                    // The order kept with an Ensnare that has ended goes after
                    // its tasks, from the last (c-SEA-4: footman 41519's 83927 ..
                    // 83923 of 189.295395, at 202.418198).
                    let netted: Vec<u32> = if e.ensnare.len() == 11 {
                        e.ensnare.drain(6..11).rev().collect()
                    } else {
                        Vec::new()
                    };
                    let old: Vec<u32> = e
                        .current
                        .take()
                        .into_iter()
                        .chain(tasks)
                        .chain(netted)
                        .collect();
                    e.captain_cleanup = parts[..kept_parts].to_vec();
                    // Its walks from here are its own (c-SEA-4: 42894's walk of
                    // 177.849197 freed at 177.948990).
                    e.group_walk = false;
                    (arrival, arrival_kept, old, order, rest)
                })
                .unwrap_or_default();
            let (mut old, mut rest) = (old, rest);
            // Its order's kept records, from the last made (c-SEA-4: the Crypt
            // Lord's 80925 .. 80921; 42460's 81289 .. 81283 at 188.502136).
            let mut order_kept = order_kept;
            order_kept.sort_by_key(|&x| std::cmp::Reverse(state.table.creation_of(x)));
            old.extend(order_kept);
            // The kept parts from the last made (c-SEA-4: 79210 .. 79205 at
            // 183.108353; 42460's 81289 .. 81283 at 188.502136).
            rest.sort_by_key(|&x| std::cmp::Reverse(state.table.creation_of(x)));
            old.extend(rest);
            end_frees.extend(arrival);
            end_frees.extend(arrival_kept);
            end_frees.push(order);
            end_frees.extend(old);
            end_frees.push(task);
            end_frees.push(notice);
            end_frees.extend(parts[kept_parts..].iter().rev());
            state.table.reorder_parts = reorder_parts;
            state
                .table
                .reorder_parts
                .extend(parts[..kept_parts].iter().copied());
        }
        // The common step with a member stopped alone, or with the captain near its
        // new target (c-SEA-4: 232.360840, 216 from troll 35710).
        // PROVISIONAL: the other deaths keep the step below, read on those of
        // 177.569778 and 183.108261.
        let next = state
            .table
            .attack_next
            .get(&key)
            .copied()
            .filter(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
        if let Some(next) = next {
            let was = state.table.attack_targets.insert(key, next);
            // The enemy the AI keeps is the agent's goal first, dead too: it is forgotten
            // after this step (SPEC-0027, "Which unit the agent goes to").
            let gone = super::base::kept_by(state, key % ATTACK_CAPTAIN)
                .is_some_and(|k| k == dead)
                .then_some(dead);
            let near = agent_near(state, key, gone.unwrap_or(next));
            // The next target starts its count at 0.
            state.table.captain_runs.insert(key, 0);
            if dropped || near || !stopped.is_empty() || !walking.is_empty() || !swinging.is_empty()
            {
                state.table.attack_next.remove(&key);
                let again: Vec<u32> = hit
                    .iter()
                    .copied()
                    .filter(|h| !stopped.contains(h))
                    .collect();
                let from = state.table.late_frees.len();
                let after = AfterDeath {
                    again,
                    stopped,
                    walking,
                    swinging,
                    gone,
                    at,
                };
                captain_step_after(state, key, near, end_frees, &after);
                // With its goal out of sight one walks on its order; where the update comes
                // before its check, 0.01 s on, the order's walk is still its own there
                // (c-SEA-4: ghoul 43414's 119439, 119440 to 298.035065, no search at the
                // update of 298.005219).
                // PROVISIONAL: read at a target dropped by the captain's timer only.
                let soon = super::movement::next_update_tick(state) <= state.ticks + 2;
                if soon && !super::fog::unit_visible(state, next, key % ATTACK_CAPTAIN) {
                    walks.retain(|(h, walk)| {
                        let own = after.again.contains(h);
                        if own {
                            walk_of_order(state, *h, walk);
                        }
                        !own
                    });
                }
                // The walks given up go with the group's at the next update, the
                // newest first (c-SEA-4: 96870, 96869, 96819, 96818 .. 96759, 96758
                // at 232.370819).
                for (_, walk) in &walks {
                    for &e in walk {
                        captain_late(state, e, true, 0);
                    }
                }
                let mut late = state
                    .table
                    .late_frees
                    .split_off(from.min(state.table.late_frees.len()));
                late.sort_by_key(|&(_, e)| std::cmp::Reverse(state.table.creation_of(e)));
                state.table.late_frees.extend(late);
                continue;
            }
            match was {
                Some(was) => state.table.attack_targets.insert(key, was),
                None => state.table.attack_targets.remove(&key),
            };
        }
        // One at its home goes on from there.
        if last && let Some(goal) = super::base::goal_at_home(state, key, dead) {
            for e in end_frees {
                state.table.defer(e, "captain: target died");
            }
            captain_goes_on(state, key, dead, goal, &walks);
            continue;
        }
        // The captain: its agent's walk, a movement group, one record per
        // member.
        let helper = state.table.take(tick, "walk: search helper");
        let walk = state.table.take_n(tick, 2, "captain: agent walk");
        state.table.free(tick, helper, "walk: search helper");
        // Its old walk goes at its agent's next update, path first (c-SEA-4:
        // 77559, 77558 at 177.589737).
        if let Some(old) = state.table.agent_walks.insert(key, walk) {
            state.table.agent_walks_gone.push((key, old));
        }
        // A defense captain's walk of a member's order as well (c-SEA-4: the Human
        // one's 104612, 104611 at 255.228287).
        if key < ATTACK_CAPTAIN
            && let Some(old) = state.table.attack_pairs.remove(&key)
        {
            state.table.agent_walks_gone.push((key, old));
        }
        // At the next update after this tick (c-SEA-4: 79295 at 177.589737,
        // 81261 at 183.138199).
        // PROVISIONAL: taken as the first member's next update after this
        // tick.
        let after = hit
            .first()
            .and_then(|&m| state.unit(Some(m)))
            .and_then(|u| u.movement)
            .map(|m| m.next_update)
            .filter(|&t| t != u64::MAX)
            .map_or_else(
                || super::movement::next_update_after(state.ticks),
                |t| {
                    if t <= state.ticks { t + 6 } else { t }
                },
            );
        // With no next target the members go home: each a move to the
        // captain's attack home, 14 records and a walk; at the end of the
        // tick the second and last task actions and the five tasks after
        // the point (SPEC-0027, "The captain's home and the return home";
        // c-SEA-4: troll 40642's death at 188.502045, 83547 .. 83648).
        // PROVISIONAL: the captain's later state is not built.
        let next_alive = state
            .table
            .attack_next
            .get(&key)
            .is_some_and(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
        let home = (!next_alive).then(|| captain_home(state, key)).flatten();
        // Sent home, there is no group record.
        if home.is_none() {
            let group = state.table.take(tick, "captain: movement group");
            // Ahead of the groups of other captains' steps at the same death (c-SEA-4:
            // 118029, then 117985, 117969 at 294.165009).
            let groups = &state.table.step_groups;
            let frees = &mut state.table.late_frees;
            let first = frees
                .iter()
                .position(|(t, e)| *t == after && groups.contains(e));
            let at = first.unwrap_or(frees.len());
            frees.insert(at, (after, group));
            state.table.step_groups.push(group);
        }
        if let Some(home) = home {
            // Sent home, its checks hand nothing again.
            state.table.captain_hands_all.remove(&key);
            if !members.is_empty() {
                let inner = 800.0 + 25.0 * members.len().min(7) as f32;
                state.captains_retreating.insert(key);
                let near = captain_outer(state, key, inner);
                captain_outer_listed(state, key, inner);
                state.captain_outer_seen.insert(key, near);
                captain_retreats_end(state, Some(key), None);
            }
            // Its agent walks home too, at 500 (c-SEA-4: from 188.756516), and
            // its arrival posts no event.
            // PROVISIONAL: where the speed comes from is not read.
            if let Some(agent) = state.captain_agents.get(&key) {
                let min = [state.world_bounds[0], state.world_bounds[1]];
                let owner = agent.owner;
                let from = super::movement::absolute(agent.origin, min);
                super::follow::agent_order(
                    state,
                    key,
                    owner,
                    from,
                    home,
                    CAPTAIN_HOME_SPEED.to_bits(),
                );
                // A defense captain's farther than 500 away is put there (c-SEA-4:
                // the Human one at 255.213318).
                if key < ATTACK_CAPTAIN {
                    super::follow::agent_put_home(state, key, home);
                } else {
                    super::follow::agent_home(state, key);
                }
            }
            let mut ensnare_walks: Vec<(u32, Vec<u32>)> = Vec::new();
            let mut frees = Vec::new();
            for &h in &members {
                // The home order waits behind a member's Cannibalize as one record,
                // in the order of the group; its order record goes (c-SEA-4: 83546
                // for 82960 of ghoul 42830 at 188.502045, replaced at 192.0; ghoul
                // 42460's 100583 at 241.117630, none at 202.418106).
                if cannibalizes(state, h) {
                    let waiting = state.table.take(tick, "captain: home order waiting");
                    if let Some(e) = entries(state, h) {
                        e.home_waiting = Some(waiting);
                        frees.extend(e.order.pop());
                        e.order.push(waiting);
                    }
                }
                // Not one casting, nor a summon (c-SEA-4: ghoul 42830 on
                // Cannibalize, beetle 39552).
                // One moving away from a hit goes on with it, with no record: a
                // move to a point it has already (SPEC-0027, "Orders a member
                // already has"; Blood Mage 42608 at 202.418106).
                let goes = state.unit(Some(h)).is_some_and(|u| {
                    let away = u.entries.flee_order && u.movement.is_some();
                    u.alive
                        && !away
                        && u.casting.is_none()
                        && !super::cast::is_summon_type(state, u.type_id)
                });
                if !goes {
                    continue;
                }
                let parts = state.table.take_n(tick, 14, "captain: home order");
                super::movement::captain_home_move(state, h, home);
                walk_made_at_order(state, h);
                let mut ensnare_walk: Vec<u32> = Vec::new();
                // The member record of one not stopped goes before the task, its order
                // in full after it (c-SEA-4: footman 38520's 102928, then 102919 ..
                // 102915, 102913 at 255.213409).
                let (cleanup, record) = entries(state, h)
                    .map(|e| (e.captain_cleanup.len(), e.captain_cleanup.first().copied()))
                    .unwrap_or_default();
                let mut full = Vec::new();
                if cleanup == 1 && !hit.contains(&h) {
                    frees.extend(record);
                    if let Some(e) = entries(state, h) {
                        e.captain_cleanup.clear();
                        full = std::mem::take(&mut e.order);
                    }
                }
                frees.push(parts[1]);
                // Then its last captain order's kept parts, from the last
                // (c-SEA-4: 43414's 83461 .. 83456, 43329's 82526 .. 82521).
                let kept = entries(state, h)
                    .map(|e| {
                        let cleanup = std::mem::take(&mut e.captain_cleanup);
                        if !cleanup.is_empty() {
                            cleanup
                        } else if e.ensnare.len() >= 17 {
                            let kept: Vec<u32> = e.ensnare.drain(9..15).collect();
                            ensnare_walk = e.ensnare.drain(9..11).collect();
                            kept
                        } else {
                            Vec::new()
                        }
                    })
                    .unwrap_or_default();
                let mut kept = kept;
                kept.extend(full);
                kept.sort_by_key(|&x| std::cmp::Reverse(state.table.creation_of(x)));
                frees.extend(kept);
                if ensnare_walk.len() == 2 {
                    ensnare_walks.push((h, ensnare_walk));
                }
                frees.push(parts[13]);
                frees.extend(parts[8..13].iter().rev());
                if let Some(e) = entries(state, h) {
                    e.captain_attack = false;
                    e.captain_point = false;
                    // From the last (c-SEA-4: 83639 .. 83634, 83632 at 190.098816).
                    e.order = [
                        parts[7], parts[6], parts[5], parts[4], parts[3], parts[2], parts[0],
                    ]
                    .to_vec();
                }
            }
            // The re-orders' walks go at the members' next updates, the last
            // member's first, then the dead one's and the old walks of an
            // Ensnare (c-SEA-4: 83542, 83541 .. 83470, 83469, 83450, 83449,
            // 82534, 82533 at 188.512024).
            // They go at the captain agent's next update with its old walk,
            // before it (c-SEA-4: 83542, 83541 .. 83470, 83469, the dead
            // troll's 83450, 83449, 43329's Ensnare walk 82534, 82533, then the
            // agent's 81530, 81529 at 188.512024).
            let mut gone: Vec<(i32, Vec<u32>)> = Vec::new();
            // Those of another captain's target dead in the same tick go with
            // them, the newest first (c-SEA-4: 100528, 100527 .. 100453, 100452
            // before 100358, 100357 at 241.127609).
            let other = (state.table.death_walks.0 == tick)
                .then(|| {
                    let of = &state.table.death_walks.1;
                    state
                        .table
                        .late_frees
                        .iter()
                        .position(|(_, e)| of.contains(e))
                })
                .flatten();
            if let Some(i) = other {
                let at = state.table.late_frees[i].0;
                let ours: Vec<(u64, u32)> = walks
                    .iter()
                    .rev()
                    .flat_map(|(_, w)| w.iter().rev().map(|&e| (at, e)).collect::<Vec<_>>())
                    .collect();
                state.table.late_frees.splice(i..i, ours);
            } else {
                gone.extend(walks.iter().rev().map(|(_, w)| (key, w.clone())));
            }
            let dead_walk = entries(state, dead)
                .map(|e| {
                    let mut w = std::mem::take(&mut e.walk);
                    w.extend(std::mem::take(&mut e.stale).into_iter().map(|(_, x)| x));
                    w
                })
                .unwrap_or_default();
            if !dead_walk.is_empty() {
                gone.push((key, dead_walk));
            }
            gone.extend(ensnare_walks.into_iter().map(|(_, w)| (key, w)));
            // And the members' walks given up before (c-SEA-4: 42894's 83450,
            // 83449), all newest first.
            for &h in &members {
                let stale = entries(state, h)
                    .map(|e| {
                        std::mem::take(&mut e.stale)
                            .into_iter()
                            .map(|(_, x)| x)
                            .collect::<Vec<u32>>()
                    })
                    .unwrap_or_default();
                for w in stale.chunks(2) {
                    gone.push((key, w.iter().rev().copied().collect()));
                }
            }
            let (old, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut state.table.agent_walks_gone)
                .into_iter()
                .partition(|(k, _)| *k == key);
            state.table.agent_walks_gone = rest;
            gone.extend(old);
            let newest = |w: &Vec<u32>| {
                w.iter()
                    .map(|&x| state.table.creation_of(x))
                    .max()
                    .unwrap_or(0)
            };
            gone.sort_by_key(|(_, w)| std::cmp::Reverse(newest(w)));
            state.table.agent_walks_gone.extend(gone);
            state.table.attack_targets.remove(&key);
            state.table.attack_next.remove(&key);
            for e in end_frees.into_iter().chain(frees) {
                state.table.defer(e, "captain: target died");
            }
            continue;
        }
        // A member with no unit to attack whose order is not the group's
        // current attack (on its AI move to the captain, or held by an
        // Ensnare on an older group point) is given the attack to the new
        // target's place before its record: the order target and five kept,
        // a task action and six transients at the end of the tick; one
        // standing takes a walk for the sixth (c-SEA-4: ghoul 43329's 81266
        // .. 81278, ghoul 42460's 81283 .. 81297 at 183.108261; 42460 on the
        // group's point (10847, 6049) at 177.569778 got none).
        let next_point = state
            .table
            .attack_next
            .get(&key)
            .and_then(|&t| super::movement::position_of(state, t));
        let full: Vec<u32> = match (state.table.attack_next.get(&key).copied(), next_point) {
            (Some(next), Some(goal)) => off_attack(state, key, next, goal),
            _ => Vec::new(),
        }
        .into_iter()
        .filter(|h| !hit.contains(h))
        .collect();
        // The group's walk to it: a helper first, its cluster and path after
        // the records, given up at once (c-SEA-4: 81262, 81299, 81300).
        let group_helper =
            (!full.is_empty()).then(|| state.table.take(tick, "walk: search helper"));
        let mut group_walks = false;
        let last_full = full.last().copied();
        let mut fresh = Vec::new();
        let mut full_frees = Vec::new();
        for &h in &members {
            if full.contains(&h)
                && let Some(point) = next_point
            {
                let order_target = state.table.take(tick, "captain: full order target");
                let first = state.table.take(tick, "captain: full order");
                let kept = state.table.take_n(tick, 5, "captain: full order kept");
                // One an Ensnare holds is not in the group's walk either.
                let walking = state.unit(Some(h)).is_some_and(|u| u.movement.is_some())
                    && !super::attack::held(state, h);
                let transient =
                    state
                        .table
                        .take_n(tick, if walking { 6 } else { 5 }, "captain: full order");
                super::movement::captain_attack_point(state, h, point);
                group_walks |= walking;
                if !walking {
                    walk_made_at_order(state, h);
                    // The walk of its Ensnare's order goes after the agent's
                    // old walk at the agent's update (c-SEA-4: 42460's 78335,
                    // 78334 at 183.108261).
                    // PROVISIONAL: read on this one.
                    let walk = entries(state, h)
                        .filter(|e| e.ensnare.len() >= 16)
                        .map(|e| e.ensnare.drain(14..16).collect::<Vec<u32>>());
                    if let Some(walk) = walk {
                        state.table.agent_walks_gone.push((key, walk));
                    }
                }
                let old = entries(state, h)
                    .map(|e| {
                        let arrival =
                            (!e.captain_cleanup.is_empty()).then(|| e.captain_cleanup.remove(0));
                        let rest: Vec<u32> = std::mem::take(&mut e.captain_cleanup);
                        // Then its target's object and tasks (c-SEA-4: 42460's 77312).
                        let rest: Vec<u32> = e
                            .current
                            .take()
                            .into_iter()
                            .chain(std::mem::take(&mut e.captain_tasks).into_iter().rev())
                            .chain(rest)
                            .collect();
                        let order = std::mem::take(&mut e.order);
                        let ensnare: Vec<u32> = if e.ensnare.len() >= 14 {
                            e.ensnare[9..14].iter().rev().copied().collect()
                        } else {
                            Vec::new()
                        };
                        if e.ensnare.len() >= 14 {
                            e.ensnare.drain(9..14);
                        }
                        e.order = std::iter::once(order_target).chain(kept).collect();
                        e.group_point = Some(point);
                        // A move away's record goes before the order's (c-SEA-4:
                        // footman 42667's 98478, 100369 at 241.117722).
                        let mut order = order;
                        let away = std::mem::take(&mut e.flee_order)
                            .then(|| order.pop())
                            .flatten();
                        (
                            arrival.into_iter().chain(away).collect::<Vec<u32>>(),
                            rest,
                            order,
                            ensnare,
                        )
                    })
                    .unwrap_or_default();
                let (arrival, rest, order, ensnare) = old;
                full_frees.extend(arrival);
                full_frees.push(first);
                full_frees.extend(order.iter().skip(1).rev().copied());
                full_frees.extend(order.first().copied());
                full_frees.extend(ensnare);
                full_frees.extend(rest);
                full_frees.extend(transient.iter().rev().copied());
            }
            let e = state.table.take(tick, "captain: member record");
            fresh.push((h, e));
            // With none of them in the group's walk there is none (c-SEA-4:
            // footman 42667 alone at 241.117630, the helper 100363 given up
            // before the Blood Mage's record).
            if Some(h) == last_full
                && let Some(helper) = group_helper
            {
                if group_walks {
                    let walk = state.table.take_n(tick, 2, "captain: group walk");
                    walks.push((full[0], walk));
                }
                state.table.free(tick, helper, "walk: search helper");
            }
        }
        // The walks given up go after it at the next update, the last
        // member's first, path before cluster (c-SEA-4: 79295, 79291, 79290,
        // 79273, 79272, ... at 177.589737).
        // At the member's next update, in this tick when it is still to
        // come (c-SEA-4: 81300, 81299, 81257, 81256, ... at 183.108261).
        let mut any_now = false;
        for (h, walk) in walks.iter().rev() {
            let next = state
                .unit(Some(*h))
                .and_then(|u| u.movement)
                .map_or(state.ticks, |m| m.next_update);
            let now_due = next <= state.ticks && state.updates_started != state.ticks;
            any_now |= now_due;
            for e in [walk[1], walk[0]] {
                if now_due {
                    state.late_due.push(e);
                } else {
                    state.table.late_frees.push((next.max(state.ticks + 1), e));
                    if state.table.death_walks.0 != tick {
                        state.table.death_walks = (tick, Vec::new());
                    }
                    state.table.death_walks.1.push(e);
                }
            }
        }
        // The dead one's own walk follows, in this tick's pass when the
        // members' come there (c-SEA-4: troll 40672's 81161, 81160 at
        // 183.108261).
        // PROVISIONAL: read on this death only.
        if any_now {
            let walk = entries(state, dead)
                .map(|e| std::mem::take(&mut e.walk))
                .unwrap_or_default();
            state.late_due.extend(walk);
        }
        // The members not given the order again let their arrival records go.
        for &h in &members {
            if hit.contains(&h) || full.contains(&h) {
                continue;
            }
            if let Some(e) = entries(state, h)
                && !e.captain_cleanup.is_empty()
            {
                let arrival = e.captain_cleanup.remove(0);
                end_frees.push(arrival);
            }
        }
        // The captain's kept next target becomes its target and each member's
        // (SPEC-0027, "The next target"; c-SEA-4: 40672 at 35748's death);
        // without one, each takes its new target at its first check.
        let next = state
            .table
            .attack_next
            .remove(&key)
            .filter(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
        if let Some(t) = next {
            state.table.attack_targets.insert(key, t);
            // Its own agent walks to the new target's place, searching at its
            // next update (c-SEA-4: the Undead agent to 40672 at (10984.75,
            // 6016.25), searching at 177.589737).
            if let Some(point) = super::movement::position_of(state, t) {
                state.ai_attack_points.insert(key, point);
                let speed = super::attack_agent_speed(state, key, point);
                super::follow::agent_order(state, key, key - ATTACK_CAPTAIN, point, point, speed);
            }
        }
        let mut acquired = Vec::new();
        let takers: Vec<u32> = members
            .iter()
            .copied()
            .filter(|&h| {
                // Those attacking the dead one, standing too, and not a summon
                // without an attack of its own (c-SEA-4: ghoul 42894 standing on
                // 40672 takes 40642 at 183.108261, beetle 39552 does not).
                let attacking = state
                    .unit(Some(h))
                    .is_some_and(|u| u.alive && u.attack.is_some_and(|a| a.target == dead));
                attacking || (full.contains(&h) && !super::attack::held(state, h))
            })
            .collect();
        for &h in &takers {
            let target = next.or_else(|| super::movement::acquirable(state, h));
            super::movement::captain_target_retaken(state, h, at, target);
            // One standing with no movement walks at this tick's update when it
            // is still to come (c-SEA-4: ghoul 42894 at 183.108261, walking
            // before 43414's search).
            if state.update_now && state.updates_started != state.ticks {
                super::movement::ordered_before_update(state, h);
            }
            // Given it by the captain, its checks start again 0.01 s on
            // (c-SEA-4: 42830's at 177.579758, then 1.0 s on).
            if next.is_some()
                && let Some(super::Object::Unit(u)) = state.objects.get_mut(&h)
                && u.acquire_phase != super::NO_PHASE
            {
                // From the hit's own time (c-SEA-4: of q 241.120926, the checks at
                // q 241.130920 in the tick of 241.127609).
                u.next_acquire = ow3_math::add(
                    state
                        .event_time
                        .unwrap_or(ow3_math::add(state.move_clock, crate::timers::TICK)),
                    super::movement::AFTER_DEATH,
                );
            }
            let parts = state.table.take_n(tick, 4, "captain: acquisition");
            // Its walk, given up as walks are (c-SEA-4: 42894's 79323, 79322 at
            // 177.859177, after its walk of 177.849197).
            walk_made_at_order(state, h);
            acquired.push(parts[3]);
            if let Some(e) = entries(state, h) {
                e.captain_tasks = parts[..3].to_vec();
                e.captain_point = false;
            }
        }
        for (h, e) in fresh {
            if let Some(en) = entries(state, h) {
                en.captain_cleanup.insert(0, e);
            }
        }
        for e in end_frees.into_iter().chain(full_frees).chain(acquired) {
            state.table.defer(e, "captain: target died");
        }
    }
}

/// Captain `key`'s outer check of items, at a whole second: those new in its
/// range are handed, and all in range when this check at its last run or the
/// small one since handed any (SPEC-0027, "Which checks, and why the order
/// repeats"; c-SEA-4: item 41736 to the Blood Mage at 203.0 and 204.0).
fn captain_outer_items(
    state: &mut super::State,
    key: i32,
    members: usize,
    centre: [u32; 2],
    second: u32,
    small_handed: bool,
) {
    if small_handed {
        state.captain_items_again.insert(key);
    }
    if f32::from_bits(second).fract() != 0.0 {
        return;
    }
    let range = 1000.0 + 25.0 * members.min(7) as f32;
    let found: std::collections::BTreeSet<u32> = state
        .objects
        .iter()
        .filter_map(|(&o, obj)| match obj {
            super::Object::Item(i) if i.carried_by.is_none() && i.life != 0 => {
                let (dx, dy) = (
                    f32::from_bits(i.x) - f32::from_bits(centre[0]),
                    f32::from_bits(i.y) - f32::from_bits(centre[1]),
                );
                (dx * dx + dy * dy <= range * range).then_some(o)
            }
            _ => None,
        })
        .collect();
    let again = state.captain_items_again.remove(&key);
    let seen = state
        .captain_outer_items
        .insert(key, found.clone())
        .unwrap_or_default();
    let handed: Vec<u32> = found
        .into_iter()
        .filter(|o| again || !seen.contains(o))
        .collect();
    if !handed.is_empty() {
        state.captain_items_again.insert(key);
    }
    for item in handed {
        captain_item_handed(state, key, item, true);
    }
}

/// Unit `h` is on Cannibalize.
fn cannibalizes(state: &super::State, h: u32) -> bool {
    state
        .unit(Some(h))
        .and_then(|u| u.casting)
        .is_some_and(|c| c.order_id == super::cast::CANNIBALIZE_ORDER)
}

/// Captain `key`'s small range check hands it `item` (SPEC-0027, "Heroes
/// take items"): with the option on, the first hero of its own units with a
/// free slot is sent to pick it up (c-SEA-4: the Crypt Lord at 178.000000,
/// 79503 .. 79518): the order target, the order, ten parts, a walk and a
/// captain record; at the end of the tick its old attack order goes, then
/// the order and the parts' last five.
/// PROVISIONAL: the full-inventory swap and items of AI priority below 30
/// while the captain has a target are not built (the latter: skipped).
pub(super) fn captain_item_handed(state: &mut super::State, key: i32, item: u32, outer: bool) {
    let player = key - ATTACK_CAPTAIN;
    if !state.heroes_take_items.contains(&player) {
        return;
    }
    let type_id = match state.objects.get(&item) {
        Some(super::Object::Item(i)) if i.carried_by.is_none() && i.life != 0 => i.type_id,
        _ => return,
    };
    let has_target = state
        .table
        .attack_targets
        .get(&key)
        .is_some_and(|&t| state.unit(Some(t)).is_some_and(|u| u.alive));
    let prio = state.data.item_prio.get(&type_id).copied().unwrap_or(0);
    if has_target && prio < 30 {
        return;
    }
    // The outer check gives the order only with no target at all.
    if outer && (has_target || state.table.attack_next.contains_key(&key)) {
        return;
    }
    let members = state
        .table
        .attack_members
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let carried = |state: &super::State, h: u32| {
        state
            .objects
            .values()
            .filter(|o| matches!(o, super::Object::Item(i) if i.carried_by == Some(h)))
            .count()
    };
    let Some(hero) = members.into_iter().find(|&h| {
        state.unit(Some(h)).is_some_and(|u| {
            u.alive
                && u.illusion.is_none()
                && u.type_id.to_be_bytes()[0].is_ascii_uppercase()
                && carried(state, h) < 6
        })
    }) else {
        return;
    };
    let tick = state.table.now;
    let target = state.table.take(tick, "captain: item order target");
    // On its way to one it goes on; the orders waiting behind it make place for
    // the new one (c-SEA-4: the Blood Mage at 203.000000, 88631, 88632 for
    // 88515).
    if state
        .unit(Some(hero))
        .and_then(|u| u.movement)
        .is_some_and(|m| matches!(m.order, super::movement::Order::PickUp { .. }))
    {
        let behind = state.table.take(tick, "captain: member record");
        let old = entries(state, hero)
            .and_then(|e| e.captain_item.as_mut())
            .map(|c| std::mem::replace(&mut c.1, vec![target, behind]))
            .unwrap_or_default();
        // Before the walks that go in this tick (c-SEA-4: 88515, then 88521).
        for e in old {
            state.table.free(tick, e, "captain: item order waiting");
        }
        return;
    }
    let order = state.table.take(tick, "captain: item order");
    let parts = state.table.take_n(tick, 10, "item order: start");
    if !super::movement::captain_item_order(state, hero, item) {
        return;
    }
    walk_made_at_order(state, hero);
    let record = state.table.take(tick, "captain: member record");
    let old = entries(state, hero)
        .map(|e| {
            let tasks: Vec<u32> = std::mem::take(&mut e.captain_tasks)
                .into_iter()
                .rev()
                .collect();
            let cleanup = std::mem::take(&mut e.captain_cleanup);
            let first = cleanup.first().copied();
            let parts: Vec<u32> = cleanup.into_iter().skip(1).rev().collect();
            // A move away ends, the order waiting behind it first (c-SEA-4: the
            // Blood Mage's 88238, 88228 .. 88221 at 202.500092).
            let mut away: Vec<u32> = if std::mem::take(&mut e.flee_order) {
                std::mem::take(&mut e.order).into_iter().rev().collect()
            } else {
                Vec::new()
            };
            let behind = (!away.is_empty()).then(|| away.remove(0));
            first
                .into_iter()
                .chain(behind)
                .chain([order])
                .chain(tasks)
                .chain(parts)
                .chain(away)
                .collect::<Vec<u32>>()
        })
        .unwrap_or_default();
    for e in old {
        state.table.defer(e, "captain: attack order");
    }
    for &e in parts[5..].iter().rev() {
        state.table.defer(e, "item order: start");
    }
    if let Some(e) = entries(state, hero) {
        e.order = parts[..5].iter().rev().copied().collect();
        e.captain_item = Some((target, vec![record]));
        e.captain_attack = false;
        e.group_walk = false;
    }
}

/// Hero `h` picked up the item its captain sent it to, the captain on its way
/// home (SPEC-0027, "What the hero does with the order"; c-SEA-4: the Blood Mage
/// at 204.498779, 88982 .. 89010): a waiting order on the item starts and ends,
/// the one behind it too, and it gets `move` on the captain as a member
/// without an order. Returns whether the captain is on its way home.
pub(super) fn captain_item_picked_home(state: &mut super::State, h: u32) -> bool {
    let Some(key) = captain_key(state, h).filter(|k| state.captains_retreating.contains(k)) else {
        return false;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(place) = state
        .captain_agents
        .get(&key)
        .map(|a| super::movement::absolute(a.origin, min))
    else {
        return false;
    };
    let Some((target, mut waiting)) = entries(state, h).and_then(|e| e.captain_item.take()) else {
        return false;
    };
    let tick = state.table.now;
    let again = if waiting.len() == 2 {
        state.table.take_n(tick, 12, "item order: start")
    } else {
        Vec::new()
    };
    let last = state.table.take(tick, "item order: last task");
    let rest = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    walk_dropped(state, h);
    let kept = state.table.take_n(tick, 7, "captain: member's move");
    let transient = state.table.take_n(tick, 6, "captain: member's move");
    super::movement::captain_home_move(state, h, place);
    if let Some(type_id) = state.unit(Some(h)).map(|u| u.type_id) {
        let reach = super::training::captain_reach(state, type_id);
        state.captain_walkers.insert(h, reach);
    }
    walk_made_at_order(state, h);
    let behind = waiting.pop();
    let ended = rest
        .into_iter()
        .chain([target])
        .chain(again.into_iter().rev())
        .chain(waiting)
        .chain([last])
        .chain(behind)
        .chain(transient.into_iter().rev());
    for e in ended {
        state.table.defer(e, "item order: ended");
    }
    if let Some(e) = entries(state, h) {
        e.captain_attack = false;
        e.captain_point = false;
        e.order = kept.into_iter().rev().collect();
    }
    true
}

/// Hero `h` picked up the item its captain sent it to (SPEC-0027, "Heroes
/// take items"; c-SEA-4: the Crypt Lord at 178.038803, 79541 .. 79556): the
/// pick-up order's last task, then the captain's group attack again to
/// `point` (an order target and five records kept, six more, a walk); at
/// the end of the tick the order target, that task, the captain's record
/// and the six go.
pub(super) fn captain_item_picked(state: &mut super::State, h: u32, point: [u32; 2]) {
    let Some((target, waiting)) = entries(state, h).and_then(|e| e.captain_item.take()) else {
        return;
    };
    let tick = state.table.now;
    let last = state.table.take(tick, "item order: last task");
    let rest = entries(state, h)
        .map(|e| std::mem::take(&mut e.order))
        .unwrap_or_default();
    for o in rest {
        state.table.defer(o, "item order: start");
    }
    walk_dropped(state, h);
    state.table.defer(target, "captain: item order target");
    state.table.defer(last, "item order: last task");
    for e in waiting {
        state.table.defer(e, "captain: member record");
    }
    let order_target = state.table.take(tick, "captain: order target");
    let kept = state.table.take_n(tick, 5, "captain: attack order");
    let transient = state.table.take_n(tick, 6, "captain: attack order");
    super::movement::captain_attack_point(state, h, point);
    walk_made_at_order(state, h);
    for &e in transient.iter().rev() {
        state.table.defer(e, "captain: attack order");
    }
    if let Some(e) = entries(state, h) {
        e.captain_cleanup = std::iter::once(order_target).chain(kept).collect();
        e.captain_no_record = true;
    }
}

/// Unit `h` is ordered to move away from its attacker (SPEC-0027, "Computer
/// units moving away when hit"; c-SEA-4: ghoul 43329 at 178.023834, 79522 ..
/// 79535): the order target, the order, six records kept with it and six
/// more; its walk and an order record follow (`ai_flee_walk`).
pub(super) fn ai_flee_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let target = state.table.take(tick, "flee: order target");
    let order = state.table.take(tick, "flee: order");
    let kept = state.table.take_n(tick, 6, "flee: order");
    let transient = state.table.take_n(tick, 6, "flee: order");
    state.table.flee_pending = Some((h, target, order, kept, transient));
}

/// The walk and the order record of `ai_flee_ordered`; at the end of the tick
/// its old order goes (a member's captain records first), then the order
/// and the six (from the last).
pub(super) fn ai_flee_walk(state: &mut super::State, h: u32) {
    let Some((who, target, order, kept, transient)) = state.table.flee_pending.take() else {
        return;
    };
    if who != h {
        return;
    }
    state.table.fled_at = Some((h, state.ticks));
    walk_made_at_order(state, h);
    let tick = state.table.now;
    let record = state.table.take(tick, "flee: order record");
    let old = entries(state, h)
        .map(|e| {
            let tasks: Vec<u32> = std::mem::take(&mut e.captain_tasks)
                .into_iter()
                .rev()
                .collect();
            let cleanup = std::mem::take(&mut e.captain_cleanup);
            let first = cleanup.first().copied();
            let parts: Vec<u32> = cleanup.into_iter().skip(1).collect();
            e.captain_attack = false;
            e.captain_point = false;
            e.group_walk = false;
            (first, tasks, parts)
        })
        .unwrap_or_default();
    let (first, tasks, parts) = old;
    // The old order's parts from the last made (c-SEA-4: ghoul 43329's 79228
    // .. 79223 at 178.023834, footman 41519's 80169 .. 80163 at 181.731125).
    let mut parts = parts;
    parts.sort_by_key(|&e| std::cmp::Reverse(state.table.creation_of(e)));
    // An order given again by its captain goes after them, from the last
    // (c-SEA-4: footman 41519's 81059 .. 81054 at 183.118240); a move away
    // still under way has its record first, before the new order's
    // (footman 43219's 81004, then 81427, 80994 .. 80989, 80987).
    let (given, was_flee) = entries(state, h)
        .map(|e| {
            (
                std::mem::take(&mut e.order),
                std::mem::take(&mut e.flee_order),
            )
        })
        .unwrap_or_default();
    // On a target it took itself its six parts go so, and a record its captain gave
    // it after them (c-SEA-4: hero 43647's 111345 .. 111340, 111423 at 278.247131).
    let own = entries(state, h).and_then(|e| {
        std::mem::take(&mut e.own_attack).then(|| std::mem::take(&mut e.target_death))
    });
    // That of a worker at its harvest goes from the last too, with the part its walk ends
    // with (c-SEA-4: ghoul 42894's 114122 .. 114114 at 282.783661).
    let arrive = entries(state, h)
        .map(|e| std::mem::take(&mut e.harvest_arrive))
        .unwrap_or_default();
    let mut given: Vec<u32> = match own {
        _ if !arrive.is_empty() => {
            let mut old: Vec<u32> = arrive.into_iter().chain(given).collect();
            old.sort_by_key(|&e| std::cmp::Reverse(state.table.creation_of(e)));
            old
        }
        Some(own) => {
            let mut own: Vec<u32> = own.into_iter().map(|(_, o)| o).collect();
            own.sort_by_key(|&e| std::cmp::Reverse(state.table.creation_of(e)));
            own.into_iter()
                .chain(given)
                .chain(std::mem::take(&mut parts))
                .collect()
        }
        None => given.into_iter().rev().collect(),
    };
    let lead = (was_flee && given.len() == 8).then(|| given.remove(0));
    // The object of a target it switched to goes after the new order (c-SEA-4:
    // footman 42667's 81579 of 183.352753, at 184.999420).
    let current = entries(state, h).and_then(|e| e.current.take());
    for e in first
        .into_iter()
        .chain(lead)
        .chain([order])
        .chain(current)
        .chain(tasks)
        .chain(parts)
        .chain(given)
    {
        state.table.defer(e, "flee: old order");
    }
    for &e in transient.iter().rev() {
        state.table.defer(e, "flee: order");
    }
    if let Some(e) = entries(state, h) {
        e.order = std::iter::once(target)
            .chain(kept)
            .chain([record])
            .collect();
        e.flee_order = true;
    }
}

/// Hero `h` is ordered by its automatic Carrion Beetles check to cast on a
/// corpse (SPEC-0041, "Carrion beetles: the automatic cast"; c-SEA-4: the
/// Crypt Lord at 181.062515, 80406 .. 80418): the order target, a
/// transient, a task action, two tasks and a task order parameter, a task
/// target, the ability target and five transients. At the end of the tick
/// the first transient, its old order's records and the five (from the
/// last) go. Its walk follows (`beetles_ordered_walk`).
/// PROVISIONAL: the task target goes 14 ticks on (181.132462).
pub(super) fn beetles_ordered(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let target = state.table.take(tick, "beetles: order target");
    let first = state.table.take(tick, "beetles: order");
    let parts = state.table.take_n(tick, 4, "beetles: order parts");
    let task_target = state.table.take(tick, "beetles: task target");
    let ability_target = state.table.take(tick, "beetles: ability target");
    let transients = state.table.take_n(tick, 5, "beetles: order");
    state.table.defer(first, "beetles: order");
    let old = entries(state, h)
        .map(|e| {
            let tasks: Vec<u32> = std::mem::take(&mut e.captain_tasks)
                .into_iter()
                .rev()
                .collect();
            // The five parts of its captain's attack go; its captain's order
            // target and member record stay (79542, 79830 to 183.108353).
            let mut cleanup = std::mem::take(&mut e.captain_cleanup);
            let parts: Vec<u32> = cleanup
                .split_off(cleanup.len().saturating_sub(5))
                .into_iter()
                .rev()
                .collect();
            e.captain_cleanup = cleanup;
            e.captain_attack = false;
            e.captain_point = false;
            tasks.into_iter().chain(parts).collect::<Vec<u32>>()
        })
        .unwrap_or_default();
    for e in old {
        state.table.defer(e, "beetles: old order");
    }
    for &e in transients.iter().rev() {
        state.table.defer(e, "beetles: order");
    }
    // 0.0001 s after the second update from the one at the order or next after
    // it, behind the walks freed there and ahead of the others of that time
    // (c-SEA-4: 80412 at 181.132462, before 79716, ordered at 181.062515;
    // 83102 at 187.608994, ordered at the update of 187.549026).
    state.table.late_frees.push((state.ticks + 14, task_target));
    state.table.late_batched.push(task_target);
    if let Some(e) = entries(state, h) {
        // They go at the order's end from the last, the target last
        // (c-SEA-4: 80411 .. 80408, 80406 at 182.629257).
        e.order = parts.iter().rev().copied().chain([target]).collect();
        // The ability target goes at the effect (`beetles_corpse_removed`).
        e.impact = vec![ability_target];
    }
}

/// The walk of hero `h` to the corpse of its Carrion Beetles order: a
/// helper freed at once, the cluster and the path.
pub(super) fn beetles_ordered_walk(state: &mut super::State, h: u32) {
    walk_made_at_order(state, h);
}

/// The corpse `corpse` taken by hero `h`'s Carrion Beetles is removed: two
/// objects; at the end of the tick the first, the death's objects it still
/// holds (the newest first), the cast's ability target, the corpse's
/// objects and the second (SPEC-0041; c-SEA-4: 80589, 79341 .. 79339,
/// 80413, 35764 .. 35748, 80590 at 181.531631).
pub(super) fn beetles_corpse_removed(state: &mut super::State, h: u32, corpse: u32) {
    let tick = state.table.now;
    let parts = state.table.take_n(tick, 2, "beetles: corpse removal");
    // Only the queue's objects still waiting for their timers (c-SEA-4:
    // 35748's, its entries 39209, 39210 freed before and taken again).
    let pending: Vec<u32> = dead_queue_of(state, corpse)
        .into_iter()
        .filter(|&e| {
            state.table.timed_q.iter().any(|t| t.1 == e)
                || state.table.rest_q.iter().any(|t| t.1 == e)
                || state.table.rest_w.iter().any(|t| t.1 == e)
                || state.table.timed_w.iter().any(|t| t.1 == e)
        })
        .collect();
    let (queue, held) = held_dead(state, corpse);
    let mut queue: Vec<u32> = queue.into_iter().filter(|e| pending.contains(e)).collect();
    // A creep's corpse gives its removal's group B: its plain objects from
    // the last down, then its first set; a camp's group object stays
    // (c-SEA-4: 35748's 35764, 35762, 35761 .. 35748, 35767 kept).
    let group_b = entries(state, corpse)
        .map(|e| std::mem::take(&mut e.removal.1))
        .unwrap_or_default();
    let held = held.map(|(_, list)| list).unwrap_or_default();
    let held = if group_b.is_empty() { held } else { group_b };
    queue.sort_by_key(|&e| std::cmp::Reverse(state.table.creation_of(e)));
    let target = entries(state, h)
        .map(|e| std::mem::take(&mut e.impact))
        .unwrap_or_default();
    state.table.defer(parts[0], "beetles: corpse removal");
    for e in queue {
        state.table.defer(e, "beetles: corpse");
    }
    for e in target {
        state.table.defer(e, "beetles: ability target");
    }
    for e in held {
        state.table.defer(e, "beetles: corpse");
    }
    state.table.defer(parts[1], "beetles: corpse removal");
    // Those of a net it was held by go 0.0001 s after them (c-SEA-4: 78314 and 78315 of
    // ghoul 42460 at 295.622681).
    let seen = entries(state, corpse)
        .map(|e| std::mem::take(&mut e.ensnare_seen))
        .unwrap_or_default();
    if !seen.is_empty() {
        state.table.removal_tails.push((tick, seen));
    }
}

/// The numbers of unit `h`'s poisoned attack (Envenomed Weapons, `Aven`),
/// if it has one (SPEC-0052).
pub(super) fn poison_of(state: &super::State, h: u32) -> Option<crate::data::AbilityLevel> {
    let u = state.unit(Some(h))?;
    let t = state.data.units.get(&u.type_id)?;
    let ability = t
        .abilities
        .iter()
        .find(|&&a| &ability_code(state, a) == b"Aven")?;
    state
        .data
        .abilities
        .get(ability)?
        .per_level
        .first()
        .copied()
}

/// Unit `target` hit by `attacker` (SPEC-0027, "Computer units moving away
/// when hit"; c-SEA-4: murloc 36720 on footman 41519 at 181.731125): an
/// attacker with Envenomed Weapons (`Aven`) poisons it, its poison and the
/// poison's damage over time taking two records, before the move-away
/// test.
/// A hit on a unit still poisoned takes none (SPEC-0052).
/// They go when the poison ends, the last first (c-SEA-4: the Blood Mage's
/// 81932, 81931 at 198.900513, 10 s after the hit of 188.901215).
/// PROVISIONAL: what a death does with them is not read.
pub(super) fn poison_hit(state: &mut super::State, target: u32, attacker: u32) {
    let Some(a) = state.unit(Some(attacker)) else {
        return;
    };
    let Some(level) = state
        .data
        .units
        .get(&a.type_id)
        .and_then(|t| {
            t.abilities
                .iter()
                .find(|&&ab| &ability_code(state, ab) == b"Aven")
        })
        .and_then(|ab| state.data.abilities.get(ab))
        .and_then(|d| d.per_level.first().copied())
    else {
        return;
    };
    let clock = state.move_clock;
    let poisoned = state
        .poisoned
        .get(&target)
        .is_some_and(|&until| f32::from_bits(until) > f32::from_bits(clock));
    let hero = state
        .unit(Some(target))
        .is_some_and(|t| crate::data::is_hero(t.type_id));
    let duration = if hero {
        level.hero_duration
    } else {
        level.duration
    };
    let until = ow3_math::add(clock, duration);
    state.poisoned.insert(target, until);
    let q = state.event_time.unwrap_or_else(|| state.timers.time());
    let gone = ow3_math::add(q, duration);
    // A hit on one still poisoned starts the duration again: no records, the
    // ticks go on (c-SEA-4: the Blood Mage, poisoned at 184.430511 for 10 s and
    // hit again to 188.901215, still poisoned for murloc 36720 at 194.609344).
    if poisoned {
        for o in entries(state, target)
            .map(|e| e.poison.clone())
            .unwrap_or_default()
        {
            state.table.timed_q.retain(|t| t.1 != o);
            state.table.free_at_q(gone, o, "poison: effect");
        }
        return;
    }
    // Its ticks: 0.01 s after the hit, then every 1.0 s of the queue, DataA
    // each, three quarters of it on a hero (SPEC-0052; c-SEA-4: footman
    // 41519 2.0 from 181.743149, the Blood Mage 1.5 from 184.443039).
    // PROVISIONAL: the hero's factor is not read.
    let per = level.data[0];
    let per = if hero {
        ow3_math::mul(per, 0.75f32.to_bits())
    } else {
        per
    };
    state
        .poison_ticks
        .insert(target, (ow3_math::add(q, 0.01f32.to_bits()), per, attacker));
    let tick = state.table.now;
    let mut made = state.table.take_n(tick, 2, "poison: effect");
    made.reverse();
    for &o in &made {
        state.table.free_at_q(gone, o, "poison: effect");
    }
    if let Some(e) = entries(state, target) {
        e.poison = made;
    }
}

/// Member `h` of attack captain `key`, a summoned unit just taken up or one
/// that came into the inner range, gets the captain's attack at the whole
/// second `second` (SPEC-0027; SPEC-0041, "Carrion beetles";
/// c-SEA-4: the beetle 39552 at 182.000000, 80698 .. 80720): the order
/// target, a transient, 11 more (five kept), its walk; then its attack
/// order starts on the captain's target (three tasks and a transient) with
/// a walk. At the end of the tick the transient, its move's kept parts
/// (from the last), the six and the order's transient go.
/// PROVISIONAL: when the kept ones go is not modelled (182.634338).
fn captain_member_joins(state: &mut super::State, key: i32, h: u32, second: u32) {
    if !state.unit(Some(h)).is_some_and(|u| u.alive) {
        return;
    }
    let Some(enemy) = captain_target(state, key) else {
        return;
    };
    let tick = state.table.now;
    // Its move's walk goes at its visit of this tick's update (c-SEA-4: 80588,
    // 80587 at 182.000565).
    if let Some(e) = entries(state, h) {
        let walk = std::mem::take(&mut e.walk);
        e.stale
            .extend(walk.into_iter().map(|w| (tick.saturating_sub(1), w)));
    }
    let target = state.table.take(tick, "summon join: order target");
    let task = state.table.take(tick, "summon join: task");
    let run = state.table.take_n(tick, 11, "summon join: order");
    walk_made_at_order(state, h);
    let first_walk = entries(state, h)
        .map(|e| std::mem::take(&mut e.walk))
        .unwrap_or_default();
    super::movement::captain_attack_moved(state, h, second, enemy);
    let summon = state
        .unit(Some(h))
        .is_some_and(|u| super::cast::is_summon_type(state, u.type_id));
    let tasks = state.table.take_n(tick, 3, "summon join: attack task");
    let transient = state.table.take(tick, "summon join: attack task");
    walk_made_at_order(state, h);
    // A move away's record goes before the task (c-SEA-4: the Blood Mage's
    // 88032, then 88035, at 201.000092).
    let mut record = None;
    // From the last (c-SEA-4: the Blood Mage's 86837 .. 86831 at 199.000092).
    let mut old = entries(state, h)
        .map(|e| {
            let mut old = std::mem::take(&mut e.order);
            if std::mem::take(&mut e.flee_order) {
                record = old.pop();
            }
            old.extend(std::mem::take(&mut e.captain_tasks));
            old.extend(std::mem::take(&mut e.captain_cleanup));
            old.extend(std::mem::take(&mut e.reaction));
            old.extend(e.current.take());
            old
        })
        .unwrap_or_default();
    old.sort_by_key(|&x| std::cmp::Reverse(state.table.creation_of(x)));
    if let Some(e) = record {
        state.table.defer(e, "summon join: old order");
    }
    state.table.defer(task, "summon join: task");
    for e in old {
        state.table.defer(e, "summon join: old order");
    }
    for &e in run[5..].iter().rev() {
        state.table.defer(e, "summon join: order");
    }
    state.table.defer(transient, "summon join: attack task");
    if let Some(e) = entries(state, h) {
        // Given up before this tick's update, at whose visit it goes (c-SEA-4:
        // 80713, 80712 at 182.000565).
        e.stale
            .extend(first_walk.into_iter().map(|w| (tick.saturating_sub(1), w)));
        e.order = std::iter::once(target)
            .chain(run[..5].iter().copied())
            .collect();
        if summon {
            e.order.extend(tasks);
        } else {
            // The third stands for its target's object: it goes when the unit
            // takes another (c-SEA-4: the Blood Mage's 86989 at 199.010193).
            e.captain_tasks = tasks;
            e.captain_point = false;
        }
    }
    if let Some(m) = state.table.attack_members.get_mut(&key)
        && !m.contains(&h)
    {
        // First in the group's list (c-SEA-4: beetle 39552's member record
        // first at 183.108261).
        m.insert(0, h);
    }
}

/// Hero `h`'s cast ends and its attack-move held aside goes on to
/// `point` (SPEC-0041, "Carrion beetles"; c-SEA-4: the Crypt Lord at
/// 182.629257, 80921 .. 80934): five records kept to its next order, six
/// freed at the end of the tick (from the last), and its walk.
pub(super) fn held_attack_resumed(state: &mut super::State, h: u32, point: [u32; 2]) {
    let tick = state.table.now;
    let kept = state.table.take_n(tick, 5, "attack resume: kept");
    let transient = state.table.take_n(tick, 6, "attack resume");
    super::movement::captain_attack_point(state, h, point);
    walk_made_at_order(state, h);
    for &e in transient.iter().rev() {
        state.table.defer(e, "attack resume");
    }
    if let Some(e) = entries(state, h) {
        e.order = kept.iter().rev().copied().collect();
    }
}

/// The cast of hero `h`, a member of an attack captain's group, that its
/// player's AI ordered ends, after the spell's hits (SPEC-0039; c-SEA-4:
/// the Blood Mage's Flame Strike at 182.788925, 81006 .. 81021): a task
/// of the cast order's end, freed with that order's records before its
/// last; then the captain's attack to its point is given again: the
/// order target and five records kept, six freed after the cast order's
/// (from the last), and its walk. The cast order's frees are at queue
/// time `q`.
pub(super) fn captain_attack_regiven(state: &mut super::State, h: u32, q: u32) {
    let tick = state.table.now;
    let task = state.table.take(tick, "cast end: task");
    let last = state
        .table
        .timed_q
        .iter()
        .rposition(|&(at, _, tag)| at == q && tag == "order end");
    match last {
        Some(i) => state.table.timed_q.insert(i, (q, task, "cast end: task")),
        None => state.table.defer(task, "cast end: task"),
    }
    let Some(transient) = captain_attack_given(state, h) else {
        return;
    };
    // Its check by the cast end's queue time (c-SEA-4: 182.798904).
    super::movement::attack_check_after(state, h, q);
    for &e in transient.iter().rev() {
        state.table.timed_q.push((q, e, "attack regiven"));
    }
}

/// The records of hero `h`'s cast order given up since `from` stay for the
/// move away that replaces it in this tick (`ai_flee_walk`): the AI's order
/// record first, then the order's from the last (c-SEA-4: the Blood Mage's
/// 84789, 84778 .. 84773 at 193.292175).
pub(super) fn cast_order_kept(state: &mut super::State, h: u32, from: usize) {
    let mut given: Vec<u32> = state
        .table
        .timed_q
        .drain(from..)
        .map(|(_, e, _)| e)
        .collect();
    let record = given.pop();
    if let Some(e) = entries(state, h) {
        e.captain_cleanup = record.into_iter().collect();
        given.reverse();
        e.order = given;
    }
}

/// Where the attack of member `h`'s attack captain goes: its target's place,
/// else its point.
pub(super) fn captain_attack_place(state: &super::State, h: u32) -> Option<[u32; 2]> {
    let key = captain_key(state, h).filter(|&k| k >= ATTACK_CAPTAIN)?;
    state
        .table
        .attack_targets
        .get(&key)
        .copied()
        .filter(|&t| state.unit(Some(t)).is_some_and(|u| u.alive))
        .and_then(|t| super::movement::position_of(state, t))
        .or_else(|| state.ai_attack_points.get(&key).copied())
}

/// Member `h` of an attack captain's group is given the captain's attack
/// to its point again (SPEC-0027; c-SEA-4: the Blood Mage at 182.788925,
/// footman 41519 at 182.868759): the order target and five records kept,
/// six transients (returned, for the caller to free from the last), and
/// its walk. None when `h` is not such a member.
fn captain_attack_given(state: &mut super::State, h: u32) -> Option<Vec<u32>> {
    // An attack to its captain's target's place, else to its point, its
    // target taken by its acquisition 0.01 s on (c-SEA-4: (2637.25,
    // -8289.0), murloc 36720 taken at 182.798904; footman 41519 at
    // 187.519089 to 36720's place then, (2773.705, -8368.731)).
    let point = captain_attack_place(state, h)?;
    let tick = state.table.now;
    let order_target = state.table.take(tick, "attack regiven: order target");
    let kept = state.table.take_n(tick, 5, "attack regiven: kept");
    let transient = state.table.take_n(tick, 6, "attack regiven");
    super::movement::captain_attack_point(state, h, point);
    walk_made_at_order(state, h);
    if let Some(e) = entries(state, h) {
        e.order = std::iter::once(order_target).chain(kept).collect();
    }
    Some(transient)
}

/// Unit `h` reached the point of its move away (SPEC-0027; c-SEA-4: ghoul
/// 43329 at 182.629257, 80914 .. 80920): the move ends (a task action and
/// two tasks), a short order is made and ended (task, order, task action,
/// task); all go at the end of the tick with the move's kept records.
/// `flee_arrived` for a member that gave up on its path (SPEC-0027, "The end
/// of the move away"; c-SEA-4: footman 43219 at 184.729889 and 198.920380):
/// the move's end (three tasks and one more), the captain's attack (order
/// target, eleven tasks, a walk, an order record), which the giving up takes
/// away, then the same attack given again (two
/// tasks, the order target and five kept, six transients, a walk). At the
/// end of the tick the move's records, the first order's and the
/// transients go; both walks at the next update.
fn flee_gave_up(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let Some(point) = captain_attack_place(state, h) else {
        return;
    };
    let end = state.table.take_n(tick, 3, "flee: order end");
    let last = state.table.take(tick, "flee: order end");
    let first_target = state.table.take(tick, "flee: first attack target");
    let first = state.table.take_n(tick, 11, "flee: first attack");
    let helper = state.table.take(tick, "walk: search helper");
    let walk1 = state.table.take_n(tick, 2, "walk: cluster and path");
    state.table.free(tick, helper, "walk: search helper");
    let record = state.table.take(tick, "flee: first attack record");
    let two = state.table.take_n(tick, 2, "attack regiven");
    let order_target = state.table.take(tick, "attack regiven: order target");
    let kept = state.table.take_n(tick, 5, "attack regiven: kept");
    let transient = state.table.take_n(tick, 6, "attack regiven");
    super::movement::captain_attack_point(state, h, point);
    let helper = state.table.take(tick, "walk: search helper");
    let walk2 = state.table.take_n(tick, 2, "walk: cluster and path");
    state.table.free(tick, helper, "walk: search helper");
    // At its next update, the newer walk first (c-SEA-4: 82079, 82078, 82061,
    // 82060 at 184.759827).
    // (Its move ends at its update: the next is an update on.)
    let next = state.ticks + 6;
    for e in [walk2[1], walk2[0], walk1[1], walk1[0]] {
        state.table.late_frees.push((next, e));
    }
    let old = entries(state, h)
        .map(|e| {
            e.flee_order = false;
            let old = std::mem::take(&mut e.order);
            e.order = std::iter::once(order_target)
                .chain(kept.iter().copied())
                .collect();
            old
        })
        .unwrap_or_default();
    let mut frees = Vec::new();
    match old.as_slice() {
        [ot, k @ .., r] if k.len() == 6 => {
            frees.push(k[5]);
            frees.extend(end.iter().rev());
            frees.extend(k[..5].iter().rev());
            frees.push(*ot);
            frees.push(last);
            frees.push(*r);
        }
        _ => {
            frees.extend(end.iter().rev());
            frees.extend(old.iter().rev());
            frees.push(last);
        }
    }
    frees.extend(first[5..].iter().rev());
    frees.push(two[0]);
    frees.extend(first[..5].iter().rev());
    frees.push(first_target);
    frees.push(two[1]);
    frees.push(record);
    frees.extend(transient.iter().rev());
    for e in frees {
        state.table.defer(e, "flee: gave up");
    }
}

/// The move away of unit `h` ended, `gave_up` when it gave up on its path
/// short of its point (SPEC-0025, "Blocked units").
pub(super) fn flee_arrived(state: &mut super::State, h: u32, gave_up: bool) {
    let tick = state.table.now;
    // A member its captain holds with a target gets the captain's attack
    // again after one task of the move's end (c-SEA-4: footman 41519 at
    // 182.868759, 81053 .. 81068; frees 80644 .. 80639, 80637, 81053,
    // 80654, 81065 .. 81060).
    // A ghoul that gathered before it joined the group is no worker (c-SEA-4: 43414 at
    // 300.854913, 120264 .. 120279).
    // PROVISIONAL: the captain's test is not read.
    let member = captain_key(state, h)
        .and_then(|k| state.table.captain_members.get(&k))
        .is_some_and(|m| m.contains(&h));
    let worker = !member && state.unit(Some(h)).is_some_and(|u| u.harvest.is_some());
    let held = !worker
        && captain_key(state, h).is_some_and(|k| {
            k >= ATTACK_CAPTAIN
                && state
                    .table
                    .attack_members
                    .get(&k)
                    .is_some_and(|m| m.contains(&h))
                && state
                    .table
                    .attack_targets
                    .get(&k)
                    .is_some_and(|&t| state.unit(Some(t)).is_some_and(|u| u.alive))
        });
    // Outside its captain's inner range it goes to the captain instead
    // (c-SEA-4: the Blood Mage at 198.800629, 86830 .. 86846; frees 86580 ..
    // 86575, 86573, 86830, 86590, 86843 .. 86838). Inside is as the last
    // whole second's check found it (c-SEA-4: the Blood Mage at 196.610184,
    // out of the range but not yet called back, gets the attack; at 198.800629
    // it is back in the range, not yet found there).
    if held && !state.table.captain_in_range.contains(&h) {
        if let Some(e) = entries(state, h) {
            e.flee_order = false;
            let old = std::mem::take(&mut e.order);
            if let [target, kept @ .., record] = old.as_slice() {
                e.order = kept.iter().rev().copied().chain([*target]).collect();
                e.captain_cleanup = vec![*record];
            } else {
                e.order = old;
            }
        }
        captain_stray_ordered(state, h);
        return;
    }
    // One of 100 life or less gets nothing and stands (SPEC-0027, "A member without
    // an order"; c-SEA-4: footman 38520 at 247.908508, 102323 .. 102329).
    let held = held
        && state
            .unit(Some(h))
            .is_some_and(|u| f32::from_bits(u.life.value()) > 100.0);
    if held && gave_up {
        flee_gave_up(state, h);
        return;
    }
    if held {
        let task = state.table.take(tick, "flee: order end");
        let old = entries(state, h)
            .map(|e| {
                e.flee_order = false;
                std::mem::take(&mut e.order)
            })
            .unwrap_or_default();
        let transient = captain_attack_given(state, h).unwrap_or_default();
        // Its new walk, made in the cluster pass, is first stepped a cycle
        // later unless another replaces it (c-SEA-4: footman 41519's cluster
        // of 187.519089, its first search at 187.578964).
        super::movement::first_step_cycle_later(state, h);
        let (target, kept, record) = match old.as_slice() {
            [t, k @ .., r] if k.len() == 6 => (Some(*t), k.to_vec(), Some(*r)),
            _ => (None, old.clone(), None),
        };
        let frees = kept
            .iter()
            .rev()
            .copied()
            .chain(target)
            .chain([task])
            .chain(record);
        for e in frees
            .chain(transient.iter().rev().copied())
            .collect::<Vec<_>>()
        {
            state.table.defer(e, "flee: arrived");
        }
        return;
    }
    // A worker its AI has on wood goes to the next tree at once (SPEC-0029, "A marked
    // worker that becomes idle"; c-SEA-4: ghoul 42894 at 283.485046, 114580 .. 114597;
    // frees 114342 .. 114337, 114335, 114580, 114352, 114594 .. 114590).
    if worker && let Some(tree) = super::ai_idle_tree(state, h) {
        let task = state.table.take(tick, "flee: order end");
        let old = entries(state, h)
            .map(|e| {
                e.flee_order = false;
                std::mem::take(&mut e.order)
            })
            .unwrap_or_default();
        let (target, kept, record) = match old.as_slice() {
            [t, k @ .., r] if k.len() == 6 => (Some(*t), k.to_vec(), Some(*r)),
            _ => (None, old.clone(), None),
        };
        for e in kept
            .iter()
            .rev()
            .copied()
            .chain(target)
            .chain([task])
            .chain(record)
        {
            state.table.defer(e, "flee: arrived");
        }
        super::ai_idle_sent(state, h, tree);
        return;
    }
    // One in no captain's group, with no work marked, just stands, and its own check comes
    // 0.01 s later (c-SEA-4: ghoul 42460 at 289.245361, 116026; frees 115793 .. 115788,
    // 115786, 116026, 115803; it finds Blademaster 43647 at 289.255310).
    if !state.table.captain_members.values().any(|m| m.contains(&h)) {
        let task = state.table.take(tick, "flee: order end");
        let old = entries(state, h)
            .map(|e| {
                e.flee_order = false;
                std::mem::take(&mut e.order)
            })
            .unwrap_or_default();
        let (target, kept, record) = match old.as_slice() {
            [t, k @ .., r] if k.len() == 6 => (Some(*t), k.to_vec(), Some(*r)),
            _ => (None, old.clone(), None),
        };
        for e in kept
            .iter()
            .rev()
            .copied()
            .chain(target)
            .chain([task])
            .chain(record)
        {
            state.table.defer(e, "flee: arrived");
        }
        super::movement::idle_check_after(state, h, state.update_time);
        return;
    }
    let end = state.table.take_n(tick, 3, "flee: order end");
    let short = state.table.take_n(tick, 4, "flee: short order");
    let old = entries(state, h)
        .map(|e| {
            e.flee_order = false;
            std::mem::take(&mut e.order)
        })
        .unwrap_or_default();
    // In the game's order (c-SEA-4: 79970, 80916, 80915, 80914, 79969 ..
    // 79965, 79963, 80917, 79980, 80919, 80920, 80918).
    let (target, kept, record) = match old.as_slice() {
        [t, k @ .., r] if k.len() == 6 => (Some(*t), k.to_vec(), Some(*r)),
        _ => (None, old.clone(), None),
    };
    let mut frees = Vec::new();
    if let Some(&last) = kept.last() {
        frees.push(last);
    }
    frees.extend(end.iter().rev().copied());
    frees.extend(kept.iter().rev().skip(1).copied());
    frees.extend(target);
    frees.push(short[0]);
    frees.extend(record);
    frees.extend([short[2], short[3], short[1]]);
    for e in frees {
        state.table.defer(e, "flee: arrived");
    }
}

/// The creation number of unit `h`'s current walk (0: none).
pub(super) fn walk_creation(state: &super::State, h: u32) -> u32 {
    state
        .unit(Some(h))
        .and_then(|u| {
            u.entries
                .walk
                .iter()
                .map(|&e| state.table.creation_of(e))
                .max()
        })
        .unwrap_or(0)
}

/// The Ensnare on unit `h` ends (SPEC-0050, "The buff"; c-SEA-4: ghoul
/// 42460 at 183.497452): one record of the order kind is taken and kept,
/// and the buff's two timing parts and the buff go at the end of the tick.
/// The unit keeps its order.
/// PROVISIONAL: the kept record's role and the later frees of the images,
/// detection and vision are not read.
pub(super) fn ensnare_ended(state: &mut super::State, h: u32) {
    let tick = state.table.now;
    let kept = state.table.take(tick, "ensnare: end order");
    // A unit without an order takes two and keeps none (c-SEA-4: ghoul 43329
    // at 196.245941, 86066 and 86067, freed before the buff's parts).
    let idle = captain_key(state, h).is_none_or(|k| k < ATTACK_CAPTAIN)
        && state.unit(Some(h)).is_some_and(|u| {
            u.movement.is_none()
                && u.attack.is_none()
                && u.casting.is_none()
                && u.entries.order.is_empty()
                && u.entries.walk.is_empty()
        });
    if idle {
        let second = state.table.take(tick, "ensnare: end order");
        state.table.defer(second, "ensnare: end order");
        state.table.defer(kept, "ensnare: end order");
    }
    let buff = entries(state, h)
        .map(|e| {
            e.ensnare_until = 0;
            e.ensnare_kept = (!idle).then_some(kept);
            if e.ensnare.len() >= 3 {
                e.ensnare.drain(..3).collect::<Vec<u32>>()
            } else {
                Vec::new()
            }
        })
        .unwrap_or_default();
    for &e in buff.iter().rev() {
        state.table.defer(e, "ensnare: buff end");
    }
    held_order_resumed(state, h);
}

/// Member `h` of an attack captain on its way home, released from an
/// Ensnare, goes on with the attack-move to the group's point it was given
/// at the hit, with the walk made then (SPEC-0050, "The buff"; c-SEA-4:
/// beetle 39552 from 192.633453 to (11055.54, 6013.12), its walk 80976,
/// 80977 kept to 193.701233).
/// PROVISIONAL: built for a captain on its way home; a member of a group
/// with a target gets its order from the group's next one.
fn held_order_resumed(state: &mut super::State, h: u32) {
    if !captain_key(state, h).is_some_and(|k| state.captains_retreating.contains(&k)) {
        return;
    }
    let Some(u) = state.unit(Some(h)) else {
        return;
    };
    // On that order since the hit, it only takes over the walk.
    let on_it = u.entries.walk.is_empty()
        && u.movement
            .is_some_and(|m| m.order == super::movement::Order::Point)
        && u.attack_move
            .is_some_and(|a| Some(a.point) == u.entries.ensnare_point);
    if !u.alive
        || (u.movement.is_some() && !on_it)
        || u.attack.is_some()
        || u.casting.is_some()
        || u.entries.ensnare.len() < 13
    {
        return;
    }
    let Some(point) = u.entries.ensnare_point else {
        return;
    };
    if !on_it && !super::movement::captain_attack_point(state, h, point) {
        return;
    }
    // The path first, as any walk's.
    let walk: Vec<u32> = entries(state, h)
        .map(|e| {
            e.walk = e.ensnare.drain(11..13).rev().collect();
            e.walk_ready = true;
            e.walk.clone()
        })
        .unwrap_or_default();
    // Its place among the updates is the kept walk's (c-SEA-4: beetle 39552
    // after peasant 41459, whose 84476 goes before the Undead agent's 83545 at
    // 193.312042).
    let kept = walk
        .iter()
        .find_map(|w| state.table.walk_key.get(w).copied());
    if let Some(super::Object::Unit(u)) = state.objects.get_mut(&h)
        && let Some(m) = u.movement.as_mut()
    {
        let given = kept.unwrap_or(m.given);
        m.given = given;
        for w in walk {
            state.table.walk_key.insert(w, given);
        }
    }
}

/// Whether member `h` of an attack captain, its order at its end, is outside
/// the captain's inner range (SPEC-0027, "A member without an order", case
/// 1; c-SEA-4: beetle 39552 at 193.671295 with the captain on its way home,
/// the Blood Mage at 198.800629 with one that is not).
/// PROVISIONAL: the other cases are not built.
pub(super) fn captain_member_strays(state: &super::State, h: u32) -> bool {
    captain_key(state, h).is_some_and(|key| {
        if key < ATTACK_CAPTAIN || !state.captain_agents.contains_key(&key) {
            return false;
        }
        !captain_within(state, key, captain_inner(state, key)).contains(&h)
    })
}

/// The same of a member of a defense captain: outside the inner range now and at
/// the last whole second's check.
pub(super) fn defender_strays(state: &super::State, h: u32) -> bool {
    captain_key(state, h).is_some_and(|key| {
        key < ATTACK_CAPTAIN
            && state.captain_agents.contains_key(&key)
            && !state.table.captain_in_range.contains(&h)
            && !captain_within(state, key, captain_inner(state, key)).contains(&h)
    })
}

/// That member gets `move` to the captain's agent (c-SEA-4: beetle 39552 at
/// 193.671295, 85369 .. 85385): 14 records and its walk. At the end of the
/// tick go its old order's (a held one's from the last), the record of its
/// Ensnare's end, the new order's first, the captain's old one, then the six
/// transients from the last.
pub(super) fn captain_stray_ordered(state: &mut super::State, h: u32) {
    let Some(key) = captain_key(state, h) else {
        return;
    };
    let min = [state.world_bounds[0], state.world_bounds[1]];
    let Some(place) = state
        .captain_agents
        .get(&key)
        .map(|a| super::movement::absolute(a.origin, min))
    else {
        return;
    };
    let tick = state.table.now;
    let parts = state.table.take_n(tick, 14, "captain: stray's move");
    super::movement::captain_home_move(state, h, place);
    if let Some(type_id) = state.unit(Some(h)).map(|u| u.type_id) {
        let reach = super::training::captain_reach(state, type_id);
        state.captain_walkers.insert(h, reach);
    }
    walk_made_at_order(state, h);
    let old = entries(state, h)
        .map(|e| {
            let mut old: Vec<u32> = Vec::new();
            if e.ensnare.len() >= 11 {
                old.extend(e.ensnare.drain(6..11).rev());
            }
            old.extend(std::mem::take(&mut e.order));
            // Without a record of the captain's the net's goes after the new order's
            // first (c-SEA-4: beetle 43808's 99588, 103094, 102791).
            let net = e.ensnare_kept.take();
            let captain = std::mem::take(&mut e.captain_cleanup);
            if captain.is_empty() {
                old.push(parts[0]);
                old.extend(net);
            } else {
                old.extend(net);
                old.push(parts[0]);
                old.extend(captain);
            }
            e.captain_attack = false;
            e.captain_point = false;
            e.order = parts[1..8].iter().rev().copied().collect();
            old
        })
        .unwrap_or_default();
    for e in old.into_iter().chain(parts[8..].iter().rev().copied()) {
        state.table.defer(e, "captain: stray's move");
    }
}

/// The second effect image of the Ensnare on `target`, `images` in the order
/// they go, 4.5 s after the end of a net that arrived at queue time `at`
/// (c-SEA-4: ghoul 42460's 78312, 78313, 78311, 78310 of 173.498245, freed at
/// 187.998184; footman 41519's of 189.295395, hit again at 191.904968, at
/// 206.404907).
fn ensnare_images_kept(state: &mut super::State, target: u32, images: Vec<u32>, at: u32) {
    let end = ow3_math::add(at, 14.5f32.to_bits());
    for &e in &images {
        state.table.free_at_q(end, e, "ensnare: effect images");
    }
    if let Some(e) = entries(state, target) {
        e.ensnare_images = images;
    }
}

/// The speed of a captain's agent on its way home (SPEC-0027).
const CAPTAIN_HOME_SPEED: f32 = 500.0;

/// The attack captain's home of `player`: 300 from its town hall away from
/// the gold mine nearest to the hall (SPEC-0027, "The captain's home";
/// c-SEA-4: the Undead's (8643.86, 5073.11)).
/// A haunted or entangled mine counts (the Undead mine of c-SEA-4 is one).
/// PROVISIONAL: with several mines the nearest is taken.
fn captain_attack_home(state: &super::State, player: i32) -> Option<[u32; 2]> {
    let hall = super::ai_town_halls(state, player).into_iter().next()?;
    let h = state.unit(Some(hall))?;
    let (hx, hy) = (f32::from_bits(h.x), f32::from_bits(h.y));
    let mine = state
        .units
        .iter()
        .copied()
        .filter(|&m| super::harvest::is_any_mine(state, m))
        .filter_map(|m| {
            state
                .unit(Some(m))
                .map(|u| (f32::from_bits(u.x), f32::from_bits(u.y)))
        })
        .min_by(|a, b| {
            let d = |p: &(f32, f32)| (p.0 - hx) * (p.0 - hx) + (p.1 - hy) * (p.1 - hy);
            d(a).total_cmp(&d(b))
        })?;
    // Divided as the game divides, to the last bit (c-SEA-4: the Undead home at
    // (8643.8604, 5073.1055), where the Crypt Lord walks from 288.0 to 291.528595).
    use ow3_math::{add, div, mul, sub};
    let (dx, dy) = (sub(mine.0.to_bits(), h.x), sub(mine.1.to_bits(), h.y));
    let len = ow3_math::natives::sqrt(add(mul(dx, dx), mul(dy, dy)));
    if f32::from_bits(len) <= 0.0 {
        return None;
    }
    let far = 300.0_f32.to_bits();
    Some([
        sub(h.x, mul(far, div(dx, len))),
        sub(h.y, mul(far, div(dy, len))),
    ])
}
