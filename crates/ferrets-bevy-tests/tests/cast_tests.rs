//! Casts: when a worked cast pays, when it lands and what canceling it
//! keeps; and transient casts, cast at once from where the caster stands.

mod utils;

use bevy::prelude::App;

use ferrets_bevy::{
    content::{pool::PoolInitial, pool_def::PoolId},
    geometry::cell_pos::CellPos,
    math::FixedU64,
    simulation::{command::SkillTarget, cooldown::Cooldown},
};

use utils::{conclave, elves, orc, shared, swarm, undead};

//
// ─── Refusing and canceling ───────────────────────────────────────────────────
//

#[test]
fn cast_refused_on_cooldown_keeps_what_caster_was_doing() {
    let mut app = necromancer_beside_hall();
    let necromancer = utils::entity(&app, 0, "necromancer");
    let homeward = utils::skill_id(&app, "homeward");

    // Homeward is cast, runs its period and frees the necromancer.
    let cast = utils::send(&mut app, 0, vec![utils::use_skill(necromancer, homeward)]);
    utils::pin!(
        app,
        utils::done_at(cast, undead::HOMEWARD_PERIOD_TICKS),
        utils::order_queue(&app, necromancer),
        vec![utils::cast_order(homeward)] => vec![]
    );

    // Sent on a walk, then told to cast homeward again while it still cools:
    // the cast is refused and the walk goes on, the cooldown counting down
    // as before.
    utils::send_and_land(
        &mut app,
        0,
        vec![utils::select(necromancer), utils::move_to(20, 20, true)],
    );
    assert_eq!(
        utils::order_queue(&app, necromancer),
        vec![utils::move_order(20, 20)]
    );
    let recast = utils::send(&mut app, 0, vec![utils::use_skill(necromancer, homeward)]);
    let remaining = undead::HOMEWARD_COOLDOWN_TICKS - (recast - cast + 1);
    utils::pin!(
        app,
        recast,
        (
            utils::order_queue(&app, necromancer),
            utils::cooldown(&app, necromancer, homeward)
        ),
        (vec![utils::move_order(20, 20)], Cooldown::Cooling { remaining: remaining + 1 })
            => (vec![utils::move_order(20, 20)], Cooldown::Cooling { remaining })
    );
}

#[test]
fn canceled_cast_paid_on_landing_costs_nothing() {
    let mut app = necromancer_beside_hall();
    let necromancer = utils::entity(&app, 0, "necromancer");
    let raise_dead = utils::skill_id(&app, "raise_dead");
    let [body] = utils::remains_n(&app);

    // Raise dead pays as it lands. Sent on a short walk before its point, the
    // necromancer drops the cast: on the tick it would have landed, the body
    // still lies, nothing is raised and his energy is untouched.
    let cast = utils::send_and_land(
        &mut app,
        0,
        vec![utils::use_skill_on(
            necromancer,
            raise_dead,
            SkillTarget::Entity(body),
        )],
    );
    utils::send(
        &mut app,
        0,
        vec![utils::select(necromancer), utils::move_to(7, 9, true)],
    );
    utils::pin!(
        app,
        utils::done_at(cast, undead::RAISE_DEAD_POINT_TICKS),
        (
            utils::remains(&app).len(),
            utils::entities(&app, 0, "skeleton").len(),
            utils::pool(&app, necromancer, PoolId::ENERGY)
        ),
        (1, 0, FixedU64::from_num(100)) => (1, 0, FixedU64::from_num(100))
    );
}

//
// ─── Paying at the start ──────────────────────────────────────────────────────
//

