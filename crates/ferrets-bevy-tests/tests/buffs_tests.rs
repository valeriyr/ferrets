//! Buffs: unit and player buffs, their terms, and how they fold together.

mod utils;

use ferrets_bevy::{
    content::{entity_stats::EntityStatId, pool::PoolInitial, pool_def::PoolId},
    math::FixedU64,
    network::message::{self, Message, gameplay::GameplayMessage},
    simulation::input::PlayerFrame,
};

use utils::{human, shared};

//
// ─── Unit buffs ───────────────────────────────────────────────────────────────
//

#[test]
fn cast_buff_raises_bearer_stat_for_its_term_then_reverts() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "archer",
        5,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    let mut app = utils::game(map, &[]);
    let archer = utils::entity(&app, 0, "archer");
    let battle_focus = utils::skill_id(&app, "battle_focus");

    // Battle focus is paid in energy the tick it lands: 60 − 30, and the tick's
    // 0.1 of regen.
    let cast = utils::send(&mut app, 0, vec![utils::use_skill(archer, battle_focus)]);
    utils::pin!(
        app,
        cast,
        utils::pool(&app, archer, PoolId::ENERGY),
        FixedU64::from_num(60) => FixedU64::lit("30.1")
    );

    // Battle focus is the archer's cast, an order it runs after the tick's
    // stat fold, so the frenzy it puts on the archer joins its stats on the
    // next tick and stands for its term: 6 damage, half again while it lasts.
    let frenzied = cast + 1;
    utils::pin!(
        app,
        frenzied,
        utils::effective_stat(&app, archer, EntityStatId::DAMAGE),
        FixedU64::from_num(6) => FixedU64::from_num(9)
    );
    utils::pin!(
        app,
        utils::done_at(frenzied, shared::FRENZY_TICKS) + 1,
        utils::effective_stat(&app, archer, EntityStatId::DAMAGE),
        FixedU64::from_num(9) => FixedU64::from_num(6)
    );
}

//
// ─── Player buffs ─────────────────────────────────────────────────────────────
//

#[test]
fn player_buff_reaches_every_owned_unit_only() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "archer", 5, 5, 0);
    utils::add_placement(&mut map, "archer", 7, 5, 0);
    utils::add_placement(&mut map, "archer", 25, 25, 1);
    let mut app = utils::game(map, &[(0, "gold", 50)]);
    let [first, second] = utils::entities(&app, 0, "archer")[..] else {
        unreachable!("two archers of player 0's are placed")
    };
    let rival = utils::entity(&app, 1, "archer");
    let war_drums = utils::skill_id(&app, "war_drums");

    // War drums is paid the tick it lands, and its owner's every unit moves
    // half again as fast from that tick: 0.3 → 0.45. The rival's archer takes
    // nothing from it.
    let cast = utils::send(&mut app, 0, vec![utils::use_player_skill(war_drums)]);
    utils::pin!(
        app,
        cast,
        (
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::effective_stat(&app, first, EntityStatId::SPEED),
            utils::effective_stat(&app, second, EntityStatId::SPEED),
            utils::effective_stat(&app, rival, EntityStatId::SPEED)
        ),
        ([50, 0], FixedU64::lit("0.3"), FixedU64::lit("0.3"), FixedU64::lit("0.3"))
            => ([0, 0], FixedU64::lit("0.45"), FixedU64::lit("0.45"), FixedU64::lit("0.3"))
    );
}

#[test]
fn player_skill_pays_boosts_expires_and_cools_down() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "archer", 5, 5, 0);
    let mut app = utils::game(map, &[(0, "gold", 150)]);
    let archer = utils::entity(&app, 0, "archer");
    let war_drums = utils::skill_id(&app, "war_drums");

    // The first cast pays 50 and boosts from the tick it lands.
    let cast = utils::send(&mut app, 0, vec![utils::use_player_skill(war_drums)]);
    utils::pin!(
        app,
        cast,
        (
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::effective_stat(&app, archer, EntityStatId::SPEED)
        ),
        ([150, 0], FixedU64::lit("0.3")) => ([100, 0], FixedU64::lit("0.45"))
    );

    // A second cast while the skill cools down is refused: nothing paid,
    // nothing stacked.
    utils::send_and_land(&mut app, 0, vec![utils::use_player_skill(war_drums)]);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [100, 0]);

    // The buff runs out while the cooldown still runs.
    utils::pin!(
        app,
        utils::done_at(cast, shared::WAR_DRUMS_TICKS) + 1,
        utils::effective_stat(&app, archer, EntityStatId::SPEED),
        FixedU64::lit("0.45") => FixedU64::lit("0.3")
    );

    // The cooldown counts from the first cast's landing. Two casts sent a tick
    // apart: one lands on the cooldown's last tick and is refused, the next
    // lands the tick after and pays and boosts.
    utils::run_until_can_send_for(&mut app, cast + shared::WAR_DRUMS_COOLDOWN_TICKS - 1);
    let refused = utils::send(&mut app, 0, vec![utils::use_player_skill(war_drums)]);
    utils::step(&mut app);
    let paid = utils::send(&mut app, 0, vec![utils::use_player_skill(war_drums)]);
    utils::run_until(&mut app, refused);
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [100, 0]);
    utils::pin!(
        app,
        paid,
        (
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::effective_stat(&app, archer, EntityStatId::SPEED)
        ),
        ([100, 0], FixedU64::lit("0.3")) => ([50, 0], FixedU64::lit("0.45"))
    );
}

