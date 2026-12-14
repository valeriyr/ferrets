//! Breeding on the engine's own content: births on a timer up to a limit,
//! broodlings seated in their breeder's berths, what happens when a broodling
//! changes form or its breeder does, and what its death or the breeder's
//! leaves behind.

mod utils;

use std::assert_matches;

use bevy::prelude::*;
use ferrets_content::{
    area::Area,
    attack::{AttackDef, Delivery, Slain, Weapon},
    berths::BerthGroup,
    brood::{Lingering, OrphanFate},
    build::BuilderAttendance,
    entity_buffs::{EntityBuffDef, Lasting},
    entity_effect::EntityEffect,
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    kinds::Kinds,
    location::{Occupancy, Solidity},
    morph::{
        MorphCancel, MorphCourse, MorphPlacement, MorphReason, MorphTransition, PoolCarry,
        RevertCarry, ViaInterrupted,
    },
    pool::Pool,
    pool_def::PoolId,
    pool_shift::PoolShift,
    projectile::{Aim, ProjectileDef},
    quantity::Quantity,
    registry::ContentRegistry,
    relation::Relation,
    repair::{RepairCost, RepairRate},
    resource::{Banking, HarvestData},
    skills::{Casting, EntityCastEffect, Reach, Recipient, SkillCaster, SkillDef, Whom},
    stack_rule::StackRule,
    transport::{PassengerConduct, PassengerFate},
    work::{Attachment, BerthStance, CrewLimit, WorkPresence},
};
use ferrets_geometry::{cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize};
use ferrets_math::{FixedU64, fixed_urect::FixedURect, fixed_uvec2::FixedUVec2};
use ferrets_nav_grid::layer_mask::LayerMask;
use ferrets_simulation::{
    beside::Lean,
    brood,
    command::{PlayerCommand, SelectMode, SkillTarget},
    components::{
        attached::AttachedComponent,
        brood::{BredComponent, BroodComponent},
        entity_info::EntityInfoComponent,
        last_hit::LastHitComponent,
        location::LocationComponent,
        order_queue::{IdlenessComponent, OrderQueueComponent},
        rally::{RallyPointComponent, RallyTarget},
        resource::{ResourceCarrierComponent, ResourceSourceComponent},
        rise::RiseAttendance,
        stance::Stance,
    },
    entity_def,
    entity_index::EntityIndex,
    events::{DeathCause, SimulationEvent, SpawnCause},
    game_loop::{
        cast::{self, Aiming, CastRefusal},
        damage,
        orders::{self, Refusal},
    },
    impacts::{FiredFrom, Following, PendingImpact, PendingImpacts},
    map::Map,
    movement_model::MovementModel,
    order::{AttackTarget, BuildTask, MoveGoal, Order},
    owner_change,
    session::{GameSession, player_slot::PlayerSlot, player_type::PlayerType},
    simulation_id::SimulationId,
    spawn::{self, Boarding},
    statistics::Statistics,
    strike::{Source, Strike},
    supply,
};

//
// ─── Breeding ──────────────────────────────────────────────────────────────────
//

#[test]
fn first_broodling_is_born_one_period_after_breeder_stands() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);

    // Period 10: nothing through tick 9, one on tick 10.
    utils::run_ticks(&mut app, 9);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 0);
    utils::run_ticks(&mut app, 1);
    let grubs = alive_of_type(&mut app, "grub");
    assert_eq!(grubs.len(), 1);

    let grub = grubs[0];
    let world = app.world();
    assert_eq!(entity_def::owner(world, grub), Some(0));
    assert_eq!(
        world
            .get::<AttachedComponent>(grub)
            .map(|attached| attached.job),
        Some(hatch_id)
    );
    assert_eq!(
        world.get::<BredComponent>(grub).map(|bred| bred.by),
        Some(hatch_id)
    );
    assert_eq!(broodlings_of(&app, hatch).len(), 1);
}

#[test]
fn births_stop_at_limit_and_timer_holds() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 20);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);

    // Births at 10, 20 and 30 fill the limit of three.
    utils::run_ticks(&mut app, 30);
    let grubs = alive_of_type(&mut app, "grub");
    assert_eq!(grubs.len(), 3);

    // One grub starts growing at tick 31: off the count, so the timer runs —
    // five ticks of it by tick 35.
    order_morph(&mut app, grubs[0], "worker");
    utils::run_ticks(&mut app, 5);
    assert_eq!(broodlings_of(&app, hatch).len(), 2);
    assert_eq!(progress_of(&app, hatch), 5);

    // The growth is called off at tick 36: the grub comes back to its seat and
    // the count, and the timer holds at 5 — no birth through tick 45.
    utils::soft_cancel_orders(app.world_mut(), grubs[0]);
    utils::run_ticks(&mut app, 10);
    assert_eq!(broodlings_of(&app, hatch).len(), 3);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 3);
    assert_eq!(progress_of(&app, hatch), 5);

    // Another grub starts growing at tick 46: the timer resumes from 5 and
    // the replacement is born at tick 50 (5 + 5), not 56.
    order_morph(&mut app, grubs[1], "worker");
    utils::run_ticks(&mut app, 4);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
    utils::run_ticks(&mut app, 1);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 3);
    assert_eq!(progress_of(&app, hatch), 0);
}

#[test]
fn births_stop_at_limit_below_slot_count() {
    // Four seats, a limit of three: the fourth seat is never filled by a birth.
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::place(&mut app, "hatch", 10, 10, 0);

    utils::run_ticks(&mut app, 60);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 3);
}

#[test]
fn rising_breeder_counts_no_time() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (_, digger) = utils::create_owned(&mut app, "digger", 5, 5, 0);
    utils::push_command(
        &mut app,
        PlayerCommand::BuildEntity {
            builder: digger,
            type_name: "ready_hatch".into(),
            anchor: utils::cell(10, 10),
            flush: true,
        },
    );

    // Nothing is born while the site rises; the two owed grubs are born the
    // tick it stands, the third one period later.
    let mut completed_at = None;
    for tick in 1..=80 {
        utils::run_ticks(&mut app, 1);
        let standing = alive_of_type(&mut app, "ready_hatch")
            .into_iter()
            .any(|hatch| !entity_def::rising(app.world(), hatch));
        if standing {
            completed_at = Some(tick);
            break;
        }
        assert_eq!(alive_of_type(&mut app, "grub").len(), 0, "tick {tick}");
    }
    let completed_at = completed_at.expect("the digger finishes the hatch within 80 ticks");
    assert_eq!(
        alive_of_type(&mut app, "grub").len(),
        2,
        "tick {completed_at}"
    );
    // The timer runs from the completion tick, so the third comes nine
    // ticks later.
    utils::run_ticks(&mut app, 8);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
    utils::run_ticks(&mut app, 1);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 3);
}

#[test]
fn initial_broodlings_are_owed_at_first_breeding_tick() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::place(&mut app, "ready_hatch", 10, 10, 0);

    // Two owed grubs on the first tick; the third at tick 10, from a timer
    // that ran from the first tick.
    utils::run_ticks(&mut app, 1);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
    utils::run_ticks(&mut app, 8);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
    utils::run_ticks(&mut app, 1);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 3);
}

#[test]
fn period_read_from_breeder_stat() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::place(&mut app, "stat_hatch", 10, 10, 0);

    // `brood_period` is 6 on the stat hatch.
    utils::run_ticks(&mut app, 5);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 1);
}

#[test]
fn berth_beyond_map_edge_is_held_at_edge_cell() {
    // The map is 32 cells tall; a hatch on its last three rows has its berth
    // row at y 32.5, off the map, so the seat is held at the edge cell's
    // middle, 31.5, where the one-cell grub's middle sits.
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::place(&mut app, "hatch", 10, 29, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    assert_eq!(
        entity_def::position(app.world(), grub).y,
        utils::fixed("31.5")
    );
}

#[test]
fn broodling_seated_past_map_edge_is_held_on_map() {
    // A hatch at (0, 10) whose one berth lies at (−1, 1.5) from its anchor:
    // 0 − 1 floors to 0 and the one-cell grub is held half a cell in, at
    // 0.5; 10 + 1.5 = 11.5 on y.
    let mut app = utils::brood_app(MovementModel::Cell);
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        let mut edge_hatch = registry
            .entity("hatch")
            .expect("the brood content declares a hatch")
            .clone()
            .with_berths([("brood", BerthGroup::new([utils::berth("-1", "1.5")], 1))]);
        edge_hatch.name = "edge_hatch".to_string();
        registry.register(edge_hatch);
    }
    utils::place(&mut app, "edge_hatch", 0, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    assert_eq!(
        entity_def::position(app.world(), grub),
        utils::point("0.5", "11.5")
    );
}

#[test]
fn broodlings_take_breeder_owner_and_announce_bred() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::record_announcements(&mut app);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);

    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    let grub_id = entity_def::simulation_id(app.world(), grub);
    assert_eq!(entity_def::owner(app.world(), grub), Some(0));
    assert!(app.world().resource::<utils::Announced>().0.contains(
        &SimulationEvent::EntitySpawned {
            entity: grub_id,
            owner: Some(0),
            cause: SpawnCause::Bred { by: hatch_id },
        }
    ));
}

//
// ─── Seating and behavior ──────────────────────────────────────────────────────
//

#[test]
fn seated_broodlings_hold_no_cells() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    let cell = utils::anchor_of(app.world(), grub);
    let map = app.world().resource::<Map>();
    assert!(!map.nav_grid().is_occupied(utils::GROUND, cell));
    assert!(
        !map.nav_grid()
            .is_claimed(LayerMask::from(utils::GROUND), cell)
    );
}

#[test]
fn berths_may_ring_footprint() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    // The brood berths lie on the row below the 3×3 footprint at (10, 10);
    // every point is one cell from the footprint, so the first seat wins the
    // tie: point (10.5, 13.5), a one-cell body's corner at (10, 13).
    assert_eq!(utils::anchor_of(app.world(), grub), CellPos::new(10, 13));
}

#[test]
fn three_broodlings_spread_over_five_points() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 30);

    let grubs = alive_of_type(&mut app, "grub");
    assert_eq!(grubs.len(), 3);
    // Each birth takes the lowest free point, and the roaming stance walks
    // the earlier grubs on to free points between births: by tick 30 the
    // three hold points 0, 2 and 3 of the five, pinned against the stance's
    // hashed walk.
    let mut seats: Vec<usize> = grubs
        .iter()
        .map(|&grub| app.world().get::<AttachedComponent>(grub).unwrap().seat)
        .collect();
    seats.sort_unstable();
    assert_eq!(seats, vec![0, 2, 3]);
}

#[test]
fn broodlings_roam_deterministically() {
    let positions = |model| {
        let mut app = utils::brood_app(model);
        utils::place(&mut app, "hatch", 10, 10, 0);
        utils::run_ticks(&mut app, 60);
        let grubs = alive_of_type(&mut app, "grub");
        grubs
            .iter()
            .map(|&grub| utils::position_of(app.world(), grub))
            .collect::<Vec<_>>()
    };
    for model in [MovementModel::Cell, MovementModel::Continuous] {
        assert_eq!(positions(model), positions(model));
    }
}

#[test]
fn broodlings_are_boxed_like_units() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 30);

    // A box over the brood row takes the three grubs.
    utils::push_command(
        &mut app,
        PlayerCommand::SelectByRect {
            rect: FixedURect::new(
                FixedUVec2::from(utils::cell(9, 13)),
                FixedUVec2::from(utils::cell(14, 14)),
            ),
            mode: SelectMode::Replace,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    assert_eq!(utils::selection(&app).len(), 3);
}

#[test]
fn broodlings_without_speed_refuse_move() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    let order = Order::Move {
        goal: MoveGoal::Position(utils::pos(20, 20)),
    };
    assert_eq!(
        orders::can_start(app.world(), grub, &order),
        Err(Refusal::Incapable)
    );
}

#[test]
fn seated_broodling_that_walks_refuses_move() {
    // A pup, a broodling that walks, sits in its kennel's berth: Move is
    // refused as busy, and a player's move, flushing its queue, leaves it
    // seated where it sits.
    let (mut app, pup) = kennel_with_seated_pup();
    let seated = utils::position_of(app.world(), pup);
    let order = Order::Move {
        goal: MoveGoal::Position(utils::pos(20, 20)),
    };
    assert_eq!(
        orders::can_start(app.world(), pup, &order),
        Err(Refusal::Busy)
    );

    let pup_id = entity_def::simulation_id(app.world(), pup);
    utils::select(&mut app, pup_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(20, 20),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 5);

    assert!(entity_def::attached(app.world(), pup));
    assert_eq!(utils::position_of(app.world(), pup), seated);
}

