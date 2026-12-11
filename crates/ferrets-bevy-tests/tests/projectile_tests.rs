//! Projectiles: flight, aim and blast.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::{
    content::{pool::PoolInitial, pool_def::PoolId},
    math::FixedU64,
};

use utils::{human, orc, terran};

//
// ─── Flight ───────────────────────────────────────────────────────────────────
//

#[test]
fn shot_lands_after_its_flight_time() {
    let mut app = mortar_and_peasant();
    let mortar = utils::entity(&app, 0, "mortar");
    let peasant = utils::entity(&app, 0, "peasant");

    // The shell is fired on the damage point and lands with its 14 after its
    // flight across the 4 cells to the peasant.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(mortar), utils::attack(peasant, true)],
    );
    let fired = utils::done_at(landed, human::MORTAR_DAMAGE_POINT);
    utils::pin!(
        app,
        fired + SHELL_FLIGHT_TICKS_OVER_4_CELLS,
        utils::pool(&app, peasant, PoolId::HEALTH),
        FixedU64::from_num(30) => FixedU64::from_num(16)
    );
}

#[test]
fn wide_shooter_fires_same_flight_either_way() {
    // The 2×2 guard tower at (10, 10) shoots from its middle, (11, 11): a
    // peasant 5 cells off its west side and one 5 cells off its east side lie
    // 5.5 cells from it either way, an arrow's 6 ticks at 1.0 a tick, rounded
    // up. Shooting from its anchor cell would make the west shot 5 and the
    // east 6.
    for x in [5, 16] {
        let mut map = utils::field_map(32, 32);
        utils::add_placement(&mut map, "guard_tower", 10, 10, 0);
        utils::add_placement(&mut map, "peasant", x, 10, 0);
        let mut app = utils::game(map, &[]);
        let tower = utils::entity(&app, 0, "guard_tower");
        let peasant = utils::entity(&app, 0, "peasant");

        let landed = utils::send(
            &mut app,
            0,
            vec![utils::select(tower), utils::attack(peasant, true)],
        );
        utils::pin!(
            app,
            utils::done_at(landed, orc::GUARD_TOWER_DAMAGE_POINT) + 6,
            utils::pool(&app, peasant, PoolId::HEALTH),
            FixedU64::from_num(30) => FixedU64::from_num(16),
            "the peasant at x = {x}"
        );
    }
}

#[test]
fn shot_at_footprint_is_aimed_at_its_nearest_cell() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "mortar", 10, 5, 0);
    utils::add_placement(&mut map, "farm", 5, 5, 0);
    let mut app = utils::game(map, &[]);
    let mortar = utils::entity(&app, 0, "mortar");
    let farm = utils::entity(&app, 0, "farm");

    // The 2×2 farm anchored at (5, 5) is shot at its nearest cell, (6, 5), 4
    // cells from the mortar: not at its middle, 4.5 off (23 ticks), nor its
    // anchor, 5 off (26 ticks). A shell deals 14, and 10 more against a
    // building.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(mortar), utils::attack(farm, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, human::MORTAR_DAMAGE_POINT) + SHELL_FLIGHT_TICKS_OVER_4_CELLS,
        utils::pool(&app, farm, PoolId::HEALTH),
        FixedU64::from_num(200) => FixedU64::from_num(176)
    );
}

#[test]
fn shot_lands_after_its_attacker_dies() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "mortar",
        5,
        5,
        0,
        &[("health", PoolInitial::Amount(FixedU64::from_num(10)))],
    );
    utils::add_placement(&mut map, "peasant", 9, 5, 0);
    utils::add_placement(&mut map, "grunt", 5, 6, 0);
    let mut app = utils::game(map, &[]);
    let mortar = utils::entity(&app, 0, "mortar");
    let peasant = utils::entity(&app, 0, "peasant");
    let grunt = utils::entity(&app, 0, "grunt");

    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(mortar), utils::attack(peasant, true)],
    );
    let fired = utils::done_at(landed, human::MORTAR_DAMAGE_POINT);

    // Once the shell is away, the grunt beside the mortar fells it with one
    // blow of 10, long before the shell comes down.
    utils::run_until(&mut app, fired);
    let ordered = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(mortar, true)],
    );
    utils::pin!(
        app,
        utils::done_at(ordered, orc::GRUNT_DAMAGE_POINT),
        utils::alive(&app, mortar),
        true => false
    );

    // The shell still lands with its 14.
    utils::pin!(
        app,
        fired + SHELL_FLIGHT_TICKS_OVER_4_CELLS,
        utils::pool(&app, peasant, PoolId::HEALTH),
        FixedU64::from_num(30) => FixedU64::from_num(16)
    );
}

