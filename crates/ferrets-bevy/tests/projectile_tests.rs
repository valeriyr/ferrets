//! Projectile delivery: a shot lands after its flight time, its blast falls off by
//! band, and it outlives the unit that fired it.

use bevy::prelude::*;
use ferrets_bevy::map;
use ferrets_content::{
    area::Area,
    attack::{AttackDef, Delivery, Slain, Weapon},
    entity_buffs::{EntityBuffDef, Lasting},
    entity_effect::EntityEffect,
    entity_modifiers::EntityModifiers,
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    location::{Occupancy, Solidity},
    player_buffs::PlayerBuffDef,
    pool::Pool,
    price::Price,
    projectile::{Aim, ProjectileDef},
    quantity::Quantity,
    registry::ContentRegistry,
    research::ResearchDef,
    splash::{SplashDef, SplashShape},
    stack_rule::StackRule,
    stats::{EntityModifier, ModifierOp},
};
use ferrets_geometry::{cell_pos::CellPos, cell_size::CellSize, projection::Projection};
use ferrets_math::{FixedI64, FixedU64};
use ferrets_nav_grid::nav_grid::NavGrid;
use ferrets_simulation::{
    beside::Lean,
    command::{PlayerCommand, SelectMode},
    impacts::PendingImpacts,
    map::Map,
    movement_model::MovementModel,
    order::AttackTarget,
    owner_change,
    session::{player_slot::PlayerSlot, player_type::PlayerType},
    spawn,
    statistics::Statistics,
};

mod utils;

//
// ─── Flight time ────────────────────────────────────────────────────────────
//