#[test]
fn held_broodling_refuses_every_walking_order() {
    // The pup its kennel holds is refused, as busy, every order that walks.
    let (mut app, pup) = kennel_with_seated_pup();
    let kennel = alive_of_type(&mut app, "kennel")[0];
    let kennel_id = entity_def::simulation_id(app.world(), kennel);

    for order in [
        Order::Move {
            goal: MoveGoal::Position(utils::pos(20, 20)),
        },
        Order::AttackMove {
            target: utils::pos(20, 20),
        },
        Order::Patrol {
            target: utils::pos(20, 20),
        },
        Order::Follow { target: kennel_id },
        Order::Guard { target: kennel_id },
    ] {
        assert_eq!(
            orders::can_start(app.world(), pup, &order),
            Err(Refusal::Busy),
            "{order:?}"
        );
    }
}

#[test]
fn held_broodling_refuses_work() {
    // Working would seat the pup at the job, or take others aboard it: the
    // berth its kennel holds it in lets it go only when the kennel does, so
    // every order that works is refused as busy — each aimed at what a free
    // pup would take: gold, a site, a wounded mound and a rider to carry.
    let (mut app, pup) = kennel_with_seated_pup();
    let lode = utils::place(&mut app, "lode", 20, 20, 0);
    let lode_id = entity_def::simulation_id(app.world(), lode);
    let (_, site_id) =
        utils::create_rising(&mut app, "ready_hatch", 25, 25, 0, RiseAttendance::Halted);
    let mound = utils::place(&mut app, "mound", 20, 4, 0);
    let mound_id = entity_def::simulation_id(app.world(), mound);
    utils::wound(&mut app, mound, "10");
    app.world_mut().resource_mut::<ContentRegistry>().register(
        utils::walker("rider", utils::GROUND_DOMAIN)
            .with_pool(Pool::health(10))
            .with_stat(EntityStatId::CARGO_SIZE, FixedU64::ONE),
    );
    let rider = utils::place(&mut app, "rider", 4, 20, 0);
    let rider_id = entity_def::simulation_id(app.world(), rider);

    for order in [
        Order::Harvest { target: lode_id },
        Order::Build {
            task: BuildTask::found("ready_hatch", utils::cell(20, 20)),
        },
        Order::Build {
            task: BuildTask::Join { site: site_id },
        },
        Order::Repair { target: mound_id },
        Order::Load { target: rider_id },
    ] {
        assert_eq!(
            orders::can_start(app.world(), pup, &order),
            Err(Refusal::Busy),
            "{order:?}"
        );
    }
}

#[test]
fn held_broodling_gives_up_attack_out_of_reach_in_its_berth() {
    // Told to attack a mound ten cells off, past the six it notices, the held
    // pup cannot walk to it: the order ends on the tick it starts, nothing
    // walking, and the pup stays where its berth seats it.
    let (mut app, pup) = kennel_with_seated_pup();
    let seated = utils::position_of(app.world(), pup);
    let mound = utils::place(&mut app, "mound", 20, 20, 0);
    let mound_id = entity_def::simulation_id(app.world(), mound);
    let pup_id = entity_def::simulation_id(app.world(), pup);

    utils::attack(&mut app, pup_id, mound_id);
    utils::run_ticks(&mut app, utils::APPLY);

    assert!(utils::order_queue_is_empty(app.world_mut(), pup));
    assert!(entity_def::attached(app.world(), pup));
    assert_eq!(utils::position_of(app.world(), pup), seated);
}

#[test]
fn held_broodling_holds_attack_on_target_it_notices_out_of_reach() {
    // A mound four cells off is past the held pup's one-cell weapon but
    // inside the six cells it notices: the pup cannot close, so it holds the
    // attack where its berth seats it, as a gun that cannot walk does,
    // waiting for the target to come in reach.
    let (mut app, pup) = kennel_with_seated_pup();
    let seated = utils::position_of(app.world(), pup);
    let seat = utils::anchor_of(app.world(), pup);
    let mound = utils::place(&mut app, "mound", seat.x + 4, seat.y, 0);
    let mound_id = entity_def::simulation_id(app.world(), mound);
    let pup_id = entity_def::simulation_id(app.world(), pup);

    utils::attack(&mut app, pup_id, mound_id);
    utils::run_ticks(&mut app, 8);

    assert!(!utils::order_queue_is_empty(app.world_mut(), pup));
    assert!(entity_def::attached(app.world(), pup));
    assert_eq!(utils::position_of(app.world(), pup), seated);
    assert_eq!(utils::health_as_u32(&app, mound), 100);
}

#[test]
fn held_broodling_on_defend_leaves_enemy_past_its_seat_alone() {
    // An enemy four cells off is inside the six cells the held pup notices
    // but past its one-cell weapon. Acquiring on Defend, the pup judges what
    // it reaches from its seat, where it acts: it picks nothing, its queue
    // empty through ten ticks — several acquisition periods.
    let (mut app, pup) = kennel_with_two_players();
    let seat = utils::anchor_of(app.world(), pup);
    utils::place(&mut app, "dummy", seat.x + 4, seat.y, 1);

    utils::run_ticks(&mut app, 10);

    assert!(utils::order_queue_is_empty(app.world_mut(), pup));
    assert!(entity_def::attached(app.world(), pup));
}

#[test]
fn held_broodling_on_defend_engages_enemy_in_reach_of_its_seat() {
    // An enemy one cell south of the seat lies within the held pup's one-cell
    // weapon: acquiring on Defend, it attacks from its berth, with no way home
    // queued behind the attack for a body that may not walk.
    let (mut app, pup) = kennel_with_two_players();
    let seat = utils::anchor_of(app.world(), pup);
    let seated = utils::position_of(app.world(), pup);
    let dummy = utils::place(&mut app, "dummy", seat.x, seat.y + 1, 1);
    let dummy_id = entity_def::simulation_id(app.world(), dummy);

    utils::run_ticks(&mut app, 10);

    assert!(queued(&app, pup, |order| matches!(
        order,
        Order::Attack { target, .. } if *target == AttackTarget::Entity(dummy_id)
    )));
    assert!(!queued(&app, pup, |order| matches!(
        order,
        Order::AttackMove { .. }
    )));
    assert!(entity_def::attached(app.world(), pup));
    assert_eq!(utils::position_of(app.world(), pup), seated);
}

#[test]
fn held_broodling_casts_only_on_what_its_seat_reaches() {
    // `nip` reaches three cells and lands at once. A free caster would walk
    // to its aim; the held pup casts from where it sits, so a pup four cells
    // past its seat is refused before the order is given, one three off is
    // not.
    let (mut app, pup) = kennel_with_seated_pup();
    let seat = utils::anchor_of(app.world(), pup);
    let far = utils::place(&mut app, "pup", seat.x, seat.y + 4, 0);
    let near = utils::place(&mut app, "pup", seat.x, seat.y + 3, 0);
    utils::run_ticks(&mut app, 1);
    let nip = utils::skill_id(&app, "nip");
    let judge = |app: &App, target: Entity| {
        cast::judge_issue(
            app.world(),
            0,
            pup,
            nip,
            Aiming::Picked(Some(SkillTarget::Entity(entity_def::simulation_id(
                app.world(),
                target,
            )))),
        )
    };

    assert_eq!(judge(&app, far), Err(CastRefusal::OutOfReach));
    assert_eq!(judge(&app, near), Ok(()));
}

#[test]
fn held_broodling_on_flee_stays_idle_in_its_berth_when_hit() {
    // A biter one cell south of the seat strikes the held pup on Flee. The
    // pup may not walk away, so no run is given it: it stays seated, idle
    // since before the first strike.
    let (mut app, pup) = kennel_with_two_players();
    let seated = utils::position_of(app.world(), pup);
    let seat = utils::anchor_of(app.world(), pup);
    let pup_id = entity_def::simulation_id(app.world(), pup);
    utils::select(&mut app, pup_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SetStance {
            stance: Stance::Flee,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    let idle = idleness_of(&app, pup);

    utils::place(&mut app, "biter", seat.x, seat.y + 1, 1);
    utils::run_ticks(&mut app, 20);

    assert!(app.world().get::<LastHitComponent>(pup).is_some(), "struck");
    assert_eq!(idleness_of(&app, pup), idle);
    assert!(entity_def::attached(app.world(), pup));
    assert_eq!(utils::position_of(app.world(), pup), seated);
}

#[test]
fn breeder_with_broodling_seated_boards_nothing() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let sow = utils::place(&mut app, "sow", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    let hog = alive_of_type(&mut app, "hog")[0];
    assert!(entity_def::attached(app.world(), hog));
    let cart = utils::place(&mut app, "cart", 12, 10, 0);

    assert_eq!(
        spawn::board(app.world_mut(), sow, cart),
        Boarding::Refused(Refusal::Busy)
    );
    assert!(!entity_def::hidden(app.world(), sow));
    assert_eq!(utils::passengers_of(app.world(), cart), []);
}

#[test]
fn breeder_seating_broodling_is_refused_building_from_inside() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (delver, delver_id) = utils::create_owned(&mut app, "delver", 5, 5, 0);
    utils::run_ticks(&mut app, 20);
    let mite = alive_of_type(&mut app, "mite")[0];
    assert!(entity_def::attached(app.world(), mite));

    // Going inside would take the delver off the map from under its mite.
    let order = Order::Build {
        task: BuildTask::found("ready_hatch", utils::cell(10, 10)),
    };
    assert_eq!(
        orders::can_start(app.world(), delver, &order),
        Err(Refusal::Busy)
    );
    utils::push_command(
        &mut app,
        PlayerCommand::BuildEntity {
            builder: delver_id,
            type_name: "ready_hatch".into(),
            anchor: utils::cell(10, 10),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 40);
    assert!(!entity_def::hidden(app.world(), delver));
    assert!(entity_def::attached(app.world(), mite));
    assert_eq!(alive_of_type(&mut app, "ready_hatch").len(), 0);
}

#[test]
fn breeder_given_broodling_on_way_gives_up_building_from_inside() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (delver, delver_id) = utils::create_owned(&mut app, "delver", 5, 5, 0);
    utils::push_command(
        &mut app,
        PlayerCommand::BuildEntity {
            builder: delver_id,
            type_name: "ready_hatch".into(),
            anchor: utils::cell(20, 20),
            flush: true,
        },
    );
    // Nothing sits on the delver yet: the order is taken and it walks.
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(queued(&app, delver, |order| matches!(
        order,
        Order::Build { .. }
    )));

    // The mite is born ten ticks on, while the delver walks; at the ground
    // the delver gives the order up rather than leave the map from under it.
    utils::run_ticks(&mut app, 60);
    let mite = alive_of_type(&mut app, "mite")[0];
    assert!(entity_def::attached(app.world(), mite));
    assert!(!entity_def::hidden(app.world(), delver));
    assert!(!queued(&app, delver, |_| true));
    assert_eq!(alive_of_type(&mut app, "ready_hatch").len(), 0);
    // It stands where the walk ended, in build range 1 of the ground at
    // (20, 20).
    assert_eq!(utils::anchor_of(app.world(), delver), CellPos::new(19, 19));
}

#[test]
fn breeder_seating_broodling_is_refused_harvesting_from_inside() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (delver, _) = utils::create_owned(&mut app, "delver", 5, 5, 0);
    let (_, lode_id) =
        utils::create_entity(app.world_mut(), "lode", utils::cell(10, 5), None).unwrap();
    utils::run_ticks(&mut app, 20);
    let mite = alive_of_type(&mut app, "mite")[0];
    assert!(entity_def::attached(app.world(), mite));

    assert_eq!(
        orders::can_start(app.world(), delver, &Order::Harvest { target: lode_id }),
        Err(Refusal::Busy)
    );
}

#[test]
fn breeder_seating_broodling_is_refused_mending_from_inside() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (delver, _) = utils::create_owned(&mut app, "delver", 5, 5, 0);
    let (sow, sow_id) = utils::create_owned(&mut app, "sow", 10, 5, 0);
    utils::wound(&mut app, sow, "10");
    utils::run_ticks(&mut app, 20);
    let mite = alive_of_type(&mut app, "mite")[0];
    assert!(entity_def::attached(app.world(), mite));

    assert_eq!(
        orders::can_start(app.world(), delver, &Order::Repair { target: sow_id }),
        Err(Refusal::Busy)
    );
}