#[test]
fn cast_paid_at_start_pays_on_its_first_tick_and_not_again_when_it_lands() {
    let mut app = necromancer_beside_hall();
    let necromancer = utils::entity(&app, 0, "necromancer");
    let [_, far_hall] = utils::entities_n(&app, 0, "necropolis");
    let grave_gate = utils::skill_id(&app, "grave_gate");

    // Grave gate pays its 100 energy on the tick the command arrives, the
    // first of its casting, with the tick's 0.5 of regen after, and starts
    // cooling.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            necromancer,
            grave_gate,
            SkillTarget::Entity(far_hall),
        )],
    );
    utils::pin!(
        app,
        cast,
        (
            utils::pool(&app, necromancer, PoolId::ENERGY),
            utils::cooldown(&app, necromancer, grave_gate)
        ),
        (FixedU64::from_num(100), Cooldown::Ready)
            => (
                FixedU64::lit("0.5"),
                Cooldown::Cooling { remaining: undead::GRAVE_GATE_COOLDOWN_TICKS - 1 }
            )
    );

    // It lands on its point, stepping the necromancer out beside the far
    // hall, at (23, 23), the corner of its footprint (24, 24)..(26, 26) facing
    // where he stood, and charges nothing more: the energy only regenerates.
    let landed = utils::done_at(cast, undead::GRAVE_GATE_POINT_TICKS);
    let before = FixedU64::lit("0.5") * FixedU64::from_num(landed - cast);
    utils::pin!(
        app,
        landed,
        (
            utils::anchor(&app, necromancer),
            utils::pool(&app, necromancer, PoolId::ENERGY)
        ),
        (CellPos::new(7, 5), before)
            => (CellPos::new(23, 23), before + FixedU64::lit("0.5"))
    );
}

#[test]
fn canceled_cast_without_refund_keeps_its_cost_and_cooldown() {
    let mut app = necromancer_beside_hall();
    let necromancer = utils::entity(&app, 0, "necromancer");
    let [_, far_hall] = utils::entities_n(&app, 0, "necropolis");
    let grave_gate = utils::skill_id(&app, "grave_gate");

    // Paid on the tick the command arrives, then dropped for a short walk:
    // the energy is not given back, only regenerates, and the cooldown runs
    // on.
    let cast = utils::send_and_land(
        &mut app,
        0,
        vec![utils::use_skill_on(
            necromancer,
            grave_gate,
            SkillTarget::Entity(far_hall),
        )],
    );
    let moved = utils::send(
        &mut app,
        0,
        vec![utils::select(necromancer), utils::move_to(7, 9, true)],
    );
    let left = FixedU64::lit("0.5") * FixedU64::from_num(moved - cast);
    let remaining = undead::GRAVE_GATE_COOLDOWN_TICKS - (moved - cast + 1);
    utils::pin!(
        app,
        moved,
        (
            utils::pool(&app, necromancer, PoolId::ENERGY),
            utils::cooldown(&app, necromancer, grave_gate)
        ),
        (left, Cooldown::Cooling { remaining: remaining + 1 })
            => (left + FixedU64::lit("0.5"), Cooldown::Cooling { remaining })
    );

    // Where its point would have stepped him out at the far hall, he stands
    // where the walk took him.
    utils::pin!(
        app,
        utils::done_at(cast, undead::GRAVE_GATE_POINT_TICKS),
        utils::anchor(&app, necromancer),
        CellPos::new(7, 9) => CellPos::new(7, 9)
    );
}

