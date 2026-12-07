//! Harvest order: carriers collecting from sources and delivering their loads.

mod utils;

use std::collections::BTreeSet;

use bevy::prelude::*;
use ferrets_content::{
    area::Area,
    berths::BerthGroup,
    cost::Cost,
    entity_type_def::EntityTypeDef,
    kinds::Kinds,
    location::{Occupancy, Outline, Solidity},
    pool::Pool,
    quantity::Quantity,
    registry::ContentRegistry,
    relation::Relation,
    resource::DepletionPolicy,
    skills::{
        Casting, EntityCastEffect, OwnerChangeScope, Reach, SkillCaster, SkillDef, SupplyCap, Whom,
    },
};
use ferrets_geometry::{cell_pos::CellPos, cell_size::CellSize};
use ferrets_math::FixedU64;
use ferrets_simulation::{
    beside::Beside,
    command::{PlayerCommand, SelectMode},
    components::{
        hidden::{HiddenComponent, Inside},
        location::LocationComponent,
        order_queue::{CancelPolicy, OrderQueueComponent},
        resource::{
            HarvestComponent, ResourceCarrierComponent, ResourceSourceComponent,
            UnderHarvestComponent,
        },
    },
    entity_def::{self, Operation},
    entity_index::EntityIndex,
    events::{DeathCause, EventRecord, SimulationEvent},
    map::Map,
    movement_model::MovementModel,
    order::{AttackTarget, Order},
    resources::PlayerResources,
    session::GameSession,
    simulation_id::SimulationId,
    spawn,
};

#[test]
fn collect_harvests_until_source_depletes() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 12;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    // A source target resolves to a harvest order.
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    );

    // Gold trips are hidden: the worker disappears into the mine while working.
    utils::run_ticks(&mut app, 10);
    assert!(entity_def::hidden(app.world(), worker));

    // 12 gold arrive over three trips (5 + 5 + 2), then the empty mine is removed
    // and the worker stops, back on the map.
    utils::run_ticks(&mut app, 63);
    assert_eq!(utils::gold(app.world_mut()), 12);
    utils::run_ticks(&mut app, 1);
    assert!(!entity_def::hidden(app.world(), worker));
    utils::run_ticks(&mut app, 1);
    utils::assert_despawned(app.world_mut(), mine);
    utils::run_ticks(&mut app, 1);
    assert!(utils::order_queue_is_empty(app.world_mut(), worker));
}

#[test]
fn visible_harvest_marks_carrier() {
    let mut app = utils::orders_app();
    let (lumberjack, lumberjack_id) = utils::create_owned(&mut app, "lumberjack", 5, 5, 0);
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 4;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    utils::select(&mut app, lumberjack_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: tree_id,
            flush: true,
        },
    );

    // Wood trips are visible: the lumberjack stays on the map, marked as working.
    utils::run_ticks(&mut app, 10);
    assert!(entity_def::harvesting(app.world(), lumberjack));
    assert!(!entity_def::hidden(app.world(), lumberjack));

    // The load is delivered, the felled tree is removed, and the marker is gone.
    utils::run_ticks(&mut app, 13);
    assert_eq!(
        app.world_mut()
            .resource::<PlayerResources>()
            .amount(0, "wood"),
        4
    );
    utils::run_ticks(&mut app, 1);
    utils::assert_despawned(app.world_mut(), tree);
    let world = app.world_mut();
    assert!(!entity_def::harvesting(world, lumberjack));
}

#[test]
fn hidden_harvest_marks_carrier_inside_source() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 12;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    );

    // Gold trips take the worker into the shaft. Off the map and at work are separate
    // facts, and a carrier down a mine is both.
    utils::run_ticks(&mut app, 10);
    let world = app.world_mut();
    assert!(entity_def::hidden(world, worker));
    assert!(
        entity_def::harvesting(world, worker),
        "a carrier inside a source is working it"
    );
}

#[test]
fn hidden_carrier_holds_no_location_and_returns_beside_its_source() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (geyser, geyser_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 20;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: geyser_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 10);
    assert!(
        app.world().get::<LocationComponent>(worker).is_none(),
        "a carrier inside its source stands nowhere"
    );
    assert_eq!(
        app.world()
            .get::<HarvestComponent>(worker)
            .expect("the worker harvests")
            .harvesting,
        Some(geyser_id),
        "at work inside the source"
    );

    // The second tick of a two-tick gather runs inside, with nothing to chase
    // from a body that stands nowhere, and ends the trip: the worker comes
    // back out beside the geyser, on the free cell nearest where it went in —
    // that cell itself, (8, 4) — carrying the full load of five.
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::position_of(app.world(), worker), utils::pos(8, 4));
    assert_eq!(
        app.world()
            .get::<ResourceCarrierComponent>(worker)
            .expect("the worker carries")
            .amount,
        5
    );
}

#[test]
fn carrier_inside_drained_source_searches_from_source() {
    let mut app = utils::continuous_orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 14, 5, 0);
    let (geyser, geyser_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 20;
    utils::create_owned(&mut app, "depot", 2, 20, 0);

    // Walked to a spot across two cells: with its middle at (11.1, 5.5) the
    // worker lies over cells 10 and 11 of row 5, in reach of the geyser at 9.
    let spot = utils::point("11.1", "5.5");
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: spot,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 20);
    assert_eq!(utils::position_of(app.world_mut(), worker), spot);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: geyser_id,
            flush: true,
        },
    );
    // The command lands and the worker goes in on the same tick, the first
    // of a two-tick gather.
    utils::run_ticks(&mut app, utils::APPLY);
    assert_eq!(
        app.world()
            .get::<HiddenComponent>(worker)
            .expect("the worker went in")
            .went_in
            .position,
        spot,
        "in reach already, it went in without a step"
    );

    // Two more seams, three cells out from either end of the cells it went
    // in on: the lower id, east of cell 11, and the other, west of cell 10.
    // Searched from where it went in they tie and the lower id would win;
    // searched from the drained geyser's cell, 9, the western one is two
    // cells off and the eastern five.
    let (east, _) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(14, 5), None).unwrap();
    let (west, west_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(7, 5), None).unwrap();
    for seam in [east, west] {
        app.world_mut()
            .get_mut::<ResourceSourceComponent>(seam)
            .unwrap()
            .amount = 20;
    }
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 0;
    // The replacement is picked before the trip ends, from inside.
    utils::run_ticks(&mut app, 1);

    assert_eq!(
        app.world()
            .get::<HarvestComponent>(worker)
            .expect("the order goes on")
            .source,
        Some(west_id)
    );
}

#[test]
fn carrier_inside_source_that_walks_comes_out_beside_it() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "lone_digger", 8, 5, 0);
    let (seam, seam_id) = utils::create_owned(&mut app, "roaming_seam", 9, 5, 0);
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(seam)
        .unwrap()
        .amount = 40;
    utils::create_owned(&mut app, "depot", 2, 4, 0);
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: seam_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(entity_def::hidden(app.world(), worker));

    // The seam walks off east with the digger inside, and the trip ends
    // there: the digger comes out beside the seam, not where it went in.
    utils::select(&mut app, seam_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(16, 5),
            flush: true,
        },
    );
    // Half a cell a tick, the seam stands on (16, 5) by the sixteenth tick;
    // the digger's trip ends on the eighteenth, and it steps out beside the
    // seam on the side it went in from, (15, 5), before walking its load off
    // to the depot.
    utils::run_ticks(&mut app, 18);
    assert_eq!(utils::anchor_of(app.world(), seam), CellPos::new(16, 5));
    assert!(!entity_def::hidden(app.world(), worker));
    assert_eq!(utils::anchor_of(app.world(), worker), CellPos::new(15, 5));
}

#[test]
fn carrier_inside_walked_source_destroyed_comes_out_beside_it() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "lone_digger", 8, 5, 0);
    let (seam, seam_id) = utils::create_owned(&mut app, "roaming_seam", 9, 5, 0);
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(seam)
        .unwrap()
        .amount = 40;
    utils::create_owned(&mut app, "depot", 2, 4, 0);
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: seam_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    utils::select(&mut app, seam_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(16, 5),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 16);
    assert_eq!(utils::anchor_of(app.world(), seam), CellPos::new(16, 5));
    assert!(entity_def::hidden(app.world(), worker));

    // The seam, which has no dying phase, is razed with the digger inside: it
    // is set down beside the seam as the seam dies, on the side it went in
    // from, (15, 5) — not back where it went in, (8, 5).
    spawn::destroy_entity(app.world_mut(), seam);
    assert!(!entity_def::hidden(app.world(), worker));
    assert_eq!(utils::anchor_of(app.world(), worker), CellPos::new(15, 5));
}

#[test]
fn carrier_draining_source_to_death_from_inside_stands_as_it_dies() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "siphon", 8, 5, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 5;
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(entity_def::hidden(app.world(), worker));

    // The trip began the tick before, its first tick of work landing as it
    // began: 2 of a harvest time of 20 are in, so 17 more leave it one short
    // and the mine standing.
    utils::run_ticks(&mut app, 17);
    assert!(
        app.world()
            .resource::<EntityIndex>()
            .alive(mine_id)
            .is_some()
    );
    assert!(entity_def::hidden(app.world(), worker));

    // The 20th banks the last 5 from inside and the mine dies of it: the
    // siphon is set down beside it in that same tick, not on its next turn,
    // on the cell it went in by (8, 5), the ring cell its lean names first.
    utils::run_ticks(&mut app, 1);
    assert!(
        app.world()
            .resource::<EntityIndex>()
            .alive(mine_id)
            .is_none()
    );
    assert!(!entity_def::hidden(app.world(), worker));
    assert_eq!(utils::anchor_of(app.world(), worker), CellPos::new(8, 5));
}

