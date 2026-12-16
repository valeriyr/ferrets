//! Follow: a body sent to a friendly keeps within a cell of it, wherever it walks.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::{geometry::cell_pos::CellPos, simulation::order::Order};

//
// ─── Following ────────────────────────────────────────────────────────────────
//

#[test]
fn follow_tracks_moving_target() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement(&mut map, "grunt", 8, 5, 0);
    let mut app = utils::game(map, &[]);
    let [follower, leader] = utils::entities_n(&app, 0, "grunt");

    // Sent to a friendly grunt it can neither attack, mend nor harvest, the
    // follower takes up a follow the tick the order lands.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(follower), utils::send_to(leader, true)],
    );
    let follows =
        |app: &App| utils::order_queue(app, follower).contains(&Order::Follow { target: leader });
    utils::pin!(app, landed, follows(&app), false => true);

    // It closes to the cell beside the leader (measured).
    utils::pin!(
        app,
        landed + 6,
        utils::anchor(&app, follower),
        CellPos::new(6, 4) => CellPos::new(7, 4)
    );

    // The leader walks off; once it stands, the follower comes up beside it
    // again (measured) and is still following.
    let moved = utils::send(
        &mut app,
        0,
        vec![utils::select(leader), utils::move_to(14, 9, true)],
    );
    utils::pin!(
        app,
        moved + 21,
        utils::anchor(&app, leader),
        CellPos::new(13, 8) => CellPos::new(14, 9)
    );
    utils::pin!(
        app,
        moved + 30,
        utils::anchor(&app, follower),
        CellPos::new(12, 8) => CellPos::new(13, 8)
    );
    utils::run_until(&mut app, moved + 60);
    assert!(follows(&app));
    assert_eq!(utils::anchor(&app, follower), CellPos::new(13, 8));
}
