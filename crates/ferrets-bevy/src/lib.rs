//! The ferrets RTS engine as a Bevy plugin.
//!
//! # Setup
//!
//! ```ignore
//! use bevy::prelude::*;
//! use ferrets_bevy::{
//!     SimulationPlugin,
//!     simulation::{map::Map, session::GameSession},
//! };
//!
//! App::new()
//!     .add_plugins(MinimalPlugins)
//!     .add_plugins(SimulationPlugin::new(session, map))
//!     .run();
//! ```
//!
//! # Ordering
//!
//! All simulation systems run in `FixedUpdate` inside [`SimulationSet`], whose
//! phases give the tick loop its shape — a plugin joins a phase rather than
//! ordering against another plugin's systems, and the sequence is stated once
//! where the phases are configured. `FixedLast` closes the step in the same way.
//!
//! Both phase enums are internal to this crate. A game with per-tick work of its
//! own joins [`GameSet`], which runs once the tick is finished and the engine
//! has settled it.
//!
//! The order mirrors a classic RTS tick loop:
//!
//! ```text
//! ── Receive ──────────────────────────────────────────────────────────────────
//! netplay::net_receive
//!     remote players' frames land; peers' checksums recorded
//! netplay::net_control
//!     tick-aligned pause/speed/drop decisions apply
//! ── Sources ──────────────────────────────────────────────────────────────────
//! recording::playback::supply_replay_input
//!     the recording, the sole frame source during playback
//! ai::supply_unmanned_input
//!     idle frames for locally-sourced slots with no brain
//! ai::supply_ai_input
//!     scripted AI frame source (thinks on its cadence)
//! ── Commit ───────────────────────────────────────────────────────────────────
//! input::flush_input
//!     drain PendingInput into InputFrames (runs while session is active)
//! ── Decide ───────────────────────────────────────────────────────────────────
//! netplay::detect_drops
//!     a stall past its grace window becomes a drop
//! ── Broadcast ────────────────────────────────────────────────────────────────
//! netplay::net_broadcast
//!     (re)broadcast the frame window
//! netplay::net_checksum
//!     exchange this tick's state hash
//! ── Execute ──────────────────────────────────────────────────────────────────
//! systems::command_executor
//!     translate InputFrames → OrderQueueComponent mutations
//! ── Simulate ─────────────────────────────────────────────────────────────────
//! [ApplyDeferred]
//! systems::process_dying
//!     exclusive system; advance Die orders, despawn entities that finished dying
//! game_loop::fields::recompute_fields
//!     exclusive system; recompute every field from the sources standing this
//!     tick
//! game_loop::stand::perform_standing_acts
//!     exclusive system; perform the one-off acts of every entity that has just
//!     come to stand
//! game_loop::buffs::refit_held_buffs
//!     exclusive system; end every buff held `While` a requirement its bearer no
//!     longer meets, whoever applied it, and apply each passive of a type to the
//!     instances that meet its requirement, ahead of the concealment marker and the
//!     stat fold that read them
//! game_loop::conceal::refit_concealment
//!     exclusive system; refit the concealment marker from what conceals each
//!     entity this tick
//! game_loop::visibility::recompute_visibility
//!     exclusive system; refresh each player's fog of war from owned entities'
//!     sight, the fields they cover and the watches they hold, before
//!     acquisition/AI read it
//! game_loop::stats::recompute_entity_stats
//!     exclusive system; fold each entity's buffs and its owner's player-level
//!     buffs and modifiers into effective stats, the once-per-tick snapshot
//!     consumers read
//! game_loop::rise::follow_work
//!     exclusive system; line up each pool of every rising entity with its work
//!     under the maxima just folded, and settle the pools of each entity risen
//!     since the last fold
//! game_loop::stats::recompute_player_stats
//!     exclusive system; refold player stats from applied modifiers and what the
//!     player's active buffs grant
//! systems::refresh_nav_hierarchy
//!     fold the static footprint changes reported since the last fold into the
//!     navigation hierarchy
//! game_loop::flee::tick
//!     exclusive system; fleeing-stance entities run from fresh hits
//! game_loop::auto_engage::tick
//!     exclusive system; stance-driven target acquisition for idle entities
//! game_loop::orders::note_idleness
//!     exclusive system; mark busy every entity given an order before the orders
//!     run, and note since when the rest have stood idle
//! systems::tick_orders
//!     exclusive system; full order lifecycle for alive entities:
//!       prepare phase: flush canceled entries, New → InProcessing,
//!         Suspended → resumed, insert driver components
//!       watch phase: suspended watchers may interrupt their running
//!         sub-order (attack-move/guard scanning mid-walk)
//!       process phase: advance InProcessing front order, remove driver
//!         components on finish, push chase sub-orders on suspend
//! game_loop::rise::lose_outside_fields
//!     exclusive system; end each rise bound to field rules whose footprint left
//!     them
//! game_loop::rise::advance_unattended
//!     exclusive system; put in a tick on each unattended rising entity
//! game_loop::rally::dispatch
//!     exclusive system; give every unit an order released or risen this tick its
//!     rally order
//! berths::advance
//!     exclusive system; move seated workers between the berths their stance walks
//!     them round
//! game_loop::brood::advance
//!     exclusive system; take lingering broodlings into each breeder's berths, then
//!     deliver the births it owes and the one its timer brings
//! annex::advance
//!     exclusive system; re-derive which primary each annex stands with, apply what
//!     its terms do to one left standing alone, and hand over the annexes a claim
//!     gives away
//! game_loop::orders::note_idleness
//!     again, once every order of the tick has run: record how long each order
//!     queue has stood empty
//! game_loop::garrison::process_garrison_attacks, game_loop::turret::process_turrets
//!     exclusive systems; the fights outside the order lifecycle
//! game_loop::pushing::resolve
//!     exclusive system; continuous-model bodies push each other apart, each claim
//!     following its body
//! game_loop::impacts::process_impacts
//!     exclusive system; land shots whose flight time has elapsed, where the
//!     same-tick delivery path lands its damage
//! game_loop::pending_reveal::process_pending_reveals
//!     exclusive system; retry reappearing entities that finished an order while
//!     boxed-in and still await a free cell
//! game_loop::buffs::process_entity_buffs
//!     exclusive system; age entities' timed buffs (expiries land next tick)
//! game_loop::buffs::process_player_buffs
//!     exclusive system; age players' timed buffs likewise
//! systems::age_watches
//!     take a tick off each watch over the map, dropping those that have run out
//! game_loop::skills::process_entity_skills
//!     exclusive system; age entity-skill cooldowns by one tick
//! game_loop::skills::process_player_skills
//!     exclusive system; age player-skill cooldowns
//! game_loop::flows::process_energy_flow
//!     exclusive system; move energy pools by energy_regen net of energy_drain,
//!     held under max_energy
//! game_loop::flows::process_health_flow
//!     exclusive system; move health pools by health_regen net of health_drain,
//!     held under max_health, skipping the dying
//! game_loop::lifetimes::process_lifetimes
//!     exclusive system; age every timed life by a tick and end the ones whose time
//!     is up
//! systems::check_game_result
//!     apply the finish policy; may end the session (last player standing, or a
//!     scripted scenario's verdict)
//! game_loop::claim_plane::check
//!     exclusive system; in debug builds, assert the claim plane holds exactly the
//!     claims of the bodies on the grid and the reservations of changes under way,
//!     and that the bodies stand where the grid can read them
//! game_loop::tick_counter::tick
//!     exclusive system; advance the simulation tick
//! ```
//!
//! Use `.after(SimulationSet)` to read sim state after the tick completes; the
//! phases are part of that set, so it covers the whole tick.
//!
//! # Cadence
//!
//! How fast those ticks come is decided outside that set: each frame the fixed
//! timestep is derived from the session's speed and from what a tick was
//! measured to cost (see [`tick`]). None of it is visible to the simulation.

