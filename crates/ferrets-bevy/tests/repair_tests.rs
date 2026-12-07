//! Repair order: menders restoring damaged entities.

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
    price,
    quantity::Quantity,
    registry::ContentRegistry,
    repair::{RepairCost, RepairRate},
    work::{Attachment, BerthStance, CrewLimit, WorkPresence},
};
use ferrets_math::{FixedU64, facing::Facing};
use ferrets_simulation::{
    beside::Lean,
    command::PlayerCommand,
    components::{
        hidden::HiddenComponent,
        location::LocationComponent,
        order_queue::{CancelPolicy, OrderQueueComponent},
        pools::{self, Spending},
        repair::{RepairComponent, UnderRepairComponent},
    },
    entity_def,
    order::Order,
    owner_change,
    session::{player_slot::PlayerSlot, player_type::PlayerType},
    simulation_id::SimulationId,
    spawn,
};

//
// ─── Mending ────────────────────────────────────────────────────────────────
//

#[test]
fn repair_restores_health_at_target_production_rate() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    utils::wound(&mut app, depot, "40");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, depot_id);
    // A 100-point pool over a rise time of 20 at speed 1 mends 5 points a tick, so
    // the 40 points lost need eight ticks of work once the two-tick walk is done.
    utils::run_ticks(&mut app, utils::APPLY + 2 + 4);
    assert_eq!(
        utils::health_as_u32(&app, depot),
        80,
        "four ticks of work land exactly four times the per-tick amount"
    );

    utils::run_ticks(&mut app, 4);
    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "the depot is mended back to its full pool on the eighth tick of work"
    );
    utils::run_ticks(&mut app, 1);
    assert!(
        utils::order_queue_is_empty(app.world_mut(), worker),
        "the order ends once there is nothing left to mend"
    );
}

#[test]
fn repair_ends_when_its_patient_changes_hands_to_enemy() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    utils::wound(&mut app, depot, "40");
    utils::grant_gold(&mut app, 500);
    repair(&mut app, worker_id, depot_id);
    // Two ticks of walking and four of work: 60 + 4 × 5.
    utils::run_ticks(&mut app, utils::APPLY + 2 + 4);
    assert_eq!(utils::health_as_u32(&app, depot), 80);

    owner_change::hand_over(app.world_mut(), depot, 1, worker_id, Lean::Nothing);
    utils::run_ticks(&mut app, 4);

    // Mending an enemy is never the intent: the order ends with the change.
    assert_eq!(utils::health_as_u32(&app, depot), 80);
    assert!(
        !entity_def::orders(app.world(), worker)
            .iter()
            .any(|order| matches!(order, Order::Repair { .. }))
    );
}

#[test]
fn repair_ratio_scales_work_against_production_time() {
    let mut app = app();
    // Same pool and rise time as the depot, but declared to mend in half the time.
    let (hall, hall_id) = utils::create_owned(&mut app, "hall", 10, 10, 0);
    let (_, worker_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    utils::wound(&mut app, hall, "50");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, hall_id);
    // Ten points a tick rather than the depot's five, so five ticks of work.
    utils::run_ticks(&mut app, utils::APPLY + 3 + 5);

    assert_eq!(
        utils::health_as_u32(&app, hall),
        100,
        "halving the ratio doubles the rate"
    );
}

#[test]
fn several_workers_mend_faster_than_one() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (_, first) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    let (_, second) = utils::create_owned(&mut app, "worker", 8, 11, 0);
    utils::wound(&mut app, depot, "40");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, first, depot_id);
    repair(&mut app, second, depot_id);
    // Four ticks of work between them instead of eight.
    utils::run_ticks(&mut app, utils::APPLY + 3 + 4);

    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "two workers on a stacking job each contribute their own rate"
    );
}

//
// ─── A flat rate, paid out of the worker ────────────────────────────────────
//

