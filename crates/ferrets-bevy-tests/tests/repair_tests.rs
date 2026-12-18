//! Repair: menders restoring damaged entities.

mod utils;

use bevy::prelude::App;
use rstest::rstest;

use ferrets_bevy::{
    content::{pool::PoolInitial, pool_def::PoolId},
    geometry::cell_pos::CellPos,
    math::{FixedU64, facing::Facing},
    simulation::{command::SkillTarget, components::stance::Stance, session::player_id::PlayerId},
};

use utils::{human, shared};

//
// ─── Mending ──────────────────────────────────────────────────────────────────
//

#[test]
fn repair_restores_health_at_target_production_rate() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "town_hall", 10, 10, 0, 760);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let hall = utils::entity(&app, 0, "town_hall");
    let peasant = utils::entity(&app, 0, "peasant");

    // The peasant mends the hall at the pace it rises, its 800 health over
    // its rise, 4 a tick, from the tick its order lands beside it.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::repair(hall, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::pool(&app, hall, PoolId::HEALTH),
        FixedU64::from_num(760) => FixedU64::from_num(764)
    );

    // The 40 points lost take ten ticks of work, and the order ends the tick
    // after, with nothing left to mend.
    utils::pin!(
        app,
        utils::done_at(landed, 10),
        utils::pool(&app, hall, PoolId::HEALTH),
        FixedU64::from_num(796) => FixedU64::from_num(800)
    );
    utils::pin!(
        app,
        utils::done_at(landed, 11),
        utils::order_queue(&app, peasant),
        vec![utils::repair_order(hall)] => vec![]
    );

    // The hall stays at its maximum: nothing mends past it.
    utils::run_until(&mut app, utils::done_at(landed, 20));
    assert_eq!(
        utils::pool(&app, hall, PoolId::HEALTH),
        FixedU64::from_num(800)
    );
}

#[test]
fn repair_ratio_scales_work_against_production_time() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "training_camp", 10, 10, 0, 450);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 500), (0, "wood", 500)]);
    let camp = utils::entity(&app, 0, "training_camp");
    let peasant = utils::entity(&app, 0, "peasant");

    // The camp declares it mends in half the time it rises, so the peasant
    // mends it twice as fast as its rise alone would set: 8.33 a tick
    // against 4.17, from the tick its order lands, cut off in fixed point
    // (measured).
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::repair(camp, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::pool(&app, camp, PoolId::HEALTH),
        FixedU64::from_num(450) => FixedU64::lit("458.3333333333")
    );

    // The 50 points lost take six ticks of work rather than twelve; six
    // leave it a hair short in fixed point (measured), and a seventh tops it
    // up.
    utils::pin!(
        app,
        utils::done_at(landed, 7),
        utils::pool(&app, camp, PoolId::HEALTH),
        FixedU64::lit("499.9999999995") => FixedU64::from_num(500)
    );
}

#[test]
fn several_workers_mend_faster_than_one() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "town_hall", 10, 10, 0, 760);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    utils::add_placement(&mut map, "peasant", 9, 11, 0);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let hall = utils::entity(&app, 0, "town_hall");
    let peasants = utils::entities(&app, 0, "peasant");

    // Peasants share a repair, each adding its own 4 a tick to the hall's
    // mending: the two restore 8 a tick from the tick their order lands.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select_all(peasants), utils::repair(hall, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::pool(&app, hall, PoolId::HEALTH),
        FixedU64::from_num(760) => FixedU64::from_num(768)
    );

    // So the 40 points lost take five ticks of work between the two instead
    // of ten.
    utils::pin!(
        app,
        utils::done_at(landed, 5),
        utils::pool(&app, hall, PoolId::HEALTH),
        FixedU64::from_num(792) => FixedU64::from_num(800)
    );
}

//
// ─── A flat rate, paid out of the worker ──────────────────────────────────────
//

