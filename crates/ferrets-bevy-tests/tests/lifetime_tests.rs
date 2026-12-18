//! Timed life: a body stands for its `lifetime` stat, and a buff moving it moves the life.

mod utils;

use utils::{swarm, undead};

//
// ─── Expiry ───────────────────────────────────────────────────────────────────
//

#[test]
fn timed_life_ends_on_last_tick_of_its_lifetime() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "hatchling", 5, 5, 0);
    let mut app = utils::game(map, &[]);
    let hatchling = utils::entity(&app, 0, "hatchling");

    // A hatchling's life is counted from the session's start, and runs out on
    // its last tick.
    utils::pin!(
        app,
        swarm::HATCHLING_LIFETIME_TICKS,
        utils::alive(&app, hatchling),
        true => false
    );
}

//
// ─── Lengthening a standing life ──────────────────────────────────────────────
//

#[test]
fn lifetime_research_extends_summon_already_standing() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "skeleton", 5, 5, 0);
    utils::add_placement(&mut map, "temple_of_the_damned", 15, 15, 0);
    let mut app = utils::game(map, &[(0, "gold", 100)]);
    let skeleton = utils::entity(&app, 0, "skeleton");
    let temple = utils::entity(&app, 0, "temple_of_the_damned");
    let longevity = utils::research_id(&app, "skeletal_longevity");

    // Skeletal longevity lands on a skeleton already standing.
    let landed = utils::send(&mut app, 0, vec![utils::research(temple, longevity)]);
    utils::pin!(
        app,
        utils::done_at(landed, undead::SKELETAL_LONGEVITY_TICKS),
        utils::research_completed(&app, 0, longevity),
        false => true
    );

    // It lengthens the stat the skeleton's age is compared against, so the
    // skeleton stands past the life it was raised with...
    utils::pin!(
        app,
        undead::SKELETON_LIFETIME_TICKS,
        utils::alive(&app, skeleton),
        true => true
    );

    // ...and its time runs out once the research's lengthening is spent.
    utils::pin!(
        app,
        undead::SKELETON_LIFETIME_TICKS + undead::SKELETAL_LONGEVITY_LIFETIME_TICKS,
        utils::alive(&app, skeleton),
        true => false
    );
}
