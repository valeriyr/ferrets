//! Skills: what a cast costs, what it requires, and whom it may be aimed at.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::{
    content::{entity_stats::EntityStatId, pool::PoolInitial, pool_def::PoolId},
    geometry::cell_pos::CellPos,
    math::FixedU64,
    simulation::{command::SkillTarget, cooldown::Cooldown, session::player_id::PlayerId},
};

use utils::orc;

//
// ─── Costs and requirements ───────────────────────────────────────────────────
//

#[test]
fn skill_requirement_gates_cast() {
    let mut app = grunt_and_war_camp(&[(0, "gold", 160)]);
    let grunt = utils::entity(&app, 0, "grunt");
    let war_camp = utils::entity(&app, 0, "war_camp");
    let blood_rite = utils::skill_id(&app, "blood_rite");
    let frenzy_ritual = utils::research_id(&app, "frenzy_ritual");

    // Blood rite requires the frenzy ritual: cast before it, it is refused,
    // nothing paid and nothing cooling, and no frenzy follows the tick after.
    let refused = utils::send_and_land(&mut app, 0, vec![utils::use_skill(grunt, blood_rite)]);
    assert_eq!(
        (
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::pool(&app, grunt, PoolId::HEALTH),
            utils::cooldown(&app, grunt, blood_rite)
        ),
        ([160, 0], FixedU64::from_num(60), Cooldown::Ready)
    );
    utils::run_until(&mut app, refused + 1);
    assert_eq!(
        utils::effective_stat(&app, grunt, EntityStatId::DAMAGE),
        FixedU64::from_num(10)
    );

    // The ritual is paid as its order lands and done on its tick.
    let started = utils::send(&mut app, 0, vec![utils::research(war_camp, frenzy_ritual)]);
    utils::pin!(
        app,
        started,
        utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
        [160, 0] => [10, 0]
    );
    let researched = utils::done_at(started, orc::FRENZY_RITUAL_TICKS);
    utils::pin!(
        app,
        researched,
        utils::research_completed(&app, 0, frenzy_ritual),
        false => true
    );

    // The same cast now lands: it pays the tick it lands, and the frenzy it
    // puts on the grunt joins its stats the tick after, 10 damage half again.
    let cast = utils::send(&mut app, 0, vec![utils::use_skill(grunt, blood_rite)]);
    utils::pin!(
        app,
        cast,
        (
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::pool(&app, grunt, PoolId::HEALTH)
        ),
        ([10, 0], FixedU64::from_num(60)) => ([0, 0], FixedU64::lit("52.05"))
    );
    utils::pin!(
        app,
        cast + 1,
        utils::effective_stat(&app, grunt, EntityStatId::DAMAGE),
        FixedU64::from_num(10) => FixedU64::from_num(15)
    );
}

#[test]
fn skill_pays_health_and_resource_cost() {
    let mut app = researched_rite(160);
    let grunt = utils::entity(&app, 0, "grunt");
    let blood_rite = utils::skill_id(&app, "blood_rite");

    // Blood rite costs 8 health and 10 gold, paid the tick it lands, and its
    // cooldown starts that tick; the grunt's 0.05 of regen comes after.
    let cast = utils::send(&mut app, 0, vec![utils::use_skill(grunt, blood_rite)]);
    utils::pin!(
        app,
        cast,
        (
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::pool(&app, grunt, PoolId::HEALTH),
            utils::cooldown(&app, grunt, blood_rite)
        ),
        ([10, 0], FixedU64::from_num(60), Cooldown::Ready)
            => (
                [0, 0],
                FixedU64::lit("52.05"),
                Cooldown::Cooling { remaining: orc::BLOOD_RITE_COOLDOWN_TICKS - 1 }
            )
    );

    // What was paid for lands: the frenzy joins the grunt's stats the tick
    // after, 10 damage half again.
    utils::pin!(
        app,
        cast + 1,
        utils::effective_stat(&app, grunt, EntityStatId::DAMAGE),
        FixedU64::from_num(10) => FixedU64::from_num(15)
    );
}

