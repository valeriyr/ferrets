//! Repair beyond the demo: an endless wait to pay, menders hidden in or seated on the patient.

mod utils;

use ferrets_geometry::{cell_pos::CellPos, cell_size::CellSize};
use std::collections::BTreeSet;

use bevy::prelude::*;
use ferrets_content::{
    berths::BerthGroup,
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    kinds::Kinds,
    location::{Occupancy, Solidity},
    morph::{
        MorphCancel, MorphCourse, MorphInterrupted, MorphPlacement, MorphReason, MorphTransition,
        PoolCarry,
    },
    pool::Pool,
    pool_def::PoolId,
    pool_shift::PoolShift,
    quantity::Quantity,
    registry::ContentRegistry,
    repair::{RepairCost, RepairRate},
    work::{Attachment, BerthStance, CrewLimit, WorkPresence},
};
use ferrets_math::FixedU64;
use ferrets_simulation::{
    command::PlayerCommand,
    components::{
        hidden::HiddenComponent,
        order_queue::{CancelPolicy, OrderQueueComponent},
        repair::{RepairComponent, UnderRepairComponent},
    },
    entity_def,
    order::Order,
    session::{player_slot::PlayerSlot, player_type::PlayerType},
    simulation_id::SimulationId,
    spawn,
};

//
// ─── Cost ───────────────────────────────────────────────────────────────────
//

#[test]
fn patient_repairer_waits_indefinitely_and_resumes_when_paid() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (worker, worker_id) = utils::create_owned(&mut app, "stoic", 8, 10, 0);
    utils::wound(&mut app, depot, "100");

    repair(&mut app, worker_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 30);
    assert_eq!(
        utils::health_as_u32(&app, depot),
        0,
        "nothing is mended without the gold to pay for it"
    );
    assert!(
        !utils::order_queue_is_empty(app.world_mut(), worker),
        "a repairer with no patience limit never gives up on the job"
    );
    // Thirty ticks of the order, the first two walking the cell to the depot:
    // twenty-eight spent broke, each counted though nothing ends the wait.
    assert_eq!(stalled_ticks(&app, worker), 28);

    utils::grant_gold(&mut app, 500);
    utils::run_ticks(&mut app, 1);
    // The first paid tick starts the wait over.
    assert_eq!(stalled_ticks(&app, worker), 0);
    utils::run_ticks(&mut app, 29);
    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "the held job resumes as soon as the work can be paid for"
    );
}

//
// ─── Sharing a job ──────────────────────────────────────────────────────────
//

#[test]
fn hidden_worker_leaves_map_and_comes_back() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (worker, worker_id) = utils::create_owned(&mut app, "mole", 8, 10, 0);
    utils::wound(&mut app, depot, "20");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 4);
    assert!(
        entity_def::hidden(app.world(), worker),
        "a worker that works from inside its job is taken off the map"
    );

    utils::run_ticks(&mut app, 20);
    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "the work still lands while the worker is out of sight"
    );
    assert!(
        !entity_def::hidden(app.world(), worker),
        "the worker comes back out once the job is done"
    );
}

#[test]
fn boxed_in_hidden_worker_finishes_job_and_waits_to_reappear() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (worker, worker_id) = utils::create_owned(&mut app, "mole", 8, 10, 0);
    utils::wound(&mut app, depot, "20");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 4);
    assert!(entity_def::hidden(app.world(), worker));

    // Take away every cell it could come back out onto, then let the work finish.
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    utils::run_ticks(&mut app, 10);

    // The mending is not held back by having nowhere to put the worker: the job
    // finishes and the worker waits off the map with a queued reveal, coming back
    // onto the one cell that frees.
    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "the job finished regardless"
    );
    utils::assert_reveal_deferred_then_lands_on(&mut app, worker, CellPos::new(9, 9));
}

#[test]
fn cancel_brings_hidden_worker_back_onto_map() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (worker, worker_id) = utils::create_owned(&mut app, "mole", 8, 10, 0);
    // Deep enough that the job is nowhere near done when the cancel lands.
    utils::wound(&mut app, depot, "90");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 4);
    assert!(entity_def::hidden(app.world(), worker));

    utils::force_cancel_orders(app.world_mut(), worker);
    utils::run_ticks(&mut app, 1);

    assert!(
        !entity_def::hidden(app.world(), worker),
        "canceling mid-job puts the worker back on the map"
    );
    utils::assert_adjacent_to_footprint(app.world_mut(), worker, depot);
    assert!(utils::order_queue_is_empty(app.world_mut(), worker));
}

