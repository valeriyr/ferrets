//! Guard: escorting a ward, engaging what threatens it, letting it go, and who may guard whom.

mod utils;

use ferrets_bevy::{
    content::pool::PoolInitial,
    geometry::cell_pos::CellPos,
    simulation::{
        command::SkillTarget,
        order::{AttackTarget, MoveGoal, Order},
    },
};

use utils::swarm;

//
// ─── Escorting ────────────────────────────────────────────────────────────────
//

#[test]
fn guard_follows_moving_ward() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 10, 0);
    utils::add_placement(&mut map, "peasant", 6, 10, 0);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let peasant = utils::entity(&app, 0, "peasant");

    // The grunt takes up the guard as the peasant sets off across the map.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select(grunt),
            utils::guard(peasant, true),
            utils::select(peasant),
            utils::move_to(20, 18, true),
        ],
    );
    utils::pin!(app, landed, utils::guarding(&app, grunt), false => true);

    // The peasant arrives, and the grunt trails it in on the tick measured,
    // coming to stand two cells off, still guarding.
    utils::pin!(
        app,
        landed + 53,
        utils::anchor(&app, peasant),
        CellPos::new(19, 17) => CellPos::new(20, 18)
    );
    utils::pin!(
        app,
        landed + 66,
        utils::anchor(&app, grunt),
        CellPos::new(17, 15) => CellPos::new(18, 16)
    );
    utils::run_until(&mut app, landed + 100);
    assert_eq!(
        (utils::anchor(&app, grunt), utils::guarding(&app, grunt)),
        (CellPos::new(18, 16), true)
    );
}

#[test]
fn guard_of_building_holds_station() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 3, 10, 0);
    utils::add_placement(&mut map, "pig_farm", 10, 10, 0);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let farm = utils::entity(&app, 0, "pig_farm");

    // Sent to guard the farm seven cells off, the grunt walks up and takes
    // station two cells short of it on the tick measured, and holds it.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::guard(farm, true)],
    );
    utils::pin!(
        app,
        landed + 18,
        utils::anchor(&app, grunt),
        CellPos::new(7, 10) => CellPos::new(8, 10)
    );
    utils::run_until(&mut app, landed + 100);
    assert_eq!(
        (utils::anchor(&app, grunt), utils::guarding(&app, grunt)),
        (CellPos::new(8, 10), true)
    );
}

//
// ─── Engagement ───────────────────────────────────────────────────────────────
//

#[test]
fn guard_engages_attacker_threatening_ward() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 8, 10, 0);
    utils::add_placement(&mut map, "pig_farm", 10, 10, 0);
    utils::add_placement(&mut map, "grunt", 16, 10, 1);
    let mut app = utils::game(map, &[]);
    let guard = utils::entity(&app, 0, "grunt");
    let farm = utils::entity(&app, 0, "pig_farm");
    let rival = utils::entity(&app, 1, "grunt");

    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(guard), utils::guard(farm, true)],
    );
    utils::pin!(app, landed, utils::guarding(&app, guard), false => true);

    // Player 1's grunt sets off to raze the farm. The guard answers for it as
    // it comes near (measured), fells it, and goes back to guarding.
    let attacked = utils::send(
        &mut app,
        1,
        vec![utils::select(rival), utils::attack(farm, true)],
    );
    utils::pin!(app, attacked + 11, utils::attacking(&app, guard), false => true);
    utils::pin!(app, attacked + 78, utils::alive(&app, rival), true => false);
    utils::pin!(
        app,
        attacked + 79,
        (utils::attacking(&app, guard), utils::guarding(&app, guard)),
        (true, true) => (false, true)
    );
}

//
// ─── Ending ───────────────────────────────────────────────────────────────────
//

#[test]
fn guard_finishes_when_ward_dies() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 10, 0);
    utils::add_placement(&mut map, "hatchling", 6, 10, 0);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let hatchling = utils::entity(&app, 0, "hatchling");

    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::guard(hatchling, true)],
    );
    utils::pin!(app, landed, utils::guarding(&app, grunt), false => true);

    // The hatchling's life runs out; the tick after, the guard is over.
    utils::pin!(
        app,
        swarm::HATCHLING_LIFETIME_TICKS + 1,
        utils::guarding(&app, grunt),
        true => false
    );
}

