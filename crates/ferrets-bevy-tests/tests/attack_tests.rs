//! Attack: ordered strikes, their cadence, and how an attack order ends.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::{
    content::pool_def::PoolId,
    geometry::cell_pos::CellPos,
    math::{FixedU64, facing::Facing},
    simulation::{session::player_id::PlayerId, simulation_id::SimulationId},
};

use utils::orc;

//
// ─── Striking ─────────────────────────────────────────────────────────────────
//

#[test]
fn attack_kills_adjacent_target() {
    let mut app = grunt_and_farm(&[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let farm = utils::entity(&app, 0, "pig_farm");
    let farm_cells = utils::footprint(&app, farm);

    // The first blow lands on the damage point: 20 − 10, the farm unarmored.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(farm, true)],
    );
    let struck = utils::done_at(landed, orc::GRUNT_DAMAGE_POINT);
    utils::pin!(
        app,
        struck,
        utils::pool(&app, farm, PoolId::HEALTH),
        FixedU64::from_num(20) => FixedU64::from_num(10)
    );

    // The second, a cycle later, fells it: it lies dying, its cells still held.
    let fell = struck + orc::GRUNT_ATTACK_PERIOD;
    utils::pin!(
        app,
        fell,
        (
            utils::alive(&app, farm),
            utils::dying(&app, farm),
            utils::ground_occupied(&app, farm_cells)
        ),
        (true, false, true) => (false, true, true)
    );

    // The grunt's order ends the tick after its target is gone, and its fight
    // state with it.
    utils::pin!(
        app,
        fell + 1,
        (utils::order_queue(&app, grunt), utils::attacking(&app, grunt)),
        (vec![utils::attack_order(farm)], true) => (vec![], false)
    );

    // The dying phase counts from the tick after the fall; when it is over the
    // farm leaves the map and frees its cells.
    utils::pin!(
        app,
        utils::done_at(fell + 1, orc::PIG_FARM_DYING_TICKS) + 1,
        (
            utils::dying(&app, farm),
            utils::gone(&app, farm),
            utils::ground_occupied(&app, farm_cells)
        ),
        (true, false, true) => (false, true, false)
    );
}

#[test]
fn attack_strikes_while_body_still_turns() {
    let mut app = grunt_and_farm(&[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let farm = utils::entity(&app, 0, "pig_farm");

    // The grunt stands facing south with the farm behind it, to the north: its
    // body comes round by itself from the tick the order lands, at 30° a tick,
    // a twelfth of a turn, 5461 of 65536 (5461.33 floored).
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(farm, true)],
    );
    utils::pin!(
        app,
        landed,
        utils::facing(&app, grunt),
        Facing::SOUTH => Facing::from_bits(27307)
    );

    // The blow does not wait for the turn: it lands on the damage point with
    // the grunt only halfway round, one bit short of east
    // (32768 − 3 × 5461 = 16385).
    let struck = utils::done_at(landed, orc::GRUNT_DAMAGE_POINT);
    utils::pin!(
        app,
        struck,
        (
            utils::pool(&app, farm, PoolId::HEALTH),
            utils::facing(&app, grunt)
        ),
        (FixedU64::from_num(20), Facing::from_bits(21846))
            => (FixedU64::from_num(10), Facing::from_bits(16385))
    );

    // Six steps leave it 2 bits short of north (32768 − 6 × 5461), and a
    // seventh closes them.
    utils::pin!(
        app,
        landed + 6,
        utils::facing(&app, grunt),
        Facing::from_bits(2) => Facing::NORTH
    );
}

#[test]
fn fractional_attack_cycle_rounds_up() {
    let mut app = grunt_and_farm(&[(0, "gold", 150)]);
    let grunt = utils::entity(&app, 0, "grunt");
    let farm = utils::entity(&app, 0, "pig_farm");
    let war_camp = utils::entity(&app, 0, "war_camp");
    let frenzy_ritual = utils::research_id(&app, "frenzy_ritual");

    // The frenzy ritual quickens every orc attack by a quarter.
    let started = utils::send(&mut app, 0, vec![utils::research(war_camp, frenzy_ritual)]);
    utils::pin!(
        app,
        utils::done_at(started, orc::FRENZY_RITUAL_TICKS),
        utils::research_completed(&app, 0, frenzy_ritual),
        false => true
    );

    // The grunt's cycle, quickened by a quarter, rounds up: the second blow
    // fells the farm one frenzied cycle after the first.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(farm, true)],
    );
    let struck = utils::done_at(landed, orc::GRUNT_DAMAGE_POINT);
    utils::pin!(
        app,
        struck,
        utils::pool(&app, farm, PoolId::HEALTH),
        FixedU64::from_num(20) => FixedU64::from_num(10)
    );
    utils::pin!(
        app,
        struck + orc::FRENZIED_GRUNT_ATTACK_PERIOD,
        utils::alive(&app, farm),
        true => false
    );
}

//
// ─── Ending ───────────────────────────────────────────────────────────────────
//