#[test]
fn flat_rate_ignores_what_target_cost_to_produce() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "peasant", 10, 10, 0, 20);
    utils::add_placement_with_health(&mut map, "archer", 20, 10, 0, 30);
    utils::add_placement(&mut map, "medic", 9, 10, 0);
    utils::add_placement(&mut map, "medic", 19, 10, 0);
    let mut app = utils::game(map, &[]);
    let peasant = utils::entity(&app, 0, "peasant");
    let archer = utils::entity(&app, 0, "archer");
    let [peasant_medic, archer_medic] = utils::entities_n(&app, 0, "medic");

    // A peasant trains faster than an archer, and a medic cares for
    // neither: it mends both a point a tick from the tick its order lands.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select(peasant_medic),
            utils::repair(peasant, true),
            utils::select(archer_medic),
            utils::repair(archer, true),
        ],
    );
    utils::pin!(
        app,
        landed,
        (
            utils::pool(&app, peasant, PoolId::HEALTH),
            utils::pool(&app, archer, PoolId::HEALTH)
        ),
        (FixedU64::from_num(20), FixedU64::from_num(30))
            => (FixedU64::from_num(21), FixedU64::from_num(31))
    );

    // So the ten each lost take both ten ticks of work.
    utils::pin!(
        app,
        utils::done_at(landed, 10),
        (
            utils::pool(&app, peasant, PoolId::HEALTH),
            utils::pool(&app, archer, PoolId::HEALTH)
        ),
        (FixedU64::from_num(29), FixedU64::from_num(39))
            => (FixedU64::from_num(30), FixedU64::from_num(40))
    );
}

#[test]
fn flat_rate_mends_target_nothing_produces() {
    let mut map = utils::field_map(32, 32);
    // Nothing trains or raises a boar: there is no production time to pace
    // a mend against.
    utils::add_placement_with_health(&mut map, "boar", 10, 10, 0, 30);
    utils::add_placement(&mut map, "medic", 9, 10, 0);
    let mut app = utils::game(map, &[]);
    let boar = utils::entity(&app, 0, "boar");
    let medic = utils::entity(&app, 0, "medic");

    // A flat point a tick needs none: the medic mends it from the tick its
    // order lands.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(medic), utils::repair(boar, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::pool(&app, boar, PoolId::HEALTH),
        FixedU64::from_num(30) => FixedU64::from_num(31)
    );

    // The ten points lost take ten ticks of work.
    utils::pin!(
        app,
        utils::done_at(landed, 10),
        utils::pool(&app, boar, PoolId::HEALTH),
        FixedU64::from_num(39) => FixedU64::from_num(40)
    );
}

#[test]
fn energy_paid_repair_spends_worker_pool_not_treasury() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "peasant", 10, 10, 0, 20);
    utils::add_placement(&mut map, "medic", 9, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let peasant = utils::entity(&app, 0, "peasant");
    let medic = utils::entity(&app, 0, "medic");

    // The medic starts with a quarter of its 200 energy and regenerates 0.2
    // a tick from the session's first; a point of health costs it half a
    // point of energy, so a tick of work leaves it 0.3 down, a hair short of
    // 50.1 in fixed point (measured).
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(medic), utils::repair(peasant, true)],
    );
    utils::pin!(
        app,
        landed,
        (
            utils::pool(&app, peasant, PoolId::HEALTH),
            utils::pool(&app, medic, PoolId::ENERGY)
        ),
        (FixedU64::from_num(20), FixedU64::lit("50.4"))
            => (FixedU64::from_num(21), FixedU64::lit("50.0999999999"))
    );

    // The ten points lost take ten ticks of work, each still leaving the
    // medic 0.3 down (measured, each a fixed-point hair short), and not a
    // coin of the owner's gold went into it.
    utils::pin!(
        app,
        utils::done_at(landed, 10),
        (
            utils::pool(&app, peasant, PoolId::HEALTH),
            utils::pool(&app, medic, PoolId::ENERGY)
        ),
        (FixedU64::from_num(29), FixedU64::lit("47.6999999996"))
            => (FixedU64::from_num(30), FixedU64::lit("47.3999999995"))
    );
    assert_eq!(utils::stock(&app, 0, "gold"), 500);
}

#[test]
fn medic_out_of_energy_waits_at_patient_and_resumes_once_it_can_pay() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "archer", 10, 10, 0, 20);
    utils::add_placement_with_pools(
        &mut map,
        "medic",
        9,
        10,
        0,
        &[("energy", PoolInitial::Amount(FixedU64::from_num(2)))],
    );
    let mut app = utils::game(map, &[]);
    let archer = utils::entity(&app, 0, "archer");
    let medic = utils::entity(&app, 0, "medic");

    // Two energy and 0.2 a tick of regeneration pay for seven ticks of work
    // at 0.5 a point. The work is paid before the tick regenerates, so the
    // eighth finds 0.3 and stalls.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(medic), utils::repair(archer, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, 7),
        utils::pool(&app, archer, PoolId::HEALTH),
        FixedU64::from_num(26) => FixedU64::from_num(27)
    );

    // Stalled, the medic spends nothing rather than overdraw: its pool only
    // takes the tick's regeneration, ending a hair under the half point in
    // fixed point (measured).
    utils::pin!(
        app,
        utils::done_at(landed, 8),
        (
            utils::repair_stalled_ticks(&app, medic),
            utils::pool(&app, medic, PoolId::ENERGY)
        ),
        (0, FixedU64::lit("0.2999999996")) => (1, FixedU64::lit("0.4999999995"))
    );

    // So the ninth stalls too. With no patience limit the medic stays at its
    // patient, and the job resumes on the tenth, the first the pool can pay.
    utils::pin!(
        app,
        utils::done_at(landed, 10),
        (
            utils::pool(&app, archer, PoolId::HEALTH),
            utils::repair_stalled_ticks(&app, medic)
        ),
        (FixedU64::from_num(27), 2) => (FixedU64::from_num(28), 0)
    );
}

