//! Training: queuing, paying for and canceling units.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::simulation::{components::stance::Stance, session::player_id::PlayerId};

use utils::{human, orc, terran};

//
// ─── Training ─────────────────────────────────────────────────────────────────
//

#[test]
fn train_pays_at_order_and_trains_in_turn() {
    let mut app = camp_and_farm(&[(0, "gold", 260)]);
    let camp = utils::entity(&app, 0, "training_camp");

    // Three archers are paid the tick the orders land; the fourth is
    // unaffordable and refused. 260 − 3 × 80 gold.
    let landed = utils::send(&mut app, 0, vec![utils::train(camp, "archer"); 4]);
    utils::pin!(
        app,
        landed,
        (utils::stocks(&app, 0, utils::GOLD_AND_WOOD), utils::train_queue_len(&app, camp)),
        ([260, 0], 0) => ([20, 0], 3)
    );

    // One at a time: each starts the tick after the one ahead of it is out.
    let outs = utils::queue_done_at(landed, human::ARCHER_TICKS, 4);
    for (count, &out) in outs[..3].iter().enumerate() {
        utils::pin!(app, out, utils::entities(&app, 0, "archer").len(), count => count + 1);
    }

    // The refused fourth never follows, and nothing more is paid.
    utils::run_until(&mut app, outs[3]);
    assert_eq!(utils::entities(&app, 0, "archer").len(), 3);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [20, 0]);
}

#[test]
fn train_outside_catalogue_is_refused_without_payment() {
    let mut app = camp_and_farm(&[(0, "gold", 50)]);
    let camp = utils::entity(&app, 0, "training_camp");

    // A training camp does not train peasants, though the 50 gold would pay
    // for one: nothing is queued or paid, on the landing tick or by the time a
    // peasant would have been out.
    let landed = utils::send_and_land(&mut app, 0, vec![utils::train(camp, "peasant")]);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [50, 0]);
    assert_eq!(utils::train_queue_len(&app, camp), 0);
    utils::run_until(&mut app, utils::done_at(landed, human::PEASANT_TICKS));
    assert_eq!(utils::entities(&app, 0, "peasant").len(), 0);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [50, 0]);
}

#[test]
fn rising_building_refuses_training() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    utils::add_placement(&mut map, "farm", 20, 20, 0);
    let mut app = utils::game(map, &[(0, "gold", 280), (0, "wood", 100)]);
    let peasant = utils::entity(&app, 0, "peasant");

    // The peasant stands beside the site: it is founded the tick the order
    // lands.
    let founded = utils::send(
        &mut app,
        0,
        vec![utils::build(peasant, "training_camp", 10, 10, true)],
    );
    utils::pin!(app, founded, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [280, 100] => [80, 0]);
    let camp = utils::entity(&app, 0, "training_camp");

    // A camp still rising trains nothing: the order is refused before
    // payment.
    utils::send_and_land(&mut app, 0, vec![utils::train(camp, "archer")]);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [80, 0]);
    assert_eq!(utils::train_queue_len(&app, camp), 0);

    utils::pin!(
        app,
        utils::risen_at(founded, human::TRAINING_CAMP_RISE_TICKS),
        utils::rising(&app, camp),
        true => false
    );

    // Risen, it trains: the archer is paid and out on time.
    let ordered = utils::send(&mut app, 0, vec![utils::train(camp, "archer")]);
    utils::pin!(app, ordered, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [80, 0] => [0, 0]);
    utils::pin!(
        app,
        utils::done_at(ordered, human::ARCHER_TICKS),
        utils::entities(&app, 0, "archer").len(),
        0 => 1
    );
}

//
// ─── Requirements ─────────────────────────────────────────────────────────────
//

#[test]
fn unmet_requirement_refuses_training_without_payment() {
    let mut app = camp_and_farm(&[(0, "gold", 120), (0, "wood", 40)]);
    let camp = utils::entity(&app, 0, "training_camp");

    // A mortar needs a standing blacksmith and none stands: nothing is queued
    // or paid on the landing tick, and no mortar is out by the time one would
    // have been.
    let landed = utils::send_and_land(&mut app, 0, vec![utils::train(camp, "mortar")]);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [120, 40]);
    assert_eq!(utils::train_queue_len(&app, camp), 0);
    utils::run_until(&mut app, utils::done_at(landed, human::MORTAR_TICKS));
    assert_eq!(utils::entities(&app, 0, "mortar").len(), 0);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [120, 40]);
}

