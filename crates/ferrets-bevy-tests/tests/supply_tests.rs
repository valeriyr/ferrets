//! Supply: standing providers grant headroom, queued and standing units take it, and training is refused when an order would not fit.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::{
    math::FixedU64,
    simulation::{components::stance::Stance, map_data::MapData, session::player_id::PlayerId},
};

use utils::human;

//
// ─── Gate on training ─────────────────────────────────────────────────────────
//

#[test]
fn train_blocked_without_headroom() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "training_camp", 10, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 80)]);
    let camp = utils::entity(&app, 0, "training_camp");

    // Nothing provides supply and an archer takes 1: the order is refused,
    // nothing queued or paid, and no archer is out by the time one would
    // have been.
    let landed = utils::send_and_land(&mut app, 0, vec![utils::train(camp, "archer")]);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [80, 0]);
    assert_eq!(utils::train_queue_len(&app, camp), 0);
    utils::run_until(&mut app, utils::done_at(landed, human::ARCHER_TICKS));
    assert_eq!(utils::entities(&app, 0, "archer").len(), 0);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [80, 0]);
}

#[test]
fn provider_grants_headroom_and_training_proceeds() {
    let mut app = camp_and_farm(&[(0, "gold", 80)]);
    let camp = utils::entity(&app, 0, "training_camp");

    // A farm grants 6; nothing takes any yet.
    assert_eq!(utils::supply_provided(&app, 0), FixedU64::from_num(6));
    assert_eq!(utils::supply_used(&app, 0), FixedU64::ZERO);

    // The queued archer takes its 1 the tick the order lands and keeps it
    // once it stands.
    let landed = utils::send(&mut app, 0, vec![utils::train(camp, "archer")]);
    utils::pin!(
        app,
        landed,
        (utils::supply_used(&app, 0), utils::stocks(&app, 0, utils::GOLD_AND_WOOD)),
        (FixedU64::ZERO, [80, 0]) => (FixedU64::ONE, [0, 0])
    );

    utils::pin!(
        app,
        utils::done_at(landed, human::ARCHER_TICKS),
        utils::entities(&app, 0, "archer").len(),
        0 => 1
    );
    assert_eq!(utils::supply_used(&app, 0), FixedU64::ONE);
    assert_eq!(utils::supply_provided(&app, 0), FixedU64::from_num(6));
}

#[test]
fn queued_units_reserve_supply() {
    let mut app = camp_and_farm(&[(0, "gold", 560)]);
    let camp = utils::entity(&app, 0, "training_camp");

    // Seven orders in one frame: six fill the farm's 6 while still queued,
    // and the seventh is refused. 560 − 6 × 80 gold.
    let landed = utils::send(&mut app, 0, vec![utils::train(camp, "archer"); 7]);
    utils::pin!(
        app,
        landed,
        (utils::supply_used(&app, 0), utils::stocks(&app, 0, utils::GOLD_AND_WOOD)),
        (FixedU64::ZERO, [560, 0]) => (FixedU64::from_num(6), [80, 0])
    );
    assert_eq!(utils::train_queue_len(&app, camp), 6);
    assert_eq!(utils::entities(&app, 0, "archer").len(), 0);

    // The six come out in turn; the refused seventh never follows.
    let outs = utils::queue_done_at(landed, human::ARCHER_TICKS, 7);
    for (count, &out) in outs[..6].iter().enumerate() {
        utils::pin!(app, out, utils::entities(&app, 0, "archer").len(), count => count + 1);
    }
    utils::run_until(&mut app, outs[6]);
    assert_eq!(utils::entities(&app, 0, "archer").len(), 6);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [80, 0]);
}

#[test]
fn cancel_train_releases_supply_of_dropped_entry() {
    let mut app = camp_and_farm(&[(0, "gold", 640)]);
    let camp = utils::entity(&app, 0, "training_camp");

    // Six orders fill the farm's 6 and a seventh is refused at the cap:
    // 640 − 6 × 80 gold.
    let ordered = utils::send(&mut app, 0, vec![utils::train(camp, "archer"); 7]);
    utils::pin!(
        app,
        ordered,
        (utils::supply_used(&app, 0), utils::stocks(&app, 0, utils::GOLD_AND_WOOD)),
        (FixedU64::ZERO, [640, 0]) => (FixedU64::from_num(6), [160, 0])
    );

    // Dropping the first one waiting gives its 1 back with its 80 gold the
    // tick the cancel lands.
    let canceled = utils::send(&mut app, 0, vec![utils::cancel_train(camp, 1)]);
    utils::pin!(
        app,
        canceled,
        (utils::supply_used(&app, 0), utils::stocks(&app, 0, utils::GOLD_AND_WOOD)),
        (FixedU64::from_num(6), [160, 0]) => (FixedU64::from_num(5), [240, 0])
    );

    // The room it left admits the order the cap refused.
    let reordered = utils::send(&mut app, 0, vec![utils::train(camp, "archer")]);
    utils::pin!(
        app,
        reordered,
        (utils::supply_used(&app, 0), utils::stocks(&app, 0, utils::GOLD_AND_WOOD)),
        (FixedU64::from_num(5), [240, 0]) => (FixedU64::from_num(6), [160, 0])
    );
}

//
// ─── Provider lifecycle ───────────────────────────────────────────────────────
//

