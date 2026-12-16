//! Damage: what a hit deals, by weapon, bonus and armor.

mod utils;

use ferrets_bevy::{content::pool_def::PoolId, math::FixedU64};

use utils::{human, orc, undead};

//
// ─── Bonus and armor ──────────────────────────────────────────────────────────
//

#[test]
fn bonus_damage_vs_tag_and_armor_shape_damage_per_hit() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "mortar", 5, 5, 0);
    utils::add_placement(&mut map, "missile_turret", 9, 5, 0);
    let mut app = utils::game(map, &[]);
    let mortar = utils::entity(&app, 0, "mortar");
    let turret = utils::entity(&app, 0, "missile_turret");

    // The mortar's shell deals 14, and 10 more against a building, less the
    // turret's 1 armor: 23. It lands after its flight over the 4 cells.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(mortar), utils::attack(turret, true)],
    );
    let hit = utils::done_at(landed, human::MORTAR_DAMAGE_POINT) + SHELL_FLIGHT_TICKS_OVER_4_CELLS;
    utils::pin!(
        app,
        hit,
        utils::pool(&app, turret, PoolId::HEALTH),
        FixedU64::from_num(200) => FixedU64::from_num(177)
    );

    // The next shell lands a cycle later and takes 23 again.
    utils::pin!(
        app,
        hit + human::MORTAR_ATTACK_PERIOD,
        utils::pool(&app, turret, PoolId::HEALTH),
        FixedU64::from_num(177) => FixedU64::from_num(154)
    );
}

#[test]
fn bonus_damage_vs_type_and_armor_shape_damage_per_hit() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "archer", 5, 5, 0);
    utils::add_placement(&mut map, "grunt", 6, 5, 0);
    let mut app = utils::game(map, &[]);
    let archer = utils::entity(&app, 0, "archer");
    let grunt = utils::entity(&app, 0, "grunt");

    // The archer's arrow, loosed on its damage point, crosses the one cell to
    // the grunt at 1.0 a tick. It deals 6, and 4 more against a grunt, less
    // the grunt's 3 armor: 7. The grunt regenerates 0.05 after the hit on its
    // tick.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(archer), utils::attack(grunt, true)],
    );
    let hit = utils::done_at(landed, human::ARCHER_DAMAGE_POINT) + 1;
    utils::pin!(
        app,
        hit,
        utils::pool(&app, grunt, PoolId::HEALTH),
        FixedU64::from_num(60) => FixedU64::lit("53.05")
    );

    // Between the arrows the grunt regenerates 0.05 a tick; the next arrow
    // takes 7 again, and the tick's 0.05 comes back after. Steps of 0.05 sum a
    // hair over in fixed point.
    utils::pin!(
        app,
        hit + human::ARCHER_ATTACK_PERIOD,
        utils::pool(&app, grunt, PoolId::HEALTH),
        FixedU64::lit("53.3500000003") => FixedU64::lit("46.4000000004")
    );
}

#[test]
fn unarmored_target_takes_full_damage() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement(&mut map, "pig_farm", 5, 3, 0);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let farm = utils::entity(&app, 0, "pig_farm");

    // The farm has no armor: the grunt's 10 lands in full.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(farm, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, orc::GRUNT_DAMAGE_POINT),
        utils::pool(&app, farm, PoolId::HEALTH),
        FixedU64::from_num(200) => FixedU64::from_num(190)
    );
}

#[test]
fn damage_equal_to_armor_still_deals_one() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement(&mut map, "egg", 6, 5, 0);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let egg = utils::entity(&app, 0, "egg");

    // The grunt's 10 against the egg's armor of 10 would deal nothing; every
    // hit deals at least 1, on each damage point.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(egg, true)],
    );
    let struck = utils::done_at(landed, orc::GRUNT_DAMAGE_POINT);
    utils::pin!(
        app,
        struck,
        utils::pool(&app, egg, PoolId::HEALTH),
        FixedU64::from_num(200) => FixedU64::from_num(199)
    );
    utils::pin!(
        app,
        struck + orc::GRUNT_ATTACK_PERIOD,
        utils::pool(&app, egg, PoolId::HEALTH),
        FixedU64::from_num(199) => FixedU64::from_num(198)
    );
}

#[test]
fn damage_below_armor_still_deals_one() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "skeleton", 5, 5, 0);
    utils::add_placement(&mut map, "egg", 6, 5, 0);
    let mut app = utils::game(map, &[]);
    let skeleton = utils::entity(&app, 0, "skeleton");
    let egg = utils::entity(&app, 0, "egg");

    // The skeleton's 7, below the egg's armor of 10, still deals 1.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(skeleton), utils::attack(egg, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, undead::SKELETON_DAMAGE_POINT),
        utils::pool(&app, egg, PoolId::HEALTH),
        FixedU64::from_num(200) => FixedU64::from_num(199)
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Ticks a mortar's shell takes over the 4 cells to its aim: 4 ÷ 0.2 a tick,
/// the speed held a hair under 0.2 in fixed point, so 20.0000001 ticks,
/// rounded up to 21.
const SHELL_FLIGHT_TICKS_OVER_4_CELLS: u32 = 21;