#[test]
fn carrier_boxed_in_at_trip_end_frees_source_and_waits_off_map() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (geyser, geyser_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 20;
    utils::create_owned(&mut app, "depot", 2, 4, 0);
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: geyser_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 10);
    assert!(entity_def::hidden(app.world(), worker));
    assert!(entity_def::under_harvest(app.world(), geyser));

    // The trip ends with no cell to come back to: the source is given back
    // up at once and the carrier waits off the map, its order held.
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    utils::run_ticks(&mut app, 10);
    assert!(!entity_def::under_harvest(app.world(), geyser));
    assert!(!entity_def::harvesting(app.world(), worker));
    assert!(entity_def::hidden(app.world(), worker));
    assert!(entity_def::pending_reveal(app.world(), worker));
    assert_eq!(
        entity_def::operation(app.world(), worker),
        Operation::Stranded
    );
    assert!(app.world().get::<HarvestComponent>(worker).is_some());
    // It waits with its load in hand: 20 - 5 = 15 left in the geyser.
    assert_eq!(carried(&app, worker), 5);
    assert_eq!(source_amount(&app, geyser), 15);
    // Waiting, it is said to be where the geyser stands.
    assert_eq!(
        entity_def::whereabouts(app.world(), worker),
        utils::pos(9, 5)
    );
    // Its return waits beside the geyser, read again on every attempt.
    let Inside::Waiting { beside, .. } = app
        .world()
        .get::<HiddenComponent>(worker)
        .expect("a waiting carrier is hidden")
        .inside
    else {
        panic!("its return is deferred");
    };
    assert_eq!(beside, Beside::Container(geyser_id));

    // The one cell freed beside the geyser takes it, and the order goes on.
    utils::free_cell(&mut app, CellPos::new(8, 5));
    utils::run_ticks(&mut app, 1);
    assert!(!entity_def::hidden(app.world(), worker));
    assert!(!entity_def::pending_reveal(app.world(), worker));
    assert_eq!(utils::anchor_of(app.world(), worker), CellPos::new(8, 5));
    assert!(app.world().get::<HarvestComponent>(worker).is_some());
    assert_eq!(carried(&app, worker), 5);
    assert_eq!(source_amount(&app, geyser), 15);
}

#[test]
fn carrier_boxed_in_with_last_load_still_destroys_spent_source() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "lone_digger", 5, 5, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 5;
    utils::create_owned(&mut app, "depot", 2, 4, 0);
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 10);
    assert!(entity_def::hidden(app.world(), worker));

    // The trip takes the last 5 and ends with no cell to come back to: the
    // spent mine goes as content declares, while the carrier waits off the
    // map with the load.
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    // The twenty-tick trip ends nineteen ticks on.
    utils::run_ticks(&mut app, 19);
    assert!(entity_def::pending_reveal(app.world(), worker));
    assert_eq!(carried(&app, worker), 5);
    assert!(
        app.world()
            .resource::<EntityIndex>()
            .alive(mine_id)
            .is_none()
    );

    // The spent mine's cell is the one that frees, and the carrier stands on
    // it.
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::anchor_of(app.world(), worker), CellPos::new(9, 5));
}

#[test]
fn waiting_carrier_returns_beside_its_source_not_where_it_went_in() {
    let (mut app, worker) = carrier_boxed_in_at_geyser();

    // One cell frees beside the geyser, one beside where the worker went in,
    // (8, 5): the return searches beside the geyser and takes (10, 5).
    free(&mut app, [CellPos::new(10, 5), CellPos::new(7, 5)]);
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::anchor_of(app.world(), worker), CellPos::new(10, 5));
}

#[test]
fn waiting_carrier_returns_on_ring_cell_nearest_where_it_went_in() {
    let (mut app, worker) = carrier_boxed_in_at_geyser();

    // Two cells of the geyser's ring free: (8, 4), a cell from where the
    // worker went in at (8, 5), and (10, 5), two cells off; the return leans
    // toward where it went in.
    free(&mut app, [CellPos::new(10, 5), CellPos::new(8, 4)]);
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::anchor_of(app.world(), worker), CellPos::new(8, 4));
}

#[test]
fn waiting_carrier_whose_source_is_removed_returns_where_source_stood() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "lone_digger", 5, 5, 0);
    let (seam, seam_id) = utils::create_owned(&mut app, "roaming_seam", 9, 5, 0);
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(seam)
        .unwrap()
        .amount = 40;
    utils::create_owned(&mut app, "depot", 2, 4, 0);
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: seam_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 10);
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    // The twenty-tick trip ends nineteen ticks on, boxed in.
    utils::run_ticks(&mut app, 19);
    assert!(entity_def::pending_reveal(app.world(), worker));

    // The seam, which has no dying phase, is razed while the digger waits:
    // the digger is said to be where the seam stood, (9, 5), and comes back
    // there once that cell and one beside where it went in, (8, 5), free.
    spawn::destroy_entity(app.world_mut(), seam);
    utils::run_ticks(&mut app, 1);
    assert!(app.world().resource::<EntityIndex>().any(seam_id).is_none());
    assert!(entity_def::hidden(app.world(), worker));
    assert_eq!(
        entity_def::whereabouts(app.world(), worker),
        utils::pos(9, 5)
    );
    free(&mut app, [CellPos::new(9, 5), CellPos::new(7, 5)]);
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::anchor_of(app.world(), worker), CellPos::new(9, 5));
}

#[test]
fn wide_carrier_waiting_beside_removed_source_at_far_edge_is_held_on_map() {
    // A 2×2 digger works a seam in the last column, (31, 5), and is boxed in
    // as it comes out; the seam is razed while it waits. It is said to be
    // where the seam stood, held on the 32-wide map: anchored at
    // (32 − 2, 5) = (30, 5), its middle (31, 6).
    let mut app = utils::orders_app();
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        let mut wide_digger = registry
            .entity("lone_digger")
            .expect("the orders content declares a lone digger")
            .clone()
            .with_location(
                utils::GROUND_DOMAIN,
                CellSize::new(2, 2),
                Solidity::Solid,
                Occupancy::Claim(Outline::Cells),
                utils::GROUND,
            );
        wide_digger.name = "wide_digger".to_string();
        registry.register(wide_digger);
    }
    let (worker, worker_id) = utils::create_owned(&mut app, "wide_digger", 27, 5, 0);
    let (seam, seam_id) = utils::create_owned(&mut app, "roaming_seam", 31, 5, 0);
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(seam)
        .unwrap()
        .amount = 40;
    utils::create_owned(&mut app, "depot", 20, 4, 0);
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: seam_id,
            flush: true,
        },
    );
    let mut waiting = false;
    for _ in 0..80 {
        utils::run_ticks(&mut app, 1);
        if entity_def::hidden(app.world(), worker) {
            utils::set_all_cells_statically_occupied(app.world_mut(), true);
        }
        if entity_def::pending_reveal(app.world(), worker) {
            waiting = true;
            break;
        }
    }
    assert!(waiting, "the digger waits to come out");

    spawn::destroy_entity(app.world_mut(), seam);
    utils::run_ticks(&mut app, 1);
    assert!(app.world().resource::<EntityIndex>().any(seam_id).is_none());
    assert_eq!(
        entity_def::whereabouts(app.world(), worker),
        utils::point("31", "6")
    );
}

#[test]
fn worker_that_dies_inside_source_dies_off_map() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (geyser, geyser_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 20;
    utils::create_owned(&mut app, "depot", 2, 4, 0);
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: geyser_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 10);
    assert!(entity_def::hidden(app.world(), worker));

    // A death off the map finishes there: the canceled trip sets no dying
    // body back on the grid, the death is announced where the source it
    // works inside stands, and nothing announces a return.
    spawn::despawn_entity(app.world_mut(), worker, DeathCause::Decayed);
    let died_at = app
        .world()
        .resource::<EventRecord>()
        .events()
        .iter()
        .find_map(|event| match event {
            SimulationEvent::EntityDied {
                entity, position, ..
            } if *entity == worker_id => Some(*position),
            _ => None,
        });
    assert_eq!(died_at, Some(utils::pos(9, 5)));
    utils::run_ticks(&mut app, 1);
    assert!(app.world().get::<LocationComponent>(worker).is_none());
    assert!(
        !app.world()
            .resource::<EventRecord>()
            .events()
            .iter()
            .any(|event| matches!(
                event,
                SimulationEvent::EntityRevealed { entity, .. } if *entity == worker_id
            )),
        "nothing comes back for a death"
    );
    utils::run_ticks(&mut app, 2);
    utils::assert_despawned(app.world_mut(), worker);
}

#[test]
fn source_destroyed_under_worker_lets_it_out() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (geyser, geyser_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 20;
    utils::create_owned(&mut app, "depot", 2, 4, 0);
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: geyser_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 10);
    let went_in_at = app
        .world()
        .get::<HiddenComponent>(worker)
        .expect("the worker is inside")
        .went_in
        .position;

    // The seam is razed under the worker: the trip is abandoned and the worker
    // comes back out where it went in, that cell being the first the search
    // around it finds free.
    spawn::destroy_entity(app.world_mut(), geyser);
    utils::run_ticks(&mut app, 1);
    assert!(!entity_def::hidden(app.world(), worker));
    assert_eq!(utils::position_of(app.world(), worker), went_in_at);
}

#[test]
fn source_emptied_mid_trip_lets_carrier_out() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (geyser, geyser_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 20;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: geyser_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 10);
    assert!(
        entity_def::hidden(app.world(), worker),
        "the trip is under way, with the worker inside"
    );

    // The seam runs dry under a worker that is still inside it and carries nothing:
    // there is no load to deliver and nothing left to work, so the order ends — and
    // ending it has to put the worker back on the map.
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 0;
    utils::run_ticks(&mut app, 1);

    let world = app.world_mut();
    assert!(!entity_def::hidden(world, worker));
    assert!(!entity_def::harvesting(world, worker));
    assert!(!entity_def::under_harvest(world, geyser));
    assert!(utils::order_queue_is_empty(app.world_mut(), worker));
}

