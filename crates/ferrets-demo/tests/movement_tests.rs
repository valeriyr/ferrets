//! Movement on the real maps and content, where the geometry that trips a walk
//! up actually exists: a packed group ordered to one point must finish its walks
//! and come to rest rather than mill around the destination, and a body rounding
//! a water corner must keep walking rather than creep at it.

mod utils;

use bevy::prelude::*;

use ferrets_bevy::{
    geometry::cell_pos::CellPos,
    math::fixed_uvec2::FixedUVec2,
    simulation::{
        components::{
            location::LocationComponent, order_queue::OrderQueueComponent,
            resource::ResourceSourceComponent,
        },
        entity_def,
        entity_index::EntityIndex,
        movement_model::MovementModel,
        order::{MoveGoal, Order},
    },
};

#[test]
fn continuous_group_move_settles_without_milling() {
    let mut app = utils::scenario_app(MovementModel::Continuous);

    // The mission's own worker pair plus two more packed beside them, as
    // freshly trained units leave a building — a marching column whose
    // bodies arrive together and contest the exact destination.
    let mut units: Vec<Entity> = Vec::new();
    for (x, y) in [(10, 6), (10, 7)] {
        let (entity, _) =
            utils::create_entity(app.world_mut(), "peasant", utils::cell(x, y), Some(0))
                .expect("extra peasant spawns");
        units.push(entity);
    }
    {
        let world = app.world_mut();
        let mission_pair: Vec<Entity> = world
            .query::<(Entity, &LocationComponent)>()
            .iter(world)
            .filter(|(_, location)| location.position.x == utils::cells("9.5"))
            .map(|(entity, _)| entity)
            .collect();
        units.extend(mission_pair);
    }
    assert_eq!(units.len(), 4, "four peasants march");

    let target = utils::pos(20, 20);
    for &unit in &units {
        app.world_mut()
            .entity_mut(unit)
            .get_mut::<OrderQueueComponent>()
            .unwrap()
            .push(
                Order::Move {
                    goal: MoveGoal::Position(target),
                },
                None,
            );
    }

    utils::run_ticks(&mut app, 600);

    // Every walk must finish: the point is contested, so the losers accept a
    // ring around it instead of grinding at it forever.
    {
        let world = app.world_mut();
        for &unit in &units {
            assert!(
                world
                    .entity(unit)
                    .get::<OrderQueueComponent>()
                    .is_some_and(|queue| queue.0.is_empty()),
                "every walk into the crowd must finish"
            );
        }
    }

    // And finishing means rest: the settled pile must not churn bodies
    // around each other under sustained contact.
    let settled = positions(&mut app, &units);
    utils::run_ticks(&mut app, 50);
    assert_eq!(
        settled,
        positions(&mut app, &units),
        "a settled crowd must rest, not mill around"
    );

    // The exact settle, to the bit: the first walk finishes the moment it
    // touches the ordered point, each later one on meeting a body that holds
    // it once as near the point as that body lets it, and the resting pile
    // drifts to the idle spacing around it, a body pushed from roughly
    // opposite sides taking no drift (sorted by position, since the query
    // order of the mission pair is not part of the contract).
    let mut resting = settled.clone();
    resting.sort_unstable_by_key(|position| (position.x, position.y));
    assert_eq!(
        resting,
        vec![
            utils::position_bits(0x13_dd19_4dca, 0x13_ec62_9cd1),
            utils::position_bits(0x14_2661_b5cb, 0x15_2274_c308),
            utils::position_bits(0x14_fb19_3c7a, 0x13_652e_a40a),
            utils::position_bits(0x15_5ad9_5fb4, 0x14_cf93_26d9),
        ]
    );
}

