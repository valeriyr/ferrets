//! Reads of player, entity and world state.

use bevy::prelude::{App, Entity};

use ferrets_bevy::{
    content::{
        entity_stats::EntityStatId, pool_def::PoolId, registry::ContentRegistry,
        research::ResearchId, skills::SkillId,
    },
    geometry::{cell_pos::CellPos, cell_rect::CellRect},
    math::{FixedU64, facing::Facing},
    simulation::{
        components::{
            attack::AttackComponent, entity_skills::SkillsComponent, entity_stats::StatsComponent,
            location::LocationComponent, order_queue::OrderQueueComponent, pools::PoolsComponent,
            rise::RiseOrigin, train::TrainQueueComponent,
        },
        cooldown::Cooldown,
        entity_def,
        entity_index::EntityIndex,
        impacts::PendingImpacts,
        map::Map,
        order::Order,
        player_research::PlayerResearch,
        resources::PlayerResources,
        session::player_id::PlayerId,
        simulation_id::SimulationId,
        statistics::{PlayerTally, Statistics},
        supply,
    },
};
use ferrets_demo_content::maps;

use super::lookups;

//
// ─── Player reads ────────────────────────────────────────────────────────────
//

/// How much of `resource` `player` holds.
pub fn stock(app: &App, player: PlayerId, resource: &str) -> u32 {
    app.world()
        .resource::<PlayerResources>()
        .amount(player, resource)
}

/// How much of each of `resources` `player` holds, in the order given.
pub fn stocks<const N: usize>(app: &App, player: PlayerId, resources: [&str; N]) -> [u32; N] {
    resources.map(|resource| stock(app, player, resource))
}

/// The supply `player`'s standing providers grant.
pub fn supply_provided(app: &App, player: PlayerId) -> FixedU64 {
    supply::provided(app.world(), player)
}

/// The supply `player`'s units and queued entries take.
pub fn supply_used(app: &App, player: PlayerId) -> FixedU64 {
    supply::used(app.world(), player)
}

/// Whether `player` has completed `research`.
pub fn research_completed(app: &App, player: PlayerId, research: ResearchId) -> bool {
    app.world()
        .resource::<PlayerResearch>()
        .is_completed(player, research)
}

/// How many `type_name`s `player` has produced, as its statistics tally them.
pub fn produced(app: &App, player: PlayerId, type_name: &str) -> u32 {
    tally(app, player).produced(lookups::entity_type_id(app, type_name))
}

/// How many of `player`'s `type_name`s were brought down, as its statistics
/// tally them.
pub fn lost(app: &App, player: PlayerId, type_name: &str) -> u32 {
    tally(app, player).lost(lookups::entity_type_id(app, type_name))
}

/// How many enemy `type_name`s `player` destroyed, as its statistics tally
/// them.
pub fn killed(app: &App, player: PlayerId, type_name: &str) -> u32 {
    tally(app, player).killed(lookups::entity_type_id(app, type_name))
}

/// How much of `resource` `player` was charged in all, as its statistics
/// tally it.
pub fn spent(app: &App, player: PlayerId, resource: &str) -> u32 {
    tally(app, player).spent(resource)
}

/// How many of `player`'s skills went off, as its statistics tally them.
pub fn skills_cast(app: &App, player: PlayerId) -> u32 {
    tally(app, player).skills_cast()
}

//
// ─── Entity index reads ──────────────────────────────────────────────────────
//

/// Whether the body `id` names is alive.
pub fn alive(app: &App, id: SimulationId) -> bool {
    app.world().resource::<EntityIndex>().alive(id).is_some()
}

/// Whether the body `id` names is dying: struck down, its dying phase not yet
/// over, or lying as remains.
pub fn dying(app: &App, id: SimulationId) -> bool {
    app.world().resource::<EntityIndex>().dying(id).is_some()
}

/// Whether the body `id` names is gone: its dying phase over, it has left the
/// game.
pub fn gone(app: &App, id: SimulationId) -> bool {
    app.world().resource::<EntityIndex>().any(id).is_none()
}