#[test]
fn breeder_seating_broodling_is_refused_mending_seated_in_berths() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (nurse, _) = utils::create_owned(&mut app, "nurse", 5, 5, 0);
    let (sow, sow_id) = utils::create_owned(&mut app, "sow", 10, 5, 0);
    utils::wound(&mut app, sow, "10");
    // The mite is born at tick 10; the sow's second hog, which would fill its
    // brood seats, only at 20.
    utils::run_ticks(&mut app, 12);
    let mite = alive_of_type(&mut app, "mite")[0];
    assert!(entity_def::attached(app.world(), mite));

    // Seated on its patient the nurse keeps a place on the map, but one with
    // no cell to step onto when the work ends would leave it from under its
    // mite.
    assert_eq!(
        orders::can_start(app.world(), nurse, &Order::Repair { target: sow_id }),
        Err(Refusal::Busy)
    );
}

#[test]
fn breeder_given_broodling_on_way_gives_up_harvesting_from_inside() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (delver, delver_id) = utils::create_owned(&mut app, "delver", 5, 5, 0);
    let (lode, lode_id) =
        utils::create_entity(app.world_mut(), "lode", utils::cell(12, 5), None).unwrap();
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(lode)
        .unwrap()
        .amount = 40;
    utils::select(&mut app, delver_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SendToEntity {
            target: lode_id,
            flush: true,
        },
    );
    // Nothing sits on the delver yet: the order is taken and it walks.
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(queued(&app, delver, |order| matches!(
        order,
        Order::Harvest { .. }
    )));

    // The mite is born at tick 10, while the delver walks the 6 cells to
    // within reach of the lode at half a cell a tick from tick 4, arriving
    // near tick 16; at the lode it gives the order up rather than leave the
    // map from under its mite.
    utils::run_ticks(&mut app, 60);
    let mite = alive_of_type(&mut app, "mite")[0];
    assert!(entity_def::attached(app.world(), mite));
    assert!(!entity_def::hidden(app.world(), delver));
    assert!(!queued(&app, delver, |_| true));
    // It stands where the walk ended, the first cell in harvest range 1 of the
    // lode at (12, 5) its path reached.
    assert_eq!(utils::anchor_of(app.world(), delver), CellPos::new(11, 6));
}

#[test]
fn breeder_given_broodling_on_way_gives_up_mending_from_inside() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (delver, delver_id) = utils::create_owned(&mut app, "delver", 5, 5, 0);
    let (sow, sow_id) = utils::create_owned(&mut app, "sow", 20, 20, 0);
    utils::wound(&mut app, sow, "10");
    utils::select(&mut app, delver_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Repair {
            target: sow_id,
            flush: true,
        },
    );
    // Nothing sits on the delver yet: the order is taken and it walks.
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(queued(&app, delver, |order| matches!(
        order,
        Order::Repair { .. }
    )));

    // The mite is born ten ticks on, while the delver walks; at the sow the
    // delver gives the order up rather than leave the map from under it.
    utils::run_ticks(&mut app, 60);
    let mite = alive_of_type(&mut app, "mite")[0];
    assert!(entity_def::attached(app.world(), mite));
    assert!(!entity_def::hidden(app.world(), delver));
    assert!(!queued(&app, delver, |_| true));
    // It stands where the walk ended, in repair range 1 of the sow at
    // (20, 20).
    assert_eq!(utils::anchor_of(app.world(), delver), CellPos::new(19, 19));
}

#[test]
fn breeder_seating_broodling_still_delivers_its_load() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (delver, _) = utils::create_owned(&mut app, "delver", 5, 5, 0);
    let (_, larder_id) = utils::create_owned(&mut app, "larder", 10, 5, 0);
    utils::run_ticks(&mut app, 20);
    let mite = alive_of_type(&mut app, "mite")[0];
    assert!(entity_def::attached(app.world(), mite));
    {
        let mut carrier = app
            .world_mut()
            .get_mut::<ResourceCarrierComponent>(delver)
            .unwrap();
        carrier.kind = Some("gold".into());
        carrier.amount = 5;
    }

    // A delivery never takes the delver off the map, so its mite does not
    // stand in the way.
    assert_eq!(
        orders::can_start(app.world(), delver, &Order::Harvest { target: larder_id }),
        Ok(())
    );
}

#[test]
fn breeder_given_broodling_on_way_gives_up_mending_seated_in_berths() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (nurse, nurse_id) = utils::create_owned(&mut app, "nurse", 5, 5, 0);
    // A delver bears one mite into two seats, so one stays free for the
    // nurse.
    let (patient, patient_id) = utils::create_owned(&mut app, "delver", 20, 20, 0);
    utils::wound(&mut app, patient, "30");
    utils::select(&mut app, nurse_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Repair {
            target: patient_id,
            flush: true,
        },
    );
    // Nothing sits on the nurse yet: the order is taken and it walks.
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(queued(&app, nurse, |order| matches!(
        order,
        Order::Repair { .. }
    )));

    // The mite is born at tick 10, while the nurse walks 14 cells at half a
    // cell a tick, arriving near tick 31; there it gives the order up rather
    // than sit down where a boxed-in end of the work would take it off the
    // map. Seated, it would still be mending 30 points at one a tick.
    utils::run_ticks(&mut app, 40);
    let mite_id = broodlings_of(&app, nurse)[0];
    let mite = app
        .world()
        .resource::<EntityIndex>()
        .alive(mite_id)
        .expect("the nurse bears its mite on the way");
    assert!(entity_def::attached(app.world(), mite));
    assert!(!entity_def::attached(app.world(), nurse));
    assert!(!queued(&app, nurse, |_| true));
}

#[test]
fn seated_breeder_breeds_nothing_until_it_stands() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (nurse, nurse_id) = utils::create_owned(&mut app, "nurse", 5, 5, 0);
    let (sow, sow_id) = utils::create_owned(&mut app, "sow", 6, 5, 0);
    // 30 of the sow's 40 health at one a tick keeps the nurse seated well
    // past tick 10, when its mite would be born.
    utils::wound(&mut app, sow, "30");
    utils::select(&mut app, nurse_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Repair {
            target: sow_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 15);

    assert!(entity_def::attached(app.world(), nurse));
    assert!(brood::broodlings(app.world(), nurse).is_empty());
}

#[test]
fn seated_patient_takes_no_seated_mender() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (nurse, nurse_id) = utils::create_owned(&mut app, "nurse", 5, 5, 0);
    let (other, _) = utils::create_owned(&mut app, "nurse", 4, 5, 0);
    let (sow, sow_id) = utils::create_owned(&mut app, "sow", 6, 5, 0);
    utils::wound(&mut app, sow, "30");
    utils::select(&mut app, nurse_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Repair {
            target: sow_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert!(entity_def::attached(app.world(), nurse));
    utils::wound(&mut app, nurse, "10");

    // The wounded nurse sits in the sow's berths: nobody sits down on it.
    let nurse_sim_id = entity_def::simulation_id(app.world(), nurse);
    assert_eq!(
        orders::can_start(
            app.world(),
            other,
            &Order::Repair {
                target: nurse_sim_id
            }
        ),
        Err(Refusal::TargetUnfit)
    );
}

#[test]
fn breeder_with_broodling_seated_is_not_loaded() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let sow = utils::place(&mut app, "sow", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    let hog = alive_of_type(&mut app, "hog")[0];
    assert!(entity_def::attached(app.world(), hog));
    let cart = utils::place(&mut app, "cart", 12, 10, 0);
    let sow_id = entity_def::simulation_id(app.world(), sow);
    let cart_id = entity_def::simulation_id(app.world(), cart);

    // The cart's Load turns away a sow that seats its brood.
    utils::push_command(
        &mut app,
        PlayerCommand::Load {
            holder: cart_id,
            target: sow_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 4);
    assert!(!entity_def::hidden(app.world(), sow));
    assert_eq!(utils::passengers_of(app.world(), cart), []);
    assert!(entity_def::orders(app.world(), cart).is_empty());
}

//
// ─── A broodling's change of form ──────────────────────────────────────────────
//

#[test]
fn broodling_steps_out_of_footprint_before_changing() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 1);

    // The egg stands on a cell of its own, off the seat, and no longer counts:
    // the grub sat at seat 0, point (10.5, 13.5), and the cell under it,
    // (10, 13), takes the egg.
    assert_eq!(type_name_of(&app, grub), "egg");
    assert!(!entity_def::attached(app.world(), grub));
    assert_eq!(utils::anchor_of(app.world(), grub), CellPos::new(10, 13));
    assert_eq!(broodlings_of(&app, hatch).len(), 0);
    assert_eq!(utils::gold(app.world()), 0);
}

#[test]
fn interim_form_holds_ground_its_own_solidity_says() {
    // A passable grub grows inside a solid egg: the ground the entity holds
    // while changing is the interim form's, not the origin's — the cell it
    // was set down on is statically occupied from the tick the egg is worn.
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 1);
    let cell = utils::anchor_of(app.world(), grub);
    let map = app.world().resource::<Map>();
    assert!(map.nav_grid().is_statically_occupied(utils::GROUND, cell));
}

#[test]
fn step_out_searches_ground_interim_form_fits() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    // A worker stands on the grub's cell: a passable grub shares it, an egg
    // cannot, so the egg is laid on the next free cell.
    let cell = utils::anchor_of(app.world(), grub);
    utils::create_owned(&mut app, "worker", cell.x, cell.y, 0);
    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 1);

    // The worker holds (10, 13); the search around it takes the free cell
    // nearest that middle, (9, 13) — (10, 12) above it is the hatch's own
    // ground.
    assert_eq!(type_name_of(&app, grub), "egg");
    assert_eq!(utils::anchor_of(app.world(), grub), CellPos::new(9, 13));
}

#[test]
fn broodling_hemmed_in_is_refused_no_room() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    free_cells(&mut app, CellPos::new(10, 10), CellSize::new(3, 3));
    utils::grant_gold(&mut app, 10);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    let order = Order::Morph {
        type_name: "worker".into(),
    };
    assert_eq!(
        orders::can_start(app.world(), grub, &order),
        Err(Refusal::NoRoom)
    );
}

#[test]
fn landing_takes_cell_interim_form_stood_on() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 1);
    let egg_cell = utils::anchor_of(app.world(), grub);
    utils::run_ticks(&mut app, 10);

    assert_eq!(type_name_of(&app, grub), "worker");
    assert_eq!(utils::anchor_of(app.world(), grub), egg_cell);
    assert!(app.world().get::<BredComponent>(grub).is_none());
}

#[test]
fn nearby_landing_moves_form_that_does_not_fit_where_it_grew() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    // A 3×3 with its middle on the egg's cell would overlap the hatch; it lands
    // on the nearest ground that takes it instead.
    order_morph(&mut app, grub, "bulk");
    utils::run_ticks(&mut app, 11);

    // The egg stood on (10, 13); a 3×3 anchored there covers rows 13–15,
    // clear of the hatch, so the search takes it as it is.
    assert_eq!(type_name_of(&app, grub), "bulk");
    assert_eq!(utils::anchor_of(app.world(), grub), CellPos::new(10, 13));
}

#[test]
fn nearby_change_fizzles_and_refunds_when_nothing_is_free() {
    let mut app = utils::brood_app(MovementModel::Cell);
    // Room for the hatch and one egg, and for nothing three cells wide.
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    free_cells(&mut app, CellPos::new(10, 10), CellSize::new(3, 3));
    free_cells(&mut app, CellPos::new(11, 13), CellSize::ONE);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    order_morph(&mut app, grub, "bulk");
    utils::run_ticks(&mut app, 1);
    assert_eq!(type_name_of(&app, grub), "egg");
    utils::run_ticks(&mut app, 10);

    // Back to a grub in its seat, with the price returned, beside the grub
    // born while it grew.
    assert_eq!(type_name_of(&app, grub), "grub");
    assert_eq!(
        app.world()
            .get::<AttachedComponent>(grub)
            .map(|attached| attached.job),
        Some(hatch_id)
    );
    assert_eq!(broodlings_of(&app, hatch).len(), 2);
    assert_eq!(utils::gold(app.world()), 10);
}

