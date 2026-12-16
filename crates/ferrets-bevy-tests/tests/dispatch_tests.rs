//! Send-to dispatch: the order one click on a body resolves into.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::{
    geometry::cell_pos::CellPos,
    simulation::{
        order::{AttackTarget, BuildTask, MoveGoal, Order},
        simulation_id::SimulationId,
    },
};

use utils::shared;

//
// ─── Hostiles and fallbacks ───────────────────────────────────────────────────
//

#[test]
fn send_to_entity_attacks_hostiles() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement(&mut map, "peasant", 6, 5, 1);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let peasant = utils::entity(&app, 1, "peasant");

    // A rival resolves to an attack the tick the click lands.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::send_to(peasant, true)],
    );
    utils::pin!(
        app,
        landed,
        (utils::order_queue(&app, grunt), utils::attacking(&app, grunt)),
        (vec![], false)
            => (
                vec![Order::Attack {
                    target: AttackTarget::Entity(peasant),
                    leash: None,
                }],
                true
            )
    );
}

#[test]
fn send_to_entity_follows_hostile_its_weapon_cannot_reach() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement(&mut map, "zeppelin", 6, 5, 1);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let zeppelin = utils::entity(&app, 1, "zeppelin");

    // The grunt's axe reaches nothing in the air, so a rival zeppelin
    // resolves to a follow.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::send_to(zeppelin, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::order_queue(&app, grunt),
        vec![] => vec![Order::Follow { target: zeppelin }]
    );
}

#[test]
fn send_to_entity_follows_non_hostile() {
    let (mut app, follower, leader) = two_grunts();

    // Only a hostile is attacked: an own grunt resolves to a follow.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(follower), utils::send_to(leader, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::order_queue(&app, follower),
        vec![] => vec![Order::Follow { target: leader }]
    );
}

#[test]
fn send_to_entity_falls_through_to_follow_for_uncarryable_kinds() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "ghoul", 9, 5, 0);
    utils::add_neutral(&mut map, "gold_mine", 10, 5, 10);
    let mut app = utils::game(map, &[]);
    let ghoul = utils::entity(&app, 0, "ghoul");
    let mine = utils::neutral(&app, "gold_mine");

    // A ghoul carries only wood, so the gold mine beside it resolves to a
    // follow, not a harvest.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(ghoul), utils::send_to(mine, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::order_queue(&app, ghoul),
        vec![] => vec![Order::Follow { target: mine }]
    );
}

//
// ─── Sources ──────────────────────────────────────────────────────────────────
//

#[test]
fn send_to_entity_harvests_carryable_source() {
    let mut map = utils::field_map(32, 32);
    utils::add_neutral(&mut map, "tree", 6, 5, 50);
    utils::add_placement(&mut map, "peasant", 5, 5, 0);
    let mut app = utils::game(map, &[]);
    let peasant = utils::entity(&app, 0, "peasant");
    let tree = utils::neutral(&app, "tree");

    // A source the unit carries from resolves to a harvest, the first order
    // a click tries.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::send_to(tree, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::order_queue(&app, peasant),
        vec![] => vec![Order::Harvest { target: tree }]
    );
}

//
// ─── Buildings ────────────────────────────────────────────────────────────────
//

#[test]
fn send_to_entity_joins_crew_raising_own_site() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    utils::add_placement(&mut map, "peasant", 12, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 500), (0, "wood", 500)]);
    let [builder, helper] = utils::entities_n(&app, 0, "peasant");

    // The builder founds a farm beside itself the tick its order lands.
    let founded = utils::send(
        &mut app,
        0,
        vec![utils::build(builder, "farm", 10, 10, true)],
    );
    utils::pin!(app, founded, utils::entities(&app, 0, "farm").len(), 0 => 1);
    let site = utils::entity(&app, 0, "farm");

    // An own site still rising resolves to joining its crew.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(helper), utils::send_to(site, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::order_queue(&app, helper),
        vec![] => vec![Order::Build { task: BuildTask::join(site) }]
    );
}

#[test]
fn send_to_entity_does_not_join_rival_rising_site() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "peasant", 9, 10, 1);
    utils::add_placement(&mut map, "peasant", 13, 10, 0);
    let mut app = utils::game(map, &[(1, "gold", 500), (1, "wood", 500)]);
    let builder = utils::entity(&app, 1, "peasant");
    let peasant = utils::entity(&app, 0, "peasant");

    // The rival founds a farm beside its builder.
    let founded = utils::send(
        &mut app,
        1,
        vec![utils::build(builder, "farm", 10, 10, true)],
    );
    utils::pin!(app, founded, utils::entities(&app, 1, "farm").len(), 0 => 1);
    let site = utils::entity(&app, 1, "farm");

    // A rival's site is not a crew to join, and the peasant has no weapon
    // to attack it with: it resolves to a follow, a walk up to the site
    // queued ahead of it.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::send_to(site, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::order_queue(&app, peasant),
        vec![] => vec![
            Order::Move {
                goal: MoveGoal::Within {
                    rect: utils::footprint(&app, site),
                    range: 1,
                },
            },
            Order::Follow { target: site },
        ]
    );
}

#[test]
fn send_to_entity_resolves_repair_for_damaged_friendly() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "town_hall", 10, 10, 0, 760);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let hall = utils::entity(&app, 0, "town_hall");
    let peasant = utils::entity(&app, 0, "peasant");

    // The same click that would bank a load or fell a rival mends a damaged
    // own building: the peasant takes a repair the tick the click lands.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::send_to(hall, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::order_queue(&app, peasant),
        vec![] => vec![Order::Repair { target: hall }]
    );
}