#[test]
fn flat_rate_ignores_what_target_cost_to_produce() {
    // The depot rises in 20 ticks, the hall mends in 10, and a flat-rate mender
    // must not care about either: both take the same eight ticks for 40 points.
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (hall, hall_id) = utils::create_owned(&mut app, "hall", 20, 20, 0);
    let (_, first) = utils::create_owned(&mut app, "medic", 8, 10, 0);
    let (_, second) = utils::create_owned(&mut app, "medic", 18, 20, 0);
    utils::wound(&mut app, depot, "40");
    utils::wound(&mut app, hall, "40");

    // Both medics already reach their patient from where they stand, so the two
    // jobs start together and can be compared tick for tick.
    repair(&mut app, first, depot_id);
    repair(&mut app, second, hall_id);
    utils::run_ticks(&mut app, utils::APPLY + 4);

    // 60 + 5 × 5: the command lands on tick APPLY, so APPLY + 4 holds five
    // ticks of work at five points each.
    assert_eq!(
        utils::health_as_u32(&app, depot),
        85,
        "the depot's job is under way but not done"
    );
    assert_eq!(
        utils::health_as_u32(&app, hall),
        85,
        "the hall keeps exact pace, its faster repair_ratio notwithstanding"
    );

    utils::run_ticks(&mut app, 4);
    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "a flat five points a tick fills the depot in eight ticks"
    );
    assert_eq!(
        utils::health_as_u32(&app, hall),
        100,
        "and fills the hall on the same tick"
    );
}

#[test]
fn flat_rate_mends_target_nothing_produces() {
    let mut app = app();
    // No build and no train_time — unmendable at a production-paced rate.
    let (monolith, monolith_id) = utils::create_owned(&mut app, "monolith", 10, 10, 0);
    let (_, medic_id) = utils::create_owned(&mut app, "medic", 8, 10, 0);
    utils::wound(&mut app, monolith, "40");

    repair(&mut app, medic_id, monolith_id);
    utils::run_ticks(&mut app, utils::APPLY + 20);

    assert_eq!(
        utils::health_as_u32(&app, monolith),
        100,
        "a flat rate needs no production time to pace itself against"
    );
}

#[test]
fn repair_range_lets_mender_work_without_closing_in() {
    let mut app = app();
    // The depot's footprint starts at (10, 10); the medic stands two cells short of
    // it, which its repair_range of 2 already covers.
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (medic, medic_id) = utils::create_owned(&mut app, "medic", 8, 10, 0);
    utils::wound(&mut app, depot, "20");
    let stood_at = utils::anchor_of(app.world_mut(), medic);

    repair(&mut app, medic_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 10);

    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "the work lands from where it stood"
    );
    assert_eq!(
        utils::anchor_of(app.world_mut(), medic),
        stood_at,
        "a longer reach means no step toward the patient at all"
    );
}

#[test]
fn energy_paid_repair_spends_worker_pool_not_treasury() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (medic, medic_id) = utils::create_owned(&mut app, "medic", 8, 10, 0);
    utils::wound(&mut app, depot, "40");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, medic_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 20);

    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "the depot is mended"
    );
    assert_eq!(
        utils::gold(app.world()),
        500,
        "not a coin of the owner's gold went into it"
    );
    // Half a point of energy per point of health, over 40 points restored.
    assert_eq!(
        utils::energy_as_u32(&app, medic),
        30,
        "the work came out of the worker's own pool"
    );
}

#[test]
fn spent_medic_waits_at_patient_and_resumes_once_it_can_pay() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (medic, medic_id) = utils::create_owned(&mut app, "medic", 8, 10, 0);
    // More damage than the energy left can pay for: 10 energy buys 20 health.
    utils::wound(&mut app, depot, "90");
    drain_energy(&mut app, medic, "40");

    repair(&mut app, medic_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 20);

    assert_eq!(
        utils::health_as_u32(&app, depot),
        30,
        "the medic spends its last energy and stops there"
    );
    assert_eq!(
        utils::energy_as_u32(&app, medic),
        0,
        "the pool is empty rather than overdrawn"
    );
    assert!(
        !utils::order_queue_is_empty(app.world_mut(), medic),
        "with no patience limit it stays at the patient instead of giving up"
    );

    grant_energy(&mut app, medic, "50");
    utils::run_ticks(&mut app, 20);
    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "the held job resumes the moment the work can be paid for"
    );
}

//
// ─── Cost ───────────────────────────────────────────────────────────────────
//