//
// ─── Cost ─────────────────────────────────────────────────────────────────────
//

#[test]
fn repair_bills_share_of_price_by_health_restored() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "town_hall", 10, 10, 0, 400);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let hall = utils::entity(&app, 0, "town_hall");
    let peasant = utils::entity(&app, 0, "peasant");

    // A whole pool restored bills a quarter of the hall's 400 gold, so the
    // half of it lost bills 50, a gold for every 8 health as it accrues:
    // the 400 points take a hundred ticks of work at 4 a tick.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::repair(hall, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, 100),
        (
            utils::pool(&app, hall, PoolId::HEALTH),
            utils::stock(&app, 0, "gold")
        ),
        (FixedU64::from_num(796), 451) => (FixedU64::from_num(800), 450)
    );
}

#[test]
fn workers_on_one_job_split_bill_rather_than_each_paying_it() {
    let mut app = hall_and_two_peasants();
    let hall = utils::entity(&app, 0, "town_hall");
    let peasants = utils::entities(&app, 0, "peasant");

    // A crew buys speed, not a discount: the two finish in fifty ticks, each
    // paying a gold for every 8 health it restores, so the bill follows the
    // health restored, the last two gold falling due together.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select_all(peasants), utils::repair(hall, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, 50),
        (
            utils::pool(&app, hall, PoolId::HEALTH),
            utils::stock(&app, 0, "gold")
        ),
        (FixedU64::from_num(792), 452) => (FixedU64::from_num(800), 450)
    );
}

#[test]
fn mixed_crew_pays_each_member_on_its_own_terms() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "command_center", 10, 10, 0, 440);
    utils::add_placement(&mut map, "scv", 9, 10, 0);
    utils::add_placement(&mut map, "repair_drone", 9, 11, 0);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let center = utils::entity(&app, 0, "command_center");
    let scv = utils::entity(&app, 0, "scv");
    let drone = utils::entity(&app, 0, "repair_drone");

    // The SCV mends the center by its rise, its 800 health over its rise, 4
    // a tick, and bills a quarter of its 400 gold for a full restore, a gold
    // for every 8 health; the drone patches a flat 5 a tick and bills a gold
    // for every tick it works. Both take the job, and together they mend 9
    // a tick from the tick their order lands.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select_all(vec![scv, drone]),
            utils::repair(center, true),
        ],
    );
    utils::pin!(
        app,
        landed,
        (
            utils::repair_crew(&app, center),
            utils::pool(&app, center, PoolId::HEALTH),
            utils::stock(&app, 0, "gold")
        ),
        (vec![], FixedU64::from_num(440), 500)
            => (vec![scv, drone], FixedU64::from_num(449), 499)
    );

    // The 360 points lost take forty ticks of work: the SCV restores 160 of
    // them for 20 gold and the drone 200 for 40, each paying its own way.
    utils::pin!(
        app,
        utils::done_at(landed, 40),
        (
            utils::pool(&app, center, PoolId::HEALTH),
            utils::stock(&app, 0, "gold")
        ),
        (FixedU64::from_num(791), 442) => (FixedU64::from_num(800), 440)
    );

    // With nothing left to mend, both leave the job the tick after.
    utils::pin!(
        app,
        utils::done_at(landed, 41),
        utils::repair_crew(&app, center),
        vec![scv, drone] => vec![]
    );
}