#[test]
fn research_requirement_gates_training() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "war_camp", 10, 10, 0);
    utils::add_placement(&mut map, "pig_farm", 20, 20, 0);
    let mut app = utils::game(map, &[(0, "gold", 270)]);
    let frenzy_ritual = utils::research_id(&app, "frenzy_ritual");
    let camp = utils::entity(&app, 0, "war_camp");

    // A shaman needs the frenzy ritual completed: refused, nothing queued or paid.
    utils::send_and_land(&mut app, 0, vec![utils::train(camp, "shaman")]);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [270, 0]);
    assert_eq!(utils::train_queue_len(&app, camp), 0);

    // The camp researches the ritual, done on its tick.
    let landed = utils::send(&mut app, 0, vec![utils::research(camp, frenzy_ritual)]);
    utils::pin!(app, landed, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [270, 0] => [120, 0]);
    utils::pin!(
        app,
        utils::done_at(landed, orc::FRENZY_RITUAL_TICKS),
        utils::research_completed(&app, 0, frenzy_ritual),
        false => true
    );

    // Completed, it admits the shaman, out on time.
    let ordered = utils::send(&mut app, 0, vec![utils::train(camp, "shaman")]);
    utils::pin!(app, ordered, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [120, 0] => [0, 0]);
    utils::pin!(
        app,
        utils::done_at(ordered, orc::SHAMAN_TICKS),
        utils::entities(&app, 0, "shaman").len(),
        0 => 1
    );
}

#[test]
fn any_requirement_admits_either_branch() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "factory", 4, 4, 0);
    utils::add_placement(&mut map, "factory", 20, 20, 0);
    utils::add_placement(&mut map, "supply_depot", 14, 4, 0);
    let mut app = utils::game(map, &[(0, "gold", 450), (0, "wood", 275)]);
    let siege_tech = utils::research_id(&app, "siege_tech");
    let [docked, bare] = utils::entities(&app, 0, "factory")[..] else {
        unreachable!("two factories are placed")
    };

    // A tank needs an annexed tech lab or siege tech; neither factory has
    // either: both orders refused, nothing paid.
    utils::send_and_land(
        &mut app,
        0,
        vec![utils::train(docked, "tank"), utils::train(bare, "tank")],
    );
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [450, 275]);

    // One factory raises a tech lab on its dock, founded the tick the order
    // lands.
    let founded = utils::send(
        &mut app,
        0,
        vec![utils::build(docked, "tech_lab", 7, 4, true)],
    );
    utils::pin!(
        app,
        founded,
        utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
        [450, 275] => [400, 250]
    );
    let lab = utils::entity(&app, 0, "tech_lab");
    utils::pin!(
        app,
        utils::risen_at(founded, terran::TECH_LAB_RISE_TICKS),
        utils::rising(&app, lab),
        true => false
    );

    // The annex branch alone: the docked factory's tank is paid, the bare
    // one's refused. 400 − 150 gold, 250 − 100 wood.
    let ordered = utils::send(
        &mut app,
        0,
        vec![utils::train(docked, "tank"), utils::train(bare, "tank")],
    );
    utils::pin!(
        app,
        ordered,
        utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
        [400, 250] => [250, 150]
    );
    assert!(!utils::research_completed(&app, 0, siege_tech));

    // The lab researches siege tech, done on its tick.
    let landed = utils::send(&mut app, 0, vec![utils::research(lab, siege_tech)]);
    utils::pin!(
        app,
        landed,
        utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
        [250, 150] => [150, 100]
    );
    utils::pin!(
        app,
        utils::done_at(landed, terran::SIEGE_TECH_TICKS),
        utils::research_completed(&app, 0, siege_tech),
        false => true
    );

    // The research branch alone admits the bare factory's tank, out on time
    // beside the docked factory's, which already stands.
    let ordered = utils::send(&mut app, 0, vec![utils::train(bare, "tank")]);
    utils::pin!(app, ordered, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [150, 100] => [0, 0]);
    utils::pin!(
        app,
        utils::done_at(ordered, terran::TANK_TICKS),
        utils::entities(&app, 0, "tank").len(),
        1 => 2
    );
}