#[test]
fn skill_with_unaffordable_resource_cost_is_refused() {
    let mut app = researched_rite(150);
    let grunt = utils::entity(&app, 0, "grunt");
    let blood_rite = utils::skill_id(&app, "blood_rite");

    // The ritual spent all 150 gold: the cast's 10 cannot be paid, so nothing
    // is, the cooldown stays ready and no frenzy follows.
    let refused = utils::send_and_land(&mut app, 0, vec![utils::use_skill(grunt, blood_rite)]);
    assert_eq!(
        (
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::pool(&app, grunt, PoolId::HEALTH),
            utils::cooldown(&app, grunt, blood_rite)
        ),
        ([0, 0], FixedU64::from_num(60), Cooldown::Ready)
    );
    utils::run_until(&mut app, refused + 1);
    assert_eq!(
        utils::effective_stat(&app, grunt, EntityStatId::DAMAGE),
        FixedU64::from_num(10)
    );
}

//
// ─── Targets ──────────────────────────────────────────────────────────────────
//

#[test]
fn heal_restores_up_to_maximum() {
    let mut app = shaman_and_targets();
    let shaman = utils::entity(&app, 0, "shaman");
    let archer = utils::entity(&app, 0, "archer");
    let second_wind = utils::skill_id(&app, "second_wind");

    // Second wind heals 15 the tick it lands: 30 + 15 is held at the archer's
    // 40. The 20 energy is paid then, and the shaman's 0.2 of regen comes
    // after.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            shaman,
            second_wind,
            SkillTarget::Entity(archer),
        )],
    );
    utils::pin!(
        app,
        cast,
        (
            utils::pool(&app, archer, PoolId::HEALTH),
            utils::pool(&app, shaman, PoolId::ENERGY),
            utils::cooldown(&app, shaman, second_wind)
        ),
        (FixedU64::from_num(30), FixedU64::from_num(80), Cooldown::Ready)
            => (
                FixedU64::from_num(40),
                FixedU64::lit("60.2"),
                Cooldown::Cooling { remaining: orc::SECOND_WIND_COOLDOWN_TICKS - 1 }
            )
    );
}

#[test]
fn buff_cast_on_enemy_target_lands() {
    let mut app = shaman_and_targets();
    let shaman = utils::entity(&app, 0, "shaman");
    let [rival, _] = utils::entities(&app, 1, "grunt")[..] else {
        unreachable!("two grunts of player 1's are placed")
    };
    let withering = utils::skill_id(&app, "withering");

    // Withering is paid and cools down from the tick it lands, and lowers the
    // rival grunt's health ceiling by 30% the tick after, its full health
    // with it: 60 × 0.7, a hair under 42 in fixed point.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            shaman,
            withering,
            SkillTarget::Entity(rival),
        )],
    );
    utils::pin!(
        app,
        cast,
        utils::cooldown(&app, shaman, withering),
        Cooldown::Ready => Cooldown::Cooling { remaining: orc::WITHERING_COOLDOWN_TICKS - 1 }
    );
    utils::pin!(
        app,
        cast + 1,
        (
            utils::effective_stat(&app, rival, EntityStatId::MAX_HEALTH),
            utils::pool(&app, rival, PoolId::HEALTH)
        ),
        (FixedU64::from_num(60), FixedU64::from_num(60))
            => (FixedU64::lit("41.9999999972"), FixedU64::lit("41.9999999972"))
    );
}