#[test]
fn pro_rata_mender_turns_down_target_with_no_price() {
    let mut app = app();
    let (shed, shed_id) = utils::create_owned(&mut app, "free_shed", 10, 10, 0);
    utils::wound(&mut app, shed, "40");
    let (_, worker_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    utils::grant_gold(&mut app, 500);

    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Repair {
            target: shed_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 6);

    // A share of no price is no price, so the work would be free: the mender
    // turns the job down instead of doing it for nothing.
    assert!(app.world().get::<UnderRepairComponent>(shed).is_none());
    assert_eq!(
        utils::health_as_u32(&app, shed),
        60,
        "100 less the 40-point hole"
    );
    assert_eq!(utils::gold(app.world()), 500);
}

#[test]
fn full_repair_bills_cost_factor_share_of_price() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (_, worker_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    // A whole pool restored at a factor of 0.5 on a 200-gold depot bills 100.
    utils::wound(&mut app, depot, "100");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 30);

    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "the depot is fully mended"
    );
    assert_eq!(
        utils::gold(app.world()),
        400,
        "mending the whole pool costs half the depot's price, charged in fractions \
         that add up exactly"
    );
}

#[test]
fn workers_on_one_job_split_bill_rather_than_each_paying_it() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (_, first) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    let (_, second) = utils::create_owned(&mut app, "worker", 8, 11, 0);
    utils::wound(&mut app, depot, "100");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, first, depot_id);
    repair(&mut app, second, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 30);

    assert_eq!(
        utils::gold(app.world()),
        400,
        "a crew buys speed, not a discount: the bill follows the health restored"
    );
}

#[test]
fn flat_per_tick_cost_totals_same_bill_for_crew_of_two() {
    // Forty points at five a tick is eight worker-ticks of work however it is
    // divided, and a flat rate bills each of them once.
    let one = per_tick_spend(&["hauler"]);
    let two = per_tick_spend(&["hauler", "hauler"]);

    assert_eq!(one, 8, "one worker pays for the eight ticks it works");
    assert_eq!(
        two, one,
        "charging per worker keeps the bill the same when a second one joins — the \
         crew buys speed, not a discount"
    );
}

#[test]
fn unaffordable_repair_holds_job_then_abandons_it() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    utils::wound(&mut app, depot, "100");
    // Enough for part of the work, then nothing.
    utils::grant_gold(&mut app, 10);

    repair(&mut app, worker_id, depot_id);
    // The order starts on the third tick and the worker reaches the depot on
    // the fifth; it mends on the sixth and seventh, and is broke from the
    // eighth.
    utils::run_ticks(&mut app, utils::APPLY + 3 + 6);

    // 0 + 10: a pro-rata point costs 200 × 0.5 / 100 = 1 gold, so the 10 gold
    // buys ten points.
    assert_eq!(
        utils::health_as_u32(&app, depot),
        10,
        "work stops partway once the gold runs out"
    );
    assert_eq!(utils::gold(app.world()), 0, "every coin went into the work");
    // Ticks 8 to 12 stalled: 5, the patience.
    assert_eq!(stalled_ticks(&app, worker), 5);

    // The thirteenth would be the sixth stalled tick, more than the patience.
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        utils::health_as_u32(&app, depot),
        10,
        "no work lands while the owner is broke"
    );
    assert!(
        utils::order_queue_is_empty(app.world_mut(), worker),
        "the job is abandoned once patience runs out"
    );
}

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
// ─── Who mends what ─────────────────────────────────────────────────────────
//

#[test]
fn repairer_refuses_target_without_tag_it_mends() {
    let mut app = app();
    // A damageable, produced unit — but not tagged as a building.
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 10, 10, 0);
    let (_, worker_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    utils::wound(&mut app, soldier, "10");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, soldier_id);
    utils::run_ticks(&mut app, utils::APPLY + 20);

    assert_eq!(
        utils::health_as_u32(&app, soldier),
        10,
        "a worker that only mends buildings leaves a wounded soldier alone"
    );
}

#[test]
fn repairer_refuses_target_nothing_produces() {
    let mut app = app();
    // Tagged as a building, but with no rise time to pace the work against.
    let (monolith, monolith_id) = utils::create_owned(&mut app, "monolith", 10, 10, 0);
    let (_, worker_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    utils::wound(&mut app, monolith, "40");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, monolith_id);
    utils::run_ticks(&mut app, utils::APPLY + 20);

    assert_eq!(
        utils::health_as_u32(&app, monolith),
        60,
        "repair paces itself against production, so an unproduced type has no rate"
    );
}

#[test]
fn repairer_refuses_enemy_target() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 1);
    let (_, worker_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    utils::wound(&mut app, depot, "40");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 20);

    assert_eq!(
        utils::health_as_u32(&app, depot),
        60,
        "an enemy structure is never mended"
    );
}

