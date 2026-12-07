//! Guard order: escorting the ward, engaging what threatens it, and finishing
//! when the ward is gone.

mod utils;

use bevy::prelude::*;
use ferrets_geometry::cell_pos::CellPos;
use ferrets_simulation::{
    beside::Lean, command::PlayerCommand, entity_def, order::Order, owner_change, spawn,
};

//
// ─── Escorting ──────────────────────────────────────────────────────────────
//

#[test]
fn guard_follows_moving_ward() {
    let mut app = utils::orders_app();
    let world = app.world_mut();
    let (sentry, sentry_id) =
        utils::create_entity(world, "sentry", utils::cell(5, 10), Some(0)).unwrap();
    let (worker, worker_id) =
        utils::create_entity(world, "worker", utils::cell(6, 10), Some(0)).unwrap();

    utils::select(&mut app, sentry_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Guard {
            target: worker_id,
            flush: true,
        },
    );
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(20, 18),
            flush: true,
        },
    );

    utils::run_ticks(&mut app, 80);
    let world = app.world_mut();
    assert!(
        utils::within(world, sentry, worker, 3),
        "guard trails the ward"
    );
    // Still guarding.
    assert!(!utils::order_queue_is_empty(world, sentry));
}

#[test]
fn guard_of_building_holds_station() {
    let mut app = utils::orders_app();
    let world = app.world_mut();
    let (sentry, sentry_id) =
        utils::create_entity(world, "sentry", utils::cell(3, 10), Some(0)).unwrap();
    let (barracks, barracks_id) =
        utils::create_entity(world, "barracks", utils::cell(10, 10), Some(0)).unwrap();

    utils::select(&mut app, sentry_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Guard {
            target: barracks_id,
            flush: true,
        },
    );

    utils::run_ticks(&mut app, 40);
    let world = app.world_mut();
    assert!(
        utils::within(world, sentry, barracks, 3),
        "guard stations near the ward"
    );
    assert!(!utils::order_queue_is_empty(world, sentry));
}

#[test]
fn guard_finishes_when_ward_dies() {
    let mut app = utils::orders_app();
    let world = app.world_mut();
    let (sentry, sentry_id) =
        utils::create_entity(world, "sentry", utils::cell(5, 10), Some(0)).unwrap();
    let (worker, worker_id) =
        utils::create_entity(world, "worker", utils::cell(6, 10), Some(0)).unwrap();

    utils::select(&mut app, sentry_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Guard {
            target: worker_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 4);

    spawn::destroy_entity(app.world_mut(), worker);
    utils::run_ticks(&mut app, 6);

    let world = app.world_mut();
    assert!(utils::order_queue_is_empty(world, sentry));
    assert_eq!(utils::anchor_of(world, sentry), CellPos::new(5, 10));
}

#[test]
fn guard_finishes_when_ward_changes_hands_to_enemy() {
    let mut app = utils::orders_app();
    let world = app.world_mut();
    let (sentry, sentry_id) =
        utils::create_entity(world, "sentry", utils::cell(5, 10), Some(0)).unwrap();
    let (worker, worker_id) =
        utils::create_entity(world, "worker", utils::cell(6, 10), Some(0)).unwrap();

    utils::select(&mut app, sentry_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Guard {
            target: worker_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 4);
    assert!(has_guard(app.world(), sentry));

    owner_change::hand_over(app.world_mut(), worker, 1, sentry_id, Lean::Nothing);
    utils::run_ticks(&mut app, 2);

    assert!(!has_guard(app.world(), sentry));
}

//
// ─── Engagement ─────────────────────────────────────────────────────────────
//

#[test]
fn guard_engages_attacker_threatening_ward() {
    let mut app = utils::orders_app();
    let world = app.world_mut();
    let (_, guard_id) = utils::create_entity(world, "sentry", utils::cell(8, 10), Some(0)).unwrap();
    let (_, barracks_id) =
        utils::create_entity(world, "barracks", utils::cell(10, 10), Some(0)).unwrap();
    // The enemy sentry will engage the barracks on its own; the guard must
    // answer for it.
    let (enemy, _) = utils::create_entity(world, "sentry", utils::cell(15, 10), Some(1)).unwrap();

    utils::select(&mut app, guard_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Guard {
            target: barracks_id,
            flush: true,
        },
    );

    utils::run_ticks(&mut app, 100);
    utils::assert_despawned(app.world_mut(), enemy);
}

//
// ─── Refusal ────────────────────────────────────────────────────────────────
//

#[test]
fn guard_on_hostile_ward_is_refused() {
    let mut app = utils::orders_app();
    let world = app.world_mut();
    let (sentry, sentry_id) =
        utils::create_entity(world, "sentry", utils::cell(5, 10), Some(0)).unwrap();
    // Well outside the sentry's acquire range, so only a guard order (escorting
    // toward it) could ever move the sentry — isolating the refusal.
    let (_, enemy_id) =
        utils::create_entity(world, "worker", utils::cell(25, 10), Some(1)).unwrap();

    utils::select(&mut app, sentry_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Guard {
            target: enemy_id,
            flush: true,
        },
    );

    // A hostile ward would just become the guard's own scan target — refused
    // outright, leaving the sentry idle where it stands.
    utils::run_ticks(&mut app, 5);
    let world = app.world_mut();
    assert!(utils::order_queue_is_empty(world, sentry));
    assert_eq!(utils::anchor_of(world, sentry), CellPos::new(5, 10));
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// Whether `entity` holds a Guard order.
fn has_guard(world: &World, entity: Entity) -> bool {
    entity_def::orders(world, entity)
        .iter()
        .any(|order| matches!(order, Order::Guard { .. }))
}