pub mod ai;
pub mod input;
pub mod intents;
pub mod map;
pub mod netplay;
pub mod recording;
pub mod scenario;
mod systems;
pub mod tick;

pub use ferrets_content as content;
pub use ferrets_geometry as geometry;
pub use ferrets_math as math;
pub use ferrets_navgrid as navgrid;
pub use ferrets_network as network;
pub use ferrets_pathfinder as pathfinder;
pub use ferrets_physics as physics;
pub use ferrets_random as random;
pub use ferrets_replay as replay;
pub use ferrets_script as script;
pub use ferrets_simulation as simulation;

use std::sync::Mutex;

use bevy::prelude::*;

use ferrets_content::registry::ContentRegistry;
use ferrets_simulation::{
    annex, berths,
    bore_id::BoreIds,
    control_groups::ControlGroups,
    entity_index::EntityIndex,
    events::EventRecord,
    game_loop::{self, movement::MovePlanShare},
    impacts::PendingImpacts,
    input::{InputFrames, PlayerFrame},
    links::LinkPassengers,
    map::Map,
    player_buffs::PlayerBuffs,
    player_research::PlayerResearch,
    player_skills::PlayerSkills,
    player_stats::PlayerStats,
    resources::PlayerResources,
    selection::Selection,
    session::{GameSession, player_slot::PlayerSlot},
    simulation_id::SimulationIds,
    statistics::Statistics,
};

