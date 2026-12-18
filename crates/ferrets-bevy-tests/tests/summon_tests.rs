//! Summons: what a summoning cast spends, what it sets down, and when.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::{
    content::{pool::PoolInitial, pool_def::PoolId},
    geometry::cell_pos::CellPos,
    math::FixedU64,
    simulation::{
        command::{PlayerCommand, SkillTarget},
        components::rise::RiseOrigin,
        cooldown::Cooldown,
        session::player_id::PlayerId,
    },
};

use utils::{orc, shared, swarm, undead};

//
// ─── Raising from a body ──────────────────────────────────────────────────────
//

#[test]
fn raise_spends_body_and_sets_down_what_it_makes() {
    let mut app = necromancer_and_body(0);
    let necromancer = utils::entity(&app, 0, "necromancer");
    let raise_dead = utils::skill_id(&app, "raise_dead");
    let [body] = utils::remains_n(&app);

    // Raise dead is worked to its point and lands there: the body is spent,
    // two skeletons of the caster's side stand, 40 of the necromancer's 50
    // energy is paid, with its 0.5 of regen after, and the cooldown starts.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            necromancer,
            raise_dead,
            SkillTarget::Entity(body),
        )],
    );
    utils::pin!(
        app,
        utils::done_at(cast, undead::RAISE_DEAD_POINT_TICKS),
        (
            utils::remains(&app).len(),
            utils::entities(&app, 0, "skeleton").len(),
            utils::pool(&app, necromancer, PoolId::ENERGY),
            utils::cooldown(&app, necromancer, raise_dead)
        ),
        (1, 0, FixedU64::from_num(50), Cooldown::Ready)
            => (
                0,
                2,
                FixedU64::lit("10.5"),
                Cooldown::Cooling { remaining: undead::RAISE_DEAD_COOLDOWN_TICKS - 1 }
            )
    );

    // They stand on the body's cell and the nearest free one beside it.
    let anchors: Vec<CellPos> = utils::entities(&app, 0, "skeleton")
        .into_iter()
        .map(|skeleton| utils::anchor(&app, skeleton))
        .collect();
    assert_eq!(anchors, vec![CellPos::new(8, 5), CellPos::new(7, 5)]);
}

#[test]
fn raise_from_enemy_body_sets_down_casters_own() {
    let mut app = necromancer_and_body(1);
    let necromancer = utils::entity(&app, 0, "necromancer");
    let raise_dead = utils::skill_id(&app, "raise_dead");
    let [body] = utils::remains_n(&app);

    // The skeletons raised from player 1's body are the caster's own.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            necromancer,
            raise_dead,
            SkillTarget::Entity(body),
        )],
    );
    utils::pin!(
        app,
        utils::done_at(cast, undead::RAISE_DEAD_POINT_TICKS),
        (
            utils::entities(&app, 0, "skeleton").len(),
            utils::entities(&app, 1, "skeleton").len()
        ),
        (0, 0) => (2, 0)
    );
}

#[test]
fn cast_holds_caster_until_its_period_ends() {
    let mut app = necromancer_and_body(0);
    let necromancer = utils::entity(&app, 0, "necromancer");
    let raise_dead = utils::skill_id(&app, "raise_dead");
    let [body] = utils::remains_n(&app);

    // The cast lands on its point and still holds the necromancer, to the end
    // of its period.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            necromancer,
            raise_dead,
            SkillTarget::Entity(body),
        )],
    );
    utils::pin!(
        app,
        cast,
        utils::order_queue(&app, necromancer),
        vec![] => vec![utils::cast_on_order(raise_dead, body)]
    );
    utils::pin!(
        app,
        utils::done_at(cast, undead::RAISE_DEAD_POINT_TICKS),
        (
            utils::entities(&app, 0, "skeleton").len(),
            utils::order_queue(&app, necromancer)
        ),
        (0, vec![utils::cast_on_order(raise_dead, body)])
            => (2, vec![utils::cast_on_order(raise_dead, body)])
    );
    utils::pin!(
        app,
        utils::done_at(cast, undead::RAISE_DEAD_PERIOD_TICKS),
        utils::order_queue(&app, necromancer),
        vec![utils::cast_on_order(raise_dead, body)] => vec![]
    );
}