#[test]
fn repairer_refuses_target_still_rising() {
    let mut app = app();
    let (depot, depot_id) = utils::create_crewed_rising(&mut app, "depot", 10, 10, 0);
    let (_, worker_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    utils::wound(&mut app, depot, "40");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 20);

    assert_eq!(
        utils::health_as_u32(&app, depot),
        60,
        "a rising entity is its rise's business, not repair's"
    );
}

#[test]
fn self_repair_is_refused_unless_declared() {
    let mut app = app();
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    utils::wound(&mut app, worker, "10");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, worker_id);
    utils::run_ticks(&mut app, utils::APPLY + 20);

    assert_eq!(
        utils::health_as_u32(&app, worker),
        10,
        "a worker that has not opted into self-repair cannot mend itself"
    );
}

//
// ─── Sharing a job ──────────────────────────────────────────────────────────
//

#[test]
fn exclusive_job_turns_second_worker_away() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (_, first) = utils::create_owned(&mut app, "loner", 8, 10, 0);
    let (second, second_id) = utils::create_owned(&mut app, "loner", 8, 11, 0);
    utils::wound(&mut app, depot, "40");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, first, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 4);
    repair(&mut app, second_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY);

    assert!(
        utils::order_queue_is_empty(app.world_mut(), second),
        "a worker that does not share a job refuses one already taken"
    );
}

#[test]
fn mended_target_records_crew_until_last_worker_leaves() {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (first, first_id) = utils::create_owned(&mut app, "worker", 8, 10, 0);
    let (second, second_id) = utils::create_owned(&mut app, "worker", 8, 11, 0);
    utils::wound(&mut app, depot, "40");
    utils::grant_gold(&mut app, 500);

    assert!(
        crew_of(&app, depot).is_none(),
        "an intact depot has no crew"
    );

    repair(&mut app, first_id, depot_id);
    repair(&mut app, second_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY);
    assert_eq!(
        crew_of(&app, depot),
        Some(BTreeSet::from([first_id, second_id])),
        "both menders show up in the job's crew"
    );

    // One of the pair stops. The other is still mending, so the job keeps its crew.
    utils::force_cancel_orders(app.world_mut(), first);
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        crew_of(&app, depot),
        Some(BTreeSet::from([second_id])),
        "one worker leaving does not free the job"
    );

    // The mark goes with the last worker off the job.
    utils::force_cancel_orders(app.world_mut(), second);
    utils::run_ticks(&mut app, 1);
    assert!(crew_of(&app, depot).is_none());
}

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
fn patient_destroyed_mid_repair_finishes_order_and_frees_worker() {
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
fn mender_in_open_follows_patient_that_walks_away() {
    let mut app = app();
    let (patient, patient_id) = utils::create_owned(&mut app, "casualty", 10, 10, 0);
    let (orderly, orderly_id) = utils::create_owned(&mut app, "orderly", 9, 10, 0);
    utils::wound(&mut app, patient, "60");

    repair(&mut app, orderly_id, patient_id);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    // 40 + 2 × 5: the command lands on tick APPLY, so APPLY + 1 holds two
    // ticks of work at five points each.
    assert_eq!(
        utils::health_as_u32(&app, patient),
        50,
        "the orderly reached its patient and started work"
    );

    // Walk the patient out of reach. A mender that works in the open has settled
    // nothing, so it keeps closing the distance rather than treating from afar. At
    // equal speed it only draws level once the patient stops, so allow for the walk
    // and the twelve ticks of work.
    utils::select(&mut app, patient_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(20, 10),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 60);

    assert_eq!(
        utils::health_as_u32(&app, patient),
        100,
        "the work carried on once the orderly caught up"
    );
    assert!(
        utils::within(app.world_mut(), orderly, patient, 1),
        "and it followed rather than staying put"
    );
}

#[test]
fn mender_stops_at_near_side_of_target() {
    let mut app = app();
    // The depot spans (10, 10) to (11, 11) and the worker comes at it from the
    // east. Closing on its anchor alone would send it round to the north-west
    // cell, the one the depot is anchored at.
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 18, 11, 0);
    utils::wound(&mut app, depot, "40");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, depot_id);
    utils::run_ticks(&mut app, 40);

    let stopped = utils::anchor_of(app.world_mut(), worker);
    assert_eq!(
        stopped.x, 12,
        "it stopped against the east face it walked up to, at {stopped:?}"
    );
    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "and mended from there"
    );
}