#[test]
fn unknown_player_skill_is_ignored() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "archer", 5, 5, 0);
    let mut app = utils::game(map, &[(0, "gold", 50)]);
    let archer = utils::entity(&app, 0, "archer");

    // A war drums cast as a peer puts it on the wire, its skill id bytes then
    // changed to one no content holds: a frame ends with the cast's id (two
    // bytes), its caster and its target (a byte each).
    let frame = PlayerFrame {
        player: 0,
        tick: 0,
        commands: vec![utils::use_player_skill(utils::skill_id(&app, "war_drums"))],
    };
    let mut bytes = message::encode(&Message::Gameplay(GameplayMessage::Frames(vec![frame])))
        .expect("a frame encodes");
    let id = bytes.len() - 4;
    bytes[id..id + 2].copy_from_slice(&u16::MAX.to_le_bytes());
    let Ok(Message::Gameplay(GameplayMessage::Frames(frames))) = message::decode(&bytes) else {
        unreachable!("the changed bytes decode as a frame")
    };
    let [PlayerFrame { commands, .. }] = &frames[..] else {
        unreachable!("one frame was encoded")
    };

    // Nothing is paid and nothing laid over the player's units, on the tick
    // it lands or after.
    let landed = utils::send_and_land(&mut app, 0, commands.clone());
    assert_eq!(utils::stocks(&app, 0, utils::GOLD_AND_WOOD), [50, 0]);
    assert_eq!(
        utils::effective_stat(&app, archer, EntityStatId::SPEED),
        FixedU64::lit("0.3")
    );
    utils::run_until(&mut app, landed + 1);
    assert_eq!(
        utils::effective_stat(&app, archer, EntityStatId::SPEED),
        FixedU64::lit("0.3")
    );
}

//
// ─── Folding ──────────────────────────────────────────────────────────────────
//

#[test]
fn unit_buff_and_player_buff_fold_together() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "archer",
        5,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    let mut app = utils::game(map, &[(0, "gold", 50)]);
    let archer = utils::entity(&app, 0, "archer");
    let battle_focus = utils::skill_id(&app, "battle_focus");
    let war_drums = utils::skill_id(&app, "war_drums");

    // War drums is a player's cast, applied as the command lands and folded
    // into this tick's stats; battle focus is the archer's cast, an order it
    // runs after this tick's fold, so its frenzy joins on the next, its
    // percentage summed with the drums': 0.3 × (1 + 0.5) = 0.45, then
    // 0.3 × (1 + 0.5 + 1) = 0.75.
    let cast = utils::send(
        &mut app,
        0,
        vec![
            utils::use_player_skill(war_drums),
            utils::use_skill(archer, battle_focus),
        ],
    );
    utils::pin!(
        app,
        cast,
        utils::effective_stat(&app, archer, EntityStatId::SPEED),
        FixedU64::lit("0.3") => FixedU64::lit("0.45")
    );
    utils::pin!(
        app,
        cast + 1,
        utils::effective_stat(&app, archer, EntityStatId::SPEED),
        FixedU64::lit("0.45") => FixedU64::lit("0.75")
    );
}

#[test]
fn flat_modifier_adds_before_percent_multiplies() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "archer",
        5,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    utils::add_placement(&mut map, "blacksmith", 20, 20, 0);
    let mut app = utils::game(map, &[(0, "gold", 100), (0, "wood", 50)]);
    let archer = utils::entity(&app, 0, "archer");
    let blacksmith = utils::entity(&app, 0, "blacksmith");
    let iron_weapons = utils::research_id(&app, "iron_weapons");
    let battle_focus = utils::skill_id(&app, "battle_focus");

    // Iron weapons is a player buff of 2 flat damage, which the archer's 6
    // takes from the tick after the research is done.
    let started = utils::send(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    utils::pin!(
        app,
        utils::done_at(started, human::IRON_WEAPONS_TICKS) + 1,
        utils::effective_stat(&app, archer, EntityStatId::DAMAGE),
        FixedU64::from_num(6) => FixedU64::from_num(8)
    );

    // Battle focus's frenzy, half again, joins the tick after the cast: the
    // flat 2 is added before the percentage multiplies, (6 + 2) × 1.5 = 12,
    // not 6 × 1.5 + 2 = 11.
    let cast = utils::send(&mut app, 0, vec![utils::use_skill(archer, battle_focus)]);
    utils::pin!(
        app,
        cast + 1,
        utils::effective_stat(&app, archer, EntityStatId::DAMAGE),
        FixedU64::from_num(8) => FixedU64::from_num(12)
    );
}