#[test]
fn fizzled_change_dies_when_declared_to() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::record_announcements(&mut app);
    // Room for the hatch and one egg, and for nothing three cells wide.
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    free_cells(&mut app, CellPos::new(10, 10), CellSize::new(3, 3));
    free_cells(&mut app, CellPos::new(11, 13), CellSize::ONE);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    let grub_id = entity_def::simulation_id(app.world(), grub);

    order_morph(&mut app, grub, "hulk");
    utils::run_ticks(&mut app, 1);
    assert_eq!(type_name_of(&app, grub), "egg");
    utils::run_ticks(&mut app, 10);

    // The landing found no ground; the transition dies rather than reverts,
    // the egg is what died, and the price came back all the same.
    assert_eq!(utils::gold(app.world()), 10);
    assert!(
        app.world()
            .resource::<utils::Announced>()
            .0
            .iter()
            .any(|event| matches!(
                event,
                SimulationEvent::EntityDied { entity, cause: DeathCause::Canceled, entity_type, .. }
                    if *entity == grub_id && *entity_type == type_id(&app, "egg")
            ))
    );
    assert_eq!(broodlings_of(&app, hatch).len(), 1);
    utils::run_ticks(&mut app, 2);
    utils::assert_despawned(app.world_mut(), grub);
}

#[test]
fn landed_broodling_obeys_breeder_rally() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::push_command(
        &mut app,
        PlayerCommand::SetRallyPoint {
            entity: hatch_id,
            target: Some(RallyTarget::Position(utils::pos(20, 20))),
        },
    );
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 11);

    assert_eq!(type_name_of(&app, grub), "worker");
    assert_eq!(
        move_goals(&app, grub),
        vec![MoveGoal::Position(utils::pos(20, 20))]
    );
}

#[test]
fn breeder_takes_rally_point_only_when_its_broodlings_produce() {
    let mut app = utils::brood_app(MovementModel::Cell);
    // Grubs grow into workers as production; a piglet's change into a worker
    // is declared a change, so the pen produces nothing.
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let pen = utils::place(&mut app, "linger_pen", 20, 10, 0);

    assert_eq!(
        app.world()
            .get::<RallyPointComponent>(hatch)
            .map(|rally| rally.0),
        Some(None)
    );
    assert!(app.world().get::<RallyPointComponent>(pen).is_none());
}

#[test]
fn reserving_change_steps_out_where_new_form_settles_clear_of_breeder() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    order_morph(&mut app, grub, "mound");
    utils::run_ticks(&mut app, 12);

    // From the berth's (10, 13) the 3×3 would settle centered at (9, 12), over
    // the hatch's row 12. The first ring tries (10, 12) on the hatch, then
    // (9, 13) and (11, 13), settling at (8, 12) and (10, 12), over it too, then
    // (10, 14), whose 3×3 settles at (9, 13), clear of it.
    assert_eq!(type_name_of(&app, grub), "mound");
    assert_eq!(utils::anchor_of(app.world(), grub), CellPos::new(9, 13));
}

#[test]
fn refused_reserving_change_leaves_broodling_seated() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    // Every cell blocked but the hatch's own and one beneath its berths: a
    // grub has a cell to step onto, but the 3x3 mound it would reserve does
    // not fit anywhere around it.
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    free_cells(&mut app, CellPos::new(10, 10), CellSize::new(3, 3));
    free_cells(&mut app, CellPos::new(11, 13), CellSize::ONE);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    // Judged before anything moves: the grub keeps its seat and its count,
    // and the gold stays.
    assert_eq!(
        orders::can_start(
            app.world(),
            grub,
            &Order::Morph {
                type_name: "mound".into()
            }
        ),
        Err(Refusal::NoRoom)
    );
    order_morph(&mut app, grub, "mound");
    utils::run_ticks(&mut app, 3);
    assert_eq!(type_name_of(&app, grub), "grub");
    assert!(entity_def::attached(app.world(), grub));
    assert_eq!(
        broodlings_of(&app, hatch),
        vec![entity_def::simulation_id(app.world(), grub)]
    );
    assert_eq!(utils::gold(app.world()), 10);
}

#[test]
fn egg_takes_rally_point_and_broodling_does_not() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    let grub_id = entity_def::simulation_id(app.world(), grub);
    assert!(app.world().get::<RallyPointComponent>(grub).is_none());

    // A grub committed to nothing takes no rally point.
    utils::push_command(
        &mut app,
        PlayerCommand::SetRallyPoint {
            entity: grub_id,
            target: Some(RallyTarget::Position(utils::pos(25, 25))),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(app.world().get::<RallyPointComponent>(grub).is_none());

    // The egg it grows a worker in does.
    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 3);
    assert_eq!(type_name_of(&app, grub), "egg");
    utils::push_command(
        &mut app,
        PlayerCommand::SetRallyPoint {
            entity: grub_id,
            target: Some(RallyTarget::Position(utils::pos(25, 25))),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    assert_eq!(
        app.world()
            .get::<RallyPointComponent>(grub)
            .map(|rally| rally.0),
        Some(Some(RallyTarget::Position(utils::pos(25, 25))))
    );
}

#[test]
fn hatched_unit_obeys_egg_rally_over_breeder_rally() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::push_command(
        &mut app,
        PlayerCommand::SetRallyPoint {
            entity: hatch_id,
            target: Some(RallyTarget::Position(utils::pos(20, 20))),
        },
    );
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    let grub_id = entity_def::simulation_id(app.world(), grub);

    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 3);
    utils::push_command(
        &mut app,
        PlayerCommand::SetRallyPoint {
            entity: grub_id,
            target: Some(RallyTarget::Position(utils::pos(25, 25))),
        },
    );
    utils::run_ticks(&mut app, 8);

    // The egg's rally is gone with the egg; its target sent the worker on.
    assert_eq!(type_name_of(&app, grub), "worker");
    assert!(app.world().get::<RallyPointComponent>(grub).is_none());
    assert_eq!(
        move_goals(&app, grub),
        vec![MoveGoal::Position(utils::pos(25, 25))]
    );
}

#[test]
fn reverted_egg_forgets_rally_point() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    let grub_id = entity_def::simulation_id(app.world(), grub);

    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 3);
    utils::push_command(
        &mut app,
        PlayerCommand::SetRallyPoint {
            entity: grub_id,
            target: Some(RallyTarget::Position(utils::pos(25, 25))),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    utils::soft_cancel_orders(app.world_mut(), grub);
    utils::run_ticks(&mut app, 1);

    assert_eq!(type_name_of(&app, grub), "grub");
    assert!(app.world().get::<RallyPointComponent>(grub).is_none());
}

#[test]
fn canceled_growth_reseats_when_seat_is_free() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 3);
    assert_eq!(type_name_of(&app, grub), "egg");
    utils::soft_cancel_orders(app.world_mut(), grub);
    utils::run_ticks(&mut app, 1);

    // The seat again, the price back, and the supply the worker held let go.
    assert_eq!(type_name_of(&app, grub), "grub");
    assert_eq!(
        app.world()
            .get::<AttachedComponent>(grub)
            .map(|attached| attached.job),
        Some(hatch_id)
    );
    assert_eq!(broodlings_of(&app, hatch).len(), 1);
    assert_eq!(utils::gold(app.world()), 10);
    assert_eq!(supply::used(app.world(), 0), FixedU64::ZERO);
}

#[test]
fn canceled_growth_dies_when_no_seat_is_free() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::record_announcements(&mut app);
    utils::grant_gold(&mut app, 10);
    // Two seats, a limit of two; the den unlocks the twenty-tick brute.
    let hatch = utils::place(&mut app, "tight_hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::place(&mut app, "den", 20, 20, 0);
    utils::run_ticks(&mut app, 20);
    let grubs = alive_of_type(&mut app, "grub");
    assert_eq!(grubs.len(), 2);

    // One grub grows from tick 21; its replacement is born at tick 30 and
    // takes the seat it left, so the growth called off at tick 31 finds none.
    order_morph(&mut app, grubs[0], "brute");
    utils::run_ticks(&mut app, 10);
    assert_eq!(type_name_of(&app, grubs[0]), "egg");
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);

    utils::soft_cancel_orders(app.world_mut(), grubs[0]);
    utils::run_ticks(&mut app, 1);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
    assert_eq!(broodlings_of(&app, hatch).len(), 2);
    let grub_id = entity_def::simulation_id(app.world(), grubs[0]);
    assert!(
        app.world()
            .resource::<utils::Announced>()
            .0
            .iter()
            .any(|event| matches!(
                event,
                SimulationEvent::EntityDied { entity, cause: DeathCause::Unseated { of }, .. }
                    if *entity == grub_id && *of == hatch_id
            ))
    );
    // The growth was refunded all the same.
    assert_eq!(utils::gold(app.world()), 10);
}

#[test]
fn canceled_growth_with_no_seat_refunds_before_it_dies() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::record_announcements(&mut app);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    let grub_id = entity_def::simulation_id(app.world(), grub);

    // The egg's hatch is gone: no seat for the grub, which dies in the egg it
    // wears once the 10 gold is back.
    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 2);
    spawn::destroy_entity(app.world_mut(), hatch);
    utils::run_ticks(&mut app, 1);
    utils::soft_cancel_orders(app.world_mut(), grub);
    utils::run_ticks(&mut app, 1);

    let events = &app.world().resource::<utils::Announced>().0;
    let refunded = events
        .iter()
        .position(|event| matches!(event, SimulationEvent::ResourcesRefunded { .. }))
        .expect("the growth is refunded");
    let died = events
        .iter()
        .position(|event| {
            matches!(event, SimulationEvent::EntityDied { entity, .. } if *entity == grub_id)
        })
        .expect("the grub dies");
    assert!(refunded < died);
    assert_eq!(utils::gold(app.world()), 10);
}

#[test]
fn canceled_growth_dies_when_breeder_is_gone() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::record_announcements(&mut app);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    let grub_id = entity_def::simulation_id(app.world(), grub);

    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 2);
    spawn::destroy_entity(app.world_mut(), hatch);
    utils::run_ticks(&mut app, 1);
    // The egg is no broodling: it outlives the hatch.
    assert_eq!(type_name_of(&app, grub), "egg");

    utils::soft_cancel_orders(app.world_mut(), grub);
    utils::run_ticks(&mut app, 1);
    assert!(
        app.world()
            .resource::<utils::Announced>()
            .0
            .iter()
            .any(|event| matches!(
                event,
                SimulationEvent::EntityDied { entity, cause: DeathCause::Unseated { of }, .. }
                    if *entity == grub_id && *of == hatch_id
            ))
    );
}

#[test]
fn canceled_change_whose_form_cannot_go_back_refunds_and_settles_brood() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::record_announcements(&mut app);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "rug_hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 20);
    let grub_ids: Vec<SimulationId> = alive_of_type(&mut app, "grub")
        .iter()
        .map(|&grub| entity_def::simulation_id(app.world(), grub))
        .collect();
    assert_eq!(grub_ids.len(), 2);

    // The rug shell lies underfoot, so a worker standing its ground, which
    // makes no way for it, stands on its (11, 11); called off, the hatch
    // cannot go back over the worker and is destroyed: the 10 gold back, its
    // grubs perishing on the hatch's terms.
    order_morph(&mut app, hatch, "great_hatch");
    utils::run_ticks(&mut app, 3);
    assert_eq!(type_name_of(&app, hatch), "rug_shell");
    assert_eq!(utils::gold(app.world()), 0);
    let worker = utils::place(&mut app, "worker", 11, 11, 0);
    let worker_id = entity_def::simulation_id(app.world(), worker);
    utils::select(&mut app, worker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::SetStance {
            stance: Stance::StandGround,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    assert_eq!(type_name_of(&app, hatch), "rug_shell");
    utils::soft_cancel_orders(app.world_mut(), hatch);
    utils::run_ticks(&mut app, 1);

    assert_eq!(utils::gold(app.world()), 10);
    let died = |entity: SimulationId, cause: DeathCause| {
        app.world()
            .resource::<utils::Announced>()
            .0
            .iter()
            .any(|event| {
                matches!(
                    event,
                    SimulationEvent::EntityDied { entity: died, cause: of, .. }
                        if *died == entity && *of == cause
                )
            })
    };
    assert!(died(hatch_id, DeathCause::Canceled));
    for grub_id in grub_ids {
        assert!(died(grub_id, DeathCause::Orphaned { of: hatch_id }));
    }
}

#[test]
fn change_refused_when_supply_headroom_is_short() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 40);
    // The hatch provides 3 supply; the den unlocks the brute.
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::place(&mut app, "den", 20, 20, 0);
    utils::run_ticks(&mut app, 30);
    let grubs = alive_of_type(&mut app, "grub");

    // Two workers take 2 of the 3; a brute at 2 more does not fit, a worker at
    // 1 more does.
    order_morph(&mut app, grubs[0], "worker");
    order_morph(&mut app, grubs[1], "worker");
    utils::run_ticks(&mut app, 1);
    assert_eq!(supply::used(app.world(), 0), FixedU64::from_num(2));
    let brute = Order::Morph {
        type_name: "brute".into(),
    };
    let worker = Order::Morph {
        type_name: "worker".into(),
    };
    assert_eq!(
        orders::can_start(app.world(), grubs[2], &brute),
        Err(Refusal::NoSupply)
    );
    assert_eq!(orders::can_start(app.world(), grubs[2], &worker), Ok(()));
}