#[test]
fn shot_deals_damage_it_was_fired_with() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "mortar", 5, 5, 0);
    utils::add_placement(&mut map, "farm", 9, 5, 0);
    utils::add_placement(&mut map, "blacksmith", 20, 20, 0);
    let mut app = utils::game(map, &[(0, "gold", 100), (0, "wood", 50)]);
    let mortar = utils::entity(&app, 0, "mortar");
    let farm = utils::entity(&app, 0, "farm");
    let blacksmith = utils::entity(&app, 0, "blacksmith");
    let iron_weapons = utils::research_id(&app, "iron_weapons");

    // Iron weapons raises every human weapon's damage by 2 when it is done.
    let started = utils::send(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    let researched = utils::done_at(started, human::IRON_WEAPONS_TICKS);

    // The first shell is fired 3 ticks before the research is done and lands
    // on the farm's nearest cell, 4 cells off, after: it deals the 14 it was
    // fired with, and 10 more against a building.
    utils::run_until_can_send_for(&mut app, researched - human::MORTAR_DAMAGE_POINT - 2);
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(mortar), utils::attack(farm, true)],
    );
    let first_hit =
        utils::done_at(landed, human::MORTAR_DAMAGE_POINT) + SHELL_FLIGHT_TICKS_OVER_4_CELLS;
    utils::pin!(
        app,
        first_hit,
        utils::pool(&app, farm, PoolId::HEALTH),
        FixedU64::from_num(200) => FixedU64::from_num(176)
    );

    // The second shell is fired a cycle later, after the research is done, so
    // the mortar is already buffed: it carries 16, and the 10.
    let second_hit = first_hit + human::MORTAR_ATTACK_PERIOD;
    utils::pin!(
        app,
        second_hit,
        utils::pool(&app, farm, PoolId::HEALTH),
        FixedU64::from_num(176) => FixedU64::from_num(150)
    );
}

//
// ─── Aim ──────────────────────────────────────────────────────────────────────
//

#[test]
fn cell_aimed_shot_hits_whoever_stands_on_cell() {
    let mut app = mortar_and_peasant();
    let mortar = utils::entity(&app, 0, "mortar");
    let peasant = utils::entity(&app, 0, "peasant");

    // A shell sent to the peasant's cell, not at the peasant, flies to the
    // cell's middle, 4 cells off, and takes the peasant all the same.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(mortar), utils::attack_cell(9, 5, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, human::MORTAR_DAMAGE_POINT) + SHELL_FLIGHT_TICKS_OVER_4_CELLS,
        utils::pool(&app, peasant, PoolId::HEALTH),
        FixedU64::from_num(30) => FixedU64::from_num(16)
    );
}

#[test]
fn cell_aiming_weapon_can_be_ordered_onto_bare_ground() {
    let mut app = mortar_and_peasant();
    let mortar = utils::entity(&app, 0, "mortar");

    // The mortar takes an order onto the bare cell (9, 9), and fires a shell
    // at it on its damage point.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(mortar), utils::attack_cell(9, 9, true)],
    );
    utils::pin!(app, landed, utils::order_queue_len(&app, mortar), 0 => 1);
    utils::pin!(
        app,
        utils::done_at(landed, human::MORTAR_DAMAGE_POINT),
        utils::shots_in_flight(&app),
        0 => 1
    );
}

#[test]
fn target_following_weapon_refuses_ground_order() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "archer", 5, 5, 0);
    let mut app = utils::game(map, &[]);
    let archer = utils::entity(&app, 0, "archer");

    // An arrow follows what it is loosed at: the archer takes no order onto a
    // cell and looses nothing, on the tick the command lands or after.
    let landed = utils::send_and_land(
        &mut app,
        0,
        vec![utils::select(archer), utils::attack_cell(8, 5, true)],
    );
    assert_eq!(utils::order_queue_len(&app, archer), 0);
    utils::run_until(&mut app, utils::done_at(landed, human::ARCHER_DAMAGE_POINT));
    assert_eq!(
        (
            utils::order_queue_len(&app, archer),
            utils::shots_in_flight(&app)
        ),
        (0, 0)
    );
}

//
// ─── Blast ────────────────────────────────────────────────────────────────────
//