#[test]
fn guard_finishes_when_ward_changes_hands_to_enemy() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 10, 0);
    utils::add_placement(&mut map, "mortar", 6, 10, 0);
    utils::add_placement_with_pools(
        &mut map,
        "binder",
        12,
        10,
        1,
        &[("energy", PoolInitial::Full)],
    );
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let mortar = utils::entity(&app, 0, "mortar");
    let binder = utils::entity(&app, 1, "binder");
    let domination = utils::skill_id(&app, "domination");

    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::guard(mortar, true)],
    );
    utils::pin!(app, landed, utils::guarding(&app, grunt), false => true);

    // Player 1 takes the mortar: the tick after, the guard is over, and the
    // tick after that the grunt turns on what is now a rival's.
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
    utils::pin!(app, cast + 1, utils::guarding(&app, grunt), true => false);
    utils::pin!(app, cast + 2, utils::attacking(&app, grunt), false => true);
}

//
// ─── Who guards whom ──────────────────────────────────────────────────────────
//

#[test]
fn guard_on_hostile_ward_is_refused() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 10, 0);
    // Within the grunt's sight, so the click reaches the guard's own check,
    // and outside its acquire range, so nobody starts a fight.
    utils::add_placement(&mut map, "peasant", 12, 10, 1);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let rival = utils::entity(&app, 1, "peasant");

    // The grunt is sent off on a walk.
    let walked = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::move_to(5, 25, true)],
    );
    utils::pin!(
        app,
        walked,
        utils::order_queue(&app, grunt),
        vec![] => vec![utils::move_order(5, 25)]
    );

    // A hostile ward would just be the guard's own scan target: the order is
    // refused outright, and the walk is not flushed for it.
    let refused = utils::send(&mut app, 0, vec![utils::guard(rival, true)]);
    utils::pin!(
        app,
        refused,
        utils::order_queue(&app, grunt),
        vec![utils::move_order(5, 25)] => vec![utils::move_order(5, 25)]
    );
}

#[test]
fn guard_by_body_that_cannot_walk_is_refused() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "guard_tower", 10, 10, 0);
    utils::add_placement(&mut map, "peon", 8, 10, 0);
    utils::add_placement(&mut map, "great_hall", 14, 10, 1);
    let mut app = utils::game(map, &[]);
    let tower = utils::entity(&app, 0, "guard_tower");
    let peon = utils::entity(&app, 0, "peon");
    let hall = utils::entity(&app, 1, "great_hall");

    // The tower is set on a rival hall in its reach.
    let set = utils::send(
        &mut app,
        0,
        vec![utils::select(tower), utils::attack(hall, true)],
    );
    let attack = Order::Attack {
        target: AttackTarget::Entity(hall),
        leash: None,
    };
    utils::pin!(
        app,
        set,
        utils::order_queue(&app, tower),
        vec![] => vec![attack.clone()]
    );

    // A guard must walk after its ward: the tower is refused, and its attack
    // is not flushed for the order.
    let refused = utils::send(&mut app, 0, vec![utils::guard(peon, true)]);
    utils::pin!(
        app,
        refused,
        utils::order_queue(&app, tower),
        vec![attack.clone()] => vec![attack]
    );
}

#[test]
fn guard_on_neutral_ward_is_accepted() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 10, 0);
    utils::add_neutral(&mut map, "gold_mine", 8, 10, 1000);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let mine = utils::neutral(&app, "gold_mine");

    // Only a hostile ward is refused, so a neutral one is taken, a walk up to
    // it queued ahead of the guard: whether it should be is open (plan Q179).
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::guard(mine, true)],
    );
    utils::pin!(
        app,
        landed,
        (utils::order_queue(&app, grunt), utils::guarding(&app, grunt)),
        (vec![], false)
            => (
                vec![
                    Order::Move {
                        goal: MoveGoal::Within {
                            rect: utils::footprint(&app, mine),
                            range: 2,
                        },
                    },
                    Order::Guard { target: mine },
                ],
                true
            )
    );
}
