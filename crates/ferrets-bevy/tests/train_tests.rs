//! Train order: spawning units, charging the price, rejecting invalid orders,
//! and dropping a queued entry back to its owner on a cancel.

mod utils;

use bevy::prelude::{App, World};
use ferrets_content::{
    domain::DomainDef,
    entity_type_def::EntityTypeDef,
    location::{Occupancy, Solidity},
    terrains::Terrains,
};
use ferrets_geometry::{cell_pos::CellPos, cell_size::CellSize};
use ferrets_simulation::{
    command::PlayerCommand, components::train::TrainQueueComponent, map::Map,
    movement_model::MovementModel, resources::PlayerResources, simulation_id::SimulationId,
};

#[test]
fn trained_unit_stands_only_on_terrain_its_domain_takes() {
    // A 2×2 barracks at (10,10) in a ring of water but for (9,10). The
    // soldier's domain takes every terrain, so it takes the ring's first cell:
    // the eight cells beside the footprint's sides all sit 1² + 3² = 10
    // half-cells² from its middle, and the tie goes to the lowest row, then
    // column — (10,9). The landlubber's domain takes land alone: (9,10).
    let ring: Vec<(u32, u32)> = (9..=12)
        .flat_map(|y| (9..=12).map(move |x| (x, y)))
        .filter(|&(x, y)| !(10..=11).contains(&x) || !(10..=11).contains(&y))
        .filter(|&cell| cell != (9, 10))
        .collect();
    let mut app = utils::dry_orders_app(MovementModel::Cell, &ring, |registry, _| {
        let barracks = registry
            .entity("barracks")
            .expect("the orders content declares a barracks")
            .clone();
        let mut camp = barracks.with_trainer(["soldier", "landlubber"]);
        camp.name = "camp".to_string();
        registry.register(camp);
    });
    let world = app.world_mut();
    let (_, camp_id) = utils::create_entity(world, "camp", utils::cell(10, 10), Some(0)).unwrap();
    world.resource_mut::<PlayerResources>().add(0, "gold", 60);

    for type_name in ["soldier", "landlubber"] {
        utils::push_command(
            &mut app,
            PlayerCommand::TrainEntity {
                trainer: camp_id,
                type_name: type_name.into(),
            },
        );
    }
    utils::run_ticks(&mut app, 30);

    let world = app.world_mut();
    assert_eq!(cells_of(world, "soldier"), [CellPos::new(10, 9)]);
    assert_eq!(cells_of(world, "landlubber"), [CellPos::new(9, 10)]);
}

#[test]
fn naval_trainee_lands_on_water_beside_its_trainer() {
    // A 2×2 barracks at (10, 10) on the shore of a sea from column 12 east.
    // The boat's domain takes water alone, so it lands on the sea cell nearest
    // the barracks' middle: (12, 10) and (12, 11) both sit beside its east side,
    // and the tie goes to the lowest row.
    let sea: Vec<(u32, u32)> = (12..32)
        .flat_map(|x| (0..32).map(move |y| (x, y)))
        .collect();
    let mut app = utils::dry_orders_app(MovementModel::Cell, &sea, |registry, _| {
        let wet = registry.register_domain(
            "wet",
            DomainDef::new(utils::GROUND, Terrains::Only(utils::WATER.into()), None),
        );
        let soldier = registry
            .entity("soldier")
            .expect("the orders content declares a soldier")
            .clone();
        let mut boat = utils::in_domain(soldier, wet);
        boat.name = "boat".to_string();
        registry.register(boat);
        let barracks = registry
            .entity("barracks")
            .expect("the orders content declares a barracks")
            .clone();
        let mut yard = barracks.with_trainer(["boat"]);
        yard.name = "yard".to_string();
        registry.register(yard);
    });
    let world = app.world_mut();
    let (_, yard_id) = utils::create_entity(world, "yard", utils::cell(10, 10), Some(0)).unwrap();
    world.resource_mut::<PlayerResources>().add(0, "gold", 30);

    utils::push_command(
        &mut app,
        PlayerCommand::TrainEntity {
            trainer: yard_id,
            type_name: "boat".into(),
        },
    );
    utils::run_ticks(&mut app, 30);

    assert_eq!(cells_of(app.world_mut(), "boat"), [CellPos::new(12, 10)]);
}

#[test]
fn own_soldiers_around_trainer_make_way_for_trained_one() {
    // Walls everywhere but the barracks and a corridor running east from it
    // along row 10, and the barracks' own idle soldiers fill the corridor
    // from (12, 10) to (19, 10) — every cell the release searches. The
    // finished soldier finds no cell, so the one on (12, 10) is asked off;
    // the soldiers ahead of it step along the corridor in turn, and the new
    // one stands on the fifteenth tick, once no step lies over a cell it
    // could take.
    let mut app = utils::orders_app();
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    {
        let mut map = app.world_mut().resource_mut::<Map>();
        for (x, y) in [(10, 10), (11, 10), (10, 11), (11, 11)] {
            map.set_static_occupied(utils::GROUND, CellPos::new(x, y), false);
        }
        for x in 12..=30 {
            map.set_static_occupied(utils::GROUND, CellPos::new(x, 10), false);
        }
    }
    let (_, barracks_id) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(10, 10), Some(0)).unwrap();
    for x in 12..=19 {
        utils::create_owned(&mut app, "soldier", x, 10, 0);
    }
    app.world_mut()
        .resource_mut::<PlayerResources>()
        .add(0, "gold", 100);
    queue_soldier(&mut app, barracks_id);

    utils::run_ticks(&mut app, 14);
    assert_eq!(utils::count_of_type(app.world_mut(), "soldier"), 8);
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::count_of_type(app.world_mut(), "soldier"), 9);
}

#[test]
fn train_of_type_wider_than_map_is_refused_without_payment() {
    // The map is 32 cells across: a 40×40 colossus has no place on it, so
    // the pen takes no order and the 50 gold stays put.
    let mut app = utils::dry_orders_app(MovementModel::Cell, &[], |registry, _| {
        registry.register(
            EntityTypeDef::new("colossus")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::new(40, 40),
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_price([("gold", 50)])
                .with_train_time(4),
        );
        registry.register(
            EntityTypeDef::new("pen")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::new(2, 2),
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_trainer(["colossus"]),
        );
    });
    let (pen, pen_id) = utils::create_owned(&mut app, "pen", 10, 10, 0);
    utils::grant_gold(&mut app, 50);

    utils::push_command(
        &mut app,
        PlayerCommand::TrainEntity {
            trainer: pen_id,
            type_name: "colossus".into(),
        },
    );
    utils::run_ticks(&mut app, 10);

    assert_eq!(utils::gold(app.world()), 50);
    assert!(
        app.world()
            .get::<TrainQueueComponent>(pen)
            .is_none_or(|queue| queue.0.is_empty())
    );
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// The cells player 0's units of `type_name` stand on.
fn cells_of(world: &mut World, type_name: &str) -> Vec<CellPos> {
    utils::owned_of_type(world, type_name, 0)
        .into_iter()
        .map(|unit| utils::anchor_of(world, unit))
        .collect()
}

/// Queues one soldier on `trainer`.
fn queue_soldier(app: &mut App, trainer: SimulationId) {
    utils::push_command(
        app,
        PlayerCommand::TrainEntity {
            trainer,
            type_name: "soldier".into(),
        },
    );
}