#[test]
fn requirement_loss_keeps_queued_production() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "blacksmith", 10, 10, 0);
    utils::add_placement(&mut map, "training_camp", 24, 24, 0);
    utils::add_placement(&mut map, "farm", 28, 20, 0);
    for y in 5..11 {
        utils::add_placement(&mut map, "archer", 21, y, 1);
    }
    let mut app = utils::game(map, &[(0, "gold", 120), (0, "wood", 40)]);
    let blacksmith = utils::entity(&app, 0, "blacksmith");
    let camp = utils::entity(&app, 0, "training_camp");
    let raiders = utils::entities(&app, 1, "archer");

    // The rival's archers walk in on the blacksmith.
    let attacked = utils::send(
        &mut app,
        1,
        vec![
            utils::select_all(raiders),
            utils::set_stance(Stance::HoldFire),
            utils::attack(blacksmith, true),
        ],
    );

    // The mortar is queued once the raid is under way, so the blacksmith
    // (down at attacked + 101) falls mid-production: any order landing
    // between attacked + 12 and + 100 does; this one lands at + 23. The
    // blacksmith stands when it lands: the requirement gates only the command.
    utils::run_until(&mut app, attacked + 20);
    let ordered = utils::send(&mut app, 0, vec![utils::train(camp, "mortar")]);
    utils::pin!(app, ordered, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [120, 40] => [0, 0]);

    // The blacksmith falls 101 ticks after the attack lands (measured), with
    // the mortar in production; the mortar still comes out on time.
    utils::pin!(
        app,
        attacked + 101,
        (utils::alive(&app, blacksmith), utils::entities(&app, 0, "mortar").len()),
        (true, 0) => (false, 0)
    );
    utils::pin!(
        app,
        utils::done_at(ordered, human::MORTAR_TICKS),
        utils::entities(&app, 0, "mortar").len(),
        0 => 1
    );
}

#[test]
fn rising_provider_satisfies_nothing() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    utils::add_placement(&mut map, "training_camp", 24, 24, 0);
    utils::add_placement(&mut map, "farm", 28, 20, 0);
    let mut app = utils::game(map, &[(0, "gold", 270), (0, "wood", 120)]);
    let peasant = utils::entity(&app, 0, "peasant");
    let camp = utils::entity(&app, 0, "training_camp");

    // The peasant stands beside the site: it is founded the tick the order
    // lands.
    let founded = utils::send(
        &mut app,
        0,
        vec![utils::build(peasant, "blacksmith", 10, 10, true)],
    );
    utils::pin!(
        app,
        founded,
        utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
        [270, 120] => [120, 40]
    );
    let blacksmith = utils::entity(&app, 0, "blacksmith");

    // A blacksmith still rising unlocks nothing: the order is refused before
    // payment.
    utils::send_and_land(&mut app, 0, vec![utils::train(camp, "mortar")]);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [120, 40]);

    utils::pin!(
        app,
        utils::risen_at(founded, human::BLACKSMITH_RISE_TICKS),
        utils::rising(&app, blacksmith),
        true => false
    );

    // Risen, it unlocks the mortar: paid and out on time.
    let ordered = utils::send(&mut app, 0, vec![utils::train(camp, "mortar")]);
    utils::pin!(app, ordered, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [120, 40] => [0, 0]);
    utils::pin!(
        app,
        utils::done_at(ordered, human::MORTAR_TICKS),
        utils::entities(&app, 0, "mortar").len(),
        0 => 1
    );
}

//
// ─── Canceling ────────────────────────────────────────────────────────────────
//

#[test]
fn cancel_train_refunds_queued_unit() {
    let mut app = camp_and_farm(&[(0, "gold", 240)]);
    let camp = utils::entity(&app, 0, "training_camp");

    // The cancel of the third rides in the same frame: paid 240 − 3 × 80 and
    // given 80 back the tick they land.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::train(camp, "archer"),
            utils::train(camp, "archer"),
            utils::train(camp, "archer"),
            utils::cancel_train(camp, 2),
        ],
    );
    utils::pin!(
        app,
        landed,
        (utils::stocks(&app, 0, utils::GOLD_AND_WOOD), utils::train_queue_len(&app, camp)),
        ([240, 0], 0) => ([80, 0], 2)
    );

    // The two that remain are out in turn; the dropped third never follows.
    let outs = utils::queue_done_at(landed, human::ARCHER_TICKS, 3);
    for (count, &out) in outs[..2].iter().enumerate() {
        utils::pin!(app, out, utils::entities(&app, 0, "archer").len(), count => count + 1);
    }
    utils::run_until(&mut app, outs[2]);
    assert_eq!(utils::entities(&app, 0, "archer").len(), 2);
}

