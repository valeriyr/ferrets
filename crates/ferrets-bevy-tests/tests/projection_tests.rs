//! Projection: diagonal walk time under the cell model, body shapes under the continuous one.

mod utils;

use rstest::rstest;

use ferrets_bevy::{
    geometry::{cell_pos::CellPos, projection::Projection},
    simulation::movement_model::MovementModel,
};

//
// ─── Cell model ───────────────────────────────────────────────────────────────
//

// A grunt walks six cells on the diagonal at 0.3 cells a tick, as long as the
// projection prices the steps. Each tick is the one its anchor steps onto
// (8, 8) (measured).
#[rstest]
// A diagonal step priced as one cell.
#[case::isometric(Projection::Isometric, 21)]
// A diagonal step priced as √2 cells, so the walk takes longer.
#[case::orthogonal(Projection::Orthogonal, 27)]
fn diagonal_walk_takes_its_priced_time(#[case] projection: Projection, #[case] ticks: u32) {
    let mut map = utils::field_map_projected(32, 32, projection);
    utils::add_placement(&mut map, "grunt", 2, 2, 0);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");

    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::move_to(8, 8, true)],
    );
    utils::pin!(
        app,
        landed + ticks,
        utils::anchor(&app, grunt),
        CellPos::new(7, 7) => CellPos::new(8, 8)
    );
}

//
// ─── Continuous model ─────────────────────────────────────────────────────────
//

#[test]
fn orthogonal_bodies_separate_as_circles() {
    let mut map = utils::field_map_projected(32, 32, Projection::Orthogonal);
    map.set_movement_model(MovementModel::Continuous);
    utils::add_placement(&mut map, "grunt", 3, 5, 0);
    utils::add_placement(&mut map, "grunt", 7, 5, 0);
    let mut app = utils::game(map, &[]);
    let [west, east] = utils::entities_n(&app, 0, "grunt");

    // Both are sent to the same cell. They meet a body apart, a cell between
    // their middles, then drift an eighth each way to the idle spacing
    // (measured).
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select(west),
            utils::move_to(5, 5, true),
            utils::select(east),
            utils::move_to(5, 5, true),
        ],
    );
    utils::pin!(
        app,
        landed + 21,
        (utils::position(&app, west), utils::position(&app, east)),
        (utils::point("5", "5.5"), utils::point("6", "5.5"))
            => (utils::point("4.875", "5.5"), utils::point("6.125", "5.5"))
    );

    // And there they rest.
    utils::run_until(&mut app, landed + 300);
    assert_eq!(
        (utils::position(&app, west), utils::position(&app, east)),
        (utils::point("4.875", "5.5"), utils::point("6.125", "5.5"))
    );
}
