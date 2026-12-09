//! Research and requirements: a research pays at issue, is worked by its
//! hosting building, completes once per player, and lands its buff through the
//! ordinary stat fold; requirement lists gate production and research commands
//! against what currently stands and what has been researched; and a player's
//! cancel gives the price back where losing the researcher does not.

mod utils;

use bevy::prelude::App;
use ferrets_simulation::{
    command::PlayerCommand, player_research::PlayerResearch, simulation_id::SimulationId, spawn,
};

//
// ─── Research lifecycle ─────────────────────────────────────────────────────
//

#[test]
fn force_cancel_keeps_price_spent_and_frees_topic() {
    let mut app = utils::research_app();
    let (lab, lab_id) = utils::create_owned(&mut app, "lab", 10, 10, 0);
    utils::grant_gold(&mut app, 50);

    start_research(&mut app, lab_id, "smithing");
    utils::run_ticks(&mut app, utils::APPLY + 4);
    // 50 granted − 30 for smithing.
    assert_eq!(utils::gold(app.world()), 20);

    utils::force_cancel_orders(app.world_mut(), lab);
    utils::run_ticks(&mut app, 1);

    // Work taken away rather than called off pays nothing back, so the 30
    // stays spent and the progress is discarded.
    assert_eq!(utils::gold(app.world()), 20);
    assert!(!completed(&app, "smithing"));

    // The topic is free again: a fresh start runs to completion.
    utils::grant_gold(&mut app, 30);
    start_research(&mut app, lab_id, "smithing");
    utils::run_ticks(&mut app, utils::APPLY + 15);
    assert!(completed(&app, "smithing"));
    // 20 left + 30 granted − 30 for the second attempt.
    assert_eq!(utils::gold(app.world()), 20);
}

#[test]
fn completion_outside_order_path_refunds_running_order() {
    let mut app = utils::research_app();
    let (lab, lab_id) = utils::create_owned(&mut app, "lab", 10, 10, 0);
    utils::grant_gold(&mut app, 50);

    start_research(&mut app, lab_id, "smithing");
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert_eq!(utils::gold(app.world()), 20);

    // A completion landing outside the order path — a scenario script's grant.
    let smithing = utils::research_id(&app, "smithing");
    app.world_mut()
        .resource_mut::<PlayerResearch>()
        .mark_completed(0, smithing);
    utils::run_ticks(&mut app, 2);

    // The running order has nothing left to work toward: it finishes and the
    // payment comes back rather than being silently consumed.
    assert_eq!(utils::gold(app.world()), 50);
    assert!(utils::order_queue_is_empty(app.world_mut(), lab));
}

//
// ─── Requirements ───────────────────────────────────────────────────────────
//

#[test]
fn research_requirement_gates_research() {
    let mut app = utils::research_app();
    let (_, lab_id) = utils::create_owned(&mut app, "lab", 10, 10, 0);
    utils::grant_gold(&mut app, 100);

    // Tactics requires smithing: refused outright, nothing paid.
    start_research(&mut app, lab_id, "tactics");
    utils::run_ticks(&mut app, utils::APPLY + 15);
    assert!(!completed(&app, "tactics"));
    assert_eq!(utils::gold(app.world()), 100);

    start_research(&mut app, lab_id, "smithing");
    utils::run_ticks(&mut app, utils::APPLY + 15);
    assert!(completed(&app, "smithing"));

    start_research(&mut app, lab_id, "tactics");
    utils::run_ticks(&mut app, utils::APPLY + 15);
    assert!(completed(&app, "tactics"));
    assert_eq!(utils::gold(app.world()), 50);
}

#[test]
fn tag_requirement_follows_standing_provider() {
    let mut app = utils::research_app();
    let (_, guardhouse_id) = utils::create_owned(&mut app, "guardhouse", 20, 20, 0);
    utils::grant_gold(&mut app, 100);

    // The knight needs a "workshop" tag on something standing: nothing does.
    utils::train_entity(&mut app, guardhouse_id, "knight");
    utils::run_ticks(&mut app, utils::APPLY + 10);
    assert_eq!(utils::count_of_type(app.world_mut(), "knight"), 0);
    assert_eq!(utils::gold(app.world()), 100);

    // A tagged building satisfies it...
    let (lab, _) = utils::create_owned(&mut app, "lab", 10, 10, 0);
    utils::train_entity(&mut app, guardhouse_id, "knight");
    utils::run_ticks(&mut app, utils::APPLY + 10);
    assert_eq!(utils::count_of_type(app.world_mut(), "knight"), 1);
    assert_eq!(utils::gold(app.world()), 90);

    // ...and its loss re-derives to refused, with no bookkeeping in between.
    spawn::destroy_entity(app.world_mut(), lab);
    utils::train_entity(&mut app, guardhouse_id, "knight");
    utils::run_ticks(&mut app, utils::APPLY + 10);
    assert_eq!(utils::count_of_type(app.world_mut(), "knight"), 1);
    assert_eq!(utils::gold(app.world()), 90);
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// Orders `researcher` to start the named research.
fn start_research(app: &mut App, researcher: SimulationId, name: &str) {
    let research = utils::research_id(app, name);
    utils::push_command(
        app,
        PlayerCommand::StartResearch {
            researcher,
            research,
        },
    );
}

/// Whether player 0 has completed the named research.
fn completed(app: &App, name: &str) -> bool {
    let research = utils::research_id(app, name);
    app.world()
        .resource::<PlayerResearch>()
        .is_completed(0, research)
}