// A flat rate bills each tick a mender works, so the 40 points the command
// center lost cost 8 gold however the work is divided. A crew buys speed,
// not a discount.
#[rstest]
// One drone patches its 5 a tick for 8 ticks.
#[case::one_drone(1, 8)]
// Two patch 10 a tick for 4.
#[case::two_drones(2, 4)]
fn flat_rate_bills_same_total_whatever_crew(#[case] drones: u32, #[case] ticks: u32) {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "command_center", 10, 10, 0, 760);
    for y in 10..10 + drones {
        utils::add_placement(&mut map, "repair_drone", 9, y, 0);
    }
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let center = utils::entity(&app, 0, "command_center");
    let crew = utils::entities(&app, 0, "repair_drone");

    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select_all(crew), utils::repair(center, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, ticks),
        (
            utils::pool(&app, center, PoolId::HEALTH),
            utils::stock(&app, 0, "gold")
        ),
        (FixedU64::from_num(800 - 5 * drones), 492 + drones)
            => (FixedU64::from_num(800), 492)
    );
}

#[test]
fn unaffordable_repair_holds_job_then_abandons_it() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "town_hall", 10, 10, 0, 400);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 10)]);
    let hall = utils::entity(&app, 0, "town_hall");
    let peasant = utils::entity(&app, 0, "peasant");

    // A gold falls due for every 8 health, two ticks of work: the tenth and
    // last on the twentieth tick.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::repair(hall, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, 20),
        (
            utils::pool(&app, hall, PoolId::HEALTH),
            utils::stock(&app, 0, "gold")
        ),
        (FixedU64::from_num(476), 1) => (FixedU64::from_num(480), 0)
    );

    // The next tick's work owes only half a gold, carried rather than due,
    // so it still lands; the one after would bring a whole gold due, and the
    // work stalls.
    utils::pin!(
        app,
        utils::done_at(landed, 21),
        utils::pool(&app, hall, PoolId::HEALTH),
        FixedU64::from_num(480) => FixedU64::from_num(484)
    );
    let broke = utils::done_at(landed, 22);
    utils::pin!(
        app,
        broke,
        utils::repair_stalled_ticks(&app, peasant),
        0 => 1
    );

    // The peasant holds the job through its patience and gives it up on the
    // stalled tick after.
    utils::pin!(
        app,
        broke + shared::WORKER_REPAIR_PATIENCE_TICKS,
        utils::order_queue(&app, peasant),
        vec![utils::repair_order(hall)] => vec![]
    );
    assert_eq!(
        utils::pool(&app, hall, PoolId::HEALTH),
        FixedU64::from_num(484)
    );
}

//
// ─── Who mends what ───────────────────────────────────────────────────────────
//

// A peasant on a walk is turned away from a body it may not or need not
// mend: the walk is kept, not flushed for the refused order, nobody joins a
// crew, and neither the target's health nor the treasury moves.
#[rstest]
// A burrow rises, but is raised by a skill rather than bought: a share of no
// price is no price, so the work would be free, and the peasant turns it
// down instead of doing it for nothing.
#[case::no_price("burrow", Some(0), 200)]
// Damageable and trained, but living: a peasant mends buildings and machines.
#[case::living_target("archer", Some(0), 30)]
// A building, but only ever an ancient's walking form, never raised: repair
// paced by production has no rate for it. It has no price either, and a
// peasant bills a share of the price, so the refusal could also come from
// that (the `no_price` case): no demo repairer is paced by production yet
// bills some other way, so the two causes cannot be told apart here (plan
// Q179).
#[case::nothing_produces("ancient_protector_uprooted", Some(0), 100)]
// A rival's building.
#[case::enemy("town_hall", Some(1), 760)]
// A neutral building belongs to nobody to mend it for.
#[case::neutral("town_hall", None, 760)]
// An unhurt farm leaves nothing to mend.
#[case::unhurt("farm", Some(0), 200)]
fn repair_is_refused(
    #[case] target: &str,
    #[case] target_owner: Option<PlayerId>,
    #[case] health: u32,
) {
    let mut map = utils::field_map(32, 32);
    match target_owner {
        Some(owner) => utils::add_placement_with_health(&mut map, target, 10, 10, owner, health),
        None => utils::add_neutral_with_health(&mut map, target, 10, 10, health),
    }
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let target = match target_owner {
        Some(owner) => utils::entity(&app, owner, target),
        None => utils::neutral(&app, target),
    };
    let peasant = utils::entity(&app, 0, "peasant");

    let walked = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::move_to(9, 25, true)],
    );
    utils::pin!(
        app,
        walked,
        utils::order_queue(&app, peasant),
        vec![] => vec![utils::move_order(9, 25)]
    );

    let refused = utils::send(&mut app, 0, vec![utils::repair(target, true)]);
    utils::pin!(
        app,
        refused,
        (
            utils::order_queue(&app, peasant),
            utils::repair_crew(&app, target),
            utils::pool(&app, target, PoolId::HEALTH),
            utils::stock(&app, 0, "gold")
        ),
        (vec![utils::move_order(9, 25)], vec![], FixedU64::from_num(health), 500)
            => (vec![utils::move_order(9, 25)], vec![], FixedU64::from_num(health), 500)
    );
}