#[test]
fn provider_death_blocks_new_training_only() {
    let mut app = raided_camp_and_farm(&[(0, "gold", 160)]);
    let camp = utils::entity(&app, 0, "training_camp");
    let farm = utils::entity(&app, 0, "farm");

    // One archer trained while the farm stands.
    let ordered = utils::send(&mut app, 0, vec![utils::train(camp, "archer")]);
    utils::pin!(app, ordered, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [160, 0] => [80, 0]);
    utils::pin!(
        app,
        utils::done_at(ordered, human::ARCHER_TICKS),
        utils::entities(&app, 0, "archer").len(),
        0 => 1
    );
    let archer = utils::entity(&app, 0, "archer");

    // The rival's archers bring the farm down, and its 6 go with it on the
    // tick it falls. The standing archer survives its provider and keeps its
    // 1, but the headroom is gone.
    let raiders = utils::entities(&app, 1, "archer");
    let attacked = utils::send(
        &mut app,
        1,
        vec![
            utils::select_all(raiders),
            utils::set_stance(Stance::HoldFire),
            utils::attack(farm, true),
        ],
    );
    // The raiders walk in and the farm falls 74 ticks after the attack lands
    // (measured).
    utils::pin!(
        app,
        attacked + 74,
        (utils::alive(&app, farm), utils::supply_provided(&app, 0)),
        (true, FixedU64::from_num(6)) => (false, FixedU64::ZERO)
    );
    assert!(utils::alive(&app, archer));
    assert_eq!(utils::supply_used(&app, 0), FixedU64::ONE);

    // A new order is refused before payment.
    let landed = utils::send_and_land(&mut app, 0, vec![utils::train(camp, "archer")]);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [80, 0]);
    utils::run_until(&mut app, utils::done_at(landed, human::ARCHER_TICKS));
    assert_eq!(utils::entities(&app, 0, "archer").len(), 1);
}

#[test]
fn queued_units_finish_after_provider_dies() {
    let mut app = raided_camp_and_farm(&[(0, "gold", 240)]);
    let camp = utils::entity(&app, 0, "training_camp");
    let farm = utils::entity(&app, 0, "farm");
    let raiders = utils::entities(&app, 1, "archer");

    // Three queued while the farm stands, taking 1 each: 240 − 3 × 80 gold.
    // The rival's attack on the farm lands on the same tick.
    let ordered = utils::send(&mut app, 0, vec![utils::train(camp, "archer"); 3]);
    let attacked = utils::send(
        &mut app,
        1,
        vec![
            utils::select_all(raiders),
            utils::set_stance(Stance::HoldFire),
            utils::attack(farm, true),
        ],
    );
    utils::pin!(
        app,
        ordered,
        (utils::supply_used(&app, 0), utils::stocks(&app, 0, utils::GOLD_AND_WOOD)),
        (FixedU64::ZERO, [240, 0]) => (FixedU64::from_num(3), [0, 0])
    );
    let outs = utils::queue_done_at(ordered, human::ARCHER_TICKS, 3);
    utils::pin!(app, outs[0], utils::entities(&app, 0, "archer").len(), 0 => 1);

    // The farm falls with two still queued. Their reservations outlive their
    // provider: no paid-for archer is stranded, and both come out in turn.
    // The raiders walk in and the farm falls 74 ticks after the attack lands
    // (measured).
    utils::pin!(
        app,
        attacked + 74,
        (utils::alive(&app, farm), utils::supply_provided(&app, 0), utils::supply_used(&app, 0)),
        (true, FixedU64::from_num(6), FixedU64::from_num(3))
            => (false, FixedU64::ZERO, FixedU64::from_num(3))
    );
    utils::pin!(app, outs[1], utils::entities(&app, 0, "archer").len(), 1 => 2);
    utils::pin!(app, outs[2], utils::entities(&app, 0, "archer").len(), 2 => 3);
    assert_eq!(utils::supply_used(&app, 0), FixedU64::from_num(3));
}

#[test]
fn rising_provider_feeds_nobody() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 40), (0, "wood", 20)]);
    let peasant = utils::entity(&app, 0, "peasant");

    // The peasant stands beside the site: it is founded the tick the order
    // lands.
    let founded = utils::send(
        &mut app,
        0,
        vec![utils::build(peasant, "farm", 10, 10, true)],
    );
    utils::pin!(app, founded, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [40, 20] => [0, 0]);
    let farm = utils::entity(&app, 0, "farm");

    // A farm still rising grants nothing; risen, it grants its 6.
    utils::pin!(
        app,
        utils::risen_at(founded, human::FARM_RISE_TICKS),
        (utils::rising(&app, farm), utils::supply_provided(&app, 0)),
        (true, FixedU64::ZERO) => (false, FixedU64::from_num(6))
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// A game with player 0's training camp and the farm that feeds it on a 32×32
/// field.
fn camp_and_farm(stockpile: &[(PlayerId, &str, u32)]) -> App {
    utils::game(camp_and_farm_map(), stockpile)
}

/// The game of [`camp_and_farm`] with six of player 1's archers in a column
/// at x = 30, y = 24..30, beyond the reach of player 0's farm and camp.
fn raided_camp_and_farm(stockpile: &[(PlayerId, &str, u32)]) -> App {
    let mut map = camp_and_farm_map();
    for y in 24..30 {
        utils::add_placement(&mut map, "archer", 30, y, 1);
    }
    utils::game(map, stockpile)
}

/// A 32×32 field with player 0's training camp and the farm that feeds it.
fn camp_and_farm_map() -> MapData {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "training_camp", 10, 10, 0);
    utils::add_placement(&mut map, "farm", 20, 20, 0);
    map
}
