//! Research: paid at issue, worked by its researcher, completed once per player, landing its buff through the stat fold; a player's cancel gives the price back.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::{
    content::entity_stats::EntityStatId,
    math::FixedU64,
    simulation::{
        command::PlayerCommand, components::stance::Stance, session::player_id::PlayerId,
    },
};

use utils::human;

//
// ─── Research lifecycle ───────────────────────────────────────────────────────
//

#[test]
fn research_pays_at_issue_and_completes() {
    let mut app = smithy(&[(0, "gold", 150), (0, "wood", 50)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let blacksmith = utils::entity(&app, 0, "blacksmith");

    // Paid the tick the order lands.
    let landed = utils::send(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    utils::pin!(app, landed, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [150, 50] => [50, 0]);

    // Iron weapons takes its ticks from the landing tick on.
    utils::pin!(
        app,
        utils::done_at(landed, human::IRON_WEAPONS_TICKS),
        utils::research_completed(&app, 0, iron_weapons),
        false => true
    );
    // Completion charges and returns nothing.
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [50, 0]);
}

#[test]
fn completed_research_buffs_existing_and_new_units() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "blacksmith", 10, 10, 0);
    utils::add_placement(&mut map, "archer", 5, 5, 0);
    utils::add_placement(&mut map, "training_camp", 20, 10, 0);
    utils::add_placement(&mut map, "farm", 20, 20, 0);
    let mut app = utils::game(map, &[(0, "gold", 180), (0, "wood", 50)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let blacksmith = utils::entity(&app, 0, "blacksmith");
    let camp = utils::entity(&app, 0, "training_camp");
    let veteran = utils::entity(&app, 0, "archer");

    let landed = utils::send_and_land(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    let done = utils::done_at(landed, human::IRON_WEAPONS_TICKS);

    // The buff reaches the archer that predates it at the fold of the tick
    // after the research is done.
    utils::pin!(app, done, utils::research_completed(&app, 0, iron_weapons), false => true);
    utils::pin!(
        app,
        done + 1,
        utils::effective_stat(&app, veteran, EntityStatId::DAMAGE),
        FixedU64::from_num(6) => FixedU64::from_num(8)
    );

    // ...and one trained after it is born with the buff, on the tick its
    // training is done.
    let ordered = utils::send_and_land(&mut app, 0, vec![utils::train(camp, "archer")]);
    utils::pin!(
        app,
        utils::done_at(ordered, human::ARCHER_TICKS),
        utils::entities(&app, 0, "archer").len(),
        1 => 2
    );
    let recruit = utils::entities(&app, 0, "archer")
        .into_iter()
        .find(|&id| id != veteran)
        .expect("the archer is trained");
    assert_eq!(
        utils::effective_stat(&app, recruit, EntityStatId::DAMAGE),
        FixedU64::from_num(8)
    );
}

#[test]
fn completed_research_refuses_repeat() {
    let mut app = smithy(&[(0, "gold", 200), (0, "wood", 100)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let blacksmith = utils::entity(&app, 0, "blacksmith");

    let landed = utils::send(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    utils::pin!(app, landed, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [200, 100] => [100, 50]);
    utils::pin!(
        app,
        utils::done_at(landed, human::IRON_WEAPONS_TICKS),
        utils::research_completed(&app, 0, iron_weapons),
        false => true
    );

    // A repeat is refused before payment: on the tick it lands, and after.
    let repeat = utils::send_and_land(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [100, 50]);
    utils::run_until(&mut app, utils::done_at(repeat, human::IRON_WEAPONS_TICKS));
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [100, 50]);
}

#[test]
fn research_under_way_blocks_second_start() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "blacksmith", 10, 10, 0);
    utils::add_placement(&mut map, "blacksmith", 20, 20, 0);
    let mut app = utils::game(map, &[(0, "gold", 200), (0, "wood", 100)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let [first, second] = utils::entities(&app, 0, "blacksmith")[..] else {
        unreachable!("two blacksmiths are placed")
    };

    // The second lands while the first order is in flight, anywhere in the
    // player's holdings: one topic, one payment, on the landing tick.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::research(first, iron_weapons),
            utils::research(second, iron_weapons),
        ],
    );
    utils::pin!(app, landed, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [200, 100] => [100, 50]);

    utils::pin!(
        app,
        utils::done_at(landed, human::IRON_WEAPONS_TICKS),
        utils::research_completed(&app, 0, iron_weapons),
        false => true
    );
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [100, 50]);
}

#[test]
fn queued_research_starts_when_one_ahead_is_done() {
    let mut app = smithy(&[(0, "gold", 180), (0, "wood", 90)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let vitality_drill = utils::research_id(&app, "vitality_drill");
    let blacksmith = utils::entity(&app, 0, "blacksmith");

    // Two topics on one blacksmith, both paid as they land: 180 − 100 − 80
    // gold, 90 − 50 − 40 wood.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::research(blacksmith, iron_weapons),
            utils::research(blacksmith, vitality_drill),
        ],
    );
    utils::pin!(app, landed, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [180, 90] => [0, 0]);

    // Iron weapons runs first; vitality drill waits its turn and starts the
    // tick after iron weapons is done.
    let done = utils::done_at(landed, human::IRON_WEAPONS_TICKS);
    utils::pin!(app, done, utils::research_completed(&app, 0, iron_weapons), false => true);
    utils::pin!(
        app,
        utils::done_at(done + 1, human::VITALITY_DRILL_TICKS),
        utils::research_completed(&app, 0, vitality_drill),
        false => true
    );
}

#[test]
fn researcher_death_keeps_price_spent_and_frees_topic() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "blacksmith", 10, 10, 0);
    utils::add_placement(&mut map, "blacksmith", 20, 20, 0);
    for y in 5..11 {
        utils::add_placement(&mut map, "archer", 21, y, 1);
    }
    let mut app = utils::game(map, &[(0, "gold", 200), (0, "wood", 100)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let [doomed, spare] = utils::entities(&app, 0, "blacksmith")[..] else {
        unreachable!("two blacksmiths are placed")
    };
    let raiders = utils::entities(&app, 1, "archer");

    let landed = utils::send(&mut app, 0, vec![utils::research(doomed, iron_weapons)]);
    utils::pin!(app, landed, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [200, 100] => [100, 50]);

    // The rival's archers bring the researcher down before the topic is done.
    // A researcher lost takes its payment with it: by the tick the topic would
    // have been done, the price stays spent and nothing is completed.
    let attacked = utils::send(
        &mut app,
        1,
        vec![
            utils::select_all(raiders),
            utils::set_stance(Stance::HoldFire),
            utils::attack(doomed, true),
        ],
    );
    // The raiders walk in and it falls 101 ticks after their attack lands
    // (measured).
    utils::pin!(app, attacked + 101, utils::alive(&app, doomed), true => false);
    utils::run_until(&mut app, utils::done_at(landed, human::IRON_WEAPONS_TICKS));
    assert!(!utils::research_completed(&app, 0, iron_weapons));
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [100, 50]);

    // Nothing holds the topic: the spare blacksmith starts it fresh, paid
    // again, and runs its whole time.
    let restarted = utils::send(&mut app, 0, vec![utils::research(spare, iron_weapons)]);
    utils::pin!(app, restarted, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [100, 50] => [0, 0]);
    utils::pin!(
        app,
        utils::done_at(restarted, human::IRON_WEAPONS_TICKS),
        utils::research_completed(&app, 0, iron_weapons),
        false => true
    );
}

//
// ─── Canceling ────────────────────────────────────────────────────────────────
//

#[test]
fn cancel_research_refunds_topic_and_frees_it() {
    let mut app = smithy(&[(0, "gold", 150), (0, "wood", 50)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let blacksmith = utils::entity(&app, 0, "blacksmith");

    let started = utils::send(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    utils::pin!(app, started, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [150, 50] => [50, 0]);

    // The player calls it off: the full price comes back the tick the cancel
    // lands.
    let canceled = utils::send(
        &mut app,
        0,
        vec![utils::cancel_research(blacksmith, iron_weapons)],
    );
    utils::pin!(app, canceled, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [50, 0] => [150, 50]);
    assert!(!utils::research_completed(&app, 0, iron_weapons));

    // The topic is free again: a fresh start is paid and runs its whole time.
    let landed = utils::send(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    utils::pin!(app, landed, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [150, 50] => [50, 0]);
    utils::pin!(
        app,
        utils::done_at(landed, human::IRON_WEAPONS_TICKS),
        utils::research_completed(&app, 0, iron_weapons),
        false => true
    );
}

#[test]
fn cancel_research_ignores_topic_not_in_flight() {
    let mut app = smithy(&[(0, "gold", 150), (0, "wood", 50)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let vitality_drill = utils::research_id(&app, "vitality_drill");
    let blacksmith = utils::entity(&app, 0, "blacksmith");

    // A cancel of vitality drill, which this blacksmith is not working, lands
    // with the start: it pays nothing and stops nothing.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::research(blacksmith, iron_weapons),
            utils::cancel_research(blacksmith, vitality_drill),
        ],
    );
    utils::pin!(app, landed, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [150, 50] => [50, 0]);

    utils::pin!(
        app,
        utils::done_at(landed, human::IRON_WEAPONS_TICKS),
        utils::research_completed(&app, 0, iron_weapons),
        false => true
    );
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [50, 0]);
}

#[test]
fn cancel_research_reaches_topic_still_waiting_its_turn() {
    let mut app = smithy(&[(0, "gold", 180), (0, "wood", 90)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let vitality_drill = utils::research_id(&app, "vitality_drill");
    let blacksmith = utils::entity(&app, 0, "blacksmith");

    // Two topics on one blacksmith: iron weapons runs, vitality drill waits.
    // Both are paid as they land: 180 − 100 − 80 gold, 90 − 50 − 40 wood.
    let landed = utils::send(
        &mut app,
        0,
        vec![
            utils::research(blacksmith, iron_weapons),
            utils::research(blacksmith, vitality_drill),
        ],
    );
    utils::pin!(app, landed, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [180, 90] => [0, 0]);
    let done = utils::done_at(landed, human::IRON_WEAPONS_TICKS);

    // Vitality drill's price comes back though it never started, the tick the
    // cancel lands.
    let canceled = utils::send(
        &mut app,
        0,
        vec![utils::cancel_research(blacksmith, vitality_drill)],
    );
    utils::pin!(app, canceled, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [0, 0] => [80, 40]);

    // Iron weapons is untouched and done on time; vitality drill never is,
    // not even by the tick it would have finished, queued behind it.
    utils::pin!(app, done, utils::research_completed(&app, 0, iron_weapons), false => true);
    utils::run_until(
        &mut app,
        utils::done_at(done + 1, human::VITALITY_DRILL_TICKS),
    );
    assert!(!utils::research_completed(&app, 0, vitality_drill));
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [80, 40]);
}

#[test]
fn cancel_research_twice_in_one_frame_pays_once() {
    let mut app = smithy(&[(0, "gold", 150), (0, "wood", 50)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let blacksmith = utils::entity(&app, 0, "blacksmith");

    let landed = utils::send(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    utils::pin!(app, landed, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [150, 50] => [50, 0]);

    // Both cancels land in one frame: the second finds the entry the first
    // already marked and pays nothing for it. 50 + 100 gold and 0 + 50 wood
    // once, not twice.
    let canceled = utils::send(
        &mut app,
        0,
        vec![
            utils::cancel_research(blacksmith, iron_weapons),
            utils::cancel_research(blacksmith, iron_weapons),
        ],
    );
    utils::pin!(app, canceled, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [50, 0] => [150, 50]);
    utils::run_until(&mut app, utils::done_at(landed, human::IRON_WEAPONS_TICKS));
    assert!(!utils::research_completed(&app, 0, iron_weapons));
}

#[test]
fn stop_leaves_research_running() {
    let mut app = smithy(&[(0, "gold", 150), (0, "wood", 50)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let blacksmith = utils::entity(&app, 0, "blacksmith");
    // The stop reads the selection, so the blacksmith is selected first.
    utils::send_and_land(&mut app, 0, vec![utils::select(blacksmith)]);
    let landed = utils::send(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    utils::pin!(app, landed, utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [150, 50] => [50, 0]);

    // A research stands through a stop: nothing comes back, and the topic is
    // done on time.
    utils::send_and_land(&mut app, 0, vec![PlayerCommand::Stop]);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [50, 0]);
    utils::pin!(
        app,
        utils::done_at(landed, human::IRON_WEAPONS_TICKS),
        utils::research_completed(&app, 0, iron_weapons),
        false => true
    );
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [50, 0]);
}

#[test]
fn cancel_research_beside_stop_in_one_frame_still_refunds_and_drops_topic() {
    for order in ["cancel then stop", "stop then cancel"] {
        let mut app = smithy(&[(0, "gold", 150), (0, "wood", 50)]);
        let iron_weapons = utils::research_id(&app, "iron_weapons");
        let blacksmith = utils::entity(&app, 0, "blacksmith");
        // The stop reads the selection, so the blacksmith is selected first.
        utils::send_and_land(&mut app, 0, vec![utils::select(blacksmith)]);
        let landed = utils::send(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
        utils::pin!(
            app,
            landed,
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            [150, 50] => [50, 0],
            "{order}"
        );

        // The stop's advisory mark neither hides the entry from the cancel
        // nor demotes the mandatory mark the cancel leaves, whichever lands
        // first: the topic is paid back once, on the landing tick, and
        // dropped.
        let canceled = utils::send(
            &mut app,
            0,
            match order {
                "cancel then stop" => {
                    vec![
                        utils::cancel_research(blacksmith, iron_weapons),
                        PlayerCommand::Stop,
                    ]
                }
                "stop then cancel" => {
                    vec![
                        PlayerCommand::Stop,
                        utils::cancel_research(blacksmith, iron_weapons),
                    ]
                }
                _ => unreachable!("the two orders above"),
            },
        );
        utils::pin!(
            app,
            canceled,
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            [50, 0] => [150, 50],
            "{order}"
        );
        utils::run_until(&mut app, utils::done_at(landed, human::IRON_WEAPONS_TICKS));
        assert!(!utils::research_completed(&app, 0, iron_weapons), "{order}");
    }
}

#[test]
fn cancel_research_ignores_rival_researcher() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "blacksmith", 20, 20, 1);
    let mut app = utils::game(map, &[(1, "gold", 150), (1, "wood", 50)]);
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let blacksmith = utils::entity(&app, 1, "blacksmith");

    // The rival starts iron weapons in its own frame.
    let landed = utils::send(&mut app, 1, vec![utils::research(blacksmith, iron_weapons)]);
    utils::pin!(app, landed, utils::stocks(&app, 1, utils::GOLD_AND_WOOD), [150, 50] => [50, 0]);

    // Player 0's cancel lands and changes nothing, on its tick or after.
    let canceled = utils::send_and_land(
        &mut app,
        0,
        vec![utils::cancel_research(blacksmith, iron_weapons)],
    );
    assert_eq!(
        utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
        [0, 0],
        "a player cancels only its own research, and is paid nothing for a rival's"
    );
    assert_eq!(
        utils::stocks(&app, 1, utils::GOLD_AND_WOOD),
        [50, 0],
        "the rival keeps what it paid"
    );
    utils::run_until(&mut app, canceled + 1);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [0, 0]);
    assert_eq!(utils::stocks(&app, 1, utils::GOLD_AND_WOOD), [50, 0]);

    // Its topic completes on time.
    utils::pin!(
        app,
        utils::done_at(landed, human::IRON_WEAPONS_TICKS),
        utils::research_completed(&app, 1, iron_weapons),
        false => true
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// A game with one blacksmith of player 0's on a 32×32 field.
fn smithy(stockpile: &[(PlayerId, &str, u32)]) -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "blacksmith", 10, 10, 0);
    utils::game(map, stockpile)
}