#[test]
fn mixed_selection_sends_only_its_menders() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "farm", 10, 10, 0, 100);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    utils::add_placement(&mut map, "archer", 9, 12, 0);
    let mut app = utils::game(map, &[(0, "gold", 500), (0, "wood", 500)]);
    let farm = utils::entity(&app, 0, "farm");
    let peasant = utils::entity(&app, 0, "peasant");
    let archer = utils::entity(&app, 0, "archer");

    // Both are sent off on a walk.
    let walked = utils::send(
        &mut app,
        0,
        vec![
            utils::select_all(vec![peasant, archer]),
            utils::move_to(9, 25, true),
        ],
    );
    utils::pin!(
        app,
        walked,
        (utils::order_queue(&app, peasant), utils::order_queue(&app, archer)),
        (vec![], vec![]) => (vec![utils::move_order(9, 25)], vec![utils::move_order(9, 25)])
    );

    // Told to mend the farm, the peasant takes the job; the archer, which
    // mends nothing, is refused and keeps its walk.
    let landed = utils::send(&mut app, 0, vec![utils::repair(farm, true)]);
    utils::pin!(
        app,
        landed,
        (utils::order_queue(&app, peasant), utils::order_queue(&app, archer)),
        (vec![utils::move_order(9, 25)], vec![utils::move_order(9, 25)])
            => (vec![utils::repair_order(farm)], vec![utils::move_order(9, 25)])
    );
}

#[test]
fn self_repair_is_refused_unless_declared() {
    let mut map = utils::field_map(32, 32);
    // The medic mends the living, and is living, but does not declare it
    // mends itself.
    utils::add_placement_with_health(&mut map, "medic", 10, 10, 0, 35);
    let mut app = utils::game(map, &[]);
    let medic = utils::entity(&app, 0, "medic");

    let walked = utils::send(
        &mut app,
        0,
        vec![utils::select(medic), utils::move_to(10, 25, true)],
    );
    utils::pin!(
        app,
        walked,
        utils::order_queue(&app, medic),
        vec![] => vec![utils::move_order(10, 25)]
    );

    // Told to mend itself, it is refused, and its walk is kept.
    let refused = utils::send(&mut app, 0, vec![utils::repair(medic, true)]);
    utils::pin!(
        app,
        refused,
        (
            utils::order_queue(&app, medic),
            utils::repair_crew(&app, medic),
            utils::pool(&app, medic, PoolId::HEALTH)
        ),
        (vec![utils::move_order(10, 25)], vec![], FixedU64::from_num(35))
            => (vec![utils::move_order(10, 25)], vec![], FixedU64::from_num(35))
    );
}

#[test]
fn declared_self_repair_mends_repairer_on_its_own_terms() {
    let mut map = utils::field_map(32, 32);
    // The repair drone declares it mends itself.
    utils::add_placement_with_health(&mut map, "repair_drone", 10, 10, 0, 40);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let drone = utils::entity(&app, 0, "repair_drone");

    // It takes the job on itself and patches its flat 5 a tick, billing its
    // gold a tick, from the tick its order lands.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(drone), utils::repair(drone, true)],
    );
    utils::pin!(
        app,
        landed,
        (
            utils::repair_crew(&app, drone),
            utils::pool(&app, drone, PoolId::HEALTH),
            utils::stock(&app, 0, "gold")
        ),
        (vec![], FixedU64::from_num(40), 500)
            => (vec![drone], FixedU64::from_num(45), 499)
    );

    // The 20 points lost take four ticks of work and four gold.
    utils::pin!(
        app,
        utils::done_at(landed, 4),
        (
            utils::pool(&app, drone, PoolId::HEALTH),
            utils::stock(&app, 0, "gold")
        ),
        (FixedU64::from_num(55), 497) => (FixedU64::from_num(60), 496)
    );
}