#[test]
fn mender_faces_nearest_part_of_patient() {
    let mut app = app();
    // Level with the depot's lower row and just east of it, so the patient's
    // nearest part lies due west. Its middle, (11, 11), does not.
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    let (worker, worker_id) = utils::create_owned(&mut app, "worker", 12, 11, 0);
    utils::wound(&mut app, depot, "20");
    utils::grant_gold(&mut app, 500);

    repair(&mut app, worker_id, depot_id);
    utils::run_ticks(&mut app, utils::APPLY + 1);

    let facing = app.world().get::<LocationComponent>(worker).unwrap().facing;
    assert_eq!(
        facing,
        Facing::WEST,
        "it faces squarely west toward the depot: aiming at the position would \
         tilt it north"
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

/// One human player plus an enemy, a 100-point `depot` rising in 20 ticks for 200
/// gold, a `hall` that mends in half its rise time, a `monolith` nothing produces,
/// an untagged `soldier`, and four repairers differing only in their terms.
fn app() -> App {
    let mut app = utils::make_app(vec![
        PlayerSlot::occupied(0, PlayerType::Human, None, None),
        PlayerSlot::occupied(1, PlayerType::Human, None, None),
    ]);
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        registry.register_resource("gold");

        registry.register(building("depot", None));
        registry.register(building("hall", Some(utils::fixed("0.5"))));
        // Tagged and damageable, but nothing produces it, so nothing paces a repair.
        registry.register(
            EntityTypeDef::new("monolith")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::new(2, 2),
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(100))
                .with_tags(["building"]),
        );
        registry.register(
            utils::walker("soldier", utils::GROUND_DOMAIN)
                .with_pool(Pool::health(20))
                .with_train_time(20),
        );
        // A patient that can walk away mid-treatment, and the field medic that mends
        // it — the pair that shows a mender following its work.
        registry.register_tag("flesh");
        registry.register(
            utils::walker("casualty", utils::GROUND_DOMAIN)
                .with_pool(Pool::health(100))
                .with_train_time(20)
                .with_tags(["flesh"]),
        );
        registry.register(
            utils::walker("orderly", utils::GROUND_DOMAIN)
                .with_pool(Pool::health(30))
                .with_stat(EntityStatId::REPAIR_SPEED, FixedU64::ONE)
                .with_stat(EntityStatId::REPAIR_RANGE, FixedU64::ONE)
                .with_repairer(
                    Kinds::tags(["flesh"]),
                    RepairRate::PerTick(FixedU64::from_num(5)),
                    WorkPresence::Present {
                        crew: CrewLimit::ONE,
                    },
                    false,
                    RepairCost::Free,
                    None,
                ),
        );

        // Seats one mender at a time, in the middle of its footprint, and can
        // be shut up into a form that seats nobody.
        registry.register(
            building("forge", None)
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
        registry.register(building("shuttered_forge", None));
        // Raised for nothing, so a pro-rata bill would be a share of nothing.
        registry.register(
            EntityTypeDef::new("free_shed")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::new(2, 2),
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(100))
                .with_rise(20, utils::rise_initial_pools(&[PoolId::HEALTH]))
                .with_tags(["building"]),
        );
        registry.register(repairer(
            "worker",
            WorkPresence::Present {
                crew: CrewLimit::Unlimited,
            },
            Some(5),
            RepairCost::ProRata,
        ));
        registry.register(repairer(
            "fitter",
            WorkPresence::Attached(Attachment::new("rim", BerthStance::Still)),
            None,
            RepairCost::ProRata,
        ));
        registry.register(repairer(
            "loner",
            WorkPresence::Present {
                crew: CrewLimit::ONE,
            },
            Some(5),
            RepairCost::ProRata,
        ));
        registry.register(repairer(
            "mole",
            WorkPresence::Hidden {
                crew: CrewLimit::ONE,
            },
            Some(5),
            RepairCost::ProRata,
        ));
        // No patience limit: it waits at the job however long it takes.
        registry.register(repairer(
            "stoic",
            WorkPresence::Present {
                crew: CrewLimit::Unlimited,
            },
            None,
            RepairCost::ProRata,
        ));
        // Pays out of its own energy at a flat rate, works alone, and reaches two
        // cells — the field-medic shape rather than the workshop one.
        registry.register(
            utils::walker("medic", utils::GROUND_DOMAIN)
                .with_pool(Pool::health(30))
                .with_pool(Pool::energy(50))
                .with_stat(EntityStatId::REPAIR_SPEED, FixedU64::ONE)
                .with_stat(EntityStatId::REPAIR_RANGE, FixedU64::from_num(2))
                .with_repairer(
                    Kinds::tags(["building"]),
                    RepairRate::PerTick(FixedU64::from_num(5)),
                    WorkPresence::Present {
                        crew: CrewLimit::ONE,
                    },
                    false,
                    RepairCost::Energy(utils::fixed("0.5")),
                    None,
                ),
        );
        // Charges a flat rate for every tick it works, rather than a share of the
        // target's price.
        registry.register(repairer(
            "hauler",
            WorkPresence::Present {
                crew: CrewLimit::Unlimited,
            },
            Some(5),
            RepairCost::PerTick(price::from([("gold", 1)])),
        ));
    }
    app.world_mut().resource::<ContentRegistry>().validate();
    utils::start_game(&mut app);
    app
}