/// The remains lying on the map, in ascending id order.
pub fn remains(app: &App) -> Vec<SimulationId> {
    app.world()
        .resource::<EntityIndex>()
        .remains_entries()
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

//
// ─── Entity reads ────────────────────────────────────────────────────────────
//

/// Whether the body `id` names is still rising.
pub fn rising(app: &App, id: SimulationId) -> bool {
    entity_def::rising(app.world(), alive_entity(app, id))
}

/// What brought the body `id` names into the world, while it rises.
pub fn rise_origin(app: &App, id: SimulationId) -> Option<RiseOrigin> {
    entity_def::rise_origin(app.world(), alive_entity(app, id))
}

/// Where the body `id` names holds its pool `pool`, alive or dying.
pub fn pool(app: &App, id: SimulationId, pool: PoolId) -> FixedU64 {
    let entity = app
        .world()
        .resource::<EntityIndex>()
        .any(id)
        .unwrap_or_else(|| panic!("{id:?} names a body alive or dying"));
    app.world()
        .get::<PoolsComponent>(entity)
        .and_then(|pools| pools.current(pool))
        .unwrap_or_else(|| panic!("{id:?} holds pool {pool:?}"))
}

/// The effective `stat` of the body `id` names.
pub fn effective_stat(app: &App, id: SimulationId, stat: EntityStatId) -> FixedU64 {
    app.world()
        .get::<StatsComponent>(alive_entity(app, id))
        .expect("a simulation entity carries stats")
        .effective(stat)
        .unwrap_or_else(|| panic!("the entity declares {stat:?}"))
}

/// Where the cooldown of the skill `skill` of the body `id` names stands.
pub fn cooldown(app: &App, id: SimulationId, skill: SkillId) -> Cooldown {
    app.world()
        .get::<SkillsComponent>(alive_entity(app, id))
        .unwrap_or_else(|| panic!("{id:?} carries skills"))
        .cooldown(skill)
}

/// How many orders the body `id` names holds.
pub fn order_queue_len(app: &App, id: SimulationId) -> usize {
    app.world()
        .get::<OrderQueueComponent>(alive_entity(app, id))
        .expect("a simulation entity carries an order queue")
        .0
        .len()
}

/// The orders the body `id` names holds, the one it works first.
pub fn order_queue(app: &App, id: SimulationId) -> Vec<Order> {
    app.world()
        .get::<OrderQueueComponent>(alive_entity(app, id))
        .expect("a simulation entity carries an order queue")
        .0
        .iter()
        .map(|entry| entry.order.clone())
        .collect()
}

/// Whether the body `id` names carries an attack's fight state.
pub fn attacking(app: &App, id: SimulationId) -> bool {
    app.world()
        .entity(alive_entity(app, id))
        .contains::<AttackComponent>()
}

/// How many entries `trainer`'s production queue holds.
pub fn train_queue_len(app: &App, trainer: SimulationId) -> usize {
    app.world()
        .get::<TrainQueueComponent>(alive_entity(app, trainer))
        .expect("a trainer carries a production queue")
        .0
        .len()
}

/// The way the body `id` names faces.
pub fn facing(app: &App, id: SimulationId) -> Facing {
    app.world()
        .get::<LocationComponent>(alive_entity(app, id))
        .expect("a simulation entity carries a location")
        .facing
}

/// The cell the body `id` names is anchored at.
pub fn anchor(app: &App, id: SimulationId) -> CellPos {
    entity_def::location(app.world(), alive_entity(app, id)).anchor()
}

/// The cells the body `id` names stands on.
pub fn footprint(app: &App, id: SimulationId) -> CellRect {
    entity_def::location(app.world(), alive_entity(app, id)).footprint()
}

//
// ─── World reads ─────────────────────────────────────────────────────────────
//

/// Whether every cell of `rect` is occupied on the ground layer.
pub fn ground_occupied(app: &App, rect: CellRect) -> bool {
    let world = app.world();
    let ground = world
        .resource::<ContentRegistry>()
        .layer(maps::GROUND)
        .expect("the demo content declares the ground layer");
    let grid = world.resource::<Map>().nav_grid();
    rect.cells().all(|cell| grid.is_occupied(ground, cell))
}

/// How many shots are in flight, released and not yet landed.
pub fn shots_in_flight(app: &App) -> usize {
    app.world().resource::<PendingImpacts>().in_flight().len()
}

//
// ─── Helpers ─────────────────────────────────────────────────────────────────
//

/// The live entity of the body `id` names.
///
/// Panics if that body is gone.
fn alive_entity(app: &App, id: SimulationId) -> Entity {
    app.world()
        .resource::<EntityIndex>()
        .alive(id)
        .unwrap_or_else(|| panic!("{id:?} names a live body"))
}

/// `player`'s statistics tally.
fn tally(app: &App, player: PlayerId) -> &PlayerTally {
    app.world().resource::<Statistics>().player(player)
}