#[test]
fn stop_cancels_attack() {
    let mut app = grunt_and_farm(&[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let farm = utils::entity(&app, 0, "pig_farm");

    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(farm, true)],
    );
    let struck = utils::done_at(landed, orc::GRUNT_DAMAGE_POINT);
    utils::pin!(
        app,
        struck,
        utils::pool(&app, farm, PoolId::HEALTH),
        FixedU64::from_num(20) => FixedU64::from_num(10)
    );

    // A stop after the first blow ends the order and its fight state the tick
    // it lands, before the second could fall: the farm stands on the one blow
    // it took.
    let stopped = utils::send(&mut app, 0, vec![utils::stop()]);
    utils::pin!(
        app,
        stopped,
        (utils::order_queue(&app, grunt), utils::attacking(&app, grunt)),
        (vec![utils::attack_order(farm)], true) => (vec![], false)
    );
    utils::run_until(&mut app, struck + orc::GRUNT_ATTACK_PERIOD);
    assert_eq!(
        utils::pool(&app, farm, PoolId::HEALTH),
        FixedU64::from_num(10)
    );
}

//
// ─── Refusal ──────────────────────────────────────────────────────────────────
//

#[test]
fn attack_on_dying_target_is_refused() {
    let mut app = grunt_and_farm(&[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let farm = utils::entity(&app, 0, "pig_farm");

    // The grunt fells the farm in two blows, then walks off, the walk queued
    // behind the attack.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::select(grunt),
            utils::attack(farm, true),
            utils::move_to(25, 25, false),
        ],
    );
    let fell = utils::done_at(landed, orc::GRUNT_DAMAGE_POINT) + orc::GRUNT_ATTACK_PERIOD;

    // A second attack on the farm is sent to land on its last dying tick.
    utils::run_until_can_send_for(
        &mut app,
        utils::done_at(fell + 1, orc::PIG_FARM_DYING_TICKS),
    );
    let refused = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(farm, true)],
    );

    // The farm falls; the attack ends the tick after, and the walk starts.
    utils::pin!(
        app,
        fell,
        (utils::alive(&app, farm), utils::dying(&app, farm)),
        (true, false) => (false, true)
    );
    utils::pin!(
        app,
        fell + 1,
        utils::order_queue(&app, grunt),
        vec![utils::attack_order(farm), utils::move_order(25, 25)]
            => vec![utils::move_order(25, 25)]
    );

    // The second attack lands while the farm still lies dying, and is refused:
    // it does not flush the walk, which a flush would end the tick after. The
    // walk to (25, 25) outlasts the farm's dying phase, so it is still under
    // way to be seen.
    utils::run_until(&mut app, refused);
    assert!(utils::dying(&app, farm));
    utils::pin!(
        app,
        refused + 1,
        (utils::gone(&app, farm), utils::order_queue(&app, grunt)),
        (false, vec![utils::move_order(25, 25)]) => (true, vec![utils::move_order(25, 25)])
    );
}

#[test]
fn attack_on_nonexistent_target_is_refused() {
    let mut app = grunt_and_farm(&[]);
    let grunt = utils::entity(&app, 0, "grunt");

    // The grunt walks off to a far cell.
    let ordered = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::move_to(25, 25, true)],
    );
    utils::pin!(
        app,
        ordered,
        utils::order_queue(&app, grunt),
        vec![] => vec![utils::move_order(25, 25)]
    );

    // An attack on a body that never existed is refused: it does not flush
    // the walk, which a flush would end the tick after it lands.
    let refused = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(SimulationId(999), true)],
    );
    utils::run_until(&mut app, refused + 1);
    assert_eq!(
        utils::order_queue(&app, grunt),
        vec![utils::move_order(25, 25)]
    );
}

#[test]
fn ground_attack_off_map_is_refused() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "mortar", 13, 10, 0);
    let mut app = utils::game(map, &[]);
    let mortar = utils::entity(&app, 0, "mortar");

    // The map is 32 cells tall: (13, 40) lies past its last row. The mortar
    // takes no order and stays where it stands, on the tick the command lands
    // and after.
    let landed = utils::send_and_land(
        &mut app,
        0,
        vec![utils::select(mortar), utils::attack_cell(13, 40, true)],
    );
    assert_eq!(utils::order_queue(&app, mortar), vec![]);
    utils::run_until(&mut app, landed + 1);
    assert_eq!(utils::order_queue(&app, mortar), vec![]);
    assert_eq!(utils::anchor(&app, mortar), CellPos::new(13, 10));
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// A game on a 32×32 field with player 0's grunt facing south, its own pig
/// farm, 20 health, right behind it to the north, and a war camp out of the
/// way. The farm is the grunt's own, so no body picks a target before an order
/// names it.
fn grunt_and_farm(stockpile: &[(PlayerId, &str, u32)]) -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement_with_health(&mut map, "pig_farm", 5, 3, 0, 20);
    utils::add_placement(&mut map, "war_camp", 20, 20, 0);
    utils::game(map, stockpile)
}