#[test]
fn changing_entity_counts_destination_supply() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::place(&mut app, "den", 20, 20, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    assert_eq!(supply::used(app.world(), 0), FixedU64::ZERO);

    // The egg holds the brute's 2 from the tick the growth starts.
    order_morph(&mut app, grub, "brute");
    utils::run_ticks(&mut app, 1);
    assert_eq!(type_name_of(&app, grub), "egg");
    assert_eq!(supply::used(app.world(), 0), FixedU64::from_num(2));
}

#[test]
fn canceled_change_dies_when_declared_to() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::record_announcements(&mut app);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    let grub_id = entity_def::simulation_id(app.world(), grub);

    order_morph(&mut app, grub, "flit");
    utils::run_ticks(&mut app, 3);
    assert_eq!(type_name_of(&app, grub), "egg");
    utils::soft_cancel_orders(app.world_mut(), grub);
    utils::run_ticks(&mut app, 1);

    // The price came back, and the egg is what died.
    assert_eq!(utils::gold(app.world()), 10);
    assert_eq!(broodlings_of(&app, hatch).len(), 0);
    assert!(
        app.world()
            .resource::<utils::Announced>()
            .0
            .iter()
            .any(|event| matches!(
                event,
                SimulationEvent::EntityDied { entity, cause: DeathCause::Canceled, entity_type, .. }
                    if *entity == grub_id && *entity_type == type_id(&app, "egg")
            ))
    );
    utils::run_ticks(&mut app, 2);
    utils::assert_despawned(app.world_mut(), grub);
}

//
// ─── The breeder dies ──────────────────────────────────────────────────────────
//

#[test]
fn perish_kills_broodlings_with_breeder() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::record_announcements(&mut app);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 30);
    let grubs = alive_of_type(&mut app, "grub");
    assert_eq!(grubs.len(), 3);

    spawn::destroy_entity(app.world_mut(), hatch);
    utils::run_ticks(&mut app, 1);

    assert_eq!(alive_of_type(&mut app, "grub").len(), 0);
    let orphaned = app
        .world()
        .resource::<utils::Announced>()
        .0
        .iter()
        .filter(|event| {
            matches!(
                event,
                SimulationEvent::EntityDied { cause: DeathCause::Orphaned { of }, .. } if *of == hatch_id
            )
        })
        .count();
    assert_eq!(orphaned, 3);
}

#[test]
fn linger_sets_broodlings_down_beside_ruin() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let pen = utils::place(&mut app, "linger_pen", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    let piglets = alive_of_type(&mut app, "piglet");
    assert_eq!(piglets.len(), 2);

    spawn::destroy_entity(app.world_mut(), pen);
    utils::run_ticks(&mut app, 3);

    // Both piglets step out of their berths onto free cells and stand alone.
    let piglets = alive_of_type(&mut app, "piglet");
    assert_eq!(piglets.len(), 2);
    for piglet in piglets {
        assert!(app.world().get::<BredComponent>(piglet).is_none());
        assert!(entity_def::stands_on_grid(app.world(), piglet));
    }
}

#[test]
fn changing_broodling_outlives_breeder_and_lands_without_rally() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::push_command(
        &mut app,
        PlayerCommand::SetRallyPoint {
            entity: hatch_id,
            target: Some(RallyTarget::Position(utils::pos(20, 20))),
        },
    );
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];

    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 2);
    spawn::destroy_entity(app.world_mut(), hatch);
    utils::run_ticks(&mut app, 10);

    assert_eq!(type_name_of(&app, grub), "worker");
    assert!(entity_def::orders(app.world(), grub).is_empty());
}

//
// ─── The breeder changes form ──────────────────────────────────────────────────
//

#[test]
fn breeder_changes_form_with_broodlings_seated() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 30);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 3);

    let order = Order::Morph {
        type_name: "great_hatch".into(),
    };
    assert_eq!(orders::can_start(app.world(), hatch, &order), Ok(()));
    order_morph(&mut app, hatch, "great_hatch");
    utils::run_ticks(&mut app, 12);

    assert_eq!(type_name_of(&app, hatch), "great_hatch");
    let grubs = alive_of_type(&mut app, "grub");
    assert_eq!(grubs.len(), 3);
    for grub in grubs {
        assert_eq!(
            app.world()
                .get::<AttachedComponent>(grub)
                .map(|attached| attached.job),
            Some(hatch_id)
        );
    }
    assert_eq!(broodlings_of(&app, hatch).len(), 3);
}

#[test]
fn breeder_keeps_breeding_through_change_without_interim_form() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 25);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);

    // Ten ticks of change from tick 26, the hatch still worn: the third grub
    // is born at tick 30 as if nothing were happening.
    order_morph(&mut app, hatch, "bare_hatch");
    utils::run_ticks(&mut app, 4);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
    utils::run_ticks(&mut app, 1);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 3);
    assert_eq!(type_name_of(&app, hatch), "hatch");
}

#[test]
fn breeder_breeds_nothing_while_wearing_interim_form() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 25);
    assert_eq!(progress_of(&app, hatch), 5);

    // The shell is worn from tick 26 to 34 and breeds nothing, the timer
    // holding at 5; the great hatch stands from tick 35 and counts on from
    // there — the third grub comes at tick 39 (5 + 4 + 1).
    order_morph(&mut app, hatch, "great_hatch");
    utils::run_ticks(&mut app, 5);
    assert_eq!(type_name_of(&app, hatch), "shell");
    assert_eq!(broodlings_of(&app, hatch).len(), 2);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    for grub in alive_of_type(&mut app, "grub") {
        assert_eq!(
            app.world()
                .get::<AttachedComponent>(grub)
                .map(|attached| attached.job),
            Some(hatch_id)
        );
    }
    assert_eq!(progress_of(&app, hatch), 5);
    utils::run_ticks(&mut app, 5);
    assert_eq!(type_name_of(&app, hatch), "great_hatch");
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
    utils::run_ticks(&mut app, 3);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
    utils::run_ticks(&mut app, 1);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 3);
}

#[test]
fn landed_form_tops_brood_up_to_its_initial() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 12);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 1);

    // The great hatch opens with two: one grub alive at the landing, so one
    // more is owed and born the tick it stands; the timer counts on from 2.
    order_morph(&mut app, hatch, "great_hatch");
    utils::run_ticks(&mut app, 9);
    assert_eq!(type_name_of(&app, hatch), "shell");
    assert_eq!(alive_of_type(&mut app, "grub").len(), 1);
    utils::run_ticks(&mut app, 1);
    assert_eq!(type_name_of(&app, hatch), "great_hatch");
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
    assert_eq!(progress_of(&app, hatch), 3);
    utils::run_ticks(&mut app, 1);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
}

#[test]
fn breeder_rally_point_survives_interim_form() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::push_command(
        &mut app,
        PlayerCommand::SetRallyPoint {
            entity: hatch_id,
            target: Some(RallyTarget::Position(utils::pos(20, 20))),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);

    // The shell breeds nothing, so it wants no rally point of its own; the
    // hatch's is live state and rides through to the great hatch.
    order_morph(&mut app, hatch, "great_hatch");
    utils::run_ticks(&mut app, 5);
    assert_eq!(type_name_of(&app, hatch), "shell");
    let rally = |app: &bevy::prelude::App| {
        app.world()
            .get::<RallyPointComponent>(hatch)
            .map(|rally| rally.0)
    };
    assert_eq!(
        rally(&app),
        Some(Some(RallyTarget::Position(utils::pos(20, 20))))
    );
    utils::run_ticks(&mut app, 6);
    assert_eq!(type_name_of(&app, hatch), "great_hatch");
    assert_eq!(
        rally(&app),
        Some(Some(RallyTarget::Position(utils::pos(20, 20))))
    );
}

#[test]
fn changed_breeder_is_not_sent_to_its_own_rally_point() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::push_command(
        &mut app,
        PlayerCommand::SetRallyPoint {
            entity: hatch_id,
            target: Some(RallyTarget::Position(utils::pos(20, 20))),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);

    // A change of form makes no unit: the rally point sends nobody, least of
    // all the building itself.
    order_morph(&mut app, hatch, "bare_hatch");
    utils::run_ticks(&mut app, 11);
    assert_eq!(type_name_of(&app, hatch), "bare_hatch");
    assert!(entity_def::orders(app.world(), hatch).is_empty());
}

#[test]
fn egg_hatching_while_interim_form_is_worn_obeys_breeder_rally() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    utils::push_command(
        &mut app,
        PlayerCommand::SetRallyPoint {
            entity: hatch_id,
            target: Some(RallyTarget::Position(utils::pos(20, 20))),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);

    // The grub's growth lands eleven ticks on; the hatch starts its change
    // three ticks later and wears the shell across that landing, its rally
    // point riding along, so the worker is still sent where the hatch said.
    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 3);
    order_morph(&mut app, hatch, "great_hatch");
    utils::run_ticks(&mut app, 8);

    assert_eq!(type_name_of(&app, hatch), "shell");
    assert_eq!(type_name_of(&app, grub), "worker");
    assert_eq!(
        move_goals(&app, grub),
        vec![MoveGoal::Position(utils::pos(20, 20))]
    );
}

#[test]
fn canceled_change_back_to_breeding_form_owes_no_top_up() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    // A great hatch opens with two grubs; one grows away, leaving one.
    let hatch = utils::place(&mut app, "great_hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
    let grub = alive_of_type(&mut app, "grub")[0];
    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 1);
    assert_eq!(broodlings_of(&app, hatch).len(), 1);

    // The change toward a hatch is called off: the great hatch comes back
    // with the one grub it had, owed nothing, and the timer alone brings the
    // next one — at its ten-tick pace from the change's start.
    order_morph(&mut app, hatch, "hatch");
    utils::run_ticks(&mut app, 3);
    utils::force_cancel_orders(app.world_mut(), hatch);
    utils::run_ticks(&mut app, 1);
    assert_eq!(type_name_of(&app, hatch), "great_hatch");
    assert_eq!(broodlings_of(&app, hatch).len(), 1);
    utils::run_ticks(&mut app, 1);
    assert_eq!(broodlings_of(&app, hatch).len(), 1);
}

#[test]
fn broodlings_new_form_cannot_hold_are_destroyed() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::record_announcements(&mut app);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 30);
    assert_eq!(alive_of_type(&mut app, "grub").len(), 3);

    // Two seats on the tight hatch: one of three grubs finds none.
    order_morph(&mut app, hatch, "tight_hatch");
    utils::run_ticks(&mut app, 11);
    assert_eq!(type_name_of(&app, hatch), "tight_hatch");
    assert_eq!(alive_of_type(&mut app, "grub").len(), 2);
    assert_eq!(broodlings_of(&app, hatch).len(), 2);
    let unseated = app
        .world()
        .resource::<utils::Announced>()
        .0
        .iter()
        .filter(|event| {
            matches!(
                event,
                SimulationEvent::EntityDied { cause: DeathCause::Unseated { of }, .. } if *of == hatch_id
            )
        })
        .count();
    assert_eq!(unseated, 1);
}