#[test]
fn hidden_mender_of_destroyed_patient_comes_back_beside_it() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (worker, worker_id) = utils::create_owned(&mut app, "mole", 8, 10, 0);
    utils::wound(&mut app, depot, "90");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 4);
    let went_in_at = app
        .world()
        .get::<HiddenComponent>(worker)
        .expect("the mole works inside its patient")
        .went_in
        .position;

    // The patient goes down under the hands mending it.
    spawn::destroy_entity(app.world_mut(), depot);
    utils::run_ticks(&mut app, 2);

    assert!(
        !entity_def::hidden(app.world(), worker),
        "losing the patient puts the worker back on the map"
    );
    // Beside where it went in, that cell being the first the search finds free.
    assert_eq!(
        utils::anchor_of(app.world(), worker),
        CellPos::from(went_in_at)
    );
    assert!(
        utils::order_queue_is_empty(app.world_mut(), worker),
        "with nothing left of its order"
    );
}

#[test]
fn attached_menders_wait_for_free_berth() {
    let mut app = app();
    let (forge, forge_id) = utils::create_owned(&mut app, "forge", 10, 10, 0);
    let (first, first_id) = utils::create_owned(&mut app, "fitter", 8, 10, 0);
    let (second, second_id) = utils::create_owned(&mut app, "fitter", 8, 12, 0);
    utils::wound(&mut app, forge, "40");
    utils::grant_gold(&mut app, 500);

    // Both orders are issued in the same tick, so both pass the berth check at
    // issue; the seat is taken on arrival.
    repair(&mut app, first_id, forge_id);
    repair(&mut app, second_id, forge_id);
    // Three ticks for the commands, two to close on the forge, and the third is
    // the tick the seat is taken and the first five points go on: 60 + 5.
    utils::run_ticks(&mut app, utils::APPLY + 3);

    assert!(
        entity_def::attached(app.world(), first),
        "the lower id takes the one seat"
    );
    assert!(
        !entity_def::attached(app.world(), second),
        "the other waits in the open"
    );
    assert_eq!(utils::health_as_u32(&app, forge), 65);

    // Thirty-five points to go, and only the seated mender working: at five a
    // tick, six ticks leave it five short.
    utils::run_ticks(&mut app, 6);
    assert_eq!(utils::health_as_u32(&app, forge), 95);
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::health_as_u32(&app, forge), 100);

    // The tick after, with nothing left to mend, both let go — the one that sat
    // down and the one that never got a berth.
    utils::run_ticks(&mut app, 1);
    assert!(utils::order_queue_is_empty(app.world_mut(), first));
    assert!(utils::order_queue_is_empty(app.world_mut(), second));
    assert_eq!(crew_of(&app, forge), None);
}

