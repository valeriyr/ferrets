//! Local input: the seat a node fields sends through the local frame source and lands as a delivered seat's frame does.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::{
    input::PendingInput,
    simulation::{command::PlayerCommand, session::local_role::LocalRole},
};

//
// ─── Landing ──────────────────────────────────────────────────────────────────
//

#[test]
fn local_and_delivered_commands_land_on_same_tick() {
    let mut app = smithies();
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let local_blacksmith = utils::entity(&app, 0, "blacksmith");
    let remote_blacksmith = utils::entity(&app, 1, "blacksmith");

    // Both seats order iron weapons on the same tick, one through the local
    // frame source, one as the network delivers it.
    let landed = send_local(
        &mut app,
        vec![utils::research(local_blacksmith, iron_weapons)],
    );
    utils::send(
        &mut app,
        1,
        vec![utils::research(remote_blacksmith, iron_weapons)],
    );

    utils::pin!(
        app,
        landed,
        (
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::stocks(&app, 1, utils::GOLD_AND_WOOD)
        ),
        ([230, 90], [150, 50]) => ([130, 40], [50, 0])
    );
}

#[test]
fn local_commands_sent_on_successive_ticks_land_on_successive_ticks() {
    let mut app = smithies();
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let vitality_drill = utils::research_id(&app, "vitality_drill");
    let blacksmith = utils::entity(&app, 0, "blacksmith");

    let first = send_local(&mut app, vec![utils::research(blacksmith, iron_weapons)]);
    utils::step(&mut app);
    let second = send_local(&mut app, vec![utils::research(blacksmith, vitality_drill)]);

    // Iron weapons is paid on the first landing, vitality drill on the
    // second, each on its own tick.
    utils::pin!(app, first, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [230, 90] => [130, 40]);
    utils::pin!(app, second, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [130, 40] => [50, 0]);
}

#[test]
fn local_commands_in_one_frame_keep_their_order() {
    for order in ["start then cancel", "cancel then start"] {
        let mut app = smithies();
        let iron_weapons = utils::research_id(&app, "iron_weapons");
        let blacksmith = utils::entity(&app, 0, "blacksmith");
        let (commands, stock) = match order {
            // Paid 100 gold and 50 wood, then given back: 230, 90.
            "start then cancel" => (
                vec![
                    utils::research(blacksmith, iron_weapons),
                    utils::cancel_research(blacksmith, iron_weapons),
                ],
                [230, 90],
            ),
            // The cancel finds nothing in flight; the start is paid: 230 − 100,
            // 90 − 50.
            "cancel then start" => (
                vec![
                    utils::cancel_research(blacksmith, iron_weapons),
                    utils::research(blacksmith, iron_weapons),
                ],
                [130, 40],
            ),
            _ => unreachable!("the two orders above"),
        };
        // The first order's stock equals the untouched one, so only the pair
        // shows the frame landed in order.
        let landed = send_local(&mut app, commands);
        utils::pin!(
            app,
            landed,
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            [230, 90] => stock,
            "{order}"
        );
    }
}

//
// ─── Idle ─────────────────────────────────────────────────────────────────────
//

#[test]
fn local_seat_idles_on_ticks_without_input() {
    let mut app = smithies();
    // Nothing is sent: the local source records an empty frame for player 0
    // on each tick, so the session runs every one of them.
    utils::run_until(&mut app, 50);
    assert_eq!(utils::tick(&app), 50);
}

//
// ─── Contract ─────────────────────────────────────────────────────────────────
//

#[test]
#[should_panic(
    expected = "player 0 is the seat this node fields: its input goes through the local frame source"
)]
fn delivered_frame_refused_for_seat_node_fields() {
    let mut app = smithies();
    // Checks the test utility, not the engine: `utils::send` stands in for the
    // network and refuses the seat this node fields itself.
    utils::send(&mut app, 0, vec![PlayerCommand::Stop]);
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// A game fielding player 0 with one blacksmith, 230 gold and 90 wood, beside
/// player 1 with one blacksmith, 150 gold and 50 wood.
fn smithies() -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "blacksmith", 10, 10, 0);
    utils::add_placement(&mut map, "blacksmith", 20, 20, 1);
    utils::game_with_role(
        map,
        &[
            (0, "gold", 230),
            (0, "wood", 90),
            (1, "gold", 150),
            (1, "wood", 50),
        ],
        LocalRole::Player(0),
    )
}

/// Queues `commands` on this node's own seat for its local frame source,
/// returning the session tick by which they have landed.
fn send_local(app: &mut App, commands: Vec<PlayerCommand>) -> u32 {
    for command in commands {
        app.world_mut().resource_mut::<PendingInput>().push(command);
    }
    utils::landing_tick(app)
}