#[test]
fn repairer_refuses_target_still_rising() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "scv", 9, 10, 0);
    utils::add_placement(&mut map, "scv", 9, 12, 0);
    let mut app = utils::game(map, &[(0, "gold", 500), (0, "wood", 500)]);
    let [builder, scv] = utils::entities_n(&app, 0, "scv");

    // A supply depot rises from a tenth of its 200 health, gaining the rest
    // with the work: 3 a tick over its rise.
    let founded = utils::send(
        &mut app,
        0,
        vec![utils::build(builder, "supply_depot", 10, 10, true)],
    );
    utils::pin!(
        app,
        founded,
        utils::entities(&app, 0, "supply_depot").len(),
        0 => 1
    );
    let site = utils::entity(&app, 0, "supply_depot");

    // The second SCV is sent off on a walk.
    let walked = utils::send(
        &mut app,
        0,
        vec![utils::select(scv), utils::move_to(9, 25, true)],
    );
    utils::pin!(
        app,
        walked,
        utils::order_queue(&app, scv),
        vec![] => vec![utils::move_order(9, 25)]
    );

    // Damaged as it is, a rising site is its rise's business, not repair's:
    // the SCV is refused, its walk kept, and the site gains only its rise's 3
    // a tick, held a hair over in fixed point (measured).
    let refused = utils::send(&mut app, 0, vec![utils::repair(site, true)]);
    utils::pin!(
        app,
        refused,
        (
            utils::order_queue(&app, scv),
            utils::repair_crew(&app, site),
            utils::pool(&app, site, PoolId::HEALTH)
        ),
        (vec![utils::move_order(9, 25)], vec![], FixedU64::lit("35.000000017"))
            => (vec![utils::move_order(9, 25)], vec![], FixedU64::lit("38.0000000168"))
    );
}

//
// ─── Sharing a job ────────────────────────────────────────────────────────────
//

#[test]
fn exclusive_job_turns_second_worker_away() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "pig_farm", 10, 10, 0, 100);
    utils::add_placement(&mut map, "peon", 9, 10, 0);
    utils::add_placement(&mut map, "peon", 9, 11, 0);
    let mut app = utils::game(map, &[(0, "gold", 500), (0, "wood", 500)]);
    let farm = utils::entity(&app, 0, "pig_farm");
    let [first, second] = utils::entities_n(&app, 0, "peon");

    // Peons work one to a job: the first takes it.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(first), utils::repair(farm, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::repair_crew(&app, farm),
        vec![] => vec![first]
    );

    // The second is sent off on a walk.
    let walked = utils::send(
        &mut app,
        0,
        vec![utils::select(second), utils::move_to(9, 25, true)],
    );
    utils::pin!(
        app,
        walked,
        utils::order_queue(&app, second),
        vec![] => vec![utils::move_order(9, 25)]
    );

    // Sent to the job once it is taken, it is refused, its walk kept.
    let refused = utils::send(&mut app, 0, vec![utils::repair(farm, true)]);
    utils::pin!(
        app,
        refused,
        (
            utils::order_queue(&app, second),
            utils::repair_crew(&app, farm)
        ),
        (vec![utils::move_order(9, 25)], vec![first])
            => (vec![utils::move_order(9, 25)], vec![first])
    );
}

#[test]
fn mended_target_records_crew_until_last_worker_leaves() {
    let mut app = hall_and_two_peasants();
    let hall = utils::entity(&app, 0, "town_hall");
    let [first, second] = utils::entities_n(&app, 0, "peasant");

    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select_all(vec![first, second]),
            utils::repair(hall, true),
        ],
    );
    utils::pin!(
        app,
        landed,
        utils::repair_crew(&app, hall),
        vec![] => vec![first, second]
    );

    // One of the pair stops; the other is still mending, so the job keeps
    // its crew.
    let first_left = utils::send(&mut app, 0, vec![utils::select(first), utils::stop()]);
    utils::pin!(
        app,
        first_left,
        utils::repair_crew(&app, hall),
        vec![first, second] => vec![second]
    );

    // The mark goes with the last worker off the job.
    let last_left = utils::send(&mut app, 0, vec![utils::select(second), utils::stop()]);
    utils::pin!(
        app,
        last_left,
        utils::repair_crew(&app, hall),
        vec![second] => vec![]
    );
}

//
// ─── Losing the patient ───────────────────────────────────────────────────────
//

