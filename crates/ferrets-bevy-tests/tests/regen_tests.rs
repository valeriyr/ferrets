//! Regeneration: how pools refill each tick.

mod utils;

use ferrets_bevy::{
    content::{entity_stats::EntityStatId, pool::PoolInitial, pool_def::PoolId},
    math::FixedU64,
};

use utils::{orc, shared};

//
// ─── Health ───────────────────────────────────────────────────────────────────
//

#[test]
fn health_regenerates_toward_maximum_and_holds_there() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "grunt",
        5,
        5,
        0,
        &[("health", PoolInitial::Amount(FixedU64::from_num(59)))],
    );
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");

    // The grunt regenerates 0.05 a tick from the session's first tick.
    utils::pin!(
        app,
        1,
        utils::pool(&app, grunt, PoolId::HEALTH),
        FixedU64::from_num(59) => FixedU64::lit("59.05")
    );

    // Nineteen ticks bring it to 59.95, held a hair over in fixed point; the
    // twentieth would carry it past its maximum of 60, so it stops there, and
    // holds.
    let topped = 20;
    utils::pin!(
        app,
        topped,
        utils::pool(&app, grunt, PoolId::HEALTH),
        FixedU64::lit("59.950000001") => FixedU64::from_num(60)
    );
    utils::run_until(&mut app, topped + 1);
    assert_eq!(
        utils::pool(&app, grunt, PoolId::HEALTH),
        FixedU64::from_num(60)
    );
}

#[test]
fn entity_without_regeneration_stays_wounded() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "pig_farm",
        5,
        5,
        0,
        &[("health", PoolInitial::Amount(FixedU64::from_num(20)))],
    );
    let mut app = utils::game(map, &[]);
    let farm = utils::entity(&app, 0, "pig_farm");

    // The pig farm declares no rate: 100 ticks on, it holds the 20 it
    // started with, under its maximum of 200.
    utils::run_until(&mut app, 100);
    assert_eq!(
        (
            utils::pool(&app, farm, PoolId::HEALTH),
            utils::effective_stat(&app, farm, EntityStatId::MAX_HEALTH)
        ),
        (FixedU64::from_num(20), FixedU64::from_num(200))
    );
}

#[test]
fn dying_entity_does_not_regenerate() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement_with_pools(
        &mut map,
        "grunt",
        6,
        5,
        0,
        &[("health", PoolInitial::Amount(FixedU64::from_num(5)))],
    );
    let mut app = utils::game(map, &[]);
    let [striker, wounded] = utils::entities(&app, 0, "grunt")[..] else {
        unreachable!("two grunts of player 0's are placed")
    };

    // The wounded grunt has regenerated 0.05 a tick, to a hair over 5.2 in
    // fixed point, when the blow lands: 10 less its 3 armor fells it.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(striker), utils::attack(wounded, true)],
    );
    let struck = utils::done_at(landed, orc::GRUNT_DAMAGE_POINT);
    utils::pin!(
        app,
        struck,
        (
            utils::alive(&app, wounded),
            utils::pool(&app, wounded, PoolId::HEALTH)
        ),
        (true, FixedU64::lit("5.2000000002"))
            => (false, FixedU64::ZERO)
    );

    // Dying, it takes nothing back on any tick of its dying phase.
    for tick in struck + 1..=utils::done_at(struck + 1, shared::FALLS_DYING_TICKS) {
        utils::run_until(&mut app, tick);
        assert_eq!(
            utils::pool(&app, wounded, PoolId::HEALTH),
            FixedU64::ZERO,
            "at tick {tick}"
        );
    }
}