#[test]
fn blast_damages_bystanders_by_band_and_armor_in_full() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "mortar", 5, 5, 0);
    for x in 9..=12 {
        utils::add_placement(&mut map, "peasant", x, 5, 0);
    }
    utils::add_placement(&mut map, "grunt", 9, 4, 0);
    let mut app = utils::game(map, &[]);
    let mortar = utils::entity(&app, 0, "mortar");
    let [target, core, ring, beyond] = utils::entities(&app, 0, "peasant")[..] else {
        unreachable!("four peasants of player 0's are placed")
    };
    let grunt = utils::entity(&app, 0, "grunt");

    // The shell lands on the target with 14. Its core, one cell about it,
    // takes 14 × 0.5 = 7, and its ring, one cell further, 14 × 0.25 = 3.5;
    // past the ring, nothing. The grunt in the core takes its 3 armor off in
    // full, 7 − 3 = 4, and regenerates 0.05 after the hit.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(mortar), utils::attack(target, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, human::MORTAR_DAMAGE_POINT) + SHELL_FLIGHT_TICKS_OVER_4_CELLS,
        (
            utils::pool(&app, target, PoolId::HEALTH),
            utils::pool(&app, core, PoolId::HEALTH),
            utils::pool(&app, ring, PoolId::HEALTH),
            utils::pool(&app, beyond, PoolId::HEALTH),
            utils::pool(&app, grunt, PoolId::HEALTH)
        ),
        (
            FixedU64::from_num(30),
            FixedU64::from_num(30),
            FixedU64::from_num(30),
            FixedU64::from_num(30),
            FixedU64::from_num(60)
        ) => (
            FixedU64::from_num(16),
            FixedU64::from_num(23),
            FixedU64::lit("26.5"),
            FixedU64::from_num(30),
            FixedU64::lit("56.05")
        )
    );
}

#[test]
fn ground_blast_spares_flier() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "mortar", 5, 5, 0);
    utils::add_placement(&mut map, "peasant", 9, 5, 0);
    utils::add_placement(&mut map, "gryphon_aloft", 10, 5, 0);
    let mut app = utils::game(map, &[]);
    let mortar = utils::entity(&app, 0, "mortar");
    let peasant = utils::entity(&app, 0, "peasant");
    let gryphon = utils::entity(&app, 0, "gryphon_aloft");

    // The gryphon flies over the shell's core; the blast reaches only the
    // ground, so it keeps its 180 as the peasant takes 14.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(mortar), utils::attack(peasant, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, human::MORTAR_DAMAGE_POINT) + SHELL_FLIGHT_TICKS_OVER_4_CELLS,
        (
            utils::pool(&app, peasant, PoolId::HEALTH),
            utils::pool(&app, gryphon, PoolId::HEALTH)
        ),
        (FixedU64::from_num(30), FixedU64::from_num(180))
            => (FixedU64::from_num(16), FixedU64::from_num(180))
    );
}

#[test]
fn blast_spares_own_side_without_friendly_fire() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "missile_turret", 5, 5, 0);
    utils::add_placement(&mut map, "gryphon_aloft", 9, 5, 0);
    utils::add_placement(&mut map, "gryphon_aloft", 7, 3, 0);
    let mut app = utils::game(map, &[]);
    let turret = utils::entity(&app, 0, "missile_turret");
    let [target, bystander] = utils::entities(&app, 0, "gryphon_aloft")[..] else {
        unreachable!("two gryphons of player 0's are placed")
    };

    // The missile crosses the 4 cells to the target's nearest cell, (9, 5),
    // in 4 ticks at 1.0 a tick, and deals 12. The other gryphon's cell (8, 4)
    // lies in the blast's core, but the missile rack's blast spares the side
    // it is dealt for.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(turret), utils::attack(target, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, terran::MISSILE_TURRET_DAMAGE_POINT) + 4,
        (
            utils::pool(&app, target, PoolId::HEALTH),
            utils::pool(&app, bystander, PoolId::HEALTH)
        ),
        (FixedU64::from_num(180), FixedU64::from_num(180))
            => (FixedU64::from_num(168), FixedU64::from_num(180))
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Ticks a mortar's shell takes over the 4 cells to its aim: 4 ÷ 0.2 a tick,
/// the speed held a hair under 0.2 in fixed point, so 20.0000001 ticks,
/// rounded up to 21.
const SHELL_FLIGHT_TICKS_OVER_4_CELLS: u32 = 21;

/// A game on a 32×32 field with player 0's mortar at (5, 5) and its own
/// peasant, 30 health, 4 cells east at (9, 5).
fn mortar_and_peasant() -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "mortar", 5, 5, 0);
    utils::add_placement(&mut map, "peasant", 9, 5, 0);
    utils::game(map, &[])
}