#[test]
fn repair_ends_when_its_patient_changes_hands_to_enemy() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "mortar", 10, 10, 0, 15);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    utils::add_placement_with_pools(
        &mut map,
        "binder",
        14,
        10,
        1,
        &[("energy", PoolInitial::Full)],
    );
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let mortar = utils::entity(&app, 0, "mortar");
    let peasant = utils::entity(&app, 0, "peasant");
    let binder = utils::entity(&app, 1, "binder");
    let domination = utils::skill_id(&app, "domination");

    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::repair(mortar, true)],
    );
    // The peasant takes the job and mends the mortar by its training, its 35
    // health over its training, from the tick its order lands.
    utils::pin!(
        app,
        landed,
        (
            utils::order_queue(&app, peasant),
            utils::repair_crew(&app, mortar),
            utils::pool(&app, mortar, PoolId::HEALTH)
        ),
        (vec![], vec![], FixedU64::from_num(15))
            => (vec![utils::repair_order(mortar)], vec![peasant], FixedU64::lit("15.3888888888"))
    );

    // Player 1 takes the mortar mid-repair, the tick's work already landed.
    let cast = utils::send(
        &mut app,
        1,
        vec![utils::use_skill_on(
            binder,
            domination,
            SkillTarget::Entity(mortar),
        )],
    );
    utils::pin!(
        app,
        cast,
        utils::entities(&app, 1, "mortar"),
        vec![] => vec![mortar]
    );

    // Mending an enemy is never the intent: the order ends the tick after,
    // and nothing more is mended than the four ticks' work before.
    utils::pin!(
        app,
        cast + 1,
        (
            utils::order_queue(&app, peasant),
            utils::repair_crew(&app, mortar),
            utils::pool(&app, mortar, PoolId::HEALTH)
        ),
        (vec![utils::repair_order(mortar)], vec![peasant], FixedU64::lit("16.555555555"))
            => (vec![], vec![], FixedU64::lit("16.555555555"))
    );
}

#[test]
fn patient_destroyed_mid_repair_finishes_order_and_frees_worker() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "mortar", 11, 5, 0, 1);
    utils::add_placement(&mut map, "peasant", 12, 5, 0);
    utils::add_placement(&mut map, "mortar", 5, 5, 1);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let patient = utils::entity(&app, 0, "mortar");
    let peasant = utils::entity(&app, 0, "peasant");
    let rival = utils::entity(&app, 1, "mortar");

    // Holding fire so it shoots only what it is told to, a rival mortar six
    // cells off fires a shell at the patient on its damage point; the shell
    // lands a flight later with more than the patient will have by then.
    let ordered = utils::send(
        &mut app,
        1,
        vec![
            utils::select(rival),
            utils::set_stance(Stance::HoldFire),
            utils::attack(patient, true),
        ],
    );
    let lands =
        utils::done_at(ordered, human::MORTAR_DAMAGE_POINT) + SHELL_FLIGHT_TICKS_OVER_6_CELLS;

    // The peasant takes the job a few ticks before the shell lands.
    utils::run_until(&mut app, lands - 6);
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::repair(patient, true)],
    );
    utils::pin!(
        app,
        landed,
        (utils::order_queue(&app, peasant), utils::repair_crew(&app, patient)),
        (vec![], vec![]) => (vec![utils::repair_order(patient)], vec![peasant])
    );

    // The patient goes down under the hands mending it, the peasant's order
    // still standing...
    utils::pin!(
        app,
        lands,
        (utils::alive(&app, patient), utils::order_queue(&app, peasant)),
        (true, vec![utils::repair_order(patient)]) => (false, vec![utils::repair_order(patient)])
    );

    // ...and the order ends the tick after: the peasant is free.
    utils::pin!(
        app,
        lands + 1,
        utils::order_queue(&app, peasant),
        vec![utils::repair_order(patient)] => vec![]
    );
}

//
// ─── Where the mender stands ──────────────────────────────────────────────────
//

#[test]
fn repair_range_lets_mender_work_without_closing_in() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "peasant", 10, 10, 0, 25);
    // Two cells short of its patient, which the medic's reach of 2 covers.
    utils::add_placement(&mut map, "medic", 8, 10, 0);
    let mut app = utils::game(map, &[]);
    let peasant = utils::entity(&app, 0, "peasant");
    let medic = utils::entity(&app, 0, "medic");

    // The work lands from where the medic stands, from the tick its order
    // lands, without a step toward the patient.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(medic), utils::repair(peasant, true)],
    );
    utils::pin!(
        app,
        landed,
        (
            utils::pool(&app, peasant, PoolId::HEALTH),
            utils::anchor(&app, medic)
        ),
        (FixedU64::from_num(25), CellPos::new(8, 10))
            => (FixedU64::from_num(26), CellPos::new(8, 10))
    );

    // The five points lost take five ticks of work, and the medic still has
    // not stepped toward the patient.
    utils::pin!(
        app,
        utils::done_at(landed, 5),
        (
            utils::pool(&app, peasant, PoolId::HEALTH),
            utils::anchor(&app, medic)
        ),
        (FixedU64::from_num(29), CellPos::new(8, 10))
            => (FixedU64::from_num(30), CellPos::new(8, 10))
    );
}

