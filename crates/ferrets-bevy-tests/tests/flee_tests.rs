//! Flee: idle fleeing-stance bodies run from what damages them, never over a command.

mod utils;

use rstest::rstest;

use ferrets_bevy::{
    content::pool_def::PoolId,
    geometry::cell_pos::CellPos,
    math::FixedU64,
    simulation::{components::stance::Stance, movement_model::MovementModel},
};

use utils::{human, shared};

//
// ─── Command over fear ────────────────────────────────────────────────────────
//

#[test]
fn commanded_worker_keeps_harvesting_under_fire() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "town_hall", 10, 10, 0);
    utils::add_neutral(&mut map, "tree", 14, 10, 100);
    utils::add_placement(&mut map, "peasant", 13, 11, 0);
    utils::add_placement(&mut map, "archer", 17, 11, 1);
    let mut app = utils::game(map, &[]);
    let peasant = utils::entity(&app, 0, "peasant");
    let tree = utils::neutral(&app, "tree");
    let archer = utils::entity(&app, 1, "archer");

    // The peasant, unarmed and so fleeing by default, is sent to chop the
    // tree beside the hall; the rival archer, four cells off, holds its fire.
    let held = utils::send(
        &mut app,
        1,
        vec![utils::select(archer), utils::set_stance(Stance::HoldFire)],
    );
    let sent = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::send_to(tree, true)],
    );
    utils::pin!(
        app,
        held,
        utils::stance(&app, archer),
        Some(Stance::Defend) => Some(Stance::HoldFire)
    );
    assert_eq!(utils::stance(&app, peasant), Some(Stance::Flee));

    // Standing between the tree and the hall, it chops a load and banks it
    // the tick after (measured): one load a trip.
    let trip = shared::WORKER_GATHER_TICKS + 1;
    utils::pin!(
        app,
        utils::done_at(sent, trip),
        utils::stock(&app, 0, "wood"),
        0 => 5
    );

    // Told to, the archer fires one arrow on its damage point, which lands a
    // flight later, and is stopped.
    let shot = utils::send(&mut app, 1, vec![utils::attack(peasant, true)]);
    utils::pin!(
        app,
        utils::done_at(shot, human::ARCHER_DAMAGE_POINT) + ARROW_FLIGHT_TICKS_OVER_4_CELLS,
        utils::pool(&app, peasant, PoolId::HEALTH),
        FixedU64::from_num(30) => FixedU64::from_num(24)
    );
    utils::send(&mut app, 1, vec![utils::stop()]);

    // Commanded outranks scared: the peasant keeps chopping and banking where
    // a fled one would have banked nothing more.
    utils::pin!(
        app,
        utils::done_at(sent, 2 * trip),
        utils::stock(&app, 0, "wood"),
        5 => 10
    );
    utils::pin!(
        app,
        utils::done_at(sent, 3 * trip),
        utils::stock(&app, 0, "wood"),
        10 => 15
    );
    assert_eq!(
        (
            utils::order_queue(&app, peasant),
            utils::anchor(&app, peasant),
            utils::pool(&app, peasant, PoolId::HEALTH)
        ),
        (
            vec![utils::harvest_order(tree)],
            CellPos::new(13, 11),
            FixedU64::from_num(24)
        )
    );
}

//
// ─── Running ──────────────────────────────────────────────────────────────────
//

#[test]
fn soldier_in_flee_stance_runs_instead_of_fighting_back() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 10, 10, 0);
    utils::add_placement(&mut map, "grunt", 13, 10, 1);
    let mut app = utils::game(map, &[]);
    let runner = utils::entity(&app, 0, "grunt");
    let rival = utils::entity(&app, 1, "grunt");

    // Player 0's grunt is set to flee; the rival closes on its own and lands
    // a blow, 10 less its 3 armor, the regen of the tick on top (measured).
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(runner), utils::set_stance(Stance::Flee)],
    );
    utils::pin!(
        app,
        landed,
        utils::stance(&app, runner),
        Some(Stance::Defend) => Some(Stance::Flee)
    );
    utils::pin!(
        app,
        landed + 15,
        utils::pool(&app, runner, PoolId::HEALTH),
        FixedU64::from_num(60) => FixedU64::lit("53.05")
    );

    // The tick after, it runs: six cells away on each axis from the rival
    // coming from the east, down and to the west, to (4, 16) (measured).
    utils::pin!(
        app,
        landed + 16,
        utils::order_queue(&app, runner),
        vec![] => vec![utils::move_order_to(utils::point("4.5", "16.5"))]
    );
    utils::pin!(
        app,
        landed + 37,
        utils::anchor(&app, runner),
        CellPos::new(5, 15) => CellPos::new(4, 16)
    );

    // It never struck back.
    assert_eq!(
        utils::pool(&app, rival, PoolId::HEALTH),
        FixedU64::from_num(60)
    );
}