#[test]
fn send_to_entity_boards_transport_with_room() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "bunker", 10, 10, 0);
    utils::add_placement(&mut map, "archer", 7, 10, 0);
    let mut app = utils::game(map, &[]);
    let bunker = utils::entity(&app, 0, "bunker");
    let archer = utils::entity(&app, 0, "archer");

    // A bunker with room resolves to boarding. The archer starts two cells
    // off, since one beside the door steps in the tick the order lands, so
    // the click queues the walk to the door ahead of the board.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(archer), utils::send_to(bunker, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::order_queue(&app, archer),
        vec![] => vec![
            Order::Move {
                goal: MoveGoal::Within {
                    rect: utils::footprint(&app, bunker),
                    range: 1,
                },
            },
            Order::Board { target: bunker },
        ]
    );
}

#[test]
fn damaged_transport_is_mended_not_boarded() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "bunker", 10, 10, 0, 300);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 500)]);
    let bunker = utils::entity(&app, 0, "bunker");
    let peasant = utils::entity(&app, 0, "peasant");

    // The peasant fits in the bunker, but mending comes before boarding.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::send_to(bunker, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::order_queue(&app, peasant),
        vec![] => vec![Order::Repair { target: bunker }]
    );
}

#[test]
fn loaded_carrier_sent_to_damaged_storage_resolves_to_delivery() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "town_hall", 10, 10, 0, 760);
    utils::add_neutral(&mut map, "tree", 14, 10, 50);
    utils::add_placement(&mut map, "peasant", 14, 11, 0);
    let mut app = utils::game(map, &[]);
    let hall = utils::entity(&app, 0, "town_hall");
    let peasant = utils::entity(&app, 0, "peasant");
    let tree = utils::neutral(&app, "tree");

    // The peasant chops a load beside the tree, sets off for the hall and is
    // stopped a step from it; it comes to rest as its crossing ends, two ticks
    // after the stop lands (measured), the load still in hand.
    let chopping = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::send_to(tree, true)],
    );
    utils::run_until(
        &mut app,
        utils::done_at(chopping, shared::WORKER_GATHER_TICKS),
    );
    let stopped = utils::send(&mut app, 0, vec![utils::stop()]);
    utils::run_until(&mut app, stopped + 2);
    assert_eq!(
        (
            utils::order_queue(&app, peasant),
            utils::anchor(&app, peasant),
            utils::load(&app, peasant)
        ),
        (vec![], CellPos::new(13, 11), Some(("wood".to_string(), 5)))
    );

    // Sent to the damaged hall, it resolves to a harvest's delivery there:
    // delivery outranks mending, so the click is no repair.
    let sent = utils::send(&mut app, 0, vec![utils::send_to(hall, true)]);
    utils::pin!(
        app,
        sent,
        utils::order_queue(&app, peasant),
        vec![] => vec![Order::Harvest { target: hall }]
    );
}

//
// ─── The click ────────────────────────────────────────────────────────────────
//

#[test]
fn send_to_entity_ignores_target_hidden_in_fog() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 2, 2, 0);
    utils::add_placement(&mut map, "grunt", 29, 29, 1);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let rival = utils::entity(&app, 1, "grunt");

    // The rival stands far out of the grunt's sight. The grunt is sent off on
    // a walk, and the player clicks the rival in the same frame: a click on
    // what the player cannot see is refused, the walk kept, not flushed for an
    // order that would end at once.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select(grunt),
            utils::move_to(2, 10, true),
            utils::send_to(rival, true),
        ],
    );
    utils::pin!(
        app,
        landed,
        utils::order_queue(&app, grunt),
        vec![] => vec![utils::move_order(2, 10)]
    );
}

#[test]
fn selected_target_takes_no_order_from_click() {
    let (mut app, follower, leader) = two_grunts();

    // Both grunts are selected and one is clicked: the other follows it, and
    // the clicked one is left out of its own order.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select_all(vec![follower, leader]),
            utils::send_to(leader, true),
        ],
    );
    utils::pin!(
        app,
        landed,
        (utils::order_queue(&app, follower), utils::order_queue(&app, leader)),
        (vec![], vec![]) => (vec![Order::Follow { target: leader }], vec![])
    );
}

#[test]
fn selected_body_that_fits_no_order_is_left_idle() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "farm", 10, 10, 0);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement(&mut map, "grunt", 6, 5, 0);
    let mut app = utils::game(map, &[]);
    let farm = utils::entity(&app, 0, "farm");
    let [follower, leader] = utils::entities_n(&app, 0, "grunt");

    // A farm can start none of the orders a click tries, not even a follow:
    // it is left idle while the grunt beside it in the selection follows.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select_all(vec![farm, follower]),
            utils::send_to(leader, true),
        ],
    );
    utils::pin!(
        app,
        landed,
        (utils::order_queue(&app, follower), utils::order_queue(&app, farm)),
        (vec![], vec![]) => (vec![Order::Follow { target: leader }], vec![])
    );
}

#[test]
fn unflushed_click_queues_behind_current_orders() {
    let (mut app, follower, leader) = two_grunts();

    // The grunt is sent off on a walk; a click that does not flush queues
    // its follow behind the walk instead of replacing it.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select(follower),
            utils::move_to(25, 25, true),
            utils::send_to(leader, false),
        ],
    );
    utils::pin!(
        app,
        landed,
        utils::order_queue(&app, follower),
        vec![] => vec![utils::move_order(25, 25), Order::Follow { target: leader }]
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Two own grunts side by side, at (5, 5) and (6, 5).
fn two_grunts() -> (App, SimulationId, SimulationId) {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement(&mut map, "grunt", 6, 5, 0);
    let app = utils::game(map, &[]);
    let [first, second] = utils::entities_n(&app, 0, "grunt");
    (app, first, second)
}