#[test]
fn solid_broodlings_new_form_cannot_hold_perish_beside_their_berths() {
    for model in [MovementModel::Cell, MovementModel::Continuous] {
        let mut app = utils::brood_app(model);
        let sty = utils::place(&mut app, "sty", 10, 10, 0);
        utils::run_ticks(&mut app, 20);
        assert_eq!(alive_of_type(&mut app, "runt").len(), 2);

        // No berths on the bare sty: both solid runts give their seats up,
        // are set down beside their berths and perish there.
        order_morph(&mut app, sty, "bare_sty");
        utils::run_ticks(&mut app, 11);
        assert_eq!(type_name_of(&app, sty), "bare_sty");
        assert_eq!(alive_of_type(&mut app, "runt").len(), 0);

        // Two ticks of dying: each leaves its husk where it was set down.
        utils::run_ticks(&mut app, 2);
        assert_eq!(utils::count_of_type(app.world_mut(), "runt"), 0);
        // The two berths sit at (10.5, 13.5) and (11, 13.5), off the sty's
        // south edge: the first runt is set down on (10, 13), the second, its
        // berth spanning (10, 13) and (11, 13), on the one still free.
        assert_eq!(
            husk_cells(&mut app),
            vec![CellPos::new(10, 13), CellPos::new(11, 13)]
        );
    }
}

#[test]
fn broodling_perishing_with_no_cell_to_stand_on_dies_off_map() {
    for model in [MovementModel::Cell, MovementModel::Continuous] {
        let mut app = utils::brood_app(model);
        let sty = utils::place(&mut app, "sty", 10, 10, 0);
        // Every cell but the sty's 3×3 is walled off: an orphan has nowhere
        // to be set down.
        {
            let mut map = app.world_mut().resource_mut::<Map>();
            for y in 0..32 {
                for x in 0..32 {
                    if !(10..13).contains(&x) || !(10..13).contains(&y) {
                        map.set_static_occupied(utils::GROUND, CellPos::new(x, y), true);
                    }
                }
            }
        }
        utils::run_ticks(&mut app, 20);
        let runts = alive_of_type(&mut app, "runt");
        assert_eq!(runts.len(), 2);

        order_morph(&mut app, sty, "bare_sty");
        utils::run_ticks(&mut app, 11);
        assert_eq!(type_name_of(&app, sty), "bare_sty");
        assert_eq!(alive_of_type(&mut app, "runt").len(), 0);
        // Both are dying off the map.
        for &runt in &runts {
            assert!(entity_def::hidden(app.world(), runt));
        }

        // Dying off the map, they leave nothing.
        utils::run_ticks(&mut app, 2);
        assert_eq!(utils::count_of_type(app.world_mut(), "runt"), 0);
        assert_eq!(husk_cells(&mut app), Vec::new());
    }
}

#[test]
fn linger_breeder_leaves_detached_broodlings_standing() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let pen = utils::place(&mut app, "linger_pen", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    assert_eq!(alive_of_type(&mut app, "piglet").len(), 2);

    // No berths on the bare pen: both piglets are set down beside it, tie
    // cut, and the pen keeps no brood to remember them by.
    order_morph(&mut app, pen, "bare_pen");
    utils::run_ticks(&mut app, 11);
    assert_eq!(type_name_of(&app, pen), "bare_pen");
    let piglets = alive_of_type(&mut app, "piglet");
    assert_eq!(piglets.len(), 2);
    for piglet in piglets {
        assert!(app.world().get::<BredComponent>(piglet).is_none());
        assert!(!entity_def::attached(app.world(), piglet));
        assert!(entity_def::stands_on_grid(app.world(), piglet));
    }
    assert!(brood::of(app.world(), pen).is_none());
}

#[test]
fn broodlings_detached_from_berths_inside_breeder_stand_beside_it() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let pen = utils::place(&mut app, "inner_pen", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    assert_eq!(alive_of_type(&mut app, "piglet").len(), 2);

    // Their berths lie on the pen's middle cell, read on the pen's old form —
    // the bare pen has no berths to read them from — so each comes out of the
    // pen as it stands, onto a free cell beside it.
    order_morph(&mut app, pen, "bare_pen");
    utils::run_ticks(&mut app, 11);
    assert_eq!(type_name_of(&app, pen), "bare_pen");
    // Out of the pen's (10..12, 10..12) they stand beside its middle: (11, 9)
    // above it and (9, 11) left of it.
    let piglets = alive_of_type(&mut app, "piglet");
    assert_eq!(piglets.len(), 2);
    let mut cells: Vec<CellPos> = piglets
        .iter()
        .map(|&piglet| utils::anchor_of(app.world(), piglet))
        .collect();
    cells.sort_unstable();
    assert_eq!(cells, vec![CellPos::new(9, 11), CellPos::new(11, 9)]);
    for piglet in piglets {
        assert!(entity_def::stands_on_grid(app.world(), piglet));
        utils::assert_adjacent_to_footprint(app.world_mut(), piglet, pen);
    }
}

#[test]
fn reseat_breeder_takes_set_down_broodlings_in_when_form_holds_them_again() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let pen = utils::place(&mut app, "reseat_pen", 10, 10, 0);
    let pen_id = entity_def::simulation_id(app.world(), pen);
    utils::run_ticks(&mut app, 20);
    let piglets = alive_of_type(&mut app, "piglet");
    assert_eq!(piglets.len(), 2);

    // The seatless shell sets both down, untied, standing beside it.
    order_morph(&mut app, pen, "roomy_pen");
    utils::run_ticks(&mut app, 3);
    assert_eq!(type_name_of(&app, pen), "pen_shell");
    for &piglet in &piglets {
        assert!(app.world().get::<BredComponent>(piglet).is_none());
        assert!(entity_def::stands_on_grid(app.world(), piglet));
    }
    assert_eq!(broodlings_of(&app, pen).len(), 0);

    // The roomy pen holds two and takes them in the tick it stands.
    utils::run_ticks(&mut app, 8);
    assert_eq!(type_name_of(&app, pen), "roomy_pen");
    for &piglet in &piglets {
        assert_eq!(
            app.world().get::<BredComponent>(piglet).map(|bred| bred.by),
            Some(pen_id)
        );
        assert_eq!(
            app.world()
                .get::<AttachedComponent>(piglet)
                .map(|attached| attached.job),
            Some(pen_id)
        );
    }
    assert_eq!(broodlings_of(&app, pen).len(), 2);
}

#[test]
fn reseat_breeder_leaves_busy_broodling() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 10);
    let pen = utils::place(&mut app, "reseat_pen", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    let piglets = alive_of_type(&mut app, "piglet");

    // One set-down piglet is ordered to change while the shell is worn: at
    // the landing it is busy with a change of its own, so only the other is
    // taken in; once it lands as a worker it is no piglet to take.
    order_morph(&mut app, pen, "roomy_pen");
    utils::run_ticks(&mut app, 3);
    order_morph(&mut app, piglets[0], "worker");
    utils::run_ticks(&mut app, 8);
    assert_eq!(type_name_of(&app, pen), "roomy_pen");
    assert!(app.world().get::<BredComponent>(piglets[0]).is_none());
    assert!(app.world().get::<BredComponent>(piglets[1]).is_some());
    assert_eq!(broodlings_of(&app, pen).len(), 1);

    utils::run_ticks(&mut app, 40);
    assert_eq!(type_name_of(&app, piglets[0]), "worker");
    assert!(app.world().get::<BredComponent>(piglets[0]).is_none());
}

#[test]
fn reseat_breeder_leaves_broodlings_beyond_its_reach() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let pen = utils::place(&mut app, "reseat_pen", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    let piglets = alive_of_type(&mut app, "piglet");
    assert_eq!(piglets.len(), 2);

    // The pen is taken off the map and its piglets linger on row 13; a pen raised at (10, 17)
    // stands four rows off, one beyond its reach of three, so it takes
    // neither.
    spawn::destroy_entity(app.world_mut(), pen);
    utils::run_ticks(&mut app, 3);
    let far = utils::place(&mut app, "reseat_pen", 10, 17, 0);
    utils::run_ticks(&mut app, 5);
    for &piglet in &piglets {
        assert!(app.world().get::<BredComponent>(piglet).is_none());
    }
    assert!(broodlings_of(&app, far).is_empty());
}

#[test]
fn canceled_change_takes_set_down_broodlings_in_again_on_return() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let pen = utils::place(&mut app, "reseat_pen", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    let piglets = alive_of_type(&mut app, "piglet");

    order_morph(&mut app, pen, "roomy_pen");
    utils::run_ticks(&mut app, 3);
    assert_eq!(broodlings_of(&app, pen).len(), 0);
    utils::force_cancel_orders(app.world_mut(), pen);
    utils::run_ticks(&mut app, 1);

    assert_eq!(type_name_of(&app, pen), "reseat_pen");
    for &piglet in &piglets {
        assert!(app.world().get::<BredComponent>(piglet).is_some());
        assert!(entity_def::attached(app.world(), piglet));
    }
    assert_eq!(broodlings_of(&app, pen).len(), 2);
}

#[test]
fn lingering_broodlings_are_taken_in_lowest_ids_first_up_to_limit() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let first = utils::place(&mut app, "reseat_pen", 10, 10, 0);
    let second = utils::place(&mut app, "reseat_pen", 10, 15, 0);
    utils::run_ticks(&mut app, 20);
    let mut ids: Vec<SimulationId> = alive_of_type(&mut app, "piglet")
        .iter()
        .map(|&piglet| entity_def::simulation_id(app.world(), piglet))
        .collect();
    ids.sort_unstable();
    assert_eq!(ids.len(), 4);

    // Both pens go and their piglets linger by their berths, rows 13 and
    // 18; a third pen at (13, 13) reaches all four within three cells and
    // seats two: the two lowest ids, the first pen's.
    spawn::destroy_entity(app.world_mut(), first);
    spawn::destroy_entity(app.world_mut(), second);
    utils::run_ticks(&mut app, 3);
    let third = utils::place(&mut app, "reseat_pen", 13, 13, 0);
    utils::run_ticks(&mut app, 1);

    assert_eq!(broodlings_of(&app, third), ids[..2].to_vec());
}

#[test]
fn hemmed_in_lingering_broodling_is_hidden_until_cell_frees() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    free_cells(&mut app, CellPos::new(10, 10), CellSize::new(3, 3));
    let pen = utils::place(&mut app, "linger_pen", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    let piglets = alive_of_type(&mut app, "piglet");
    assert_eq!(piglets.len(), 2);

    // No cell around the dying pen takes a piglet — its own footprint is
    // held for the two ticks it dies — so both wait off the map, and the
    // first takes the one cell that opens, beside its berth.
    spawn::destroy_entity(app.world_mut(), pen);
    utils::run_ticks(&mut app, 1);
    utils::assert_reveal_deferred_then_lands_on(&mut app, piglets[0], CellPos::new(11, 13));
}

#[test]
fn shot_following_broodling_hidden_by_same_batch_is_lost_with_it() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let (pelter_type, stone) = {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        let stone =
            registry.register_projectile("stone", ProjectileDef::new(FixedU64::ONE, Aim::Entity));
        registry.register(
            EntityTypeDef::new("pelter")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(20))
                .with_attack(
                    AttackDef::new(Weapon::new(
                        utils::GROUND,
                        Delivery::Projectile(stone),
                        None,
                        Slain::Remains,
                    )),
                    10,
                    8,
                    8,
                    5,
                    2,
                ),
        );
        (registry.type_id("pelter").expect("registered above"), stone)
    };
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    free_cells(&mut app, CellPos::new(10, 10), CellSize::new(3, 3));
    free_cells(&mut app, CellPos::new(2, 2), CellSize::ONE);
    let pen = utils::place(&mut app, "linger_pen", 10, 10, 0);
    let pelter = utils::place(&mut app, "pelter", 2, 2, 0);
    utils::run_ticks(&mut app, 20);
    let piglet = alive_of_type(&mut app, "piglet")[0];
    let piglet_id = entity_def::simulation_id(app.world(), piglet);
    let pen_id = entity_def::simulation_id(app.world(), pen);
    let pelter_id = entity_def::simulation_id(app.world(), pelter);

    // Two stones land in one batch: the first fells the pen, whose lingering
    // piglet, with no cell to stand on, goes off the map; the second followed
    // that piglet and finds it gone off the map mid-batch.
    let tick = app.world().resource::<GameSession>().tick();
    let shot = |target: SimulationId, damage: u32| PendingImpact {
        strike: Strike {
            source: Source {
                entity: pelter_id,
                side: Some(0),
            },
            attacker_type: pelter_type,
            fired_from: FiredFrom::Body,
            damage: FixedU64::from_num(damage),
            blast: None,
        },
        projectile: stone,
        target: Following::Target(target),
        origin: utils::pos(2, 2),
        impact: utils::pos(11, 11),
        emitted_on_tick: tick,
        lands_on_tick: tick,
    };
    let mut impacts = app.world_mut().resource_mut::<PendingImpacts>();
    impacts.push(shot(pen_id, 300));
    impacts.push(shot(piglet_id, 10));
    utils::run_ticks(&mut app, 1);

    // 20: the piglet, off the map, was hit by nothing.
    assert!(entity_def::hidden(app.world(), piglet));
    assert_eq!(utils::health_as_u32(&app, piglet), 20);
}