#[test]
fn persistent_source_stays_on_map_when_depleted() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (geyser, geyser_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 4;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: geyser_id,
            flush: true,
        },
    );

    // One trip empties the geyser; the load is delivered and the order finishes.
    utils::run_ticks(&mut app, 23);
    assert_eq!(utils::gold(app.world_mut()), 4);
    utils::run_ticks(&mut app, 1);
    assert!(utils::order_queue_is_empty(app.world_mut(), worker));

    // The empty geyser is still on the map.
    let world = app.world_mut();
    assert_eq!(
        world.get::<ResourceSourceComponent>(geyser).unwrap().amount,
        0
    );
}

#[test]
fn boxed_in_cancel_defers_reveal_until_cell_frees() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(7, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 12;

    // Gold trips are hidden: send the worker to disappear into the mine to work.
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 6);
    assert!(entity_def::hidden(app.world(), worker));

    // Box the worker in — every cell is occupied, so it has nowhere to reappear —
    // then cancel the harvest while it is still inside the mine.
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    utils::force_cancel_orders(app.world_mut(), worker);
    utils::run_ticks(&mut app, 1);

    // The cancel cannot retry itself, so rather than forcing an overlap it queues
    // the reveal; freeing the cell the worker went in from brings it back there.
    let anchor = CellPos::from(
        app.world()
            .get::<HiddenComponent>(worker)
            .expect("still inside")
            .went_in
            .position,
    );
    utils::assert_reveal_deferred_then_lands_on(&mut app, worker, anchor);
}

#[test]
fn harvest_range_reaches_source_but_not_drop_off() {
    let mut app = utils::orders_app();
    // Three cells short of the mine, which its harvest_range of 3 already covers.
    let (prospector, prospector_id) = utils::create_owned(&mut app, "prospector", 6, 5, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 5;
    let (depot, _) = utils::create_owned(&mut app, "depot", 2, 4, 0);
    let stood_at = utils::anchor_of(app.world_mut(), prospector);

    utils::select(&mut app, prospector_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    );

    // The seam is worked from where it stands, so the trip starts the moment the
    // order lands rather than after a walk.
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(
        entity_def::harvesting(app.world(), prospector),
        "the trip is under way"
    );
    assert_eq!(
        utils::anchor_of(app.world_mut(), prospector),
        stood_at,
        "a longer reach means no step toward the mine at all"
    );

    // Delivering is another matter: the load has to be carried to the storage, not
    // lobbed at it from three cells back.
    utils::run_ticks(&mut app, 20);
    assert_eq!(utils::gold(app.world_mut()), 5);
    utils::assert_adjacent_to_footprint(app.world_mut(), prospector, depot);
}

//
// ─── Sharing a source ─────────────────────────────────────────────────────────
//

#[test]
fn crew_shares_one_source() {
    let mut app = utils::orders_app();
    let (first, first_id) = utils::create_owned(&mut app, "logger", 8, 5, 0);
    let (second, second_id) = utils::create_owned(&mut app, "logger", 10, 5, 0);
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 20;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    send_both_to(&mut app, first_id, second_id, tree_id);

    // Both start in reach of the stand, and neither has to wait for the other.
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(entity_def::harvesting(app.world(), first));
    assert!(entity_def::harvesting(app.world(), second));
}

#[test]
fn worked_source_records_crew_until_last_carrier_leaves() {
    let mut app = utils::orders_app();
    let (first, first_id) = utils::create_owned(&mut app, "logger", 8, 5, 0);
    let (second, second_id) = utils::create_owned(&mut app, "logger", 10, 5, 0);
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 20;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    assert!(
        crew_of(&app, tree).is_none(),
        "an untouched stand carries no crew"
    );

    send_both_to(&mut app, first_id, second_id, tree_id);
    utils::run_ticks(&mut app, utils::APPLY);
    assert_eq!(
        crew_of(&app, tree),
        Some(BTreeSet::from([first_id, second_id])),
        "both carriers show up in the stand's crew"
    );

    // One of the pair stops. The other is still at work, so the stand keeps its crew.
    utils::force_cancel_orders(app.world_mut(), first);
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        crew_of(&app, tree),
        Some(BTreeSet::from([second_id])),
        "one carrier leaving does not idle the stand"
    );

    // With nobody left on it the mark goes with the last carrier out.
    utils::force_cancel_orders(app.world_mut(), second);
    utils::run_ticks(&mut app, 1);
    assert!(crew_of(&app, tree).is_none());
}

#[test]
fn carrier_that_works_alone_waits_for_source_another_holds() {
    let mut app = utils::orders_app();
    let (first, first_id) = utils::create_owned(&mut app, "lumberjack", 8, 5, 0);
    let (second, second_id) = utils::create_owned(&mut app, "lumberjack", 10, 5, 0);
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 20;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    send_both_to(&mut app, first_id, second_id, tree_id);
    utils::run_ticks(&mut app, utils::APPLY);

    let world = app.world_mut();
    let working = [first, second]
        .into_iter()
        .filter(|carrier| entity_def::harvesting(world, *carrier))
        .count();
    assert_eq!(working, 1, "one carrier has the stand and the other waits");
    assert!(
        !utils::order_queue_is_empty(app.world_mut(), first)
            && !utils::order_queue_is_empty(app.world_mut(), second),
        "the one kept waiting holds its order rather than giving up"
    );
}

//
// ─── Reach from a body part way across its cells ───────────────────────────────
//

/// A carrier diagonally past a storage's corner is standing beside it and hands
/// its load over from there. Judging such a body by one of the two cells it lies
/// across reads it as out of range on whichever axis that cell rounds away, so
/// it would owe a step it is already done with.
#[test]
fn carrier_part_way_across_cells_delivers_from_corner_it_stands_on() {
    let mut app = utils::continuous_orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 12, 8, 0);
    let (_, depot_id) = utils::create_owned(&mut app, "depot", 10, 12, 0);

    // Walked to the spot rather than placed on it: a point move lands on the
    // ordered position to the bit, and only a walk leaves a body off the
    // lattice with its claims in order.
    let spot = utils::point("13.1", "11.1");
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: spot,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 20);
    assert_eq!(utils::position_of(app.world_mut(), worker), spot);
    load_with_gold(&mut app, worker);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: depot_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 3);

    assert_eq!(utils::gold(app.world()), 5, "the load went into the depot");
    assert_eq!(
        utils::position_of(app.world_mut(), worker),
        spot,
        "already in reach, so nothing was walked"
    );
}

//
// ─── Unreachable storage ──────────────────────────────────────────────────────
//

/// A load that cannot be walked anywhere is not a load the carrier stops
/// carrying: the trip waits for the way to open, as a blocked source does.
#[test]
fn carrier_waits_in_place_when_way_to_storage_is_shut() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (_, depot_id) = utils::create_owned(&mut app, "depot", 20, 20, 0);
    wall_in(&mut app, 20, 20, 2);
    load_with_gold(&mut app, worker);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: depot_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 300);

    assert_eq!(utils::gold(app.world()), 0, "the box still stands");
    assert!(
        !utils::order_queue_is_empty(app.world_mut(), worker),
        "the only storage around is merely blocked, so the trip waits it out"
    );
    assert_eq!(
        app.world()
            .get::<ResourceCarrierComponent>(worker)
            .unwrap()
            .amount,
        5,
        "and the load is still in hand"
    );
}

#[test]
fn carrier_delivers_only_to_storage_it_can_reach() {
    let mut app = utils::orders_app();
    let (_, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 5;
    // The walled-in depot lies nearer the mine than the open one.
    utils::create_owned(&mut app, "depot", 6, 10, 0);
    wall_in(&mut app, 6, 10, 2);
    utils::create_owned(&mut app, "depot", 15, 5, 0);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 200);

    assert_eq!(
        utils::gold(app.world()),
        5,
        "the load went to the open depot, the walled one never tried"
    );
}

#[test]
fn carrier_delivers_to_storage_it_reaches_from_cell_beside_any_cell_it_stands_on() {
    // A barge, a storage afloat, rests with its middle at (11, 5.5) under the
    // continuous model, across water cells (10, 5) and (11, 5); the land starts
    // at column 12. The drudge walks land alone: it reaches the barge only from
    // (12, 5), one cell from (11, 5) — two from (10, 5), the cell the barge's
    // low edge floors into.
    let mut app = barge_app();
    let (barge, _) = utils::create_owned(&mut app, "barge", 10, 5, 0);
    utils::walk_onto(&mut app, barge, utils::point("11", "5.5"), 10);
    let (_, drudge_id) = utils::create_owned(&mut app, "drudge", 14, 5, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(16, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 5;

    utils::select(&mut app, drudge_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    );
    // The load is drawn and the drudge walks to (12, 5), the shore cell beside
    // the barge, banking there on the sixteenth tick: the search keeps the
    // barge as a storage reached from a cell beside either cell it stands on,
    // and the walk plans toward those same cells.
    utils::run_ticks(&mut app, 15);
    assert_eq!(utils::gold(app.world()), 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::gold(app.world()), 5);
}

#[test]
fn carrier_delivers_to_storage_nearest_by_cells_it_stands_on() {
    // The barge rests with its middle at (11, 5.5), across (10, 5) and (11, 5);
    // a depot stands at (16..17, 5..6), placed first. From the loaded drudge at
    // (13, 5) the depot is three cells off and so is the barge's floored cell,
    // but the barge stands on (11, 5), two off: the drudge banks at the barge,
    // from (12, 5), rather than at the depot, a tick later.
    let mut app = barge_app();
    utils::create_owned(&mut app, "depot", 16, 5, 0);
    let (barge, _) = utils::create_owned(&mut app, "barge", 10, 5, 0);
    utils::walk_onto(&mut app, barge, utils::point("11", "5.5"), 10);
    let (drudge, drudge_id) = utils::create_owned(&mut app, "drudge", 13, 5, 0);
    load_with_gold(&mut app, drudge);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(13, 12), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 5;

    utils::select(&mut app, drudge_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    );
    // Off on the fourth tick, at (12, 5) on the fifth, banking on the seventh.
    utils::run_ticks(&mut app, 6);
    assert_eq!(utils::gold(app.world()), 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::gold(app.world()), 5);
    assert_eq!(utils::position_of(app.world(), drudge), utils::pos(12, 5));
}

#[test]
fn waiting_carrier_delivers_when_way_to_storage_opens() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (_, depot_id) = utils::create_owned(&mut app, "depot", 20, 20, 0);
    let walls = wall_in(&mut app, 20, 20, 2);
    load_with_gold(&mut app, worker);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: depot_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 100);
    assert_eq!(utils::gold(app.world()), 0, "the box still stands");

    for boulder in walls {
        spawn::destroy_entity(app.world_mut(), boulder);
    }
    utils::run_ticks(&mut app, 300);

    assert_eq!(
        utils::gold(app.world()),
        5,
        "the way opened and the waiting load went in"
    );
}