#[test]
fn canceled_refundable_cast_returns_its_energy_and_resets_cooldown() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "arbiter",
        5,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    utils::add_placement(&mut map, "grunt", 10, 5, 1);
    let mut app = utils::game(map, &[]);
    let arbiter = utils::entity(&app, 0, "arbiter");
    let grunt = utils::entity(&app, 1, "grunt");
    let drag_in = utils::skill_id(&app, "drag_in");

    // Drag in pays its 100 energy at the start and gives it all back when
    // canceled: dropped for a walk before its point, the arbiter's energy
    // is whole again and the cooldown is ready.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            arbiter,
            drag_in,
            SkillTarget::Cell(CellPos::new(10, 5)),
        )],
    );
    utils::pin!(
        app,
        cast,
        (
            utils::pool(&app, arbiter, PoolId::ENERGY),
            utils::cooldown(&app, arbiter, drag_in)
        ),
        (FixedU64::from_num(200), Cooldown::Ready)
            => (
                FixedU64::lit("100.5"),
                Cooldown::Cooling { remaining: conclave::DRAG_IN_COOLDOWN_TICKS - 1 }
            )
    );
    let moved = utils::send(
        &mut app,
        0,
        vec![utils::select(arbiter), utils::move_to(5, 9, true)],
    );
    let left = FixedU64::lit("100.5") + FixedU64::lit("0.5") * FixedU64::from_num(moved - cast - 1);
    utils::pin!(
        app,
        moved,
        (
            utils::pool(&app, arbiter, PoolId::ENERGY),
            utils::cooldown(&app, arbiter, drag_in)
        ),
        (left, Cooldown::Cooling { remaining: conclave::DRAG_IN_COOLDOWN_TICKS - (moved - cast) })
            => (FixedU64::from_num(200), Cooldown::Ready)
    );

    // The grunt it would have pulled in stays where it stands.
    utils::pin!(
        app,
        utils::done_at(cast, conclave::DRAG_IN_POINT_TICKS),
        utils::anchor(&app, grunt),
        CellPos::new(10, 5) => CellPos::new(10, 5)
    );
}

#[test]
fn canceled_refundable_cast_returns_its_resources_and_resets_cooldown() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "warren", 5, 5, 0);
    let mut app = utils::game(map, &[(0, "gold", 400), (0, "wood", 400)]);
    let warren = utils::entity(&app, 0, "warren");
    let raise_burrow = utils::skill_id(&app, "raise_burrow");

    // Raise burrow pays its 75 gold and 75 wood on the tick the cast starts.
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

    // Stopped before its point, the warren gives the gold and wood back and
    // the cooldown is ready.
    let stopped = utils::send(&mut app, 0, vec![utils::select(warren), utils::stop()]);
    utils::pin!(
        app,
        stopped,
        (
            utils::stocks(&app, 0, utils::GOLD_AND_WOOD),
            utils::cooldown(&app, warren, raise_burrow)
        ),
        (
            [325, 325],
            Cooldown::Cooling { remaining: swarm::RAISE_BURROW_COOLDOWN_TICKS - (stopped - cast) }
        )
            => ([400, 400], Cooldown::Ready)
    );

    // No burrow breaks ground on the tick it would have landed.
    utils::pin!(
        app,
        utils::done_at(cast, swarm::RAISE_BURROW_POINT_TICKS),
        utils::entities(&app, 0, "burrow").len(),
        0 => 0
    );
}

//
// ─── Transient casts: casting on the move ─────────────────────────────────────
//

#[test]
fn transient_cast_leaves_walk_going() {
    let mut app = shore();
    let naga = utils::entity(&app, 0, "naga");
    let submerge = utils::skill_id(&app, "submerge");
    let submerged = utils::entity_buff_id(&app, "submerged");

    // Sent up the channel, the naga takes the walk.
    let walked = utils::send(
        &mut app,
        0,
        vec![utils::select(naga), utils::move_to(6, 25, true)],
    );
    utils::pin!(
        app,
        walked,
        utils::order_queue(&app, naga),
        vec![] => vec![utils::move_order(6, 25)]
    );

    // Swimming, it submerges on the tick the command arrives: the buff is on,
    // the cooldown runs, and the walk stays queued.
    let cast = utils::send(&mut app, 0, vec![utils::use_skill(naga, submerge)]);
    utils::pin!(
        app,
        cast,
        (
            utils::bears(&app, naga, submerged),
            utils::cooldown(&app, naga, submerge),
            utils::order_queue(&app, naga)
        ),
        (false, Cooldown::Ready, vec![utils::move_order(6, 25)])
            => (
                true,
                Cooldown::Cooling { remaining: elves::SUBMERGE_COOLDOWN_TICKS - 1 },
                vec![utils::move_order(6, 25)]
            )
    );

    // It swims on into (6, 25), still submerged, and finishes the walk there
    // the tick after.
    let reached = walked + SWIM_TICKS;
    utils::pin!(
        app,
        reached,
        (utils::anchor(&app, naga), utils::bears(&app, naga, submerged)),
        (CellPos::new(6, 24), true) => (CellPos::new(6, 25), true)
    );
    utils::pin!(
        app,
        reached + 1,
        (utils::order_queue(&app, naga), utils::bears(&app, naga, submerged)),
        (vec![utils::move_order(6, 25)], true) => (vec![], true)
    );
}

