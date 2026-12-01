#![allow(dead_code)]

//! Helpers shared by the simulation's integration suites.

use bevy_ecs::{entity::Entity, world::World};
use ferrets_content::{
    domain::DomainDef,
    entity_type_def::EntityTypeDef,
    layer::LayerLevel,
    location::{Occupancy, Solidity},
    movement::{MovementDef, Precedence},
    pool::Pool,
    quantity::Quantity,
    registry::ContentRegistry,
    relation::{Relation, Relations},
    terrains::Terrains,
};
use ferrets_geometry::{cell_pos::CellPos, cell_size::CellSize, projection::Projection};
use ferrets_math::FixedU64;
use ferrets_nav_grid::nav_grid::NavGrid;
use ferrets_simulation::{
    components::field_source::FieldReach,
    control_groups::ControlGroups,
    entity_index::EntityIndex,
    events::EventRecord,
    impacts::PendingImpacts,
    map::Map,
    movement_model::MovementModel,
    player_buffs::PlayerBuffs,
    player_stats::PlayerStats,
    resources::PlayerResources,
    ruleset::{RemainsLimit, Ruleset},
    selection::Selection,
    session::{
        GameSession, ai_hosting::AiHosting, authority::Authority, drop_policy::DropPolicy,
        finish_policy::FinishPolicy, local_role::LocalRole, player_slot::PlayerSlot,
        player_type::PlayerType,
    },
    simulation_id::SimulationIds,
    spawn::{self, Arrival, At},
};

/// The players a [`world`] seats.
const PLAYERS: usize = 1;

/// A world ready to spawn simulation entities: the built-in registry with a
/// ground layer, a land terrain, a domain over it and one `unit` type (one
/// cell, solid, carrying `pools`), a 16-cell map of land, one seated human,
/// and the stores a spawn and its stat fold read.
pub fn world(pools: impl IntoIterator<Item = Pool>) -> World {
    let mut registry = ContentRegistry::default();
    let ground = registry.register_layer("ground", LayerLevel::At(1), &[]);
    let land = registry.register_terrain("land");
    let domain = registry.register_domain("ground", DomainDef::new(ground, Terrains::Any, None));
    let unit = pools.into_iter().fold(
        EntityTypeDef::new("unit").with_location(
            domain,
            CellSize::ONE,
            Solidity::Solid,
            Occupancy::Static,
            ground,
        ),
        EntityTypeDef::with_pool,
    );
    registry.register(unit);
    registry.validate();
    let mut nav_grid = NavGrid::new(16, 16, |_| land);
    nav_grid.add_flat_layer(ground, 1);

    let mut world = World::new();
    world.insert_resource(registry);
    world.insert_resource(GameSession::configured(
        LocalRole::Player(0),
        vec![PlayerSlot::occupied(0, PlayerType::Human, None, None)],
        "test",
        Authority::Host {
            ai_hosting: AiHosting::Replicated,
        },
        DropPolicy::Automatic,
        FinishPolicy::Endless,
        Ruleset::new(RemainsLimit::Unbounded),
    ));
    world.insert_resource(Map::new(
        "test",
        Projection::Isometric,
        MovementModel::Cell,
        nav_grid,
        vec![],
    ));
    world.insert_resource(Selection::new(PLAYERS));
    world.insert_resource(ControlGroups::new(PLAYERS));
    world.insert_resource(PlayerResources::new(PLAYERS));
    world.insert_resource(PlayerStats::new(PLAYERS));
    world.insert_resource(PlayerBuffs::new(PLAYERS));
    world.insert_resource(EntityIndex::default());
    world.insert_resource(SimulationIds::default());
    world.insert_resource(EventRecord::default());
    world.insert_resource(PendingImpacts::default());
    world
}

/// Spawns an unowned `unit` at cell `(x, y)` of a [`world`].
pub fn spawn_unit(world: &mut World, x: u32, y: u32) -> Entity {
    spawn::create_entity(
        world,
        "unit",
        At::Cell(CellPos::new(x, y)),
        None,
        FieldReach::Initial,
        Arrival::Standing { starts: &[] },
    )
    .expect("the world registers a unit")
    .0
}

/// A fixed-point value parsed from decimal digits.
pub fn fixed(text: &str) -> FixedU64 {
    text.parse()
        .unwrap_or_else(|_| panic!("'{text}' is a value"))
}

/// Movement at precedence 0, jostling own, allied and nobody's bodies.
pub fn movement() -> MovementDef {
    MovementDef::new(
        Precedence::Level(Quantity::from(0)),
        Relations::FRIENDLY | Relation::Neutral,
    )
}