//
// ─── Unreachable sources and kind lock ────────────────────────────────────────
//

#[test]
fn carrier_switches_to_nearby_source_when_ordered_one_unreachable() {
    let mut app = utils::orders_app();
    let (_, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    // The ordered mine sits inside a boulder ring; another gold source stands
    // in the open beside it.
    let (walled, walled_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(20, 20), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(walled)
        .unwrap()
        .amount = 10;
    wall_in(&mut app, 20, 20, 1);
    let (open, _) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(16, 20), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(open)
        .unwrap()
        .amount = 5;

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: walled_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 400);

    assert_eq!(
        utils::gold(app.world()),
        5,
        "the load came from the open mine beside the walled one"
    );
    assert_eq!(
        app.world()
            .get::<ResourceSourceComponent>(walled)
            .unwrap()
            .amount,
        10,
        "the walled mine was never touched"
    );
}

#[test]
fn carrier_looks_for_replacement_source_around_itself() {
    let mut app = utils::orders_app();
    let (_, worker_id) = utils::create_owned(&mut app, "worker", 5, 12, 0);
    utils::create_owned(&mut app, "depot", 2, 8, 0);
    // The ordered mine stands in the middle of a walled yard, (14,6)..(26,18):
    // the worker gets no nearer than the yard's wall, at (12,12), eight cells
    // off. The open mine lies ten cells back from there, beyond the twelve-cell
    // search around the walled mine but within the one around the worker.
    let (walled, walled_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(20, 12), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(walled)
        .unwrap()
        .amount = 10;
    wall_in(&mut app, 14, 6, 13);
    let (open, _) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(2, 12), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(open)
        .unwrap()
        .amount = 5;

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: walled_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 400);

    assert_eq!(
        utils::gold(app.world()),
        5,
        "the load came from the open mine near the worker"
    );
}

#[test]
fn carrier_waits_in_place_when_unreachable_source_is_only_one_around() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    let (walled, walled_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(20, 20), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(walled)
        .unwrap()
        .amount = 10;
    wall_in(&mut app, 20, 20, 1);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: walled_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 300);

    assert!(
        !utils::order_queue_is_empty(app.world_mut(), worker),
        "the only source around is merely blocked, so the order waits it out"
    );
    assert_eq!(utils::gold(app.world()), 0);
}

#[test]
fn waiting_carrier_resumes_when_way_to_source_opens() {
    let mut app = utils::orders_app();
    let (_, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    let (walled, walled_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(20, 20), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(walled)
        .unwrap()
        .amount = 5;
    let ring = wall_in(&mut app, 20, 20, 1);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: walled_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 100);
    assert_eq!(utils::gold(app.world()), 0, "the ring still stands");

    for boulder in ring {
        spawn::destroy_entity(app.world_mut(), boulder);
    }
    utils::run_ticks(&mut app, 300);

    assert_eq!(
        utils::gold(app.world()),
        5,
        "the retry finds the way open and the trip completes"
    );
}

#[test]
fn carrier_picks_next_source_only_among_those_it_can_reach() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    utils::create_owned(&mut app, "depot", 2, 4, 0);
    let mine = |app: &mut App, x, y, amount| {
        let (mine, id) =
            utils::create_entity(app.world_mut(), "mine", utils::cell(x, y), None).unwrap();
        app.world_mut()
            .get_mut::<ResourceSourceComponent>(mine)
            .unwrap()
            .amount = amount;
        (mine, id)
    };
    // One load in the ordered mine; past it a walled-in mine, nearer the depot
    // than an open one further on.
    let (_, first_id) = mine(&mut app, 8, 5, 5);
    let (walled, _) = mine(&mut app, 12, 5, 10);
    wall_in(&mut app, 12, 5, 1);
    let (_, open_id) = mine(&mut app, 16, 5, 5);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: first_id,
            flush: true,
        },
    );
    // The first load is banked by the twenty-first tick, and the next source is
    // the open mine: the walled one is nearer but no cell beside it lies where
    // the worker walks.
    utils::run_ticks(&mut app, 21);
    assert_eq!(utils::gold(app.world()), 5);
    assert_eq!(
        app.world()
            .get::<HarvestComponent>(worker)
            .and_then(|harvest| harvest.source),
        Some(open_id)
    );

    // With the open mine spent, no source it can reach is left: the order ends
    // rather than waiting on the walled one.
    utils::run_ticks(&mut app, 379);
    assert_eq!(utils::gold(app.world()), 10);
    assert_eq!(
        app.world()
            .get::<ResourceSourceComponent>(walled)
            .unwrap()
            .amount,
        10
    );
    assert!(utils::order_queue_is_empty(app.world_mut(), worker));
}

#[test]
fn foreign_load_is_wasted_at_first_transfer_not_delivered() {
    let mut app = utils::orders_app();
    let (forager, forager_id) = utils::create_owned(&mut app, "forager", 5, 5, 0);
    utils::create_owned(&mut app, "depot", 2, 4, 0);
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 5;

    // Three gold in hand when the order names wood: the worker walks straight
    // to the tree — no storage detour — and the gold is gone the moment the
    // wood is in hand.
    {
        let mut carrier = app
            .world_mut()
            .get_mut::<ResourceCarrierComponent>(forager)
            .unwrap();
        carrier.kind = Some("gold".to_string());
        carrier.amount = 3;
    }

    utils::select(&mut app, forager_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: tree_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 200);

    assert_eq!(utils::gold(app.world()), 0, "the gold load was wasted");
    assert_eq!(utils::wood(app.world()), 5, "a clean wood load arrived");
    assert!(utils::order_queue_is_empty(app.world_mut(), forager));
}

#[test]
fn order_locked_to_wood_does_not_switch_to_gold() {
    let mut app = utils::orders_app();
    // The forager can carry either kind; only the order's lock is on trial.
    let (forager, forager_id) = utils::create_owned(&mut app, "forager", 5, 5, 0);
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    // One tree holding exactly one load, with a gold mine right beside it.
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 5;
    let (mine, _) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(10, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 10;

    utils::select(&mut app, forager_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: tree_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 200);

    assert_eq!(utils::wood(app.world()), 5, "the tree's one load arrived");
    assert_eq!(
        utils::gold(app.world()),
        0,
        "a wood order never drifts to gold, however close the mine stands"
    );
    assert_eq!(
        app.world()
            .get::<ResourceSourceComponent>(mine)
            .unwrap()
            .amount,
        10
    );
    assert!(
        utils::order_queue_is_empty(app.world_mut(), forager),
        "with no wood left anywhere near, the order gives up"
    );
}

//
// ─── Whose storage takes a delivery ───────────────────────────────────────────
//

#[test]
fn loaded_carrier_sent_to_rival_storage_follows_it_instead_of_delivering() {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (_, rival_depot) = utils::create_owned(&mut app, "depot", 14, 14, 1);
    load_with_gold(&mut app, worker);
    utils::run_ticks(&mut app, 1);

    utils::send_to(&mut app, worker_id, rival_depot);
    utils::run_ticks(&mut app, utils::APPLY + 1);

    let orders = entity_def::orders(app.world(), worker);
    assert!(
        orders
            .iter()
            .any(|order| matches!(order, Order::Follow { .. })),
        "a rival's storage takes nothing in, so the click falls through to following it"
    );
    assert!(
        !orders
            .iter()
            .any(|order| matches!(order, Order::Harvest { .. })),
        "and no delivery is queued"
    );
}

#[test]
fn taken_harvester_banks_its_load_for_new_owner() {
    let mut app = utils::orders_app();
    let binder_id = binder_of_zero(&mut app, 5, 8);
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 1);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 20;
    let (_, depot_id) = utils::create_owned(&mut app, "depot", 2, 10, 0);

    // Player 1, with no storage, works the mine and keeps its first load.
    let at = app.world().resource::<GameSession>().tick() + utils::APPLY;
    let harvest = vec![
        PlayerCommand::SelectById {
            id: worker_id,
            mode: SelectMode::Add,
        },
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    ];
    utils::run_ticks_commanding(&mut app, utils::APPLY + 1, 1, at, harvest);
    for _ in 0..60 {
        if !entity_def::hidden(app.world(), worker) && carried(&app, worker) == 5 {
            break;
        }
        utils::run_ticks(&mut app, 1);
    }
    assert_eq!(carried(&app, worker), 5);

    // Taken with its load, then sent to player 0's depot.
    utils::cast_on(&mut app, binder_id, "domination", worker_id);
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert_eq!(entity_def::owner(app.world(), worker), Some(0));
    assert_eq!(carried(&app, worker), 5);
    utils::send_to(&mut app, worker_id, depot_id);
    for _ in 0..40 {
        if utils::gold(app.world()) > 0 {
            break;
        }
        utils::run_ticks(&mut app, 1);
    }

    // 0 + 5 at its first delivery: the load player 1 mined banks for
    // player 0.
    let resources = app.world().resource::<PlayerResources>();
    assert_eq!(resources.amount(0, "gold"), 5);
    assert_eq!(resources.amount(1, "gold"), 0);
}