/// A 2×2, 100-point structure costing 200 gold and rising in 20 ticks, optionally
/// declaring how its repair time relates to that.
fn building(name: &str, repair_ratio: Option<FixedU64>) -> EntityTypeDef {
    let def = EntityTypeDef::new(name)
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
        .with_tags(["building"]);
    match repair_ratio {
        Some(ratio) => def.with_repair_ratio(ratio),
        None => def,
    }
}

/// Gold spent mending a 40-point hole in one depot with the given crew, all of them
/// charging a flat rate per tick.
fn per_tick_spend(crew: &[&str]) -> u32 {
    let mut app = app();
    let (depot, depot_id) = utils::create_owned(&mut app, "depot", 10, 10, 0);
    utils::wound(&mut app, depot, "40");
    utils::grant_gold(&mut app, 500);

    for (index, type_name) in crew.iter().enumerate() {
        let (_, worker) = utils::create_owned(&mut app, type_name, 8, 10 + index as u32, 0);
        repair(&mut app, worker, depot_id);
    }
    utils::run_ticks(&mut app, utils::APPLY + 30);

    assert_eq!(
        utils::health_as_u32(&app, depot),
        100,
        "the crew finishes the job"
    );
    500 - utils::gold(app.world())
}

/// A worker that mends buildings at the rate they rise, on the given terms.
fn repairer(
    name: &str,
    presence: WorkPresence,
    patience: Option<u32>,
    cost: RepairCost,
) -> EntityTypeDef {
    let def = utils::walker(name, utils::GROUND_DOMAIN)
        .with_pool(Pool::health(20))
        .with_stat(EntityStatId::REPAIR_SPEED, FixedU64::ONE)
        .with_stat(EntityStatId::REPAIR_RANGE, FixedU64::ONE);
    // The factor only means something to a pro-rata bill, and declaring it without
    // one is rejected at registration.
    let def = match cost {
        RepairCost::ProRata => def.with_stat(EntityStatId::REPAIR_COST_FACTOR, utils::fixed("0.5")),
        _ => def,
    };
    def.with_repairer(
        Kinds::tags(["building"]),
        RepairRate::Production,
        presence,
        false,
        cost,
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

/// Refills `amount` energy directly, standing in for a pool that regenerated.
fn grant_energy(app: &mut App, entity: Entity, amount: &str) {
    pools::restore(
        app.world_mut(),
        entity,
        PoolId::ENERGY,
        utils::fixed(amount),
    );
}

/// Spends `amount` energy directly, to set up a worker that is nearly spent.
fn drain_energy(app: &mut App, entity: Entity, amount: &str) {
    assert_eq!(
        pools::spend(
            app.world_mut(),
            entity,
            PoolId::ENERGY,
            utils::fixed(amount)
        ),
        Spending::Paid,
        "the worker had that much energy to spend"
    );
}

/// How many ticks `worker`'s repair has gone on unable to pay.
fn stalled_ticks(app: &App, worker: Entity) -> u32 {
    app.world()
        .get::<RepairComponent>(worker)
        .expect("the worker is on a repair")
        .patience
        .waited()
}
