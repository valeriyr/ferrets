//! Owner change contracts: what never changes hands on its own.

use bevy_ecs::{entity::Entity, world::World};
use ferrets_content::{
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    kinds::Kinds,
    location::{Occupancy, Solidity},
    network::NetworkDef,
    pool::Pool,
    registry::ContentRegistry,
    relation::{Relation, Relations},
    transport::{PassengerConduct, PassengerFate},
};
use ferrets_geometry::{cell_pos::CellPos, cell_size::CellSize};
use ferrets_math::FixedU64;
use ferrets_simulation::{
    beside::Lean,
    components::{
        brood::BredComponent,
        field_source::FieldReach,
        hidden::{HiddenComponent, Inside},
        location::LocationComponent,
        transport::TransporterComponent,
    },
    control_groups::ControlGroups,
    entity_def,
    entity_index::EntityIndex,
    links::LinkKey,
    networks::NetworkScope,
    owner_change,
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
    simulation_id::SimulationId,
    spawn::{self, Arrival, At},
};

mod utils;

//
// ─── Where it is ──────────────────────────────────────────────────────────────
//

#[test]
#[should_panic(expected = "a passenger changes hands only with the transporter it rides aboard")]
fn passenger_never_changes_hands_alone() {
    let mut world = utils::world([Pool::health(10)]);
    let unit = utils::spawn_unit(&mut world, 5, 5);
    hide_inside(
        &mut world,
        unit,
        Inside::Transporter(SimulationId(u32::MAX)),
    );

    owner_change::hand_over(&mut world, unit, 0, SimulationId(u32::MAX), Lean::Nothing);
}

#[test]
#[should_panic(expected = "an entity inside a link never changes hands")]
fn entity_inside_link_never_changes_hands() {
    let mut world = utils::world([Pool::health(10)]);
    let network = world.resource_mut::<ContentRegistry>().register_network(
        "burrows",
        NetworkDef::new(Kinds::Any, Relations::FRIENDLY, 4, PassengerFate::Eject),
    );
    let unit = utils::spawn_unit(&mut world, 5, 5);
    let key = LinkKey::Network {
        network,
        scope: NetworkScope::Player(0),
    };
    hide_inside(&mut world, unit, Inside::Link(key));

    owner_change::hand_over(&mut world, unit, 0, SimulationId(u32::MAX), Lean::Nothing);
}

//
// ─── Breeder ties ─────────────────────────────────────────────────────────────
//

#[test]
fn tie_to_breeder_killed_during_hand_over_is_left_to_its_death() {
    let mut world = utils::world([Pool::health(10)]);
    seat_two_enemies(&mut world);
    register_ferry(&mut world);
    let ferry = spawn_at(&mut world, "ferry", 5, 5, None);
    let breeder = spawn_at(&mut world, "unit", 6, 5, Some(1));
    let breeder_id = entity_def::simulation_id(&world, breeder);
    // Bred by player 1's unit, which rides aboard the unowned ferry, which
    // admits only neutrals.
    world
        .entity_mut(ferry)
        .insert(BredComponent { by: breeder_id });
    put_aboard(&mut world, breeder, ferry);

    owner_change::hand_over(&mut world, ferry, 0, breeder_id, Lean::Nothing);

    // Player 0's ferry bars player 1's unit, an enemy, and destroys it; the
    // ferry's tie to it is left to its death.
    assert_eq!(entity_def::owner(&world, ferry), Some(0));
    assert!(world.resource::<EntityIndex>().alive(breeder_id).is_none());
    assert_eq!(
        world.get::<BredComponent>(ferry).map(|bred| bred.by),
        Some(breeder_id)
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Takes `entity` off the map into `inside`, from where it stands.
fn hide_inside(world: &mut World, entity: Entity, inside: Inside) {
    let went_in = world
        .get::<LocationComponent>(entity)
        .expect("a spawned unit stands somewhere")
        .clone();
    world
        .entity_mut(entity)
        .insert(HiddenComponent::new(went_in, inside));
}

/// Seats player 0 and player 1 on two teams, with the stores sized for both.
fn seat_two_enemies(world: &mut World) {
    world.insert_resource(Selection::new(2));
    world.insert_resource(ControlGroups::new(2));
    world.insert_resource(PlayerResources::new(2));
    world.insert_resource(PlayerStats::new(2));
    world.insert_resource(PlayerBuffs::new(2));
    world.insert_resource(GameSession::configured(
        LocalRole::Player(0),
        vec![
            PlayerSlot::occupied(0, PlayerType::Human, None, Some(1)),
            PlayerSlot::occupied(1, PlayerType::Human, None, Some(2)),
        ],
        "test",
        Authority::Host {
            ai_hosting: AiHosting::Replicated,
        },
        DropPolicy::Automatic,
        FinishPolicy::Endless,
        Ruleset::new(RemainsLimit::Unbounded),
    ));
}

/// Registers `ferry`: one cell, carrying anyone neutral to its owner, its
/// passengers destroyed with it.
fn register_ferry(world: &mut World) {
    let mut registry = world.resource_mut::<ContentRegistry>();
    let ground = registry
        .layer("ground")
        .expect("the world has a ground layer");
    let domain = registry
        .domain("ground")
        .expect("the world has a ground domain");
    registry.register(
        EntityTypeDef::new("ferry")
            .with_location(
                domain,
                CellSize::ONE,
                Solidity::Solid,
                Occupancy::Static,
                ground,
            )
            .with_pool(Pool::health(10))
            .with_stat(EntityStatId::LOAD_RANGE, FixedU64::ONE)
            .with_stat(EntityStatId::UNLOAD_RANGE, FixedU64::ONE)
            .with_stat(EntityStatId::LOAD_PERIOD, FixedU64::ZERO)
            .with_stat(EntityStatId::UNLOAD_PERIOD, FixedU64::ZERO)
            .with_stat(EntityStatId::CARGO_CAPACITY, FixedU64::from_num(4))
            .with_transporter(
                Kinds::Any,
                Relations::from(Relation::Neutral),
                PassengerFate::Destroy,
                PassengerConduct::Shelter,
            ),
    );
}

/// Spawns `type_name` for `owner` at cell `(x, y)`.
fn spawn_at(world: &mut World, type_name: &str, x: u32, y: u32, owner: Option<u8>) -> Entity {
    spawn::create_entity(
        world,
        type_name,
        At::Cell(CellPos::new(x, y)),
        owner,
        FieldReach::Initial,
        Arrival::Standing { starts: &[] },
    )
    .expect("the type is registered")
    .0
}

/// Puts `passenger` aboard `holder` as a ride holds it.
fn put_aboard(world: &mut World, passenger: Entity, holder: Entity) {
    let holder_id = entity_def::simulation_id(world, holder);
    let passenger_id = entity_def::simulation_id(world, passenger);
    hide_inside(world, passenger, Inside::Transporter(holder_id));
    world
        .get_mut::<TransporterComponent>(holder)
        .expect("a ferry carries a passenger list")
        .passengers
        .insert(passenger_id);
}