//
// ─── Banking where the carrier stands ─────────────────────────────────────────
//

#[test]
fn attached_carrier_sits_in_tree_and_banks_wood_without_felling_it() {
    let mut app = utils::orders_app();
    let (sylph, sylph_id) = utils::create_owned(&mut app, "sylph", 7, 5, 0);
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 20;
    // No storage anywhere: nothing is ever walked back.

    utils::select(&mut app, sylph_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: tree_id,
            flush: true,
        },
    );
    // The order lands on the third tick and the sylph, already in reach, takes
    // the tree up: on the tree's own cell, at work, on the map.
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(entity_def::attached(app.world(), sylph));
    assert!(!entity_def::hidden(app.world(), sylph));
    assert!(entity_def::harvesting(app.world(), sylph));
    assert_eq!(utils::anchor_of(app.world(), sylph), CellPos::new(8, 5));
    let grid = app.world().resource::<Map>().nav_grid();
    assert!(
        !grid.is_claimed(utils::GROUND, CellPos::new(7, 5)),
        "the cell it stood on is free"
    );

    // Two ticks a load, five wood a load, straight into the stockpile — and
    // the tree loses nothing, so the carrier never leaves it.
    utils::run_ticks(&mut app, 2);
    assert_eq!(utils::wood(app.world()), 5);
    utils::run_ticks(&mut app, 6);
    assert_eq!(utils::wood(app.world()), 20);
    assert_eq!(
        app.world()
            .get::<ResourceSourceComponent>(tree)
            .unwrap()
            .amount,
        20
    );
    assert!(entity_def::attached(app.world(), sylph));
    assert_eq!(
        app.world()
            .get::<ResourceCarrierComponent>(sylph)
            .unwrap()
            .amount,
        0,
        "nothing is ever in its hands"
    );
}

#[test]
fn attached_carriers_fill_berths_of_one_vein_and_drain_it_together() {
    let mut app = utils::orders_app();
    let (first, first_id) = utils::create_owned(&mut app, "sylph", 7, 5, 0);
    let (second, second_id) = utils::create_owned(&mut app, "sylph", 7, 6, 0);
    let (vein, vein_id) =
        utils::create_entity(app.world_mut(), "vein", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(vein)
        .unwrap()
        .amount = 12;

    send_both_to(&mut app, first_id, second_id, vein_id);
    utils::run_ticks(&mut app, utils::APPLY);
    assert_eq!(
        crew_of(&app, vein),
        Some(BTreeSet::from([first_id, second_id])),
        "both sit on the vein at once"
    );
    // Each with its middle on the rim berth nearest to where it stood, the
    // two west points (8.5, 5.5) and (8.5, 6.5).
    assert_eq!(
        utils::position_of(app.world(), first),
        utils::point("8.5", "5.5")
    );
    assert_eq!(
        utils::position_of(app.world(), second),
        utils::point("8.5", "6.5")
    );

    // First load, two ticks in: 5 + 5 banked, 2 left in the vein. Second
    // load: the lower id takes the 2, the other finds nothing and stops.
    utils::run_ticks(&mut app, 2);
    assert_eq!(utils::gold(app.world()), 10);
    assert_eq!(
        app.world()
            .get::<ResourceSourceComponent>(vein)
            .unwrap()
            .amount,
        2
    );
    utils::run_ticks(&mut app, 2);
    assert_eq!(utils::gold(app.world()), 12);

    // The empty vein goes, and both carriers step back onto the grid beside
    // where it stood with nothing left to do.
    utils::run_ticks(&mut app, 4);
    utils::assert_despawned(app.world_mut(), vein);
    for carrier in [first, second] {
        assert!(!entity_def::attached(app.world(), carrier));
        assert!(utils::order_queue_is_empty(app.world_mut(), carrier));
    }
    assert_ne!(
        utils::anchor_of(app.world(), first),
        utils::anchor_of(app.world(), second),
        "each takes a cell of its own"
    );
}

#[test]
fn attached_carrier_waits_for_free_berth() {
    // Two berths on the vein, three carriers: the third stands by until a
    // berth frees, then takes it.
    let mut app = utils::orders_app();
    let (first, first_id) = utils::create_owned(&mut app, "sylph", 7, 5, 0);
    let (_, second_id) = utils::create_owned(&mut app, "sylph", 7, 6, 0);
    let (third, third_id) = utils::create_owned(&mut app, "sylph", 7, 7, 0);
    let (vein, vein_id) =
        utils::create_entity(app.world_mut(), "vein", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(vein)
        .unwrap()
        .amount = 1000;

    send_both_to(&mut app, first_id, second_id, vein_id);
    utils::select(&mut app, third_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: vein_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert!(!entity_def::attached(app.world(), third));
    assert!(
        !entity_def::harvesting(app.world(), third),
        "the third waits in place, not at work"
    );
    assert!(!utils::order_queue_is_empty(app.world_mut(), third));
    assert_eq!(
        crew_of(&app, vein),
        Some(BTreeSet::from([first_id, second_id]))
    );

    // The first is called off; its berth is the third's on the next tick.
    utils::force_cancel_orders(app.world_mut(), first);
    utils::run_ticks(&mut app, 2);
    assert!(entity_def::attached(app.world(), third));
    assert_eq!(utils::anchor_of(app.world(), third), CellPos::new(8, 5));
    assert_eq!(
        crew_of(&app, vein),
        Some(BTreeSet::from([second_id, third_id]))
    );
}

#[test]
fn berth_group_seats_no_more_than_its_slots() {
    // The lode has three spots but seats two: the third carrier waits though
    // a spot stands free.
    let mut app = utils::orders_app();
    let (_, first_id) = utils::create_owned(&mut app, "sylph", 7, 5, 0);
    let (_, second_id) = utils::create_owned(&mut app, "sylph", 7, 6, 0);
    let (third, third_id) = utils::create_owned(&mut app, "sylph", 7, 7, 0);
    let (lode, lode_id) =
        utils::create_entity(app.world_mut(), "lode", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(lode)
        .unwrap()
        .amount = 1000;

    send_both_to(&mut app, first_id, second_id, lode_id);
    utils::select(&mut app, third_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: lode_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert_eq!(
        crew_of(&app, lode),
        Some(BTreeSet::from([first_id, second_id]))
    );
    assert!(!entity_def::attached(app.world(), third));
    assert!(!utils::order_queue_is_empty(app.world_mut(), third));
}

#[test]
fn attached_carrier_turned_away_by_source_without_its_berths() {
    // The mine offers no berths at all, so a carrier that sits in a "rim"
    // has no way to work it: the order is refused before it starts. Pushed
    // straight onto the queue, so the refusal is the harvest's own and not a
    // smart send reading the mine some other way.
    let mut app = utils::orders_app();
    let (sylph, _) = utils::create_owned(&mut app, "sylph", 7, 5, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 20;

    app.world_mut()
        .get_mut::<OrderQueueComponent>(sylph)
        .unwrap()
        .push(
            Order::Harvest { target: mine_id },
            Some(CancelPolicy::Force),
        );
    utils::run_ticks(&mut app, 2);
    assert!(utils::order_queue_is_empty(app.world_mut(), sylph));
    assert!(!entity_def::attached(app.world(), sylph));
    assert_eq!(utils::gold(app.world()), 0);
}

#[test]
fn roaming_carrier_crosses_straight_to_berth_of_its_own_pick() {
    let mut app = utils::orders_app();
    let (roamer, roamer_id) = utils::create_owned(&mut app, "roamer", 7, 5, 0);
    let (lode, lode_id) =
        utils::create_entity(app.world_mut(), "lode", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(lode)
        .unwrap()
        .amount = 1000;

    utils::select(&mut app, roamer_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: lode_id,
            flush: true,
        },
    );
    // Seated on the third tick with its middle on the nearest berth,
    // (8.5, 5.5). Its stay starts one tick along — the first simulation id's
    // mix, 1364076727, is odd, against a two-tick dwell — so that same tick its
    // two ticks are up; of the two free berths its mix picks the second, the
    // south-east one at (9.5, 6.5), and it sets off straight across the
    // diagonal: one cell of ground under the isometric metric, a quarter a
    // tick, so a quarter of the way on the fourth tick and there on the
    // seventh.
    utils::run_ticks(&mut app, utils::APPLY);
    assert_eq!(
        utils::position_of(app.world(), roamer),
        utils::point("8.5", "5.5")
    );
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        utils::position_of(app.world(), roamer),
        utils::point("8.75", "5.75")
    );
    utils::run_ticks(&mut app, 3);
    assert_eq!(
        utils::position_of(app.world(), roamer),
        utils::point("9.5", "6.5")
    );
    assert!(
        entity_def::harvesting(app.world(), roamer),
        "moving between the berths never interrupts the work"
    );
}

#[test]
fn circling_carrier_walks_loop_to_next_berth() {
    let mut app = utils::orders_app();
    let (circler, circler_id) = utils::create_owned(&mut app, "circler", 7, 5, 0);
    let (lode, lode_id) =
        utils::create_entity(app.world_mut(), "lode", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(lode)
        .unwrap()
        .amount = 1000;

    utils::select(&mut app, circler_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: lode_id,
            flush: true,
        },
    );
    // Seated at (8.5, 5.5) on the third tick, its stay one tick along (the
    // first id's mix, 1364076727, is odd), so it sets off that tick — and the
    // odd mix also sends it backward round the loop, to the south-east spot
    // (9.5, 6.5) along the diagonal closing leg: one cell of ground under the
    // isometric metric, a quarter a tick, a quarter of the way on the fourth
    // tick and there on the seventh. Two full ticks there, and its second
    // hop's mix, 920564995, is odd too: backward again, one cell west to
    // (8.5, 6.5), a quarter of the way on the tenth tick, there on the
    // thirteenth.
    utils::run_ticks(&mut app, utils::APPLY);
    assert_eq!(
        utils::position_of(app.world(), circler),
        utils::point("8.5", "5.5")
    );
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        utils::position_of(app.world(), circler),
        utils::point("8.75", "5.75")
    );
    utils::run_ticks(&mut app, 3);
    assert_eq!(
        utils::position_of(app.world(), circler),
        utils::point("9.5", "6.5")
    );
    utils::run_ticks(&mut app, 3);
    assert_eq!(
        utils::position_of(app.world(), circler),
        utils::point("9.25", "6.5")
    );
    utils::run_ticks(&mut app, 3);
    assert_eq!(
        utils::position_of(app.world(), circler),
        utils::point("8.5", "6.5")
    );
}

#[test]
fn orbiting_carrier_circles_its_berth_without_leaving_it() {
    let mut app = utils::orders_app();
    let (hoverer, hoverer_id) = utils::create_owned(&mut app, "hoverer", 7, 5, 0);
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 20;

    utils::select(&mut app, hoverer_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: tree_id,
            flush: true,
        },
    );
    // Seated with its middle on the canopy, (8.5, 5.5), on the third tick. Its
    // circuit starts three quarter turns round — the first simulation id's
    // mix, 1364076727, is 3 past a multiple of four — and turns another
    // quarter that tick, so its middle is north of the berth by the
    // quarter-cell radius, then east, south and west on the ticks after, and
    // always rounds to the tree's cell.
    utils::run_ticks(&mut app, utils::APPLY);
    assert_eq!(
        utils::position_of(app.world(), hoverer),
        utils::point("8.5", "5.25")
    );
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        utils::position_of(app.world(), hoverer),
        utils::point("8.75", "5.5")
    );
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        utils::position_of(app.world(), hoverer),
        utils::point("8.5", "5.75")
    );
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        utils::position_of(app.world(), hoverer),
        utils::point("8.25", "5.5")
    );
    assert_eq!(utils::anchor_of(app.world(), hoverer), CellPos::new(8, 5));
    // Two ticks a load, five wood a load, banked as it hovers: on the fourth
    // tick and the sixth.
    assert_eq!(utils::wood(app.world()), 10);
    assert!(entity_def::harvesting(app.world(), hoverer));
}