#[test]
fn cast_under_way_on_stranded_broodling_holds_and_resumes_when_it_stands() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::set_all_cells_statically_occupied(app.world_mut(), true);
    free_cells(&mut app, CellPos::new(10, 10), CellSize::new(3, 3));
    let pen = utils::place(&mut app, "linger_pen", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    let piglet = alive_of_type(&mut app, "piglet")[0];
    let piglet_id = entity_def::simulation_id(app.world(), piglet);

    // The pen starts a ten-tick change into a form with no berths; four
    // ticks in, a seated piglet begins a delayed cast on itself: five damage
    // at the sixth tick of an eight-tick cast, due after the change lands.
    order_morph(&mut app, pen, "bare_pen");
    utils::run_ticks(&mut app, 4);
    utils::cast_self(&mut app, piglet_id, "squeal");
    utils::run_ticks(&mut app, utils::APPLY + 1);
    let orders = entity_def::orders(app.world(), piglet);
    assert_matches!(orders.as_slice(), [Order::Cast { .. }]);
    assert_eq!(utils::health_as_u32(&app, piglet), 20);

    // The change lands and the piglet, with no cell to step onto, is
    // stranded: the cast holds, counted no further however long the wait.
    utils::run_ticks(&mut app, 3);
    assert_eq!(type_name_of(&app, pen), "bare_pen");
    assert!(entity_def::hidden(app.world(), piglet));
    assert!(entity_def::pending_reveal(app.world(), piglet));
    utils::run_ticks(&mut app, 10);
    let orders = entity_def::orders(app.world(), piglet);
    assert_matches!(orders.as_slice(), [Order::Cast { .. }]);
    assert_eq!(utils::health_as_u32(&app, piglet), 20);

    // The one cell beside its berth frees: it stands, and the cast resumes
    // where it left off and lands.
    utils::free_cell(&mut app, CellPos::new(11, 13));
    utils::run_ticks(&mut app, 1);
    assert!(!entity_def::hidden(app.world(), piglet));
    // Three of the six ticks to the point ran before the change landed, so
    // the cast lands on the third tick standing, not the sixth.
    utils::run_ticks(&mut app, 2);
    assert_eq!(utils::health_as_u32(&app, piglet), 20);
    utils::run_ticks(&mut app, 1);
    // 20 - 5 = 15
    assert_eq!(utils::health_as_u32(&app, piglet), 15);
    // Two ticks more to the eighth, and the cast is over.
    utils::run_ticks(&mut app, 2);
    assert!(entity_def::orders(app.world(), piglet).is_empty());
}

#[test]
fn reseat_breeder_takes_in_broodlings_another_breeder_left_behind() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let pen = utils::place(&mut app, "reseat_pen", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    let piglets = alive_of_type(&mut app, "piglet");
    assert_eq!(piglets.len(), 2);

    // The pen goes and its piglets linger on the row beneath its ruin; a
    // second pen raised flush against the ruin's east side has them within
    // its three-cell reach and two seats free, so it takes both in on its
    // first operating tick.
    spawn::destroy_entity(app.world_mut(), pen);
    utils::run_ticks(&mut app, 3);
    for &piglet in &piglets {
        assert!(app.world().get::<BredComponent>(piglet).is_none());
    }
    let other = utils::place(&mut app, "reseat_pen", 13, 10, 0);
    let other_id = entity_def::simulation_id(app.world(), other);
    utils::run_ticks(&mut app, 1);

    for &piglet in &piglets {
        assert_eq!(
            app.world().get::<BredComponent>(piglet).map(|bred| bred.by),
            Some(other_id)
        );
    }
    assert_eq!(broodlings_of(&app, other).len(), 2);
}

#[test]
fn broodlings_die_when_new_form_has_no_berths() {
    let mut app = utils::brood_app(MovementModel::Cell);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    utils::run_ticks(&mut app, 30);

    order_morph(&mut app, hatch, "bare_hatch");
    utils::run_ticks(&mut app, 11);
    assert_eq!(type_name_of(&app, hatch), "bare_hatch");
    assert_eq!(alive_of_type(&mut app, "grub").len(), 0);
    assert!(app.world().get::<BroodComponent>(hatch).is_none());
}

#[test]
fn brood_set_down_by_interim_form_stays_off_ground_change_reserved() {
    // A 3×3 lair on (10..12, 10..12) seats its two piglets at its southern
    // foot, on row 13. It changes through a seatless 3×3 shell into a 4×4
    // great lair reserving its ground. The shell sets the piglets down as the
    // change begins, after the great lair's 16 cells are held, so neither is
    // set down on them, and the great lair lands on all 16.
    let mut app = lair_app();
    let lair = utils::place(&mut app, "lair", 10, 10, 0);
    utils::run_ticks(&mut app, 25);
    assert_eq!(broodlings_of(&app, lair).len(), 2);

    order_morph(&mut app, lair, "great_lair");
    utils::run_ticks(&mut app, 1);
    assert_eq!(type_name_of(&app, lair), "lair_shell");
    let piglets = alive_of_type(&mut app, "piglet");
    assert_eq!(piglets.len(), 2);
    let set_down: Vec<CellRect> = piglets
        .iter()
        .map(|&piglet| entity_def::location(app.world(), piglet).footprint())
        .collect();
    let held_at_start: Vec<CellPos> = {
        let grid = app.world().resource::<Map>().nav_grid();
        CellRect::new(CellPos::new(6, 6), CellSize::new(12, 12))
            .cells()
            .filter(|&cell| grid.is_statically_occupied(utils::GROUND, cell))
            .collect()
    };

    utils::run_ticks(&mut app, 12);
    assert_eq!(type_name_of(&app, lair), "great_lair");
    let landed = entity_def::location(app.world(), lair).footprint();
    assert_eq!(landed.size, CellSize::new(4, 4));
    assert!(landed.cells().all(|cell| held_at_start.contains(&cell)));
    for piglet in set_down {
        assert!(
            !piglet.intersects(landed),
            "a piglet was set down on {piglet:?}, inside {landed:?}"
        );
    }
    assert_eq!(alive_of_type(&mut app, "piglet").len(), 2);
}

//
// ─── Changing hands ──────────────────────────────────────────────────────────
//

#[test]
fn breeder_changing_hands_takes_its_brood_along() {
    let mut app = two_player_brood_app();
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 20);
    let held = broodlings_of(&app, hatch);
    // A grub every 10 ticks.
    assert_eq!(held.len(), 2);

    owner_change::hand_over(app.world_mut(), hatch, 1, hatch_id, Lean::Nothing);

    assert_eq!(broodlings_of(&app, hatch), held);
    for grub in alive_of_type(&mut app, "grub") {
        assert_eq!(entity_def::owner(app.world(), grub), Some(1));
        assert!(entity_def::attached(app.world(), grub), "still seated");
        assert_eq!(
            app.world().get::<BredComponent>(grub).map(|bred| bred.by),
            Some(hatch_id)
        );
    }
}

#[test]
fn breeder_changing_hands_drops_its_broodlings_orders() {
    let mut app = two_player_brood_app();
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    order_morph(&mut app, grub, "worker");

    owner_change::hand_over(app.world_mut(), hatch, 1, hatch_id, Lean::Nothing);

    let queue = app.world().get::<OrderQueueComponent>(grub).unwrap();
    assert_eq!(queue.0.len(), 0, "the old owner's change of form goes");
    assert_eq!(entity_def::owner(app.world(), grub), Some(1));
}

#[test]
fn broodling_changing_hands_alone_perishes_as_its_breeder_orphans_do() {
    let mut app = two_player_brood_app();
    utils::record_announcements(&mut app);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    let grub_id = entity_def::simulation_id(app.world(), grub);

    owner_change::hand_over(app.world_mut(), grub, 1, hatch_id, Lean::Nothing);
    utils::run_ticks(&mut app, 1);

    assert!(broodlings_of(&app, hatch).is_empty());
    assert!(!utils::alive(&app, grub_id));
    assert!(
        app.world()
            .resource::<utils::Announced>()
            .0
            .iter()
            .any(|event| matches!(
                event,
                SimulationEvent::EntityDied { entity, cause: DeathCause::Orphaned { of }, .. }
                    if *entity == grub_id && *of == hatch_id
            )),
        "the hatch's grubs perish without it"
    );
}

#[test]
fn dying_breeder_never_changes_hands_nor_cuts_its_ties() {
    let mut app = two_player_brood_app();
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 1);
    assert_eq!(type_name_of(&app, grub), "egg");
    let source = utils::source_of(&app, hatch_id);
    damage::apply(
        app.world_mut(),
        source,
        hatch,
        FixedU64::from_num(1000),
        Slain::Nothing,
    );

    owner_change::hand_over(app.world_mut(), hatch, 1, hatch_id, Lean::Nothing);

    // Struck down first, the hatch is not handed over, and its egg, off the
    // count, keeps its tie to it.
    assert_eq!(entity_def::owner(app.world(), hatch), Some(0));
    assert!(entity_def::dying(app.world(), hatch));
    assert_eq!(
        app.world().get::<BredComponent>(grub).map(|bred| bred.by),
        Some(hatch_id)
    );
}

#[test]
fn lingering_broodling_changing_hands_alone_stands_free_of_its_breeder() {
    let mut app = two_player_brood_app();
    let pen = utils::place(&mut app, "linger_pen", 10, 10, 0);
    let pen_id = entity_def::simulation_id(app.world(), pen);
    utils::run_ticks(&mut app, 10);
    let piglet = alive_of_type(&mut app, "piglet")[0];

    owner_change::hand_over(app.world_mut(), piglet, 1, pen_id, Lean::Nothing);

    assert_eq!(entity_def::owner(app.world(), piglet), Some(1));
    assert!(broodlings_of(&app, pen).is_empty());
    assert!(app.world().get::<BredComponent>(piglet).is_none());
    assert!(!entity_def::attached(app.world(), piglet), "set down");
    assert!(!entity_def::hidden(app.world(), piglet));
    // Its berth sits beside the pen's footprint, on (10, 13): set down there,
    // it holds that cell.
    let cell = utils::cell(10, 13);
    assert_eq!(utils::anchor_of(app.world(), piglet), cell);
    let map = app.world().resource::<Map>();
    assert!(map.nav_grid().is_statically_occupied(utils::GROUND, cell));
}

#[test]
fn changing_broodling_left_behind_by_its_breeder_loses_its_tie() {
    let mut app = two_player_brood_app();
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 1);
    assert_eq!(type_name_of(&app, grub), "egg");
    assert!(broodlings_of(&app, hatch).is_empty(), "off the count");

    owner_change::hand_over(app.world_mut(), hatch, 1, hatch_id, Lean::Nothing);

    assert_eq!(entity_def::owner(app.world(), grub), Some(0));
    assert!(app.world().get::<BredComponent>(grub).is_none());
}

#[test]
fn changing_broodling_changing_hands_alone_loses_its_tie() {
    let mut app = two_player_brood_app();
    utils::grant_gold(&mut app, 10);
    let hatch = utils::place(&mut app, "hatch", 10, 10, 0);
    let hatch_id = entity_def::simulation_id(app.world(), hatch);
    utils::run_ticks(&mut app, 10);
    let grub = alive_of_type(&mut app, "grub")[0];
    let grub_id = entity_def::simulation_id(app.world(), grub);
    order_morph(&mut app, grub, "worker");
    utils::run_ticks(&mut app, 1);
    assert_eq!(type_name_of(&app, grub), "egg");
    assert!(broodlings_of(&app, hatch).is_empty(), "off the count");

    owner_change::hand_over(app.world_mut(), grub, 1, hatch_id, Lean::Nothing);

    assert_eq!(entity_def::owner(app.world(), grub), Some(1));
    assert!(app.world().get::<BredComponent>(grub).is_none());
    assert!(
        utils::alive(&app, grub_id),
        "off the count, it is no orphan"
    );
}