#[test]
fn skill_aimed_where_it_cannot_land_is_refused() {
    // Each aim is refused at the command: on the tick it lands, where a cast
    // would pay and start cooling, the shaman's full 80 energy stays 80 and
    // its cooldown stays ready.
    let mut app = shaman_and_targets();
    let shaman = utils::entity(&app, 0, "shaman");
    let [rival, unseen] = utils::entities(&app, 1, "grunt")[..] else {
        unreachable!("two grunts of player 1's are placed")
    };
    let farm = utils::entity(&app, 0, "pig_farm");
    let second_wind = utils::skill_id(&app, "second_wind");
    let withering = utils::skill_id(&app, "withering");
    let fog_cloud = utils::skill_id(&app, "fog_cloud");
    let aims = [
        (
            "a heal with no target",
            utils::use_skill(shaman, second_wind),
            second_wind,
        ),
        (
            "a heal on a rival, not a friend",
            utils::use_skill_on(shaman, second_wind, SkillTarget::Entity(rival)),
            second_wind,
        ),
        (
            "a heal on a building, not the living",
            utils::use_skill_on(shaman, second_wind, SkillTarget::Entity(farm)),
            second_wind,
        ),
        (
            "a curse on a rival no one of the side sees",
            utils::use_skill_on(shaman, withering, SkillTarget::Entity(unseen)),
            withering,
        ),
        (
            "a fog cloud past the map's edge",
            utils::use_skill_on(shaman, fog_cloud, SkillTarget::Cell(CellPos::new(5, 40))),
            fog_cloud,
        ),
    ];
    for (aim, command, skill) in aims {
        utils::send_and_land(&mut app, 0, vec![command]);
        assert_eq!(
            (
                utils::pool(&app, shaman, PoolId::ENERGY),
                utils::cooldown(&app, shaman, skill)
            ),
            (FixedU64::from_num(80), Cooldown::Ready),
            "{aim}"
        );
    }
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// A game on a 32×32 field with player 0's grunt at (5, 5), its war camp and
/// the pig farm the frenzy ritual requires out of the way.
fn grunt_and_war_camp(stockpile: &[(PlayerId, &str, u32)]) -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 5, 5, 0);
    utils::add_placement(&mut map, "war_camp", 20, 20, 0);
    utils::add_placement(&mut map, "pig_farm", 10, 20, 0);
    utils::game(map, stockpile)
}

/// [`grunt_and_war_camp`] with `gold` in the stockpile and the frenzy ritual
/// researched: its 150 gold paid on the tick the order lands, the ritual done
/// on its tick, and the session run to the tick after.
fn researched_rite(gold: u32) -> App {
    let mut app = grunt_and_war_camp(&[(0, "gold", gold)]);
    let war_camp = utils::entity(&app, 0, "war_camp");
    let frenzy_ritual = utils::research_id(&app, "frenzy_ritual");
    let started = utils::send(&mut app, 0, vec![utils::research(war_camp, frenzy_ritual)]);
    utils::pin!(
        app,
        started,
        utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
        [gold, 0] => [gold - 150, 0]
    );
    let researched = utils::done_at(started, orc::FRENZY_RITUAL_TICKS);
    utils::pin!(
        app,
        researched,
        utils::research_completed(&app, 0, frenzy_ritual),
        false => true
    );
    utils::run_until(&mut app, researched + 1);
    app
}

/// A game on a 32×32 field with player 0's shaman at (5, 5), its energy full;
/// its own archer at (6, 6), 30 of 40 health; its own pig farm at (5, 8); a
/// rival grunt of player 1's at (12, 5), in the shaman's sight and out of the
/// grunt's acquire range; and a second rival grunt at (25, 25), out of all of
/// player 0's sight.
fn shaman_and_targets() -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "shaman",
        5,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    utils::add_placement_with_pools(
        &mut map,
        "archer",
        6,
        6,
        0,
        &[("health", PoolInitial::Amount(FixedU64::from_num(30)))],
    );
    utils::add_placement(&mut map, "pig_farm", 5, 8, 0);
    utils::add_placement(&mut map, "grunt", 12, 5, 1);
    utils::add_placement(&mut map, "grunt", 25, 25, 1);
    utils::game(map, &[])
}