use crate::{
    input::PendingInput,
    intents::{pause, speed},
    netplay::NetworkActive,
    recording::{
        playback::{self, ReplayPlayback},
        recorder,
    },
    systems::{
        age_watches, check_game_result, command_executor, process_dying, refresh_nav_hierarchy,
        retire_events, tick_orders,
    },
};

/// System set containing all simulation systems.
///
/// Schedule systems that read sim state `.after(SimulationSet)`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimulationSet;

/// System set for a game's own per-tick work — the one place outside this crate
/// may join the tick.
///
/// Runs in `FixedLast`, after the tick has finished and after the engine has
/// settled it: what the tick announced has been tallied and recorded, and none of
/// it has been retired yet. So a system here reads a complete, final tick rather
/// than racing the engine for it.
///
/// Members are not ordered against each other — a game putting two systems here
/// that write the same state still owes them an explicit order of its own.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct GameSet;

/// The phases of `FixedUpdate`, in the order they run — the tick loop's shape,
/// stated once.
///
/// Every plugin places its systems in a phase instead of ordering against
/// another plugin's systems by name, so the sequence is readable in one place
/// and a new plugin has somewhere to belong. The order is total: nothing in the
/// tick is left to the executor's choice, because `push_frame` is
/// first-write-wins — two sources reaching the same slot in an undeclared order
/// would resolve differently on different nodes, which is a desync.
///
/// A game extending the tick joins [`GameSet`] instead, which is ordered after
/// all of this.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum FixedUpdateSet {
    /// Remote frames land and the session-level decisions riding with them
    /// apply (a tick-aligned pause, a speed change, an authoritative drop).
    Receive,
    /// The frame sources fill the slots nobody has filled: a recording during
    /// playback, idle frames for unmanned slots, the scripted AI. Ordered after
    /// [`Receive`](Self::Receive) so a synthesized frame can never beat the real
    /// one a peer sent.
    ///
    /// The recording and the live sources are not ordered against each other,
    /// and need not be: they are mutually exclusive by run condition — the
    /// recording drives every slot when a playback is installed, the live
    /// sources only when none is — so no tick ever runs both.
    Sources,
    /// The local player's pending input is committed to the queue.
    Commit,
    /// What the committed queue is missing becomes a decision: a stall, and the
    /// drop that may follow it.
    Decide,
    /// The frame window and the state checksum go out to the peers.
    Broadcast,
    /// Committed commands become orders.
    Execute,
    /// The simulation advances, and the tick counter with it.
    Simulate,
}

/// The phases of `FixedLast`, in the order they run: what a completed tick owes,
/// then closing the measurement of what it cost.
///
/// Declared as sets rather than left to system-to-system ordering so a plugin
/// adding end-of-tick work states which phase it belongs to, instead of naming
/// another plugin's systems — and so the order stays stated in one place as more
/// of them appear.
///
/// [`GameSet`] sits between [`Work`](Self::Work) and [`Retire`](Self::Retire)
/// and is what a game joins.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum FixedLastSet {
    /// Work that belongs to the tick just executed: recording its input,
    /// verifying its checksum, anything a game does with a completed tick. Its
    /// cost is part of what the tick cost.
    Work,
    /// The tick's scratch state is dropped, now that everything reading it has
    /// run.
    Retire,
    /// Closes the step's cost measurement, so everything the tick owed counts
    /// toward what it is measured to cost.
    Measure,
}

