//! The tally: whom the tick's announcements count for.

use bevy_ecs::world::World;
use ferrets_content::pool::Pool;
use ferrets_simulation::{
    components::rise::RiseOrigin,
    entity_def,
    events::{EventRecord, SimulationEvent, SpawnCause},
    game_loop::tally,
    statistics::Statistics,
};

mod utils;

//
// ─── Production ─────────────────────────────────────────────────────────────
//

#[test]
fn training_counts_for_owner_announcement_names() {
    let mut world = tally_world();
    let trainer = utils::spawn_unit(&mut world, 2, 2);
    let unit = utils::spawn_unit(&mut world, 5, 5);
    let announced = SimulationEvent::EntitySpawned {
        entity: entity_def::simulation_id(&world, unit),
        owner: Some(0),
        cause: SpawnCause::Trained {
            trainer: entity_def::simulation_id(&world, trainer),
        },
    };
    world.resource_mut::<EventRecord>().emit(announced);

    tally::collect(&mut world);

    // The unit is nobody's now; it came out for player 0.
    let unit_type = entity_def::type_id(&world, unit);
    let statistics = world.resource::<Statistics>();
    assert_eq!(statistics.player(0).produced(unit_type), 1);
}

#[test]
fn rise_counts_for_owner_announcement_names() {
    let mut world = tally_world();
    let unit = utils::spawn_unit(&mut world, 5, 5);
    let id = entity_def::simulation_id(&world, unit);
    let announced = SimulationEvent::EntityRisen {
        entity: id,
        owner: Some(0),
        by: id,
        origin: RiseOrigin::Founded { payer: Some(0) },
    };
    world.resource_mut::<EventRecord>().emit(announced);

    tally::collect(&mut world);

    // The unit is nobody's now; it rose for player 0.
    let unit_type = entity_def::type_id(&world, unit);
    let statistics = world.resource::<Statistics>();
    assert_eq!(statistics.player(0).produced(unit_type), 1);
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// A [`utils::world`] keeping the tallies of its one player.
fn tally_world() -> World {
    let mut world = utils::world([Pool::health(10)]);
    world.insert_resource(Statistics::new(1));
    world
}