#[test]
fn raise_aimed_at_living_is_refused() {
    let mut app = necromancer_and_body(0);
    let necromancer = utils::entity(&app, 0, "necromancer");
    let grunt = utils::entity(&app, 0, "grunt");
    let raise_dead = utils::skill_id(&app, "raise_dead");

    // Raise dead takes bodies only: aimed at the living grunt, it is refused,
    // nothing paid, nothing cooling, and no skeleton by its point.
    let refused = utils::send_and_land(
        &mut app,
        0,
        vec![utils::use_skill_on(
            necromancer,
            raise_dead,
            SkillTarget::Entity(grunt),
        )],
    );
    assert_eq!(
        (
            utils::order_queue(&app, necromancer),
            utils::pool(&app, necromancer, PoolId::ENERGY),
            utils::cooldown(&app, necromancer, raise_dead)
        ),
        (vec![], FixedU64::from_num(50), Cooldown::Ready)
    );
    utils::run_until(
        &mut app,
        utils::done_at(refused, undead::RAISE_DEAD_POINT_TICKS),
    );
    assert_eq!(
        (
            utils::entities(&app, 0, "skeleton").len(),
            utils::remains(&app).len()
        ),
        (0, 1)
    );
}

#[test]
fn body_in_fog_cannot_be_raised() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "necromancer",
        5,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    utils::add_placement(&mut map, "grunt", 25, 24, 1);
    utils::add_placement_with_health(&mut map, "peasant", 25, 25, 1, 5);
    let mut app = utils::game(map, &[]);
    let necromancer = utils::entity(&app, 0, "necromancer");
    let grunt = utils::entity(&app, 1, "grunt");
    let peasant = utils::entity(&app, 1, "peasant");
    let raise_dead = utils::skill_id(&app, "raise_dead");

    // Player 1 fells its own peasant far out of player 0's sight, and its body
    // appears the tick after its dying phase.
    let attacked = utils::send(
        &mut app,
        1,
        vec![utils::select(grunt), utils::attack(peasant, true)],
    );
    let fell = utils::done_at(attacked, orc::GRUNT_DAMAGE_POINT);
    utils::pin!(
        app,
        utils::done_at(fell + 1, shared::FALLS_DYING_TICKS) + 1,
        utils::remains(&app).len(),
        0 => 1
    );
    let [body] = utils::remains_n(&app);

    // A raise aimed at the body the fog hides is refused: no order, nothing
    // paid, nothing cooling, the necromancer where it stood, and no skeleton
    // by the cast's point.
    let refused = utils::send_and_land(
        &mut app,
        0,
        vec![utils::use_skill_on(
            necromancer,
            raise_dead,
            SkillTarget::Entity(body),
        )],
    );
    assert_eq!(
        (
            utils::order_queue(&app, necromancer),
            utils::pool(&app, necromancer, PoolId::ENERGY),
            utils::cooldown(&app, necromancer, raise_dead)
        ),
        (vec![], FixedU64::from_num(50), Cooldown::Ready)
    );
    utils::run_until(
        &mut app,
        utils::done_at(refused, undead::RAISE_DEAD_POINT_TICKS),
    );
    assert_eq!(
        (
            utils::anchor(&app, necromancer),
            utils::entities(&app, 0, "skeleton").len(),
            utils::remains(&app).len()
        ),
        (CellPos::new(5, 5), 0, 1)
    );
}

//
// ─── Summoning what rises ─────────────────────────────────────────────────────
//

#[test]
fn rising_summon_arrives_rising_on_its_own() {
    let mut app = warren_with_stock();
    let warren = utils::entity(&app, 0, "warren");
    let raise_burrow = utils::skill_id(&app, "raise_burrow");

    // Raise burrow pays its 75 gold and 75 wood on the tick the cast starts,
    // and the cooldown starts with it.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            warren,
            raise_burrow,
            SkillTarget::Cell(CellPos::new(12, 5)),
        )],
    );
    utils::pin!(
        app,
        cast,
        (
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::cooldown(&app, warren, raise_burrow)
        ),
        ([400, 400], Cooldown::Ready)
            => (
                [325, 325],
                Cooldown::Cooling { remaining: swarm::RAISE_BURROW_COOLDOWN_TICKS - 1 }
            )
    );

    // It lands on its point, setting the burrow down on the aimed cell.
    let landed = utils::done_at(cast, swarm::RAISE_BURROW_POINT_TICKS);
    utils::pin!(
        app,
        landed,
        utils::entities(&app, 0, "burrow").len(),
        0 => 1
    );
    let burrow = utils::entity(&app, 0, "burrow");
    assert_eq!(
        (
            utils::anchor(&app, burrow),
            utils::rise_origin(&app, burrow)
        ),
        (
            CellPos::new(12, 5),
            Some(RiseOrigin::Summoned {
                skill: raise_burrow
            })
        )
    );

    // It rises on its own, with nobody working it.
    utils::pin!(
        app,
        utils::done_at(landed, swarm::BURROW_RISE_TICKS),
        utils::rising(&app, burrow),
        true => false
    );
}