#[test]
fn attached_mender_gives_up_job_that_loses_its_berths() {
    let mut app = app();
    let (forge, forge_id) = utils::create_owned(&mut app, "forge", 10, 10, 0);
    let (fitter, fitter_id) = utils::create_owned(&mut app, "fitter", 16, 10, 0);
    utils::wound(&mut app, forge, "40");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, fitter_id, forge_id);
    // Three ticks for the command, and two of the walk: the order stands and
    // the mender is on its way, four cells out.
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert!(!utils::order_queue_is_empty(app.world_mut(), fitter));

    // Now the forge shuts itself up into a form that seats nobody, while the
    // mender is still walking.
    app.world_mut()
        .entity_mut(forge)
        .get_mut::<OrderQueueComponent>()
        .unwrap()
        .push(
            Order::Morph {
                type_name: "shuttered_forge".into(),
            },
            Some(CancelPolicy::Force),
        );
    // One tick to take the change up, one to make it, then eight for the four
    // cells left at half a cell a tick.
    utils::run_ticks(&mut app, 10);

    assert_eq!(
        entity_def::of(app.world(), forge).name,
        "shuttered_forge",
        "the forge wears the form with no berths"
    );
    assert!(!entity_def::attached(app.world(), fitter));
    assert!(
        utils::order_queue_is_empty(app.world_mut(), fitter),
        "a mender with nowhere to sit gives the job up rather than waiting"
    );
    assert_eq!(crew_of(&app, forge), None);
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// One human player, a 100-point `depot` rising in 20 ticks for 200 gold, a
/// `forge` seating one mender that can be shuttered into a form seating none,
/// and three repairers differing only in their terms.
fn app() -> App {
    let mut app = utils::make_app(vec![PlayerSlot::occupied(0, PlayerType::Human, None, None)]);
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        registry.register_resource("gold");

        registry.register(building("depot"));
        // Seats one mender at a time, in the middle of its footprint, and can
        // be shut up into a form that seats nobody.
        registry.register(
            building("forge")
                .with_berths([("rim", BerthGroup::new([utils::berth("1.0", "1.0")], 1))])
                .with_morphs([MorphTransition::new(
                    "shuttered_forge",
                    MorphCourse::direct(MorphInterrupted::Reverts),
                    Quantity::from(1),
                    MorphPlacement::Reserve,
                    MorphCancel::Committed,
                    MorphReason::Change,
                    Vec::new(),
                    Vec::new(),
                    [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
                )]),
        );
        registry.register(building("shuttered_forge"));
        registry.register(repairer(
            "fitter",
            WorkPresence::Attached(Attachment::new("rim", BerthStance::Still)),
            None,
        ));
        registry.register(repairer(
            "mole",
            WorkPresence::Hidden {
                crew: CrewLimit::ONE,
            },
            Some(5),
        ));
        // No patience limit: it waits at the job however long it takes.
        registry.register(repairer(
            "stoic",
            WorkPresence::Present {
                crew: CrewLimit::Unlimited,
            },
            None,
        ));
    }
    app.world_mut().resource::<ContentRegistry>().validate();
    utils::start_game(&mut app);
    app
}

/// A 2×2, 100-point structure costing 200 gold and rising in 20 ticks.
fn building(name: &str) -> EntityTypeDef {
    EntityTypeDef::new(name)
        .with_location(
            utils::GROUND_DOMAIN,
            CellSize::new(2, 2),
            Solidity::Solid,
            Occupancy::Static,
            utils::GROUND,
        )
        .with_pool(Pool::health(100))
        .with_price([("gold", 200)])
        .with_rise(20, utils::rise_initial_pools(&[PoolId::HEALTH]))
        .with_tags(["building"])
}

/// A worker that mends buildings at the rate they rise, billing half their
/// price for a full restore, present, hidden or seated as `presence` says.
fn repairer(name: &str, presence: WorkPresence, patience: Option<u32>) -> EntityTypeDef {
    utils::walker(name, utils::GROUND_DOMAIN)
        .with_pool(Pool::health(20))
        .with_stat(EntityStatId::REPAIR_SPEED, FixedU64::ONE)
        .with_stat(EntityStatId::REPAIR_RANGE, FixedU64::ONE)
        .with_stat(EntityStatId::REPAIR_COST_FACTOR, utils::fixed("0.5"))
        .with_repairer(
            Kinds::tags(["building"]),
            RepairRate::Production,
            presence,
            false,
            RepairCost::ProRata,
            patience,
        )
}

/// Selects `worker` and orders it to mend `target`.
fn repair(app: &mut App, worker: SimulationId, target: SimulationId) {
    utils::select(app, worker);
    utils::push_command(
        app,
        PlayerCommand::Repair {
            target,
            flush: true,
        },
    );
}

/// The crew a target records, if anybody is mending it.
fn crew_of(app: &App, target: Entity) -> Option<BTreeSet<SimulationId>> {
    app.world()
        .get::<UnderRepairComponent>(target)
        .map(|crew| crew.repairers.clone())
}

/// How many ticks `worker`'s repair has gone on unable to pay.
fn stalled_ticks(app: &App, worker: Entity) -> u32 {
    app.world()
        .get::<RepairComponent>(worker)
        .expect("the worker is on a repair")
        .patience
        .waited()
}
