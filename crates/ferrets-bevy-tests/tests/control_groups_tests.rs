//! Control groups: assigning, appending, recalling, and pruning lost members.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::simulation::simulation_id::SimulationId;

//
// ─── Assigning and recalling ──────────────────────────────────────────────────
//

#[test]
fn assign_then_recall_restores_selection() {
    let (mut app, a, b) = two_grunts();

    // Both grunts are grouped, the selection narrowed to one, and the group
    // recalled over it, all in one frame: the selection is the group again.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select(a),
            utils::select_add(b),
            utils::assign_group(0),
            utils::select(a),
            utils::recall_group(0),
        ],
    );
    utils::pin!(
        app,
        landed,
        (utils::control_group(&app, 0, 0), utils::selection(&app, 0)),
        (vec![], vec![]) => (vec![a, b], vec![a, b])
    );
}

#[test]
fn append_group_adds_without_dropping_members() {
    let (mut app, a, b) = two_grunts();

    // One grunt is grouped, the other appended, and the group recalled.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select(a),
            utils::assign_group(1),
            utils::select(b),
            utils::append_group(1),
            utils::recall_group(1),
        ],
    );
    utils::pin!(
        app,
        landed,
        (utils::control_group(&app, 0, 1), utils::selection(&app, 0)),
        (vec![], vec![]) => (vec![a, b], vec![a, b])
    );
}

//
// ─── Members lost ─────────────────────────────────────────────────────────────
//

#[test]
fn recalled_group_excludes_destroyed_member() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement_with_health(&mut map, "peasant", 10, 10, 0, 10);
    utils::add_placement(&mut map, "grunt", 11, 12, 1);
    let mut app = utils::game(map, &[]);
    let survivor = utils::entity(&app, 0, "grunt");
    let victim = utils::entity(&app, 0, "peasant");
    let enemy = utils::entity(&app, 1, "grunt");

    let grouped = utils::send(
        &mut app,
        0,
        vec![
            utils::select(survivor),
            utils::select_add(victim),
            utils::assign_group(2),
        ],
    );
    utils::pin!(
        app,
        grouped,
        utils::control_group(&app, 0, 2),
        vec![] => vec![survivor, victim]
    );

    // Player 1's grunt steps up and fells the peasant, 10 to its 10
    // (measured): the group loses it the tick it falls.
    let attacked = utils::send(
        &mut app,
        1,
        vec![utils::select(enemy), utils::attack(victim, true)],
    );
    utils::pin!(
        app,
        attacked + 7,
        (utils::alive(&app, victim), utils::control_group(&app, 0, 2)),
        (true, vec![survivor, victim]) => (false, vec![survivor])
    );

    // With the rival grunt selected instead, recalling the group selects
    // what is left of it.
    let selected = utils::send(&mut app, 0, vec![utils::select(enemy)]);
    utils::pin!(
        app,
        selected,
        utils::selection(&app, 0),
        vec![survivor] => vec![enemy]
    );
    let recalled = utils::send(&mut app, 0, vec![utils::recall_group(2)]);
    utils::pin!(
        app,
        recalled,
        utils::selection(&app, 0),
        vec![enemy] => vec![survivor]
    );
}

#[test]
fn recalling_group_skips_fogged_member_but_keeps_it_grouped() {
    // Unarmed peasants, so nobody starts a fight: the rival three cells off
    // within the watcher's sight of four, and a second own peasant ten cells
    // down, too far to see the rival.
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "peasant", 3, 5, 0);
    utils::add_placement(&mut map, "peasant", 6, 5, 1);
    utils::add_placement(&mut map, "peasant", 3, 15, 0);
    let mut app = utils::game(map, &[]);
    let [own, other] = utils::entities_n(&app, 0, "peasant");
    let rival = utils::entity(&app, 1, "peasant");

    // Seen, the rival is grouped with the other own peasant.
    let grouped = utils::send(
        &mut app,
        0,
        vec![
            utils::select(rival),
            utils::select_add(other),
            utils::assign_group(3),
        ],
    );
    utils::pin!(
        app,
        grouped,
        utils::control_group(&app, 0, 3),
        vec![] => vec![rival, other]
    );

    // The watcher walks off, taking the sight with it. A grouped rival is a
    // bookmark, not a beacon: recalling the group once the fog swallowed the
    // rival selects only the other peasant, and the group keeps both.
    let walked = utils::send(
        &mut app,
        0,
        vec![utils::select(own), utils::move_to(25, 25, true)],
    );
    utils::run_until(&mut app, walked + 120);
    let recalled = utils::send(&mut app, 0, vec![utils::recall_group(3)]);
    utils::pin!(
        app,
        recalled,
        (utils::selection(&app, 0), utils::control_group(&app, 0, 3)),
        (vec![own], vec![rival, other]) => (vec![other], vec![rival, other])
    );
}

//
// ─── Nothing to recall ────────────────────────────────────────────────────────
//

#[test]
fn recalling_empty_group_keeps_selection() {
    let (mut app, a, _) = two_grunts();
    let selected = utils::send(&mut app, 0, vec![utils::select(a)]);
    utils::pin!(app, selected, utils::selection(&app, 0), vec![] => vec![a]);

    // Group 5 was never assigned; recalling it keeps the selection.
    let recalled = utils::send(&mut app, 0, vec![utils::recall_group(5)]);
    utils::pin!(app, recalled, utils::selection(&app, 0), vec![a] => vec![a]);
}

#[test]
fn out_of_range_group_command_is_ignored() {
    let (mut app, a, _) = two_grunts();
    let selected = utils::send(&mut app, 0, vec![utils::select(a)]);
    utils::pin!(app, selected, utils::selection(&app, 0), vec![] => vec![a]);

    // A group past the valid range can arrive over the wire: assigning and
    // recalling it is ignored rather than a panic.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::assign_group(200), utils::recall_group(200)],
    );
    utils::pin!(app, landed, utils::selection(&app, 0), vec![a] => vec![a]);
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Two of player 0's grunts side by side.
fn two_grunts() -> (App, SimulationId, SimulationId) {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement(&mut map, "grunt", 6, 5, 0);
    let app = utils::game(map, &[]);
    let [first, second] = utils::entities_n(&app, 0, "grunt");
    (app, first, second)
}