#[test]
fn circling_crew_spreads_round_loop() {
    // Two circlers sit down next to each other, at the north-west and
    // north-east spots nearest their approaches. Each, when it moves on,
    // skips the spot beside its neighbor for the one farthest from it.
    let mut app = utils::orders_app();
    let (first, first_id) = utils::create_owned(&mut app, "circler", 7, 5, 0);
    let (second, second_id) = utils::create_owned(&mut app, "circler", 10, 5, 0);
    let (ring, ring_id) =
        utils::create_entity(app.world_mut(), "ring", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(ring)
        .unwrap()
        .amount = 1000;

    send_both_to(&mut app, first_id, second_id, ring_id);
    utils::run_ticks(&mut app, utils::APPLY);
    assert_eq!(
        utils::position_of(app.world(), first),
        utils::point("8.5", "5.5")
    );
    assert_eq!(
        utils::position_of(app.world(), second),
        utils::point("9.5", "5.5")
    );

    // The first's stay is a tick along already and its mix is odd, so it
    // leaves that tick backward round the loop: the south-west spot, one leg
    // away and two steps from its neighbor, reached on the seventh tick. The
    // second's mix, 821347078, is even: it leaves on the fourth tick forward,
    // and of the free spots — the north-west the first vacated and the
    // south-east — both a step from the first's new spot, takes the nearer
    // ahead, the south-east, reached on the eighth.
    utils::run_ticks(&mut app, 4);
    assert_eq!(
        utils::position_of(app.world(), first),
        utils::point("8.5", "6.5")
    );
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        utils::position_of(app.world(), second),
        utils::point("9.5", "6.5")
    );
}