//
// ─── Statistics ────────────────────────────────────────────────────────────────
//

#[test]
fn production_tally_counts_transitions_declared_production() {
    let mut app = utils::brood_app(MovementModel::Cell);
    utils::grant_gold(&mut app, 20);
    utils::place(&mut app, "hatch", 10, 10, 0);
    utils::place(&mut app, "den", 20, 20, 0);
    utils::run_ticks(&mut app, 20);
    let grubs = alive_of_type(&mut app, "grub");

    order_morph(&mut app, grubs[0], "worker");
    order_morph(&mut app, grubs[1], "brute");
    utils::run_ticks(&mut app, 22);
    assert_eq!(type_name_of(&app, grubs[0]), "worker");
    assert_eq!(type_name_of(&app, grubs[1]), "brute");

    let statistics = app.world().resource::<Statistics>();
    assert_eq!(statistics.player(0).produced(type_id(&app, "worker")), 1);
    assert_eq!(statistics.player(0).produced(type_id(&app, "brute")), 0);
    assert_eq!(statistics.player(0).produced(type_id(&app, "grub")), 0);
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// The alive entities of `type_name`, in ascending simulation-id order.
fn alive_of_type(app: &mut App, type_name: &str) -> Vec<Entity> {
    let world = app.world();
    world
        .resource::<EntityIndex>()
        .alive_entries()
        .into_iter()
        .map(|(_, entity)| entity)
        .filter(|&entity| {
            world
                .get::<EntityInfoComponent>(entity)
                .is_some_and(|info| info.type_name() == type_name)
        })
        .collect()
}

/// The type an entity currently is.
fn type_name_of(app: &App, entity: Entity) -> String {
    app.world()
        .entity(entity)
        .get::<EntityInfoComponent>()
        .expect("a live entity carries its info")
        .type_name()
        .to_string()
}

/// The handle of a registered type.
fn type_id(app: &App, type_name: &str) -> ferrets_content::entity_type_def::EntityTypeId {
    app.world()
        .resource::<ferrets_content::registry::ContentRegistry>()
        .type_id(type_name)
        .expect("test content registers the type")
}

/// The broodlings a breeder counts.
fn broodlings_of(app: &App, breeder: Entity) -> Vec<SimulationId> {
    app.world()
        .get::<BroodComponent>(breeder)
        .map_or_default(|brood| brood.broodlings.clone())
}

/// A breeder's ticks toward its next birth.
fn progress_of(app: &App, breeder: Entity) -> u32 {
    app.world()
        .get::<BroodComponent>(breeder)
        .expect("a breeder counts a brood")
        .progress
}

/// Pushes a Morph order into `type_name` onto the entity's queue.
/// The order is prepared on the tick after this call and lands when its
/// progress runs out: a change of ten ticks stands in its new form eleven
/// ticks later, an interim form from the first. Suites that look past the
/// landing itself — at a rally, a birth — run one tick more.
fn order_morph(app: &mut App, entity: Entity, type_name: &str) {
    app.world_mut()
        .entity_mut(entity)
        .get_mut::<OrderQueueComponent>()
        .unwrap()
        .push(
            Order::Morph {
                type_name: type_name.to_string(),
            },
            None,
        );
}

/// Where every walk in `entity`'s queue goes, front first.
fn move_goals(app: &App, entity: Entity) -> Vec<MoveGoal> {
    entity_def::orders(app.world(), entity)
        .iter()
        .filter_map(Order::move_goal)
        .collect()
}

/// Frees the static occupancy of the `size` cells at `origin`.
fn free_cells(app: &mut App, origin: CellPos, size: CellSize) {
    let mut map = app.world_mut().resource_mut::<Map>();
    for dy in 0..size.height {
        for dx in 0..size.width {
            let cell = CellPos::new(origin.x + dx, origin.y + dy);
            if map.nav_grid().is_statically_occupied(utils::GROUND, cell) {
                map.set_static_occupied(utils::GROUND, cell, false);
            }
        }
    }
}

/// Whether `entity` holds an order `matching` says yes to.
fn queued(app: &App, entity: Entity, matching: impl Fn(&Order) -> bool) -> bool {
    app.world()
        .get::<OrderQueueComponent>(entity)
        .expect("simulation entities carry an order queue")
        .0
        .iter()
        .any(|entry| matching(&entry.order))
}

/// The cells the husks lie on, in row-major order.
fn husk_cells(app: &mut App) -> Vec<CellPos> {
    let world = app.world_mut();
    let mut cells: Vec<CellPos> = world
        .query::<(&EntityInfoComponent, &LocationComponent)>()
        .iter(world)
        .filter(|(info, _)| info.type_name() == "husk")
        .map(|(_, location)| CellPos::from(location.position))
        .collect();
    cells.sort_unstable_by_key(|cell| (cell.y, cell.x));
    cells
}

/// Whether `entity` has been idle, and since when, as last noted.
fn idleness_of(app: &App, entity: Entity) -> IdlenessComponent {
    *app.world()
        .get::<IdlenessComponent>(entity)
        .expect("a simulation entity notes its idleness")
}

/// The brood roster under the cell model plus a `kennel` — the `sow` breeding
/// `pup`s, broodlings that walk, see ten cells, fight at one cell noticing
/// six, mend, harvest gold, raise a `ready_hatch`, carry a passenger and cast
/// `nip`, landing at once within three cells — standing at (10, 10), and the
/// pup its first breeding seats, held in a berth.
fn kennel_with_seated_pup() -> (App, Entity) {
    kennel_with_seated_pup_for(vec![PlayerSlot::occupied(0, PlayerType::Human, None, None)])
}

/// [`kennel_with_seated_pup`] for player 0 against player 1, with a `dummy`
/// that only stands and a `biter` that strikes for one at one cell.
fn kennel_with_two_players() -> (App, Entity) {
    let (mut app, pup) = kennel_with_seated_pup_for(vec![
        PlayerSlot::occupied(0, PlayerType::Human, None, None),
        PlayerSlot::occupied(1, PlayerType::Human, None, None),
    ]);
    let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
    registry.register(utils::walker("dummy", utils::GROUND_DOMAIN).with_pool(Pool::health(100)));
    registry.register(
        utils::walker("biter", utils::GROUND_DOMAIN)
            .with_pool(Pool::health(100))
            .with_sight_range(5)
            .with_attack(utils::weapon(utils::GROUND), 1, 1, 3, 4, 2),
    );
    (app, pup)
}

/// [`kennel_with_seated_pup`] seated on `slots`, the kennel player 0's.
fn kennel_with_seated_pup_for(slots: Vec<PlayerSlot>) -> (App, Entity) {
    let mut app = utils::brood_app_for(slots, MovementModel::Cell);
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        let nipped = registry.register_entity_buff(
            "nipped",
            EntityBuffDef {
                effects: vec![EntityEffect::Conceal],
                lasting: Lasting::For(100),
                stack_rule: StackRule::Ignore,
                interrupted_by: Vec::new(),
            },
        );
        let nip = registry.register_skill(
            "nip",
            SkillDef {
                cooldown: 10,
                caster: SkillCaster::Entity {
                    costs: Vec::new(),
                    casting: Casting::Instant,
                    effect: EntityCastEffect::ApplyBuff {
                        buff: nipped,
                        on: Recipient::Standing {
                            whom: Whom {
                                relations: Relation::Own.into(),
                                kinds: Kinds::Any,
                            },
                            reach: Reach::Within(Area::Around(Quantity::from(3))),
                        },
                    },
                },
                requires: Vec::new(),
            },
        );
        registry.register(
            utils::walker("pup", utils::GROUND_DOMAIN)
                .with_pool(Pool::health(20))
                .with_sight_range(10)
                .with_attack(utils::weapon(utils::GROUND), 10, 1, 6, 4, 2)
                .with_stat(EntityStatId::REPAIR_SPEED, FixedU64::ONE)
                .with_stat(EntityStatId::REPAIR_RANGE, FixedU64::ONE)
                .with_repairer(
                    Kinds::Any,
                    RepairRate::PerTick(FixedU64::ONE),
                    WorkPresence::Present {
                        crew: CrewLimit::ONE,
                    },
                    false,
                    RepairCost::Free,
                    None,
                )
                .with_stat(EntityStatId::HARVEST_RANGE, FixedU64::ONE)
                .with_resource_carrier([(
                    "gold",
                    HarvestData::new(
                        5,
                        5,
                        20,
                        WorkPresence::Present {
                            crew: CrewLimit::ONE,
                        },
                        Banking::Direct,
                        Kinds::Any,
                    ),
                )])
                .with_stat(EntityStatId::BUILD_RANGE, FixedU64::ONE)
                .with_builder(
                    ["ready_hatch"],
                    BuilderAttendance::Crew(WorkPresence::Present {
                        crew: CrewLimit::ONE,
                    }),
                )
                .with_stat(EntityStatId::CARGO_CAPACITY, FixedU64::ONE)
                .with_stat(EntityStatId::LOAD_RANGE, FixedU64::ONE)
                .with_stat(EntityStatId::UNLOAD_RANGE, FixedU64::ONE)
                .with_stat(EntityStatId::LOAD_PERIOD, FixedU64::ZERO)
                .with_stat(EntityStatId::UNLOAD_PERIOD, FixedU64::ZERO)
                .with_transporter(
                    Kinds::Any,
                    Relation::Own.into(),
                    PassengerFate::Eject,
                    PassengerConduct::Shelter,
                )
                .with_skills([nip])
                .with_broodling(Attachment::new("brood", BerthStance::Still)),
        );
        let mut kennel = registry
            .entity("sow")
            .expect("the brood content declares a sow")
            .clone()
            .with_breeder("pup", Quantity::from(10), 2, 0, OrphanFate::Perish);
        kennel.name = "kennel".to_string();
        registry.register(kennel);
    }
    utils::place(&mut app, "kennel", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    let pup = alive_of_type(&mut app, "pup")[0];
    assert!(entity_def::attached(app.world(), pup));
    (app, pup)
}

/// [`utils::brood_app`] on the cell model, with a 3×3 `lair` that seats, breeds
/// and houses two piglets that linger where they are set down, as the linger
/// pen does, and changes in ten ticks, through a seatless 3×3 `lair_shell`,
/// into a 4×4 `great_lair`, reserving its ground.
fn lair_app() -> App {
    let mut app = utils::brood_app(MovementModel::Cell);
    let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
    register_lair(&mut registry);
    app
}

/// Registers [`lair_app`]'s lair, its shell and its great lair.
fn register_lair(registry: &mut ContentRegistry) {
    let footprint = |name: &str, size: CellSize| {
        EntityTypeDef::new(name)
            .with_location(
                utils::GROUND_DOMAIN,
                size,
                Solidity::Solid,
                Occupancy::Static,
                utils::GROUND,
            )
            .with_pool(Pool::health(300))
    };
    let seats = registry
        .entity("linger_pen")
        .and_then(|pen| pen.berths.clone())
        .expect("the linger pen seats its brood");
    registry.register(
        footprint("lair", CellSize::new(3, 3))
            .with_stat(EntityStatId::SUPPLY_PROVIDED, FixedU64::from_num(3))
            .with_berths(
                seats
                    .groups()
                    .map(|(name, group)| (name.to_string(), group.clone())),
            )
            .with_breeder(
                "piglet",
                Quantity::from(10),
                2,
                0,
                OrphanFate::Linger(Lingering::Stay),
            )
            .with_morphs([MorphTransition::new(
                "great_lair",
                MorphCourse::via(
                    "lair_shell",
                    [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
                    ViaInterrupted::reverts([(
                        PoolId::HEALTH,
                        RevertCarry::Carry(PoolCarry::Shift(PoolShift::Share)),
                    )]),
                ),
                Quantity::from(10),
                MorphPlacement::Reserve,
                MorphCancel::Refundable,
                MorphReason::Change,
                Vec::new(),
                Vec::new(),
                [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
            )]),
    );
    registry.register(footprint("lair_shell", CellSize::new(3, 3)));
    registry.register(footprint("great_lair", CellSize::new(4, 4)));
    registry.validate();
}

/// The brood suite's app seated with two players, 0 and 1.
fn two_player_brood_app() -> App {
    utils::brood_app_for(
        vec![
            PlayerSlot::occupied(0, PlayerType::Human, None, None),
            PlayerSlot::occupied(1, PlayerType::Human, None, None),
        ],
        MovementModel::Cell,
    )
}