#[test]
fn runner_shot_from_inside_holder_flees_from_holder() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "bunker", 10, 10, 0);
    utils::add_placement(&mut map, "archer", 10, 7, 0);
    // A rival peasant, unarmed and so fleeing, in the garrison's reach, one
    // row above the bunker's top, the row the archer boards by.
    utils::add_placement(&mut map, "peasant", 15, 9, 1);
    let mut app = utils::game(map, &[]);
    let bunker = utils::entity(&app, 0, "bunker");
    let archer = utils::entity(&app, 0, "archer");
    let runner = utils::entity(&app, 1, "peasant");

    let boarded = utils::send(
        &mut app,
        0,
        vec![utils::select(archer), utils::board(bunker, true)],
    );
    utils::pin!(
        app,
        boarded + 9,
        utils::passengers(&app, bunker),
        vec![] => vec![archer]
    );

    // The garrison shoots it (measured), and the shot comes from where the
    // bunker is, its middle (11, 11): the peasant flees six cells away on each
    // axis, east and north, to (21, 3). From the cell the archer boarded by,
    // above the bunker, it would flee south instead.
    utils::pin!(
        app,
        boarded + 19,
        utils::pool(&app, runner, PoolId::HEALTH),
        FixedU64::from_num(30) => FixedU64::from_num(24)
    );
    utils::pin!(
        app,
        boarded + 20,
        utils::order_queue(&app, runner),
        vec![] => vec![utils::move_order_to(utils::point("21.5", "3.5"))]
    );
    utils::pin!(
        app,
        boarded + 41,
        utils::anchor(&app, runner),
        CellPos::new(20, 4) => CellPos::new(21, 3)
    );
}

//
// ─── Wide bodies ──────────────────────────────────────────────────────────────
//

// The war wagon covers its anchor and the three cells east and south of it.
// Hit from the rival grunt that walks up from the west, under the continuous
// model, it runs six cells away on each axis and stands at the middle of its
// 2×2, anchor + (1, 1). The grunt's walk up to its first blow is measured.
#[rstest]
// Anchored at (10, 10), it runs to the anchor (16, 16), its middle (17, 17).
#[case::onto_its_cells(10, 4, 20, ("17", "17"))]
// Anchored at (28, 10) on the 32-wide map, x would run to min(28 + 6, 31) =
// 31, but a 2×2 at (31, 16) would cover column 32, so it is held on the map
// at the anchor (32 − 2, 16) = (30, 16), its middle (31, 17).
#[case::onto_map_at_far_edge(28, 20, 26, ("31", "17"))]
fn wide_body_flees_to_where_its_whole_footprint_fits(
    #[case] wagon_x: u32,
    #[case] grunt_x: u32,
    #[case] walk: u32,
    #[case] middle: (&str, &str),
) {
    let mut map = utils::field_map(32, 32);
    map.set_movement_model(MovementModel::Continuous);
    utils::add_placement(&mut map, "war_wagon", wagon_x, 10, 0);
    utils::add_placement(&mut map, "grunt", grunt_x, 10, 1);
    let mut app = utils::game(map, &[]);
    let wagon = utils::entity(&app, 0, "war_wagon");
    let grunt = utils::entity(&app, 1, "grunt");

    let set = utils::send(
        &mut app,
        0,
        vec![utils::select(wagon), utils::set_stance(Stance::Flee)],
    );
    utils::pin!(
        app,
        set,
        utils::stance(&app, wagon),
        Some(Stance::Defend) => Some(Stance::Flee)
    );

    let attacked = utils::send(
        &mut app,
        1,
        vec![utils::select(grunt), utils::attack(wagon, true)],
    );
    let hit = attacked + walk;
    utils::pin!(
        app,
        hit,
        utils::pool(&app, wagon, PoolId::HEALTH),
        FixedU64::from_num(90) => FixedU64::from_num(82)
    );

    // It takes flight the tick after the blow.
    utils::pin!(
        app,
        hit + 1,
        utils::order_queue(&app, wagon),
        vec![] => vec![utils::move_order_to(utils::point(middle.0, middle.1))]
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Ticks an arrow takes over the 4 cells from the archer to the peasant,
/// middle to middle: 4 ÷ 1.0 a tick.
const ARROW_FLIGHT_TICKS_OVER_4_CELLS: u32 = 4;