#[test]
fn roaming_carriers_never_share_berth() {
    let mut app = utils::orders_app();
    let (first, first_id) = utils::create_owned(&mut app, "roamer", 7, 5, 0);
    let (second, second_id) = utils::create_owned(&mut app, "roamer", 7, 6, 0);
    let (vein, vein_id) =
        utils::create_entity(app.world_mut(), "vein", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(vein)
        .unwrap()
        .amount = 1000;

    send_both_to(&mut app, first_id, second_id, vein_id);
    // Both berths taken, so neither ever finds a free one to cross to.
    for _ in 0..4 {
        utils::run_ticks(&mut app, 4);
        let (a, b) = (
            utils::anchor_of(app.world(), first),
            utils::anchor_of(app.world(), second),
        );
        assert_ne!(a, b, "two carriers in one berth");
        assert!([CellPos::new(8, 5), CellPos::new(8, 6)].contains(&a));
        assert!([CellPos::new(8, 5), CellPos::new(8, 6)].contains(&b));
    }
}

#[test]
fn attached_carrier_can_be_killed_at_work() {
    let mut app = utils::orders_app();
    let (sylph, sylph_id) = utils::create_owned(&mut app, "sylph", 7, 5, 0);
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 20;
    let (_, soldier_id) = utils::create_owned(&mut app, "soldier", 9, 7, 1);

    utils::select(&mut app, sylph_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: tree_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(entity_def::attached(app.world(), sylph));

    // The soldier is not the local player's, so its order is pushed straight
    // onto its queue: attack the sylph where it sits.
    let soldier = app
        .world()
        .resource::<EntityIndex>()
        .alive(soldier_id)
        .unwrap();
    app.world_mut()
        .get_mut::<OrderQueueComponent>(soldier)
        .unwrap()
        .push(
            Order::Attack {
                target: AttackTarget::Entity(sylph_id),
                leash: None,
            },
            Some(CancelPolicy::Force),
        );
    // Twenty ticks: the soldier's walk into range, then two hits of ten on a
    // twenty-health carrier.
    utils::run_ticks(&mut app, 20);
    utils::assert_despawned(app.world_mut(), sylph);
    assert_eq!(crew_of(&app, tree), None, "the tree is nobody's job now");
}

#[test]
fn attached_carrier_is_walked_through_and_never_pushed_under_continuous_model() {
    // Holding no cells means holding no body either: a walker crossing the
    // cell the carrier left, and the cell it sits on, meets nothing.
    let mut app = utils::continuous_orders_app();
    let (sylph, sylph_id) = utils::create_owned(&mut app, "sylph", 7, 5, 0);
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 20;
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 3, 5, 0);

    utils::select(&mut app, sylph_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: tree_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(entity_def::attached(app.world(), sylph));
    let seat = utils::position_of(app.world(), sylph);

    // The soldier is sent onto the cell the sylph left, right beside the tree.
    utils::select(&mut app, soldier_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(7, 5),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 30);
    assert_eq!(utils::anchor_of(app.world(), soldier), CellPos::new(7, 5));
    assert!(utils::order_queue_is_empty(app.world_mut(), soldier));
    assert_eq!(
        utils::position_of(app.world(), sylph),
        seat,
        "nothing shoulders an attached carrier aside"
    );
}

#[test]
fn carrier_seated_inside_its_source_steps_out_of_whole_footprint() {
    // A 3×3 core vein at (8..10, 5..7) seats one carrier at its middle cell,
    // (9, 6), every neighbor of which is the vein's own. Stopped, the sylph
    // comes out of the vein's whole footprint, beside it — of the cells two
    // off its berth, (9, 4) is first by row — and is not left waiting off the
    // map.
    let mut app = utils::dry_orders_app(MovementModel::Cell, &[], |registry, _| {
        registry.register(utils::core_vein());
    });
    let (sylph, sylph_id) = utils::create_owned(&mut app, "sylph", 7, 6, 0);
    let (vein, vein_id) =
        utils::create_entity(app.world_mut(), "core_vein", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(vein)
        .unwrap()
        .amount = 20;

    utils::select(&mut app, sylph_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: vein_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(entity_def::attached(app.world(), sylph));
    assert_eq!(utils::anchor_of(app.world(), sylph), CellPos::new(9, 6));

    utils::force_cancel_orders(app.world_mut(), sylph);
    utils::run_ticks(&mut app, 1);

    assert!(!entity_def::attached(app.world(), sylph));
    assert!(!entity_def::hidden(app.world(), sylph));
    assert_eq!(utils::anchor_of(app.world(), sylph), CellPos::new(9, 4));
}

#[test]
fn stopped_attached_carrier_steps_back_beside_source() {
    let mut app = utils::orders_app();
    let (sylph, sylph_id) = utils::create_owned(&mut app, "sylph", 7, 5, 0);
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 20;

    utils::select(&mut app, sylph_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: tree_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(entity_def::attached(app.world(), sylph));

    utils::force_cancel_orders(app.world_mut(), sylph);
    utils::run_ticks(&mut app, 1);
    assert!(!entity_def::attached(app.world(), sylph));
    assert!(!entity_def::harvesting(app.world(), sylph));
    utils::assert_adjacent_to_footprint(app.world_mut(), sylph, tree);
    let cell = utils::anchor_of(app.world(), sylph);
    let grid = app.world().resource::<Map>().nav_grid();
    assert!(grid.is_claimed(utils::GROUND, cell));
}

#[test]
fn direct_carrier_steps_back_when_source_runs_dry() {
    let mut app = utils::orders_app();
    let (sylph, sylph_id) = utils::create_owned(&mut app, "sylph", 8, 5, 0);
    // A geyser holds its ground when emptied, so the drained source is still
    // standing there when the carrier looks for its next one.
    let (geyser, geyser_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 3;

    utils::select(&mut app, sylph_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: geyser_id,
            flush: true,
        },
    );
    // Three ticks for the command, then two of drawing — the tick it sits down
    // is the first of them: the whole three arrive at once, since a drain of
    // five takes all there is.
    utils::run_ticks(&mut app, utils::APPLY + 3);
    assert_eq!(utils::gold(app.world_mut()), 3);
    assert_eq!(
        app.world()
            .get::<ResourceSourceComponent>(geyser)
            .unwrap()
            .amount,
        0
    );

    // With nothing left to draw and no other seam near, the trip ends on the
    // next tick: the carrier is back on the grid and the geyser is nobody's job.
    utils::run_ticks(&mut app, 1);
    assert!(!entity_def::attached(app.world(), sylph));
    assert!(!entity_def::harvesting(app.world(), sylph));
    assert_eq!(crew_of(&app, geyser), None);
    assert!(utils::order_queue_is_empty(app.world_mut(), sylph));
    // Back on the grid, holding a cell of its own again.
    let cell = utils::anchor_of(app.world(), sylph);
    assert!(
        app.world()
            .resource::<Map>()
            .nav_grid()
            .is_claimed(utils::GROUND, cell)
    );
}

#[test]
fn direct_carrier_leaves_dry_source_behind_when_it_moves_on() {
    let mut app = utils::orders_app();
    let (sylph, sylph_id) = utils::create_owned(&mut app, "sylph", 8, 5, 0);
    // Two geysers: the near one runs dry and holds its ground, so the carrier
    // has to give it up before it can take the far one.
    let (near, near_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(near)
        .unwrap()
        .amount = 3;
    let (far, _) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(12, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(far)
        .unwrap()
        .amount = 10;

    utils::select(&mut app, sylph_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: near_id,
            flush: true,
        },
    );
    // Three ticks for the command, two to draw the near geyser dry, one to step
    // back onto the grid, one to take up the walk, and the rest of the nine for
    // the cells to the far geyser at half a cell a tick.
    utils::run_ticks(&mut app, utils::APPLY + 9);
    assert_eq!(
        crew_of(&app, near),
        None,
        "the emptied geyser is nobody's job once the carrier moves on"
    );
    assert_eq!(crew_of(&app, far), Some(BTreeSet::from([sylph_id])));
    assert!(entity_def::attached(app.world(), sylph));
}

#[test]
fn drain_takes_less_from_source_than_carrier_banks() {
    let mut app = utils::orders_app();
    let (_, tapper_id) = utils::create_owned(&mut app, "tapper", 8, 5, 0);
    let (vein, vein_id) =
        utils::create_entity(app.world_mut(), "vein", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(vein)
        .unwrap()
        .amount = 10;

    utils::select(&mut app, tapper_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: vein_id,
            flush: true,
        },
    );
    // Every draw banks what the seam holds up to a load of five and takes two
    // out of it: from ten, that is 5 + 5 + 5 + 4 + 2 banked over five draws,
    // and the seam is empty.
    utils::run_ticks(&mut app, utils::APPLY + 12);
    assert_eq!(utils::gold(app.world_mut()), 21);
    assert_eq!(utils::count_of_type(app.world_mut(), "vein"), 0);
}

//
// ─── Berths given up ──────────────────────────────────────────────────────────
//

#[test]
fn carrier_destroyed_in_berth_gives_it_back() {
    let mut app = utils::orders_app();
    let (first, first_id) = utils::create_owned(&mut app, "sylph", 7, 5, 0);
    let (tree, tree_id) =
        utils::create_entity(app.world_mut(), "tree", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(tree)
        .unwrap()
        .amount = 20;

    utils::select(&mut app, first_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: tree_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(entity_def::attached(app.world(), first));

    // Boxed in, so the berth is the only place it holds when it dies.
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    spawn::destroy_entity(app.world_mut(), first);
    // Two ticks of dying, then the body is cleared on the next.
    utils::run_ticks(&mut app, 3);
    utils::assert_despawned(app.world_mut(), first);
    utils::set_all_cells_statically_occupied(app.world_mut(), false);

    // The canopy seats one: the seat the dead carrier held is free for the next.
    let (second, second_id) = utils::create_owned(&mut app, "sylph", 7, 5, 0);
    utils::select(&mut app, second_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: tree_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert!(entity_def::attached(app.world(), second));
}

#[test]
fn roaming_carrier_called_off_steps_out_by_berth_it_holds() {
    let mut app = utils::orders_app();
    let (roamer, roamer_id) = utils::create_owned(&mut app, "roamer", 7, 5, 0);
    let (lode, lode_id) =
        utils::create_entity(app.world_mut(), "lode", utils::cell(8, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(lode)
        .unwrap()
        .amount = 1000;
    utils::select(&mut app, roamer_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: lode_id,
            flush: true,
        },
    );
    // Seated on the third tick at the north-west berth, its middle on (8.5, 5.5),
    // and that same tick it takes the south-east berth at (9.5, 6.5) to cross to
    // (see `roaming_carrier_crosses_straight_to_berth_of_its_own_pick`). A stop
    // sent a tick after the order lands on the fourth, before it has moved.
    utils::run_ticks(&mut app, 1);
    utils::push_command(&mut app, PlayerCommand::Stop);
    utils::run_ticks(&mut app, utils::APPLY - 1);
    assert_eq!(
        utils::position_of(app.world(), roamer),
        utils::point("8.5", "5.5")
    );
    utils::run_ticks(&mut app, 1);

    // Called off before it has moved, it comes out by the berth it holds, cell
    // (9, 6): the free cell nearest it beside the lode, (10, 6). Read from where
    // it still stands, (8, 5), it would come out at (8, 4).
    assert!(!entity_def::attached(app.world(), roamer));
    assert_eq!(utils::position_of(app.world(), roamer), utils::pos(10, 6));
}

#[test]
fn wide_carrier_called_off_steps_out_beside_every_cell_it_sat_on() {
    // A 2×2 carrier seated at the slab's west berth, its middle on (10, 11.5),
    // lies across (9..10, 10..12), half off the slab at (10..12, 10..12). Then
    // every cell is walled but the carrier's own column, a pocket at
    // (7..8, 8..9) beside its top corner, and one at (13..14, 10..11) beside
    // the slab. Called off, it steps out of the cells it sat on into the near
    // pocket; read as the one cell its corner rounds to, (9, 11), it would
    // reach no pocket and come out across the slab instead.
    let mut app = wide_sylph_app(&[("0.0", "1.5")]);
    let (slab, slab_id) =
        utils::create_entity(app.world_mut(), "slab", utils::cell(10, 10), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(slab)
        .unwrap()
        .amount = 1000;
    let (sylph, sylph_id) = utils::create_owned(&mut app, "wide_sylph", 5, 10, 0);
    utils::select(&mut app, sylph_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: slab_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 14);
    assert!(entity_def::attached(app.world(), sylph));
    assert_eq!(
        utils::position_of(app.world(), sylph),
        utils::point("10", "11.5")
    );
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    for (x, y) in [
        (9, 10),
        (9, 11),
        (9, 12),
        (7, 8),
        (8, 8),
        (7, 9),
        (8, 9),
        (13, 10),
        (14, 10),
        (13, 11),
        (14, 11),
    ] {
        utils::free_cell(&mut app, CellPos::new(x, y));
    }

    // The stop lands on the third tick after it is sent.
    utils::push_command(&mut app, PlayerCommand::Stop);
    utils::run_ticks(&mut app, 2);
    assert!(entity_def::attached(app.world(), sylph));
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        utils::position_of(app.world(), sylph),
        utils::point("8", "9")
    );
}

#[test]
fn wide_carrier_takes_berth_its_body_sits_nearest() {
    // A 2×2 carrier arrives from the south-west to stand on (8..9, 13..14),
    // with two free berths: the first at (11, 10), the second at (12, 11).
    // Seated, its body would cover (10..11, 9..10) at the first, three cells
    // off, and (11..12, 10..11) at the second, two off: it takes the second.
    // By the cells the berths' points lie on, both are three off and the
    // first would win the tie.
    let mut app = wide_sylph_app(&[("1.0", "0.0"), ("2.0", "1.0")]);
    let (slab, slab_id) =
        utils::create_entity(app.world_mut(), "slab", utils::cell(10, 10), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(slab)
        .unwrap()
        .amount = 1000;
    let (sylph, sylph_id) = utils::create_owned(&mut app, "wide_sylph", 4, 16, 0);
    utils::select(&mut app, sylph_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: slab_id,
            flush: true,
        },
    );
    // Standing on (8, 13) on the eleventh tick, seated on the twelfth.
    utils::run_ticks(&mut app, 11);
    assert_eq!(
        utils::position_of(app.world(), sylph),
        utils::point("9", "14")
    );
    utils::run_ticks(&mut app, 1);
    assert!(entity_def::attached(app.world(), sylph));
    assert_eq!(
        utils::position_of(app.world(), sylph),
        utils::point("12", "11")
    );
}

//
// ─── How many may work one source ─────────────────────────────────────────────
//

#[test]
fn hidden_crew_of_two_admits_two_and_leaves_third_waiting() {
    let mut app = utils::orders_app();
    let (first, first_id) = utils::create_owned(&mut app, "paired_digger", 8, 5, 0);
    let (second, second_id) = utils::create_owned(&mut app, "paired_digger", 10, 5, 0);
    let (third, third_id) = utils::create_owned(&mut app, "paired_digger", 9, 6, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 60;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    send_both_to(&mut app, first_id, second_id, mine_id);
    utils::select(&mut app, third_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    );
    // All three stand in reach of the seam, so the crew limit is the only
    // thing that can keep one out. Three ticks of a twenty-tick trip.
    utils::run_ticks(&mut app, utils::APPLY + 2);

    // The seam takes the two the carrier's crew limit allows, and both are
    // inside it while they work.
    assert_eq!(crew_of(&app, mine).map(|crew| crew.len()), Some(2));
    assert!(entity_def::harvesting(app.world(), first));
    assert!(entity_def::harvesting(app.world(), second));
    assert!(entity_def::hidden(app.world(), first));

    // The third is turned away and waits, rather than joining or giving up:
    // its order stands, so it takes the seam up when a place frees.
    assert!(!entity_def::harvesting(app.world(), third));
    assert!(!entity_def::hidden(app.world(), third));
    assert!(!utils::order_queue_is_empty(app.world_mut(), third));
}

#[test]
fn carrier_that_works_alone_shuts_out_one_that_would_share() {
    let mut app = utils::orders_app();
    let (lone, lone_id) = utils::create_owned(&mut app, "lone_digger", 8, 5, 0);
    let (paired, paired_id) = utils::create_owned(&mut app, "paired_digger", 10, 5, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 40;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    // The one that works alone takes the seam first.
    send_to(&mut app, lone_id, mine_id);
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(
        entity_def::harvesting(app.world(), lone),
        "the first one down the shaft is working it"
    );

    // The second one's own terms would admit a crew of two, so only the crew
    // already on the seam can turn it away: the strictest worker on a job is
    // the one that decides, whichever of them asked first.
    send_to(&mut app, paired_id, mine_id);
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(
        !entity_def::harvesting(app.world(), paired),
        "a crew of one that admits nobody turns away a carrier that would share"
    );
    assert_eq!(
        crew_of(&app, mine),
        Some(BTreeSet::from([lone_id])),
        "the seam is still worked by the one that claimed it"
    );
    assert!(
        !utils::order_queue_is_empty(app.world_mut(), paired),
        "the one turned away holds its order rather than giving up"
    );
}

//
// ─── Which sources a kind will work ───────────────────────────────────────────
//

#[test]
fn carrier_turns_down_source_its_kind_does_not_list() {
    let mut app = utils::orders_app();
    let (tapper, tapper_id) = utils::create_owned(&mut app, "geyser_tapper", 8, 5, 0);
    let (mine, mine_id) =
        utils::create_entity(app.world_mut(), "mine", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(mine)
        .unwrap()
        .amount = 60;
    utils::create_owned(&mut app, "depot", 2, 4, 0);

    utils::select(&mut app, tapper_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: mine_id,
            flush: true,
        },
    );
    // Standing in reach from the start, so a carrier the seam admitted would
    // be at work by the tick the order lands.
    utils::run_ticks(&mut app, utils::APPLY);

    // A bare seam is not a source it lists, so the gold in it is no business
    // of the tapper's.
    assert!(!entity_def::harvesting(app.world(), tapper));
    assert!(crew_of(&app, mine).is_none());

    // The click is not swallowed, though: with nothing to work there it reads
    // as a plain approach, so the tapper holds an order rather than dropping
    // it, and stands where it already is.
    assert!(!utils::order_queue_is_empty(app.world_mut(), tapper));
    assert!(utils::within(app.world_mut(), tapper, mine, 1));

    // A geyser is, and the same order works it.
    let (geyser, geyser_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(7, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 60;
    utils::select(&mut app, tapper_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: geyser_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 4);
    assert!(entity_def::harvesting(app.world(), tapper));
    assert_eq!(crew_of(&app, geyser).map(|crew| crew.len()), Some(1));
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Fills `carrier`'s hands with a full load of gold, so the next thing its trip
/// does is look for somewhere to put it.
fn load_with_gold(app: &mut App, carrier: Entity) {
    let mut component = app
        .world_mut()
        .get_mut::<ResourceCarrierComponent>(carrier)
        .unwrap();
    component.kind = Some("gold".to_string());
    component.amount = 5;
}

/// The orders content on a continuous-model map whose columns 0 to 11 are
/// water, with a `barge` — a storage of gold afloat, the orders content's
/// soldier fitted to take deliveries — and a `drudge`, its worker walking land
/// alone.
fn barge_app() -> App {
    let water: Vec<(u32, u32)> = (0..=11)
        .flat_map(|x| (0..=20).map(move |y| (x, y)))
        .collect();
    utils::dry_orders_app(MovementModel::Continuous, &water, |registry, dry| {
        let mut barge = registry
            .entity("soldier")
            .expect("the orders content declares a soldier")
            .clone()
            .with_resource_storage(["gold"]);
        barge.name = "barge".to_string();
        registry.register(barge);
        let mut drudge = utils::in_domain(
            registry
                .entity("worker")
                .expect("the orders content declares a worker")
                .clone(),
            dry,
        );
        drudge.name = "drudge".to_string();
        registry.register(drudge);
    })
}

/// The orders content with a `wide_sylph` — the sylph on a 2×2 footprint,
/// seated in the `rim` berths of a gold source — and a 3×3 gold `slab` whose
/// `rim` berths lie at `points`, one worker a berth.
fn wide_sylph_app(points: &[(&str, &str)]) -> App {
    let mut app = utils::orders_app();
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        let sylph = registry
            .entity("sylph")
            .expect("the orders content declares a sylph")
            .clone();
        let location = sylph.location.expect("the sylph stands");
        let mut wide = sylph.with_location(
            location.domain(),
            CellSize::new(2, 2),
            location.solidity(),
            Occupancy::Claim(Outline::Cells),
            location.occupies(),
        );
        wide.name = "wide_sylph".to_string();
        registry.register(wide);
        registry.register(
            EntityTypeDef::new("slab")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::new(3, 3),
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_resource_source("gold", DepletionPolicy::Persist)
                .with_berths([(
                    "rim",
                    BerthGroup::new(
                        points.iter().map(|&(x, y)| utils::berth(x, y)),
                        points.len(),
                    ),
                )]),
        );
    }
    app
}

/// Walls the `size`-by-`size` footprint at `(x, y)` in on every side with
/// boulders, so nothing outside can reach it. Returns them, for a test that
/// opens the way again.
fn wall_in(app: &mut App, x: u32, y: u32, size: u32) -> Vec<Entity> {
    let mut walls = Vec::new();
    let span = 0..size as i32;
    for dx in -1..=size as i32 {
        for dy in -1..=size as i32 {
            if span.contains(&dx) && span.contains(&dy) {
                continue;
            }
            let (bx, by) = ((x as i32 + dx) as u32, (y as i32 + dy) as u32);
            let (boulder, _) =
                utils::create_entity(app.world_mut(), "boulder", utils::cell(bx, by), None)
                    .unwrap();
            walls.push(boulder);
        }
    }
    walls
}

/// Selects both carriers and sends the pair to one target, as a player crowding a
/// source would.
/// Selects `carrier` alone and sends it to `target`.
fn send_to(app: &mut App, carrier: SimulationId, target: SimulationId) {
    utils::push_command(
        app,
        PlayerCommand::SelectById {
            id: carrier,
            mode: SelectMode::Replace,
        },
    );
    utils::push_command(
        app,
        PlayerCommand::SendToEntity {
            target,
            flush: true,
        },
    );
}

fn send_both_to(app: &mut App, first: SimulationId, second: SimulationId, target: SimulationId) {
    utils::push_command(
        app,
        PlayerCommand::SelectById {
            id: first,
            mode: SelectMode::Replace,
        },
    );
    utils::push_command(
        app,
        PlayerCommand::SelectById {
            id: second,
            mode: SelectMode::Add,
        },
    );
    utils::push_command(
        app,
        PlayerCommand::SendToEntity {
            target,
            flush: true,
        },
    );
}

/// The crew a source records, if any is working it.
fn crew_of(app: &App, source: Entity) -> Option<BTreeSet<SimulationId>> {
    app.world()
        .get::<UnderHarvestComponent>(source)
        .map(|crew| crew.carriers.clone())
}

/// What `carrier` holds.
fn carried(app: &App, carrier: Entity) -> u32 {
    app.world()
        .get::<ResourceCarrierComponent>(carrier)
        .unwrap()
        .amount
}

/// What `source` has left.
fn source_amount(app: &App, source: Entity) -> u32 {
    app.world()
        .get::<ResourceSourceComponent>(source)
        .unwrap()
        .amount
}

/// A `worker` inside a 20-gold geyser at (9, 5), gone in from (8, 5), whose
/// trip ends with every cell taken: it waits off the map, owed a cell.
fn carrier_boxed_in_at_geyser() -> (App, Entity) {
    let mut app = utils::orders_app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 5, 5, 0);
    let (geyser, geyser_id) =
        utils::create_entity(app.world_mut(), "geyser", utils::cell(9, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(geyser)
        .unwrap()
        .amount = 20;
    utils::create_owned(&mut app, "depot", 2, 4, 0);
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: geyser_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 10);
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    utils::run_ticks(&mut app, 10);
    assert!(entity_def::pending_reveal(app.world(), worker));
    (app, worker)
}

/// Frees `cells` on the ground plane.
fn free<const N: usize>(app: &mut App, cells: [CellPos; N]) {
    let mut map = app.world_mut().resource_mut::<Map>();
    for cell in cells {
        map.set_static_occupied(utils::GROUND, cell, false);
    }
}

/// Adds to the orders content a `binder` with `domination` — an instant
/// cast taking an enemy's entity, whatever it is, within six cells — and
/// places one for player 0 at `(x, y)`.
fn binder_of_zero(app: &mut App, x: u32, y: u32) -> SimulationId {
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        let domination = registry.register_skill(
            "domination",
            SkillDef {
                cooldown: 1,
                caster: SkillCaster::Entity {
                    costs: vec![Cost::Energy(FixedU64::from_num(100))],
                    casting: Casting::Instant,
                    effect: EntityCastEffect::ChangeOwner {
                        whom: Whom {
                            relations: Relation::Enemy.into(),
                            kinds: Kinds::Any,
                        },
                        reach: Reach::Within(Area::Around(Quantity::from(6))),
                        scope: OwnerChangeScope::Target,
                        supply: SupplyCap::Uncapped,
                    },
                },
                requires: Vec::new(),
            },
        );
        registry.register(
            utils::walker("binder", utils::GROUND_DOMAIN)
                .with_pool(Pool::health(40))
                .with_pool(Pool::energy(200))
                .with_sight_range(10)
                .with_skills([domination]),
        );
    }
    utils::create_owned(app, "binder", x, y, 0).1
}