#[test]
fn cancel_train_drops_unit_in_progress_and_restarts_next() {
    let mut app = camp_and_farm(&[(0, "gold", 160)]);
    let camp = utils::entity(&app, 0, "training_camp");

    // 160 − 2 × 80 gold; the first archer is worked half its time.
    let ordered = utils::send(&mut app, 0, vec![utils::train(camp, "archer"); 2]);
    utils::pin!(app, ordered, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [160, 0] => [0, 0]);
    utils::run_until(&mut app, utils::done_at(ordered, human::ARCHER_TICKS / 2));

    // Dropping the one in progress gives its price back the tick the cancel
    // lands.
    let canceled = utils::send(&mut app, 0, vec![utils::cancel_train(camp, 0)]);
    utils::pin!(
        app,
        canceled,
        (utils::stocks(&app, 0, utils::GOLD_AND_WOOD), utils::train_queue_len(&app, camp)),
        ([0, 0], 2) => ([80, 0], 1)
    );

    // The one behind it starts over on the tick the cancel landed: the ticks
    // already worked belonged to the dropped archer.
    utils::pin!(
        app,
        utils::done_at(canceled, human::ARCHER_TICKS),
        utils::entities(&app, 0, "archer").len(),
        0 => 1
    );
}

#[test]
fn cancel_train_of_waiting_slot_keeps_progress_of_entry_in_work() {
    let mut app = camp_and_farm(&[(0, "gold", 160)]);
    let camp = utils::entity(&app, 0, "training_camp");

    // 160 − 2 × 80 gold; the first archer is worked half its time.
    let ordered = utils::send(&mut app, 0, vec![utils::train(camp, "archer"); 2]);
    utils::pin!(app, ordered, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [160, 0] => [0, 0]);
    let trained = utils::done_at(ordered, human::ARCHER_TICKS);
    utils::run_until(&mut app, utils::done_at(ordered, human::ARCHER_TICKS / 2));

    // The one waiting its turn: its price comes back the tick the cancel
    // lands.
    let canceled = utils::send(&mut app, 0, vec![utils::cancel_train(camp, 1)]);
    utils::pin!(
        app,
        canceled,
        (utils::stocks(&app, 0, utils::GOLD_AND_WOOD), utils::train_queue_len(&app, camp)),
        ([0, 0], 2) => ([80, 0], 1)
    );

    // The entry in work keeps its progress and is out on its own time; the
    // dropped one never follows.
    utils::pin!(app, trained, utils::entities(&app, 0, "archer").len(), 0 => 1);
    utils::run_until(&mut app, utils::done_at(trained + 1, human::ARCHER_TICKS));
    assert_eq!(utils::entities(&app, 0, "archer").len(), 1);
}

#[test]
fn cancel_train_past_queue_end_changes_nothing() {
    let mut app = camp_and_farm(&[(0, "gold", 80)]);
    let camp = utils::entity(&app, 0, "training_camp");

    // A cancel of a slot past the queue's end rides with the only order:
    // it is paid, and nothing paid back.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::train(camp, "archer"), utils::cancel_train(camp, 7)],
    );
    utils::pin!(
        app,
        landed,
        (utils::stocks(&app, 0, utils::GOLD_AND_WOOD), utils::train_queue_len(&app, camp)),
        ([80, 0], 0) => ([0, 0], 1)
    );

    utils::pin!(
        app,
        utils::done_at(landed, human::ARCHER_TICKS),
        utils::entities(&app, 0, "archer").len(),
        0 => 1
    );
}

#[test]
fn cancel_train_ignores_rival_trainer() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "training_camp", 20, 10, 1);
    utils::add_placement(&mut map, "farm", 20, 20, 1);
    let mut app = utils::game(map, &[(1, "gold", 80)]);
    let camp = utils::entity(&app, 1, "training_camp");

    // The rival queues an archer in its own frame.
    let ordered = utils::send(&mut app, 1, vec![utils::train(camp, "archer")]);
    utils::pin!(app, ordered, utils::stocks(&app, 1, utils::GOLD_AND_WOOD), [80, 0] => [0, 0]);

    // Player 0's cancel lands and changes nothing.
    utils::send_and_land(&mut app, 0, vec![utils::cancel_train(camp, 0)]);
    assert_eq!(
        utils::train_queue_len(&app, camp),
        1,
        "a player cancels only its own production"
    );
    assert_eq!(
        utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
        [0, 0],
        "and is paid nothing for a rival's"
    );
    assert_eq!(utils::stocks(&app, 1, utils::GOLD_AND_WOOD), [0, 0]);

    // The rival's archer is out on time.
    utils::pin!(
        app,
        utils::done_at(ordered, human::ARCHER_TICKS),
        utils::entities(&app, 1, "archer").len(),
        0 => 1
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// A game with player 0's training camp and the farm that feeds it on a 32×32
/// field.
fn camp_and_farm(stockpile: &[(PlayerId, &str, u32)]) -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "training_camp", 10, 10, 0);
    utils::add_placement(&mut map, "farm", 20, 20, 0);
    utils::game(map, stockpile)
}
