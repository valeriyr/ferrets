//! Local input: commands from the seat a node fields.

mod utils;

use bevy::prelude::App;
use rstest::rstest;

use ferrets_bevy::{
    content::research::ResearchId,
    input::PendingInput,
    simulation::{
        command::PlayerCommand, session::local_role::LocalRole, simulation_id::SimulationId,
    },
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

// A start and a cancel of iron weapons sent in one frame land in the order
// sent. The first case's stock equals the untouched one, so only the pair
// shows the frame landed in order.
#[rstest]
// The start pays 100 gold and 50 wood and the cancel gives them back: 230, 90.
#[case::start_then_cancel(|blacksmith, topic| vec![utils::research(blacksmith, topic), utils::cancel_research(blacksmith, topic)], [230, 90])]
// The cancel finds nothing in flight; the start is paid: 230 − 100, 90 − 50.
#[case::cancel_then_start(|blacksmith, topic| vec![utils::cancel_research(blacksmith, topic), utils::research(blacksmith, topic)], [130, 40])]
fn local_commands_in_one_frame_keep_their_order(
    #[case] frame: fn(SimulationId, ResearchId) -> Vec<PlayerCommand>,
    #[case] stock: [u32; 2],
) {
    let mut app = smithies();
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let blacksmith = utils::entity(&app, 0, "blacksmith");

    let landed = send_local(&mut app, frame(blacksmith, iron_weapons));
    utils::pin!(
        app,
        landed,
        utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
        [230, 90] => stock
    );
}

//
// ─── Idle ─────────────────────────────────────────────────────────────────────
//

#[test]
fn session_advances_on_ticks_without_local_input() {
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
fn sending_for_seat_this_node_fields_is_refused() {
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