/// (Re)installs the per-game state: sizes the per-player stores to the session's
/// slots and clears everything a previous game in the same app may have left
/// behind. Call at game start once [`GameSession`] holds the finalized
/// configuration (e.g. from a lobby), since the plugin is built before the real
/// slots are known.
///
/// Everything the plugin holds *for one game* is cleared here — the simulation's
/// transient state, the control plane's pending decisions and observations, and
/// what the cadence measured — so a game need not know which of the engine's
/// resources are per-game and which last the app's lifetime. Left alone are the
/// game's own choices ([`DropConfig`](netplay::DropConfig),
/// [`ThrottleConfig`](tick::ThrottleConfig)) and the cadence it installed
/// ([`NominalTimestep`](tick::NominalTimestep)).
///
/// The map-shaped resources — [`Map`], [`VisibilityGrid`] and the field grid —
/// are not installed here: the scene spawner builds them from the game's map
/// data (see [`instantiate_map`](map::instantiate_map)).
pub fn install_game_resources(world: &mut World) {
    // Each subsystem owns its own per-game roster; this only gathers them so
    // every entry path installs the same set.
    install_simulation_per_game(world);
    pause::install_per_game(world);
    speed::install_per_game(world);
    netplay::install_per_game(world);
    tick::install_per_game(world);
}

/// Starts the game on the installed map and content: refuses a map that cannot
/// plan for one of the content's movers, then starts the session.
pub fn start_game(world: &mut World) {
    world
        .resource::<Map>()
        .assert_serves_movers(world.resource::<ContentRegistry>());
    world.resource_mut::<GameSession>().start();
}

/// Tears the per-game state down when leaving a game: despawns every simulation
/// entity, resets the simulation stores to their pre-game state, and removes
/// what the game's entry path installed — the network session, a recorder or
/// playback, any AI or scenario runtimes, and pending step/seek requests. The
/// mirror of [`install_game_resources`], owned here for the same reason: a game
/// need not know which engine resources a finished game leaves behind, and one
/// left behind would keep acting — a live network session keeps receiving, an
/// installed playback keeps supplying.
///
/// The game's own state — its scene, UI, and the [`Map`] its next game installs —
/// stays the game's to clean up.
pub fn tear_down_game_resources(world: &mut World) {
    // The mirror of installing: each subsystem removes its own.
    remove_simulation_per_game(world);
    pause::remove_per_game(world);
    speed::remove_per_game(world);
    netplay::remove_per_game(world);
    ai::remove_ai_runtimes(world);
    scenario::remove_scenario_runtime(world);
    recorder::remove_per_game(world);
    playback::remove_per_game(world);
    tick::remove_per_game(world);
}

/// Drives the ferrets simulation from Bevy's `FixedUpdate` schedule.
///
/// Inserts all simulation resources and registers simulation systems.
/// Requires `MinimalPlugins` (or `DefaultPlugins`) alongside it.
pub struct SimulationPlugin(Mutex<Option<(GameSession, Map)>>);

impl SimulationPlugin {
    pub fn new(session: GameSession, map: Map) -> Self {
        Self(Mutex::new(Some((session, map))))
    }
}