#[test]
fn transient_cast_is_judged_from_cell_walking_caster_has_reached() {
    let mut app = huntress();
    let huntress = utils::entity(&app, 0, "huntress");
    let dash = utils::skill_id(&app, "dash");

    // Dash reaches four cells; the aim, (5, 13), is eight cells north of the
    // huntress at (5, 5), out of her reach where she starts.
    //
    // 1. She is sent on a walk north, through the aim.
    let walked = utils::send(
        &mut app,
        0,
        vec![utils::select(huntress), utils::move_to(5, 25, true)],
    );
    utils::pin!(
        app,
        walked,
        (utils::anchor(&app, huntress), utils::order_queue(&app, huntress)),
        (CellPos::new(5, 5), vec![]) => (CellPos::new(5, 5), vec![utils::move_order(5, 25)])
    );

    // 2. Told to dash to the aim at once, a cell into the walk, she is seven
    //    cells short: refused, the walk goes on and the cooldown stays ready.
    let early = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            huntress,
            dash,
            SkillTarget::Cell(CellPos::new(5, 13)),
        )],
    );
    utils::pin!(
        app,
        early,
        (
            utils::anchor(&app, huntress),
            utils::cooldown(&app, huntress, dash),
            utils::order_queue(&app, huntress)
        ),
        (CellPos::new(5, 6), Cooldown::Ready, vec![utils::move_order(5, 25)])
            => (CellPos::new(5, 6), Cooldown::Ready, vec![utils::move_order(5, 25)])
    );

    // 3. She walks into (5, 9), four cells short of the aim: within reach.
    utils::pin!(
        app,
        walked + REACH_TICKS,
        utils::anchor(&app, huntress),
        CellPos::new(5, 8) => CellPos::new(5, 9)
    );

    // 4. Told to dash to the aim again, she is still on (5, 9) when the
    //    command arrives, so the dash is judged from (5, 9), not from where
    //    she started: she lands on the aim, and the dash ends her walk.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            huntress,
            dash,
            SkillTarget::Cell(CellPos::new(5, 13)),
        )],
    );
    utils::pin!(
        app,
        cast,
        (utils::anchor(&app, huntress), utils::order_queue(&app, huntress)),
        (CellPos::new(5, 9), vec![utils::move_order(5, 25)])
            => (CellPos::new(5, 13), vec![])
    );
}

//
// ─── Transient casts: reach ───────────────────────────────────────────────────
//

#[test]
fn transient_cast_within_reach_lands_without_walking() {
    let mut app = huntress();
    let huntress = utils::entity(&app, 0, "huntress");
    let dash = utils::skill_id(&app, "dash");

    // Three cells off, within its four: the huntress lands on (8, 5) on the
    // tick the command arrives, with no walk first, and the cooldown starts.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            huntress,
            dash,
            SkillTarget::Cell(CellPos::new(8, 5)),
        )],
    );
    utils::pin!(
        app,
        cast,
        (
            utils::anchor(&app, huntress),
            utils::cooldown(&app, huntress, dash),
            utils::order_queue(&app, huntress)
        ),
        (CellPos::new(5, 5), Cooldown::Ready, vec![])
            => (
                CellPos::new(8, 5),
                Cooldown::Cooling { remaining: elves::DASH_COOLDOWN_TICKS - 1 },
                vec![]
            )
    );
}