#[test]
fn harvest_of_unreachable_tree_switches_to_reachable_neighbor() {
    let mut app = utils::scenario_app(MovementModel::Continuous);

    // A tree fully ringed by other trees: no cell within harvest range of it
    // is passable, so the chase can never arrive — but the ring itself is
    // wood, so the order must swap to a reachable neighbor of the same kind
    // instead of giving up or grinding at the grove's edge forever.
    let mut center = None;
    let mut ring = Vec::new();
    for y in 20..23 {
        for x in 20..23 {
            let (tree, id) = utils::create_entity(app.world_mut(), "tree", utils::cell(x, y), None)
                .expect("tree spawns");
            // A spawned source starts empty; stock it so the harvest
            // settles on the ordered tree instead of falling back to the
            // mission's grove.
            app.world_mut()
                .entity_mut(tree)
                .get_mut::<ResourceSourceComponent>()
                .unwrap()
                .amount = 400;
            if (x, y) == (21, 21) {
                center = Some(id);
            } else {
                ring.push(tree);
            }
        }
    }
    let center = center.unwrap();
    let (worker, _) =
        utils::create_entity(app.world_mut(), "peasant", utils::cell(15, 21), Some(0))
            .expect("worker spawns");

    app.world_mut()
        .entity_mut(worker)
        .get_mut::<OrderQueueComponent>()
        .unwrap()
        .push(Order::Harvest { target: center }, None);

    utils::run_ticks(&mut app, 400);

    assert!(
        !app.world()
            .entity(worker)
            .get::<OrderQueueComponent>()
            .is_some_and(|queue| queue.0.is_empty()),
        "the harvest keeps working the grove instead of giving up"
    );
    let world = app.world();
    let center_entity = world
        .resource::<EntityIndex>()
        .alive(center)
        .expect("the walled tree still stands");
    assert_eq!(
        world
            .entity(center_entity)
            .get::<ResourceSourceComponent>()
            .unwrap()
            .amount,
        400,
        "the unreachable tree is never touched"
    );
    let ring_left: u32 = ring
        .iter()
        .map(|&tree| {
            world
                .entity(tree)
                .get::<ResourceSourceComponent>()
                .map_or(0, |source| source.amount)
        })
        .sum();
    assert!(
        ring_left < 8 * 400,
        "the worker chops a reachable neighbor of the same kind"
    );
}

#[test]
fn walk_rounds_water_corner_without_creeping_at_it() {
    // North out of the river ford (the river's deep channel is x 47..=49, open
    // only at y 17..=21): the body has to round its corner at (49, 16) to
    // reach (50, 13) on the bank.
    //
    // Aiming diagonally past that corner puts the wall across the way rather
    // than beside it, so the surviving axis carries only the aim's sideways
    // share — which shrinks as the aim rotates, leaving the body creeping for
    // several ticks before it stalls and is put right. Re-aiming round the
    // corner instead keeps it walking at speed.
    //
    // Simulation behaviour does not belong in the demo, and this is here on
    // sufferance: the press needs the waypoints smoothing produces over *this*
    // geometry, and a bare wall with a gap in the plugin harness is walked
    // without ever creeping, whatever the gap's width or the body's speed. It
    // moves to the plugin once the demo's content is shared with it.
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    let (walker, _) =
        utils::create_entity(app.world_mut(), "peasant", utils::cell(48, 19), Some(0))
            .expect("peasant spawns");

    app.world_mut()
        .entity_mut(walker)
        .get_mut::<OrderQueueComponent>()
        .unwrap()
        .push(
            Order::Move {
                goal: MoveGoal::Position(utils::pos(50, 13)),
            },
            None,
        );

    // Six cells north and two east at a peasant's pace: 18 ticks with the
    // corner rounded for its body's low edge to cross into (50, 13), 19 while
    // creeping at it.
    utils::run_ticks(&mut app, 18);

    let world = app.world();
    let arrived = entity_def::location(world, walker).bounds().min();
    assert_eq!(
        CellPos::from(arrived),
        CellPos::new(50, 13),
        "the walk's low edge was still at {arrived:?}, creeping at the corner"
    );
}

//
// ─── Helpers ─────────────────────────────────────────────────────────────────
//

fn positions(app: &mut App, units: &[Entity]) -> Vec<FixedUVec2> {
    units
        .iter()
        .map(|&unit| utils::position_of(app.world_mut(), unit))
        .collect()
}