impl Plugin for SimulationPlugin {
    fn build(&self, app: &mut App) {
        let (session, map) = self
            .0
            .lock()
            .unwrap()
            .take()
            .expect("SimulationPlugin::build called twice");

        app.insert_resource(session);
        // The map-shaped pair and the per-game rosters come from the functions
        // that own them, so the plugin cannot drift from what the game-start
        // installers build.
        map::install_map(app.world_mut(), map);
        install_simulation_per_game(app.world_mut());
        pause::install_per_game(app.world_mut());
        speed::install_per_game(app.world_mut());
        tick::install_per_game(app.world_mut());
        app.init_resource::<ContentRegistry>()
            .init_resource::<tick::NominalTimestep>()
            .init_resource::<tick::ThrottleConfig>()
            // The requested speed and the throttle become a cadence here, before
            // the fixed loop decides how many ticks this frame owes; the two
            // measuring systems bracket each step.
            .add_systems(First, tick::sync_fixed_timestep)
            .add_systems(FixedFirst, tick::mark_tick_start)
            // The tick's phases, ordered once here — every plugin joins one
            // instead of ordering against another plugin's systems by name. They
            // are also part of `SimulationSet`, so a game's `.after(SimulationSet)`
            // still covers the whole tick.
            .configure_sets(
                FixedUpdate,
                (
                    FixedUpdateSet::Receive,
                    FixedUpdateSet::Sources,
                    FixedUpdateSet::Commit,
                    FixedUpdateSet::Decide,
                    FixedUpdateSet::Broadcast,
                    FixedUpdateSet::Execute,
                    FixedUpdateSet::Simulate,
                )
                    .chain()
                    .in_set(SimulationSet),
            )
            // The step's closing phases, ordered once here; `measure_tick` sits
            // in the last one so it observes everything the tick caused.
            // A game's own per-tick work sits between the engine settling the
            // tick and retiring it, so it reads a complete tick and everything
            // the tick announced is still there to read.
            .configure_sets(
                FixedLast,
                (
                    FixedLastSet::Work,
                    GameSet,
                    FixedLastSet::Retire,
                    FixedLastSet::Measure,
                )
                    .chain(),
            )
            .add_systems(
                FixedLast,
                game_loop::tally::collect.in_set(FixedLastSet::Work),
            )
            .add_systems(
                FixedLast,
                retire_events::retire_events.in_set(FixedLastSet::Retire),
            )
            .add_systems(FixedLast, tick::measure_tick.in_set(FixedLastSet::Measure))
            // A requested step or seek runs its ticks itself, so it belongs
            // outside the fixed loop — and ahead of it. Applied in `Update` it
            // would land in the middle of the frame: the fixed loop and whatever
            // the game already drew would have seen the tick it started from,
            // and the interpolation snapshot taken during that loop would be
            // blended against positions far later. Here the jump is over before
            // the frame does anything with it. Pause and speed intents apply
            // first, so a pause pressed together with a step lands before it.
            .add_systems(
                PreUpdate,
                (
                    // Gated on an active session as well as on there being no
                    // control plane: between games the session is the inert
                    // pending placeholder, and steering that would carry into
                    // the next game (`configure` replaces the slots, not the
                    // pause or the speed).
                    pause::apply_local_pause
                        .run_if(session_is_active.and_then(not(resource_exists::<NetworkActive>))),
                    speed::apply_local_speed
                        .run_if(session_is_active.and_then(not(resource_exists::<NetworkActive>))),
                    tick::apply_step.run_if(resource_exists::<tick::Step>),
                    tick::apply_seek.run_if(resource_exists::<tick::Seek>),
                )
                    .chain(),
            )
            .add_systems(
                FixedUpdate,
                // flush_input and command_executor run whenever the session is active
                // (running OR blocked), so input keeps draining and a blocked tick can
                // notice its frame became ready and resume. command_executor sets the
                // blocked/running state from the frame's readiness.
                //
                // flush_input is the local player's frame source, so it is silenced
                // during replay playback — the replay drives every slot itself, and a
                // second local frame would collide with the recorded one.
                (
                    input::flush_input
                        .in_set(FixedUpdateSet::Commit)
                        .run_if(not(resource_exists::<ReplayPlayback>)),
                    // Not while an installed recording has nothing for this
                    // tick: the executor is what re-derives running-or-blocked
                    // from the queue, so letting it run past the recording's end
                    // would unblock the session on the warm-up frames the
                    // engine seeded and replay ticks that were never recorded.
                    command_executor::command_executor
                        .in_set(FixedUpdateSet::Execute)
                        .run_if(not(playback::replay_exhausted)),
                )
                    .run_if(session_is_active.and_then(session_is_not_paused)),
            )
            .add_systems(
                FixedUpdate,
                // Entity processing and the tick counter advance only while running — a
                // blocked tick holds here, freezing the tick until the frame arrives.
                // ApplyDeferred makes command_executor's deferred mutations visible first.
                (
                    ApplyDeferred,
                    process_dying::process_dying,
                    // Refresh fields, let what has just come to stand act on
                    // them, refit the concealment marker from this tick's
                    // fields and buffs, then refresh fog of war, before
                    // anything acts on any of it: dead sources are gone, a
                    // standing act sees this tick's sustained cells, what
                    // stands inside or outside a field is judged before stats
                    // fold it in, and this tick's acquisition and AI see
                    // current-tick visibility and concealment — dead entities
                    // no longer granting sight, and a field that grants vision
                    // read as it stands this tick.
                    (
                        game_loop::fields::recompute_fields,
                        game_loop::stand::perform_standing_acts,
                        // Buffs held on a requirement are refitted before the
                        // marker a buff's concealment sets and before the
                        // fold, so what one grants or takes away is in force
                        // the tick its requirement is met or lapses.
                        game_loop::buffs::refit_held_buffs,
                        game_loop::conceal::refit_concealment,
                        game_loop::visibility::recompute_visibility,
                    )
                        .chain(),
                    // Fold active buffs into effective stats before consumers
                    // read them, so a buff applied by a command this tick is in
                    // this tick's snapshot.
                    // A rising entity's pools are lined up with its work, and
                    // one risen last tick has its pools settled, under the
                    // maxima just folded, before any order heals or spends
                    // from them; a tick of work moves the line as it is put in.
                    (
                        game_loop::stats::recompute_entity_stats,
                        game_loop::rise::follow_work,
                    )
                        .chain(),
                    game_loop::stats::recompute_player_stats,
                    // Static footprint changes reported since the last fold —
                    // by the commands and the deaths above, or by last tick's
                    // passes after it — are folded into the navigation
                    // hierarchy before initiative and the orders read its
                    // regions; set-downs in the commands and the deaths read
                    // the last fold.
                    refresh_nav_hierarchy::refresh_nav_hierarchy,
                    // Stance-driven initiative first, so a fresh engagement or
                    // flee response executes on the same tick it was decided.
                    game_loop::flee::tick,
                    game_loop::auto_engage::tick,
                    // Every order given before the orders run is in the
                    // queues — the commands', flight's and acquisition's — so
                    // one given now makes its entity busy even if it ends
                    // this tick.
                    game_loop::orders::note_idleness,
                    // A rise bound to field rules whose field left it this
                    // tick ends before its tick of rise goes in. Unattended
                    // rising entities put in their tick right after the crews
                    // put in theirs, so every rise finishes at the same point
                    // of the tick. Units released by this tick's orders —
                    // trained, unloaded, hatched — and movers risen this tick
                    // are then sent to their rally point, once every order has
                    // run and their queues are back in place.
                    // Attached workers move about their berths once the orders
                    // that seat them have run.
                    // Breeders bear their broodlings once the orders that use
                    // them up have run, so a seat freed this tick is filled
                    // this tick.
                    // Annexes are re-bound right after, so a primary that has
                    // just landed, been raised or lifted off is answered for
                    // in the tick it did so.
                    (
                        tick_orders::tick_orders,
                        game_loop::rise::lose_outside_fields,
                        game_loop::rise::advance_unattended,
                        game_loop::rally::dispatch,
                        berths::advance,
                        game_loop::brood::advance,
                        annex::advance,
                        // Every order of the tick has run, rallies included:
                        // what stands idle now has stood idle since now.
                        game_loop::orders::note_idleness,
                    )
                        .chain(),
                    // The two fights that run outside the order lifecycle, right
                    // after it, so their shots join this tick's impacts on the
                    // same schedule as ordered attacks: a garrisoned passenger
                    // firing from its holder, and the turrets a body carries.
                    // Both read positions the orders have already settled this
                    // tick.
                    (
                        game_loop::garrison::process_garrison_attacks,
                        game_loop::turret::process_turrets,
                    )
                        .chain(),
                    // Continuous-model contact: bodies moved by their orders
                    // this tick push each other apart before anything reads
                    // the settled positions.
                    game_loop::pushing::resolve,
                    // Shots released earlier land here — the same point in the tick
                    // where a hit delivered without a projectile is applied, so both
                    // delivery paths reach their victims on the same schedule.
                    game_loop::impacts::process_impacts,
                    game_loop::pending_reveal::process_pending_reveals,
                    // Age timed buffs; expiries land in the next tick's
                    // recompute snapshots.
                    (
                        game_loop::buffs::process_entity_buffs,
                        game_loop::buffs::process_player_buffs,
                        age_watches::age_watches,
                    )
                        .chain(),
                    // Skill cooldowns tick down and the per-entity pools refill,
                    // after every source of damage and spending this tick has been
                    // applied.
                    game_loop::skills::process_entity_skills,
                    game_loop::skills::process_player_skills,
                    (
                        game_loop::flows::process_energy_flow,
                        game_loop::flows::process_health_flow,
                        game_loop::lifetimes::process_lifetimes,
                    )
                        .chain(),
                    // Every pass that writes claims has run: the claim plane
                    // is checked against the bodies on it.
                    (
                        check_game_result::check_game_result,
                        game_loop::claim_plane::check,
                    )
                        .chain(),
                    game_loop::tick_counter::tick,
                )
                    .chain()
                    .in_set(FixedUpdateSet::Simulate)
                    .run_if(session_is_advancing),
            );
    }
}