#[test]
fn transient_cast_out_of_reach_is_refused_without_walking() {
    let mut app = huntress();
    let huntress = utils::entity(&app, 0, "huntress");
    let dash = utils::skill_id(&app, "dash");

    // On a walk north, the huntress is told to dash to (11, 6), six cells
    // east, within her sight of nine but past dash's four: refused, she does
    // not walk over, the walk north goes on and the cooldown stays ready.
    utils::send_and_land(
        &mut app,
        0,
        vec![utils::select(huntress), utils::move_to(5, 25, true)],
    );
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            huntress,
            dash,
            SkillTarget::Cell(CellPos::new(11, 6)),
        )],
    );
    utils::pin!(
        app,
        cast,
        (
            utils::anchor(&app, huntress),
            utils::cooldown(&app, huntress, dash),
            utils::order_queue(&app, huntress)
        ),
        (CellPos::new(5, 6), Cooldown::Ready, vec![utils::move_order(5, 25)])
            => (CellPos::new(5, 6), Cooldown::Ready, vec![utils::move_order(5, 25)])
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// The session tick the necromancer of [`necromancer_beside_hall`] fills on:
/// from 50 at 0.5 a tick, (100 − 50) / 0.5.
const FULL_TICK: u32 = 100;

/// Ticks from the tick the walk of [`huntress`]'s huntress north from
/// (5, 5) lands to the tick she enters (5, 9), measured.
const REACH_TICKS: u32 = 10;

/// Ticks from the tick the walk of [`shore`]'s naga from (6, 5) to (6, 25)
/// lands to the tick it enters (6, 25), measured.
const SWIM_TICKS: u32 = 58;

/// A game on a 32×32 field with player 0's huntress at (5, 5).
fn huntress() -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "huntress", 5, 5, 0);
    utils::game(map, &[])
}

/// A game on a 32×32 field with player 0's necropolis at (4, 4), its 3×3
/// footprint over (4, 4)..(6, 6) and its blight six cells around it, player
/// 0's necromancer beside it at (7, 5), a second necropolis of player 0's at
/// (24, 24), and the body of player 1's peasant at (10, 5), felled there by
/// player 0's grunt at (10, 4): the peasant, 5 health, falls on the grunt's
/// first blow, lies dying, and its body appears the tick after. Placed at a
/// full pool, the necromancer starts at the off-blight ceiling of 50 (the
/// blight covers his cell from the first tick, plan Q181) and regenerates
/// 0.5 a tick (0.3, and 0.2 while unhurt) to his on-blight ceiling of 100 on
/// tick 100; the session is run to that tick.
fn necromancer_beside_hall() -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "necropolis", 4, 4, 0);
    utils::add_placement(&mut map, "necropolis", 24, 24, 0);
    utils::add_placement_with_pools(
        &mut map,
        "necromancer",
        7,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    utils::add_placement(&mut map, "grunt", 10, 4, 0);
    utils::add_placement_with_health(&mut map, "peasant", 10, 5, 1, 5);
    let mut app = utils::game(map, &[]);
    let grunt = utils::entity(&app, 0, "grunt");
    let peasant = utils::entity(&app, 1, "peasant");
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
    let necromancer = utils::entity(&app, 0, "necromancer");
    utils::pin!(
        app,
        FULL_TICK,
        utils::pool(&app, necromancer, PoolId::ENERGY),
        FixedU64::lit("99.5") => FixedU64::from_num(100)
    );
    app
}

/// A game on a 32×32 field with deep water over columns 3 to 9, every row,
/// and player 0's naga in it at (6, 5).
fn shore() -> App {
    let mut map = utils::field_map(32, 32);
    for x in 3..=9 {
        for y in 0..32 {
            map.set_terrain((x, y), "deep_water");
        }
    }
    utils::add_placement(&mut map, "naga", 6, 5, 0);
    utils::game(map, &[])
}