#[test]
fn mender_in_open_follows_patient_that_walks_away() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "archer", 10, 10, 0, 10);
    utils::add_placement(&mut map, "medic", 9, 10, 0);
    let mut app = utils::game(map, &[]);
    let archer = utils::entity(&app, 0, "archer");
    let medic = utils::entity(&app, 0, "medic");

    // Beside its patient, the medic mends from the tick its order lands.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(medic), utils::repair(archer, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::pool(&app, archer, PoolId::HEALTH),
        FixedU64::from_num(10) => FixedU64::from_num(11)
    );

    // Walked away, the archer is mended while it stays within the medic's
    // reach of 2, and then followed: a mender working in the open has
    // settled nothing, so it keeps closing the distance. It catches up two
    // cells short of where the archer stops, and the work resumes there
    // (measured).
    let moved = utils::send(
        &mut app,
        0,
        vec![utils::select(archer), utils::move_to(20, 10, true)],
    );
    let resumed = moved + 50;
    utils::pin!(
        app,
        resumed,
        utils::pool(&app, archer, PoolId::HEALTH),
        FixedU64::from_num(20) => FixedU64::from_num(21)
    );
    assert_eq!(
        (utils::anchor(&app, archer), utils::anchor(&app, medic)),
        (CellPos::new(20, 10), CellPos::new(18, 10))
    );

    // The other nineteen points take nineteen more ticks of work.
    utils::pin!(
        app,
        utils::done_at(resumed, 20),
        utils::pool(&app, archer, PoolId::HEALTH),
        FixedU64::from_num(39) => FixedU64::from_num(40)
    );
}

#[test]
fn mender_stops_at_near_side_of_target() {
    let mut map = utils::field_map(32, 32);
    // The hall spans (10, 10) to (12, 12) and the peasant comes at it from
    // the east: closing on its anchor alone would send it around to the
    // northwest cell.
    utils::add_placement_with_health(&mut map, "town_hall", 10, 10, 0, 760);
    utils::add_placement(&mut map, "peasant", 20, 11, 0);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let hall = utils::entity(&app, 0, "town_hall");
    let peasant = utils::entity(&app, 0, "peasant");

    // It stops against the east face it walks up to, and the first work
    // lands from there (measured).
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::repair(hall, true)],
    );
    utils::pin!(
        app,
        landed + 29,
        utils::pool(&app, hall, PoolId::HEALTH),
        FixedU64::from_num(760) => FixedU64::from_num(764)
    );
    assert_eq!(utils::anchor(&app, peasant), CellPos::new(13, 11));
}

#[test]
fn mender_faces_nearest_part_of_patient() {
    let mut map = utils::field_map(32, 32);
    // Level with the hall's top row and just east of it, so the hall's
    // nearest part lies due west; its middle does not.
    utils::add_placement_with_health(&mut map, "town_hall", 10, 10, 0, 760);
    utils::add_placement(&mut map, "peasant", 13, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let hall = utils::entity(&app, 0, "town_hall");
    let peasant = utils::entity(&app, 0, "peasant");

    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::repair(hall, true)],
    );
    // Facing south, it turns 30° a tick from the tick its order lands,
    // three steps leaving it a unit short of west in fixed point (measured)
    // and the fourth squaring it up.
    utils::pin!(
        app,
        utils::done_at(landed, 4),
        utils::facing(&app, peasant),
        Facing::from_bits(49151) => Facing::WEST
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Ticks a mortar's shell takes over the 6 cells to its aim: 6 ÷ 0.2 a tick,
/// the speed held a hair under 0.2 in fixed point, so a hair over 30 ticks,
/// rounded up to 31.
const SHELL_FLIGHT_TICKS_OVER_6_CELLS: u32 = 31;

/// A town hall at half its 800 health with two peasants at its west side, and
/// 500 gold.
fn hall_and_two_peasants() -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "town_hall", 10, 10, 0, 400);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    utils::add_placement(&mut map, "peasant", 9, 11, 0);
    utils::game(map, &[(0, "gold", 500)])
}