/// (Re)installs the simulation's own per-game state — the stores the tick
/// reads and writes: sizes the per-player stores to the session's slots and
/// clears everything transient a previous game in the same app may have left
/// behind.
fn install_simulation_per_game(world: &mut World) {
    let session = world.resource::<GameSession>();
    let player_count = session.slots().len();
    let frames = warm_up_input_frames(session.slots());
    world.insert_resource(Selection::new(player_count));
    world.insert_resource(ControlGroups::new(player_count));
    world.insert_resource(PlayerResources::new(player_count));
    world.insert_resource(PlayerStats::new(player_count));
    world.insert_resource(PlayerSkills::new(player_count));
    world.insert_resource(PlayerBuffs::new(player_count));
    world.insert_resource(PlayerResearch::new(player_count));
    world.insert_resource(Statistics::new(player_count));
    world.insert_resource(frames);
    world.insert_resource(EntityIndex::default());
    world.insert_resource(SimulationIds::default());
    world.insert_resource(PendingImpacts::default());
    world.insert_resource(LinkPassengers::default());
    world.insert_resource(BoreIds::default());
    world.insert_resource(EventRecord::default());
    world.insert_resource(PendingInput::default());
    world.insert_resource(MovePlanShare::default());
}

/// Removes the simulation's per-game state when leaving a game: despawns every
/// simulation entity and resets the stores and the session to their pre-game
/// state.
fn remove_simulation_per_game(world: &mut World) {
    let entities: Vec<Entity> = world
        .resource::<EntityIndex>()
        .all_entries()
        .into_iter()
        .map(|(_, entity)| entity)
        .collect();
    for entity in entities {
        world.despawn(entity);
    }
    // The pending session has no slots, so reinstalling sizes every per-player
    // store to nothing and resets the rest.
    world.insert_resource(GameSession::pending());
    install_simulation_per_game(world);
}

/// Builds the input queue with the lockstep warm-up pre-seeded: ticks
/// `0..SYNC_LATENCY` can never be targeted by a source scheduling `SYNC_LATENCY`
/// ahead, so every occupied slot is recorded idle for them — otherwise the loop
/// would block at startup. Unoccupied slots get nothing: no tick requires their
/// input. Seeded identically on every peer, so it stays deterministic.
fn warm_up_input_frames(slots: &[PlayerSlot]) -> InputFrames {
    let mut frames = InputFrames::new(slots.len());
    for tick in 0..ferrets_simulation::input::SYNC_LATENCY {
        for slot in slots {
            if slot.player_type().is_some() {
                frames.push_frame(PlayerFrame::idle(slot.id(), tick));
            }
        }
    }
    frames
}

fn session_is_active(session: Res<GameSession>) -> bool {
    session.is_active()
}

fn session_is_not_paused(session: Res<GameSession>) -> bool {
    !session.is_paused()
}

fn session_is_advancing(session: Res<GameSession>) -> bool {
    session.is_advancing()
}