#[test]
fn shot_lands_after_its_flight_time() {
    let mut app = app();
    let (_, gunner) = utils::create_entity(app.world_mut(), "gunner", utils::cell(5, 5), Some(0))
        .expect("gunner spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 5), Some(1))
            .expect("target spawns");

    utils::attack(&mut app, gunner, target_id);
    // The command needs three ticks to arrive, then the shell crosses four cells at
    // half a cell per tick — eight more.
    utils::run_ticks(&mut app, 5);

    assert_eq!(
        utils::health_as_u32(&app, target),
        100,
        "the shell is still in the air, so nothing has been hit yet"
    );
    assert_eq!(
        app.world().resource::<PendingImpacts>().in_flight().len(),
        1,
        "exactly one shot is in flight"
    );

    utils::run_ticks(&mut app, 8);
    // One shell has arrived, for the gunner's full 20 damage against an unarmored
    // target; the next is still in its attack cycle.
    assert_eq!(utils::health_as_u32(&app, target), 80);
}

#[test]
fn wide_shooter_fires_same_flight_either_way() {
    // The mortar covers (10..11, 10..11) with its middle at (11, 11). A dummy
    // at (5, 10) has its middle at (5.5, 10.5), one at (16, 10) at
    // (16.5, 10.5): 11 − 5.5 = 16.5 − 11 = 5.5 cells either way, eleven
    // ticks at half a cell a tick.
    for dummy_at in [utils::cell(5, 10), utils::cell(16, 10)] {
        let mut app = app();
        let (_, mortar) =
            utils::create_entity(app.world_mut(), "mortar", utils::cell(10, 10), Some(0))
                .expect("mortar spawns");
        let (_, dummy) = utils::create_entity(app.world_mut(), "dummy", dummy_at, Some(1))
            .expect("dummy spawns");

        utils::attack(&mut app, mortar, dummy);
        assert_eq!(flight_of(&mut app), 11, "from {dummy_at:?}");
    }
}

#[test]
fn ground_shot_flies_to_cell_middle() {
    // From the sieger at (5, 14), middle (5.5, 14.5), a shell sent to the
    // ground at (11, 14) lands on its middle (11.5, 14.5): 6 cells, twelve
    // ticks at half a cell a tick.
    let mut app = app();
    let (_, sieger) = utils::create_entity(app.world_mut(), "sieger", utils::cell(5, 14), Some(0))
        .expect("sieger spawns");

    utils::push_command(
        &mut app,
        PlayerCommand::SelectById {
            id: sieger,
            mode: SelectMode::Replace,
        },
    );
    utils::push_command(
        &mut app,
        PlayerCommand::Attack {
            target: AttackTarget::Cell(utils::cell(11, 14)),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 6);
    let shots = app.world().resource::<PendingImpacts>();
    let [shot] = shots.in_flight() else {
        panic!("one shell is in the air");
    };
    assert_eq!(shot.impact, utils::point("11.5", "14.5"));
    assert_eq!(shot.lands_on_tick - shot.emitted_on_tick, 12);
}

#[test]
fn shot_at_wide_target_flies_to_cell_it_lands_on() {
    // The bunker covers (10..11, 5..6). From the gunner at (15, 5), middle
    // (15.5, 5.5), the shell is aimed at (11, 5), middle (11.5, 5.5): 4 cells,
    // eight ticks at half a cell a tick.
    let mut app = app();
    let (_, gunner) = utils::create_entity(app.world_mut(), "gunner", utils::cell(15, 5), Some(0))
        .expect("gunner spawns");
    let (_, bunker) = utils::create_entity(app.world_mut(), "bunker", utils::cell(10, 5), Some(1))
        .expect("bunker spawns");

    utils::attack(&mut app, gunner, bunker);
    assert_eq!(flight_of(&mut app), 8);
    let shots = app.world().resource::<PendingImpacts>();
    assert_eq!(shots.in_flight()[0].impact, utils::point("11.5", "5.5"));
}

//
// ─── Blast falloff ──────────────────────────────────────────────────────────
//

#[test]
fn blast_damages_bystanders_by_band() {
    let mut app = app();
    let (_, gunner) = utils::create_entity(app.world_mut(), "gunner", utils::cell(5, 20), Some(0))
        .expect("gunner spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 20), Some(1))
            .expect("target spawns");
    // One cell from the impact (half damage) and two cells away (quarter damage).
    let (near, _) = utils::create_entity(app.world_mut(), "dummy", utils::cell(10, 20), Some(1))
        .expect("near bystander spawns");
    let (far, _) = utils::create_entity(app.world_mut(), "dummy", utils::cell(11, 20), Some(1))
        .expect("far bystander spawns");

    utils::attack(&mut app, gunner, target_id);
    utils::run_ticks(&mut app, 14);

    let (direct, near_lost, far_lost) = (
        100 - utils::health_as_u32(&app, target),
        100 - utils::health_as_u32(&app, near),
        100 - utils::health_as_u32(&app, far),
    );
    // 20 damage at the impact, halved one cell out and quartered two cells out.
    assert_eq!((direct, near_lost, far_lost), (20, 10, 5));
}

#[test]
fn blast_spares_body_targetable_off_its_layers() {
    let mut app = app();
    let (_, gunner) = utils::create_entity(app.world_mut(), "gunner", utils::cell(5, 20), Some(0))
        .expect("gunner spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 20), Some(1))
            .expect("target spawns");
    // Standing on the ground one cell from the impact, but attacked only in the
    // air: the ground blast's half band passes it by.
    let (skimmer, _) =
        utils::create_entity(app.world_mut(), "skimmer", utils::cell(10, 20), Some(1))
            .expect("skimmer spawns");

    utils::attack(&mut app, gunner, target_id);
    utils::run_ticks(&mut app, 14);

    // The shell landed: the target took the full 20.
    assert_eq!(utils::health_as_u32(&app, target), 80);
    assert_eq!(utils::health_as_u32(&app, skimmer), 100);
}

#[test]
fn air_blast_spares_ground_body_towering_into_air() {
    let mut app = app();
    let (_, flak) = utils::create_entity(app.world_mut(), "flak", utils::cell(5, 20), Some(0))
        .expect("flak spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 20), Some(1))
            .expect("target spawns");
    // One cell either side of the impact, both bursting in the air's half
    // band: the skimmer declares itself attacked in the air, the pylon only
    // towers into it and is attacked on the ground it stands on.
    let (skimmer, _) =
        utils::create_entity(app.world_mut(), "skimmer", utils::cell(8, 20), Some(1))
            .expect("skimmer spawns");
    let (pylon, _) = utils::create_entity(app.world_mut(), "pylon", utils::cell(10, 20), Some(1))
        .expect("pylon spawns");

    utils::attack(&mut app, flak, target_id);
    utils::run_ticks(&mut app, 14);

    // The shell hits the target for the full 20 and bursts in the air for
    // 20 × 0.5 = 10 one cell out: 100 − 20 = 80, 100 − 10 = 90, 100.
    assert_eq!(utils::health_as_u32(&app, target), 80);
    assert_eq!(utils::health_as_u32(&app, skimmer), 90);
    assert_eq!(utils::health_as_u32(&app, pylon), 100);
}

#[test]
fn shot_whose_target_died_in_flight_hits_nobody_directly() {
    let mut app = app();
    let (_, gunner) = utils::create_entity(app.world_mut(), "gunner", utils::cell(5, 20), Some(0))
        .expect("gunner spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 20), Some(1))
            .expect("target spawns");
    utils::attack(&mut app, gunner, target_id);
    utils::run_ticks(&mut app, 5);
    assert_eq!(
        app.world().resource::<PendingImpacts>().in_flight().len(),
        1
    );

    // The target is gone while the shell flies, and another stands on its
    // cell when the shell lands.
    spawn::destroy_entity(app.world_mut(), target);
    utils::run_ticks(&mut app, 1);
    let (stand_in, _) = utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 20), Some(1))
        .expect("stand-in spawns");
    utils::run_ticks(&mut app, 8);

    // A following shot hits its target or nobody: the stand-in takes only the
    // burst, 20 × 0.5 = 10, not the direct 20.
    assert_eq!(100 - utils::health_as_u32(&app, stand_in), 10);
}

#[test]
fn blast_spares_own_side_without_friendly_fire() {
    let mut app = app();
    let (_, gunner) = utils::create_entity(app.world_mut(), "gunner", utils::cell(5, 26), Some(0))
        .expect("gunner spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 26), Some(1))
            .expect("target spawns");
    // An own-side unit standing inside the blast.
    let (ally, _) = utils::create_entity(app.world_mut(), "dummy", utils::cell(10, 26), Some(0))
        .expect("ally spawns");

    utils::attack(&mut app, gunner, target_id);
    utils::run_ticks(&mut app, 14);

    // The enemy takes the direct 20; the gunner's own unit stands one cell from the
    // impact, inside the half-damage band, and is untouched.
    assert_eq!(
        (
            utils::health_as_u32(&app, target),
            utils::health_as_u32(&app, ally)
        ),
        (80, 100)
    );
}

#[test]
fn blast_spares_side_that_fired_it_though_its_gunner_changed_hands() {
    let mut app = app();
    let (gunner_entity, gunner) =
        utils::create_entity(app.world_mut(), "gunner", utils::cell(5, 26), Some(0))
            .expect("gunner spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 26), Some(1))
            .expect("target spawns");
    let (ally, _) = utils::create_entity(app.world_mut(), "dummy", utils::cell(10, 26), Some(0))
        .expect("ally spawns");

    utils::attack(&mut app, gunner, target_id);
    utils::run_ticks(&mut app, 5);
    assert_eq!(
        app.world().resource::<PendingImpacts>().in_flight().len(),
        1,
        "the shot is in flight"
    );
    // Taken by player 1 while its shell is still traveling.
    owner_change::hand_over(app.world_mut(), gunner_entity, 1, target_id, Lean::Nothing);
    utils::run_ticks(&mut app, 9);

    // The shell is player 0's: the target takes the direct 20, and player 0's
    // dummy in the half band is spared as before.
    assert_eq!(
        (
            utils::health_as_u32(&app, target),
            utils::health_as_u32(&app, ally)
        ),
        (80, 100)
    );
}

#[test]
fn shot_credits_side_that_fired_it_though_its_gunner_changed_hands() {
    let mut app = app();
    let (gunner_entity, gunner) =
        utils::create_entity(app.world_mut(), "gunner", utils::cell(5, 28), Some(0))
            .expect("gunner spawns");
    let (_, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 28), Some(1))
            .expect("target spawns");

    utils::attack(&mut app, gunner, target_id);
    utils::run_ticks(&mut app, 5);
    owner_change::hand_over(app.world_mut(), gunner_entity, 1, target_id, Lean::Nothing);
    utils::run_ticks(&mut app, 9);

    // The 20 the shell deals are player 0's, dealt to an enemy.
    let statistics = app.world().resource::<Statistics>();
    assert_eq!(statistics.player(0).damage_dealt(), FixedU64::from_num(20));
    assert_eq!(statistics.player(1).damage_dealt(), FixedU64::ZERO);
}

#[test]
fn shot_deals_damage_of_side_that_fired_it_though_its_gunner_changed_hands() {
    let mut app = app();
    let (_, forge_id) = utils::create_owned(&mut app, "forge", 2, 12, 0);
    let sharpening = utils::research_id(&app, "sharpening");
    utils::push_command(
        &mut app,
        PlayerCommand::StartResearch {
            researcher: forge_id,
            research: sharpening,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 2);
    let (gunner_entity, gunner) =
        utils::create_entity(app.world_mut(), "gunner", utils::cell(5, 5), Some(0))
            .expect("gunner spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 5), Some(1))
            .expect("target spawns");

    utils::attack(&mut app, gunner, target_id);
    utils::run_ticks(&mut app, 5);
    owner_change::hand_over(app.world_mut(), gunner_entity, 1, target_id, Lean::Nothing);
    utils::run_ticks(&mut app, 8);

    // 100 - (20 + 10): the shell carries player 0's +10, released before the
    // gunner was taken.
    assert_eq!(utils::health_as_u32(&app, target), 70);
}

#[test]
fn blast_scales_bonus_and_subtracts_armor_in_full() {
    // An armored bystander in the half band. The band must scale the anti-armor
    // bonus along with the base — otherwise the blast edge deals its full bonus —
    // and armor must then come off in full, because it mitigates each hit it takes.
    let mut app = app();
    let (_, gunner) = utils::create_entity(app.world_mut(), "gunner", utils::cell(5, 30), Some(0))
        .expect("gunner spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 30), Some(1))
            .expect("target spawns");
    let (tank, _) = utils::create_entity(app.world_mut(), "tank", utils::cell(10, 30), Some(1))
        .expect("armored bystander spawns");

    utils::attack(&mut app, gunner, target_id);
    utils::run_ticks(&mut app, 14);

    // Direct hit on the untagged target: 20 base, no bonus, no armor.
    assert_eq!(100 - utils::health_as_u32(&app, target), 20);
    // Bystander one cell out: (20 base + 12 vs armored) x 0.5 = 16, less 6 armor.
    assert_eq!(100 - utils::health_as_u32(&app, tank), 10);
}

#[test]
fn blast_core_read_from_stat_pushes_its_ring_out() {
    let mut app = app();
    let (bombard, bombard_id) =
        utils::create_entity(app.world_mut(), "bombard", utils::cell(5, 20), Some(0))
            .expect("bombard spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 20), Some(1))
            .expect("target spawns");
    let bystanders = bystanders_east_of(&mut app, 9, 20);
    let wider = utils::entity_buff_id(&app, "wider_charges");
    utils::apply_buff(app.world_mut(), bombard, wider);

    utils::attack(&mut app, bombard_id, target_id);
    utils::run_ticks(&mut app, 14);

    // The core reaches 1 + 1 = 2 cells at half of 20, and the ring one cell
    // further, 3, at a quarter.
    assert_eq!(losses(&app, target, bystanders), (20, [10, 10, 5]));
}

#[test]
fn blast_is_read_off_attacker_when_shot_is_released() {
    let mut app = app();
    let (bombard, bombard_id) =
        utils::create_entity(app.world_mut(), "bombard", utils::cell(5, 12), Some(0))
            .expect("bombard spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 12), Some(1))
            .expect("target spawns");
    let bystanders = bystanders_east_of(&mut app, 9, 12);
    let wider = utils::entity_buff_id(&app, "wider_charges");

    utils::attack(&mut app, bombard_id, target_id);
    utils::run_ticks(&mut app, 5);
    assert_eq!(
        app.world().resource::<PendingImpacts>().in_flight().len(),
        1,
        "the shot is in flight"
    );
    utils::apply_buff(app.world_mut(), bombard, wider);
    utils::run_ticks(&mut app, 8);

    // The core reaches the 1 cell it read at release at half of 20, the ring
    // 2 at a quarter: the buff after release widens nothing.
    assert_eq!(losses(&app, target, bystanders), (20, [10, 5, 0]));
}

//
// ─── Cell-aimed shots ───────────────────────────────────────────────────────
//

#[test]
fn shot_at_footprint_is_aimed_at_its_nearest_cell() {
    // The keep is anchored at its north-west cell, (5, 5). A shell from the
    // south-east is aimed at the cell of the footprint nearest the gun, its
    // south-east corner (7, 7) — the edge the range was measured to — and
    // lands there, not across the keep on the cell it is anchored at.
    let mut app = app();
    let (_, sieger) = utils::create_entity(app.world_mut(), "sieger", utils::cell(11, 11), Some(0))
        .expect("sieger spawns");
    let (keep, keep_id) = utils::create_entity(app.world_mut(), "keep", utils::cell(5, 5), Some(1))
        .expect("keep spawns");

    utils::attack(&mut app, sieger, keep_id);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    let shots = app.world().resource::<PendingImpacts>();
    let [shot] = shots.in_flight() else {
        panic!("one shell is in the air");
    };
    assert_eq!(shot.impact, utils::pos(7, 7));

    // Four cells at half a cell a tick: eight ticks of flight, and 20 off the
    // keep when it lands.
    utils::run_ticks(&mut app, 8);
    assert_eq!(utils::health_as_u32(&app, keep), 280);
}

#[test]
fn shot_at_body_is_aimed_at_nearest_cell_it_stands_on() {
    // Under the continuous model a runner of the other side rests with its
    // middle at (10, 20.5), across (9, 20) and (10, 20). A shell from (14, 20)
    // is aimed at the middle of (10, 20), the nearer cell it stands on — the
    // cell the range was measured to — not at (9, 20), the cell its low edge
    // floors into.
    let mut app = app();
    let projection = app.world().resource::<Map>().projection();
    utils::install_map(&mut app, projection, MovementModel::Continuous);
    let (_, gunner) = utils::create_entity(app.world_mut(), "gunner", utils::cell(14, 20), Some(0))
        .expect("gunner spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "runner", utils::cell(9, 20), Some(1))
            .expect("target spawns");
    utils::walk_onto(&mut app, target, utils::point("10", "20.5"), 10);

    utils::attack(&mut app, gunner, target_id);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    let shots = app.world().resource::<PendingImpacts>();
    let [shot] = shots.in_flight() else {
        panic!("one shell is in the air");
    };
    assert_eq!(shot.impact, utils::pos(10, 20));
}

#[test]
fn cell_aimed_shot_misses_target_that_moves_away() {
    // The shell is sent to the cell the target stood on. The target walks off before
    // it lands, so nothing is there to take the hit.
    let mut app = app();
    let (_, sieger) = utils::create_entity(app.world_mut(), "sieger", utils::cell(5, 4), Some(0))
        .expect("sieger spawns");
    let (runner, runner_id) =
        utils::create_entity(app.world_mut(), "runner", utils::cell(11, 4), Some(1))
            .expect("runner spawns");

    utils::attack(&mut app, sieger, runner_id);
    utils::run_ticks(&mut app, 6);
    // Step the runner off the aimed cell while the shell is still in the air.
    spawn::relocate(app.world_mut(), &[(runner, CellPos::new(20, 4))]);
    utils::run_ticks(&mut app, 20);

    assert_eq!(
        utils::health_as_u32(&app, runner),
        60,
        "the shell landed on the cell the runner left"
    );
}

#[test]
fn cell_aimed_shot_hits_whoever_stands_on_cell() {
    // Same shot against a target that does not move: the cell is still occupied when
    // the shell arrives, so the occupant takes the full hit even with no blast.
    let mut app = app();
    let (_, sieger) = utils::create_entity(app.world_mut(), "sieger", utils::cell(5, 8), Some(0))
        .expect("sieger spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(11, 8), Some(1))
            .expect("target spawns");

    utils::attack(&mut app, sieger, target_id);
    utils::run_ticks(&mut app, 24);

    assert_eq!(100 - utils::health_as_u32(&app, target), 20);
}

#[test]
fn cell_aiming_weapon_can_be_ordered_onto_bare_ground() {
    // Nothing is standing on the cell, so the shell simply lands. What matters is
    // that the order is accepted and the shot is released at all.
    let mut app = app();
    let (_, sieger) = utils::create_entity(app.world_mut(), "sieger", utils::cell(5, 14), Some(0))
        .expect("sieger spawns");

    utils::push_command(
        &mut app,
        PlayerCommand::SelectById {
            id: sieger,
            mode: SelectMode::Replace,
        },
    );
    utils::push_command(
        &mut app,
        PlayerCommand::Attack {
            target: AttackTarget::Cell(utils::cell(11, 14)),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 6);

    assert_eq!(
        app.world().resource::<PendingImpacts>().in_flight().len(),
        1,
        "the ground attack released a shell"
    );
}

#[test]
fn target_following_weapon_refuses_ground_order() {
    // The gunner's shells follow what they were fired at, so there is nothing for a
    // bare cell to mean and the order is dropped rather than silently reinterpreted.
    let mut app = app();
    let (gunner_entity, gunner) =
        utils::create_entity(app.world_mut(), "gunner", utils::cell(5, 18), Some(0))
            .expect("gunner spawns");

    utils::push_command(
        &mut app,
        PlayerCommand::SelectById {
            id: gunner,
            mode: SelectMode::Replace,
        },
    );
    utils::push_command(
        &mut app,
        PlayerCommand::Attack {
            target: AttackTarget::Cell(utils::cell(11, 18)),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, 6);

    assert!(
        utils::order_queue_is_empty(app.world_mut(), gunner_entity),
        "the gunner took no order"
    );
    assert_eq!(
        app.world().resource::<PendingImpacts>().in_flight().len(),
        0,
        "and released nothing"
    );
}

//
// ─── Outliving the attacker ─────────────────────────────────────────────────
//

#[test]
fn shot_lands_after_its_attacker_dies() {
    let mut app = app();
    let (gunner_entity, gunner) =
        utils::create_entity(app.world_mut(), "gunner", utils::cell(5, 12), Some(0))
            .expect("gunner spawns");
    let (target, target_id) =
        utils::create_entity(app.world_mut(), "dummy", utils::cell(9, 12), Some(1))
            .expect("target spawns");

    utils::attack(&mut app, gunner, target_id);
    utils::run_ticks(&mut app, 5);
    assert_eq!(
        app.world().resource::<PendingImpacts>().in_flight().len(),
        1,
        "the shot is in flight"
    );

    // Kill the gunner while its shell is still traveling.
    spawn::destroy_entity(app.world_mut(), gunner_entity);
    utils::run_ticks(&mut app, 8);

    // The gunner is gone, but its shell still deals the 20 damage frozen at release.
    assert_eq!(utils::health_as_u32(&app, target), 80);
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// Three of player 1's dummies, one, two and three cells east of `(x, y)`.
fn bystanders_east_of(app: &mut App, x: u32, y: u32) -> [Entity; 3] {
    [1, 2, 3].map(|offset| {
        utils::create_entity(
            app.world_mut(),
            "dummy",
            utils::cell(x + offset, y),
            Some(1),
        )
        .expect("bystander spawns")
        .0
    })
}

/// The health `target` and each of `bystanders` lost from their 100.
fn losses(app: &App, target: Entity, bystanders: [Entity; 3]) -> (u32, [u32; 3]) {
    (
        100 - utils::health_as_u32(app, target),
        bystanders.map(|bystander| 100 - utils::health_as_u32(app, bystander)),
    )
}

/// Two players and a roster with a `gunner` firing slow bursting shells, a
/// `flak` gun whose shell bursts in the air, a stationary 100-hp `dummy` to
/// catch them, a `skimmer` on the ground that is attacked only in the air, and
/// a `pylon` on the ground towering into the air, a two-cell-wide `mortar`
/// and `bunker`, and a `forge` researching `sharpening` (+10 damage).
fn app() -> App {
    let mut app = utils::make_app(vec![
        PlayerSlot::occupied(0, PlayerType::Human, None, None),
        PlayerSlot::occupied(1, PlayerType::Human, None, None),
    ]);
    // The air over the ground, which the flak's burst and the pylon reach.
    {
        let mut grid = NavGrid::new(32, 32, |_| utils::LAND);
        grid.add_flat_layer(utils::GROUND, 1);
        grid.add_flat_layer(utils::AIR, 2);
        map::install_map(
            app.world_mut(),
            Map::new(
                "test",
                Projection::Isometric,
                MovementModel::Cell,
                grid,
                vec![],
            ),
        );
    }
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        registry.register_tag("armored");
        // A one-tick research at a `forge` adding 10 damage to every unit of
        // the player that researched it.
        let sharpened = registry.register_player_buff(
            "sharpened",
            PlayerBuffDef {
                player_modifiers: Vec::new(),
                entity_modifiers: vec![EntityModifiers::Stats(vec![EntityModifier {
                    stat: EntityStatId::DAMAGE,
                    op: ModifierOp::FlatAdd,
                    magnitude: FixedI64::from_num(10),
                }])],
                duration: None,
                stack_rule: StackRule::Ignore,
            },
        );
        let sharpening = registry.register_research(
            "sharpening",
            ResearchDef::new(Price::new(), 1, Some(sharpened), Vec::new()),
        );
        registry.register(utils::building("forge").with_researcher([sharpening]));
        let shell = registry.register_projectile(
            "shell",
            ProjectileDef::new(utils::fixed("0.5"), Aim::Entity),
        );
        registry.register(
            EntityTypeDef::new("gunner")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_sight_range(12)
                .with_pool(Pool::health(40))
                .with_bonus_damage_vs([("armored", 12u32)])
                .with_attack(
                    AttackDef::new(Weapon::new(
                        utils::GROUND,
                        Delivery::Projectile(shell),
                        Some(SplashDef::new(
                            SplashShape::Circular,
                            (Area::Around(Quantity::from(1)), utils::fixed("0.5")),
                            vec![(Quantity::from(1), utils::fixed("0.25"))],
                            utils::GROUND,
                            false,
                        )),
                        Slain::Remains,
                    )),
                    20,
                    6,
                    6,
                    4,
                    2,
                ),
        );
        // A gun whose blast core reads a stat, ringed one cell further, and a
        // buff that widens the core by a cell.
        let blast_core = registry.register_entity_stat("blast_core", FixedU64::ONE);
        registry.register(
            EntityTypeDef::new("bombard")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_sight_range(12)
                .with_pool(Pool::health(40))
                .with_stat(blast_core, FixedU64::ONE)
                .with_attack(
                    AttackDef::new(Weapon::new(
                        utils::GROUND,
                        Delivery::Projectile(shell),
                        Some(SplashDef::new(
                            SplashShape::Circular,
                            (
                                Area::Around(Quantity::Stat(blast_core)),
                                utils::fixed("0.5"),
                            ),
                            vec![(Quantity::from(1), utils::fixed("0.25"))],
                            utils::GROUND,
                            false,
                        )),
                        Slain::Remains,
                    )),
                    20,
                    6,
                    6,
                    4,
                    2,
                ),
        );
        registry.register_entity_buff(
            "wider_charges",
            EntityBuffDef {
                effects: vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                    EntityModifier {
                        stat: blast_core,
                        op: ModifierOp::FlatAdd,
                        magnitude: FixedI64::ONE,
                    },
                ]))],
                lasting: Lasting::Forever,
                stack_rule: StackRule::Ignore,
                interrupted_by: Vec::new(),
            },
        );
        // A two-cell-wide gun and target, for flights from and to a middle
        // between cells.
        registry.register(
            EntityTypeDef::new("mortar")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::new(2, 2),
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_sight_range(12)
                .with_pool(Pool::health(40))
                .with_attack(
                    AttackDef::new(Weapon::new(
                        utils::GROUND,
                        Delivery::Projectile(shell),
                        None,
                        Slain::Remains,
                    )),
                    20,
                    8,
                    8,
                    30,
                    2,
                ),
        );
        registry.register(
            EntityTypeDef::new("bunker")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::new(2, 2),
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(100)),
        );
        // A wide, stout target, for where a shot at a footprint is aimed.
        registry.register(
            EntityTypeDef::new("keep")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::new(3, 3),
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(300)),
        );
        let lob = registry.register_projectile(
            "lob",
            ProjectileDef::new(utils::fixed("0.5"), Aim::Position),
        );
        registry.register(
            EntityTypeDef::new("sieger")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_sight_range(12)
                .with_pool(Pool::health(40))
                .with_attack(
                    AttackDef::new(Weapon::new(
                        utils::GROUND,
                        Delivery::Projectile(lob),
                        None,
                        Slain::Remains,
                    )),
                    20,
                    8,
                    8,
                    30,
                    2,
                ),
        );
        registry
            .register(utils::walker("runner", utils::GROUND_DOMAIN).with_pool(Pool::health(60)));
        registry.register(
            EntityTypeDef::new("tank")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_sight_range(12)
                .with_pool(Pool::health(100))
                .with_armor(6)
                .with_tags(["armored"]),
        );
        registry.register(
            EntityTypeDef::new("dummy")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(100)),
        );
        // On the ground, attacked only in the air.
        utils::register_air(&mut registry);
        registry.register(
            EntityTypeDef::new("flak")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_sight_range(12)
                .with_pool(Pool::health(40))
                .with_attack(
                    AttackDef::new(Weapon::new(
                        utils::GROUND,
                        Delivery::Projectile(shell),
                        Some(SplashDef::new(
                            SplashShape::Circular,
                            (Area::Around(Quantity::from(1)), utils::fixed("0.5")),
                            Vec::new(),
                            utils::AIR,
                            false,
                        )),
                        Slain::Remains,
                    )),
                    20,
                    6,
                    6,
                    4,
                    2,
                ),
        );
        // On the ground and towering into the air, declaring nothing.
        registry.register(
            EntityTypeDef::new("pylon")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND | utils::AIR,
                )
                .with_pool(Pool::health(100)),
        );
        registry.register(
            EntityTypeDef::new("skimmer")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_targetable(utils::AIR)
                .with_pool(Pool::health(100)),
        );
    }
    app.world_mut().resource::<ContentRegistry>().validate();
    utils::start_game(&mut app);
    app
}

/// The ticks the one shot in the air takes from release to landing, once the
/// attack command has arrived and the first swing has fired.
fn flight_of(app: &mut App) -> u32 {
    utils::run_ticks(app, utils::APPLY + 1);
    let shots = app.world().resource::<PendingImpacts>();
    let [shot] = shots.in_flight() else {
        panic!("one shell is in the air");
    };
    shot.lands_on_tick - shot.emitted_on_tick
}