#[test]
fn rising_summon_is_not_canceled() {
    let mut app = warren_with_stock();
    let warren = utils::entity(&app, 0, "warren");
    let raise_burrow = utils::skill_id(&app, "raise_burrow");
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            warren,
            raise_burrow,
            SkillTarget::Cell(CellPos::new(12, 5)),
        )],
    );
    utils::pin!(
        app,
        utils::done_at(cast, swarm::RAISE_BURROW_POINT_TICKS),
        utils::entities(&app, 0, "burrow").len(),
        0 => 1
    );
    let burrow = utils::entity(&app, 0, "burrow");

    // A summon is a cast that has landed already: canceling it as a site is
    // refused, the burrow still rising and nothing refunded.
    utils::send_and_land(
        &mut app,
        0,
        vec![PlayerCommand::CancelBuild { site: burrow }],
    );
    assert_eq!(
        (
            utils::alive(&app, burrow),
            utils::rising(&app, burrow),
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD)
        ),
        (true, true, [325, 325])
    );
}

#[test]
fn sighted_summon_lands_only_where_its_side_sees() {
    let mut app = warren_with_stock();
    let warren = utils::entity(&app, 0, "warren");
    let raise_burrow = utils::skill_id(&app, "raise_burrow");

    // (28, 28) lies in the fog, past the warren's sight of 7: refused, with
    // nothing set down, paid or cooling.
    utils::send_and_land(
        &mut app,
        0,
        vec![utils::use_skill_on(
            warren,
            raise_burrow,
            SkillTarget::Cell(CellPos::new(28, 28)),
        )],
    );
    assert_eq!(
        (
            utils::entities(&app, 0, "burrow").len(),
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::cooldown(&app, warren, raise_burrow)
        ),
        (0, [400, 400], Cooldown::Ready)
    );

    // (12, 5) lies in its sight: the burrow is set down on the cast's point.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            warren,
            raise_burrow,
            SkillTarget::Cell(CellPos::new(12, 5)),
        )],
    );
    utils::pin!(
        app,
        utils::done_at(cast, swarm::RAISE_BURROW_POINT_TICKS),
        utils::entities(&app, 0, "burrow").len(),
        0 => 1
    );
}

#[test]
fn exact_summon_aimed_at_held_cells_is_refused() {
    let mut app = warren_with_stock();
    let warren = utils::entity(&app, 0, "warren");
    let raise_burrow = utils::skill_id(&app, "raise_burrow");

    // A 2×2 burrow at (7, 5) would cover the warren's cells (7, 5) and
    // (7, 6): refused, with nothing paid or cooling, and the free (8, 5)
    // beside it does not stand in for it.
    utils::send_and_land(
        &mut app,
        0,
        vec![utils::use_skill_on(
            warren,
            raise_burrow,
            SkillTarget::Cell(CellPos::new(7, 5)),
        )],
    );
    assert_eq!(
        (
            utils::entities(&app, 0, "burrow").len(),
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::cooldown(&app, warren, raise_burrow)
        ),
        (0, [400, 400], Cooldown::Ready)
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// A game on a 32×32 field with player 0's necromancer at (5, 5), its energy
/// full, and the body of `peasant_owner`'s peasant at (8, 5), felled there by
/// player 0's grunt at (8, 4): the peasant, 5 health, falls on the grunt's
/// first blow, lies dying, and its body appears the tick after; the session
/// is run to that tick.
fn necromancer_and_body(peasant_owner: PlayerId) -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "necromancer",
        5,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    utils::add_placement(&mut map, "grunt", 8, 4, 0);
    utils::add_placement_with_health(&mut map, "peasant", 8, 5, peasant_owner, 5);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let peasant = utils::entity(&app, peasant_owner, "peasant");
    let attacked = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(peasant, true)],
    );
    let fell = utils::done_at(attacked, orc::GRUNT_DAMAGE_POINT);
    utils::pin!(app, fell, utils::alive(&app, peasant), true => false);
    utils::pin!(
        app,
        utils::done_at(fell + 1, shared::FALLS_DYING_TICKS) + 1,
        utils::remains(&app).len(),
        0 => 1
    );
    app
}

/// A game on a 32×32 field with player 0's warren at (5, 5), its 3×3
/// footprint over (5, 5)..(7, 7), and 400 gold and 400 wood in player 0's
/// stockpile.
fn warren_with_stock() -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "warren", 5, 5, 0);
    utils::game(map, &[(0, "gold", 400), (0, "wood", 400)])
}
