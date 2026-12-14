//! Fields end-to-end: sources grow and project while standing, coverage
//! decays by policy, placement reads the grid, effects fold into stats or
//! disable the entity, a disabled entity is gated at command, at the front of
//! its queue and mid-order, casts cover and clear, and a watching field is
//! seen by whom its watch names, judged from its coverers.

mod utils;

use std::assert_matches;

use bevy::prelude::*;

use ferrets_bevy::{ai, map};
use ferrets_content::{
    area::Area,
    attack::{Delivery, Slain, Weapon},
    build::BuilderAttendance,
    coverage::Coverage,
    detection::Detection,
    entity_buffs::{EntityBuffDef, Lasting},
    entity_effect::EntityEffect,
    entity_modifiers::EntityModifiers,
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    field::{
        Emission, FieldAction, FieldDecay, FieldDef, FieldEffect, FieldGrowth, FieldId,
        FieldPlacement, FieldSourceDef, FieldWatch,
    },
    kinds::Kinds,
    location::{Occupancy, Outline, Solidity},
    morph::{
        MorphCancel, MorphCourse, MorphInterrupted, MorphPlacement, MorphReason, MorphTransition,
        PoolCarry, RevertCarry, ViaInterrupted,
    },
    player_buffs::PlayerBuffDef,
    pool::Pool,
    pool_def::PoolId,
    pool_shift::PoolShift,
    price,
    quantity::Quantity,
    registry::ContentRegistry,
    relation::{Relation, Relations},
    repair::{RepairCost, RepairRate},
    requirement::{Bound, Requirement, Threshold},
    research::ResearchDef,
    resource::{Banking, DepletionPolicy, HarvestData},
    skills::{Casting, EntityCastEffect, Reach, Recipient, SkillCaster, SkillDef, Spot, Whom},
    stack_rule::StackRule,
    stats::{EntityModifier, ModifierOp},
    terrains::Terrains,
    transport::{PassengerConduct, PassengerFate},
    turret::{TurretDef, TurretMount, TurretStats, WeaponConduct},
    work::{CrewLimit, WorkPresence},
};
use ferrets_geometry::{cell_pos::CellPos, cell_size::CellSize, projection::Projection};
use ferrets_math::FixedU64;
use ferrets_simulation::{
    beside::{Beside, Lean},
    checksum,
    command::PlayerCommand,
    components::{
        field_source::{Emitted, FieldReach, FieldSourcesComponent, Growth},
        hidden::Inside,
        pools,
        research::ResearchComponent,
        resource::ResourceSourceComponent,
        train::TrainComponent,
    },
    entity_def::{self, Operation, Outage},
    entity_index::EntityIndex,
    events::{DeathCause, SimulationEvent},
    field_cover,
    fields::{self, FieldGrid},
    game_loop::buffs,
    map_data::{MapData, Placement},
    movement_model::MovementModel,
    order::Order,
    owner_change,
    player_research::PlayerResearch,
    requirements,
    session::{
        GameSession, ai_detection::AiDetection, ai_vision::AiVision, player_id::PlayerId,
        player_mask::PlayerMask, player_slot::PlayerSlot, player_type::PlayerType,
    },
    spawn::{self, Arrival, At},
    visibility::{CellVisibility, VisibilityGrid},
};

//
// ─── Sources ──────────────────────────────────────────────────────────────────
//

#[test]
fn instant_source_covers_its_area_when_it_stands() {
    let mut app = field_app();
    let Fields { power, .. } = fields(&app);
    utils::create_owned(&mut app, "pylon", 10, 10, 0);

    utils::run_ticks(&mut app, 1);

    assert!(utils::covered_by(&app, power, 13, 10, 0));
    assert!(utils::covered_by(&app, power, 7, 10, 0));
    assert!(!utils::covered_by(&app, power, 14, 10, 0));
    assert!(!utils::covered_by(&app, power, 13, 10, 1));
}

#[test]
fn gradual_source_grows_one_cell_per_cycle_up_to_its_area() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    utils::create_owned(&mut app, "hive", 10, 10, 0);

    utils::run_ticks(&mut app, 1);
    assert!(
        utils::covered_by(&app, creep, 12, 10, 0),
        "first ring at once"
    );
    assert!(!utils::covered_by(&app, creep, 13, 10, 0));

    utils::run_ticks(&mut app, 1);
    assert!(
        utils::covered_by(&app, creep, 13, 10, 0),
        "second ring after one cycle"
    );
    assert!(!utils::covered_by(&app, creep, 14, 10, 0));

    utils::run_ticks(&mut app, 10);
    assert!(utils::covered_by(&app, creep, 15, 10, 0), "area reached");
    assert!(
        !utils::covered_by(&app, creep, 16, 10, 0),
        "never beyond the area"
    );
}

#[test]
fn source_area_read_from_stat_moves_with_its_modifiers() {
    let mut app = field_app();
    let Fields { power, .. } = fields(&app);
    let (signal, _) = utils::create_owned(&mut app, "signal", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    // A reach of 2 from (10, 10): (12, 10) is covered, (13, 10) is not.
    assert!(utils::covered_by(&app, power, 12, 10, 0));
    assert!(!utils::covered_by(&app, power, 13, 10, 0));

    let stronger = utils::entity_buff_id(&app, "stronger_signal");
    utils::apply_buff(app.world_mut(), signal, stronger);
    // The fields recompute before the stats fold the buff in: the tick after.
    utils::run_ticks(&mut app, 2);

    // 2 + 2 = 4: (14, 10) is covered, (15, 10) is not.
    assert!(utils::covered_by(&app, power, 14, 10, 0));
    assert!(!utils::covered_by(&app, power, 15, 10, 0));
}

#[test]
fn lowered_area_cuts_grown_reach() {
    let mut app = field_app();
    let (mound, _) = utils::create_owned(&mut app, "mound", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    // From inside, a cell a tick up to its spread of 3: 0 + 3 = 3.
    assert_eq!(emitted(&app, mound), Emitted::Reach(3));

    let sunken = utils::entity_buff_id(&app, "sunken_mound");
    utils::apply_buff(app.world_mut(), mound, sunken);
    // The fields recompute before the stats fold the buff in: the tick after.
    utils::run_ticks(&mut app, 2);

    // 3 − 2 = 1: the grown reach is cut to the lowered area.
    assert_eq!(emitted(&app, mound), Emitted::Reach(1));
}

#[test]
fn held_area_read_from_stat_is_what_disabled_source_keeps() {
    let mut app = field_app();
    let Fields { power, .. } = fields(&app);
    let (post, _) = utils::create_owned(&mut app, "glow_post", 10, 10, 0);
    let brighter = utils::entity_buff_id(&app, "brighter_glow");
    utils::apply_buff(app.world_mut(), post, brighter);
    utils::run_ticks(&mut app, 2);
    // Operating, its area of 4: 10 + 4 = 14 is covered.
    assert!(utils::covered_by(&app, power, 14, 10, 0));

    utils::disable_for(&mut app, post, 50);
    utils::run_ticks(&mut app, 2);

    // The glow stat holds 2 + 1 = 3: (13, 10) is covered, (14, 10) is not.
    assert_eq!(emitted(&app, post), Emitted::Reach(3));
    assert!(utils::covered_by(&app, power, 13, 10, 0));
    assert!(!utils::covered_by(&app, power, 14, 10, 0));
}

#[test]
fn held_patch_past_growth_carries_growth_out_to_it() {
    let mut app = field_app();
    let (cinder, _) = utils::create_owned(&mut app, "cinder", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, cinder), Emitted::Reach(1));

    // Disabled at one cell out, it holds a patch two cells out.
    utils::disable_for(&mut app, cinder, 3);
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, cinder), Emitted::Reach(2));

    // Enabled again, it grows on from the patch it held: 2 + 1 = 3.
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, cinder), Emitted::Reach(3));
}

#[test]
fn held_area_never_reaches_past_source_area() {
    let mut app = field_app();
    let (post, _) = utils::create_owned(&mut app, "glow_post", 10, 10, 0);
    let blinding = utils::entity_buff_id(&app, "blinding_glow");
    utils::apply_buff(app.world_mut(), post, blinding);
    utils::run_ticks(&mut app, 2);

    utils::disable_for(&mut app, post, 50);
    utils::run_ticks(&mut app, 2);

    // The glow stat holds 2 + 3 = 5, past the post's area of 4: it holds 4.
    assert_eq!(emitted(&app, post), Emitted::Reach(4));
}

#[test]
fn re_enabled_source_regrows_from_what_its_field_kept() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (warren, _) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, warren), Emitted::Reach(3));

    // Disabled for five ticks, it holds up nothing and the creep recedes a
    // ring every two ticks: 3 − 2 = 1 ring is left.
    utils::disable_for(&mut app, warren, 4);
    utils::run_ticks(&mut app, 5);
    assert_eq!(emitted(&app, warren), Emitted::Nothing);
    assert!(utils::covered_by(&app, creep, 11, 10, 0));
    assert!(!utils::covered_by(&app, creep, 12, 10, 0));

    // Enabled again, it regrows a cell a tick from that ring: 1 + 1 = 2.
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, warren), Emitted::Reach(2));
}

#[test]
fn re_enabled_source_regrows_from_footprint_when_its_field_went_at_once() {
    let mut app = field_app();
    let (seedling, _) = utils::create_owned(&mut app, "seedling", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, seedling), Emitted::Reach(3));

    // Power goes the tick nothing holds it up, and the growth with it.
    utils::disable_for(&mut app, seedling, 4);
    utils::run_ticks(&mut app, 5);
    assert_eq!(emitted(&app, seedling), Emitted::Nothing);

    // Enabled again, it regrows a cell a tick from its footprint: 0 + 1 = 1.
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, seedling), Emitted::Reach(1));
}

#[test]
fn cleared_patch_of_disabled_source_is_not_covered_again_at_once() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (warren, _) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, warren), Emitted::Reach(3));

    // Disabled, its creep is cleared by a rival before a single ring recedes.
    utils::disable_for(&mut app, warren, 4);
    utils::run_ticks(&mut app, 2);
    field_cover::apply_action(
        app.world_mut(),
        1,
        creep,
        CellPos::new(10, 10),
        5,
        FieldAction::Clear,
    );
    utils::run_ticks(&mut app, 4);

    // Enabled again, nothing of its creep lies around it: 0 + 1 = 1.
    assert_eq!(emitted(&app, warren), Emitted::Reach(1));
}

#[test]
fn re_enabled_source_keeps_reach_its_neighbor_held_up() {
    let mut app = field_app();
    utils::create_owned(&mut app, "bloom", 11, 10, 0);
    let (warren, _) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 8);

    // The bloom's creep, six cells out of (11, 10), covers all three of the
    // warren's rings while it is disabled: it comes back at its whole 3.
    utils::disable_for(&mut app, warren, 8);
    utils::run_ticks(&mut app, 10);
    assert_eq!(emitted(&app, warren), Emitted::Reach(3));
}

#[test]
fn risen_source_starts_at_its_growth_start_past_patch_it_held() {
    let mut app = field_app();
    let (mound, _) = utils::create_unattended_rising(&mut app, "nesting_mound", 10, 20, 0);
    utils::run_ticks(&mut app, 1);
    // Rising, it holds a patch one cell out.
    assert_eq!(emitted(&app, mound), Emitted::Reach(1));

    // Risen, it starts three cells out and grows a cell a tick: 3 + 1 = 4.
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, mound), Emitted::Reach(4));
}

#[test]
fn hidden_source_starts_over_as_fresh_arrival() {
    let mut app = field_app();
    let (warren, _) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, warren), Emitted::Reach(3));

    spawn::hide_entity(app.world_mut(), warren, Inside::Nothing);
    let state = app
        .world()
        .get::<FieldSourcesComponent>(warren)
        .expect("a source carries its state")
        .0[0];
    assert_eq!(state.growth, Growth::Unread(FieldReach::Initial));
    assert_eq!(state.last_emitted, Emitted::Nothing);
}

#[test]
fn source_back_from_hiding_begins_fresh_growth_cycle() {
    let mut app = field_app();
    let (hive, _) = utils::create_owned(&mut app, "hive", 10, 10, 0);
    // From one cell out, a cell every two ticks: 1, 2, then halfway to 3.
    utils::run_ticks(&mut app, 3);
    assert_eq!(emitted(&app, hive), Emitted::Reach(2));

    spawn::hide_entity(app.world_mut(), hive, Inside::Nothing);
    spawn::place_back_beside(app.world_mut(), hive, Beside::WentIn, Lean::WentIn);
    // Back where it went in, it starts one cell out and is a whole cycle from
    // its next cell, not half of one.
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, hive), Emitted::Reach(1));
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, hive), Emitted::Reach(2));
}

#[test]
fn source_out_for_one_tick_regrows_from_what_its_field_kept() {
    let mut app = field_app();
    let (seedling, _) = utils::create_owned(&mut app, "seedling", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, seedling), Emitted::Reach(3));

    // Power goes the tick nothing holds it up, so even the shortest outage
    // leaves nothing to come back to: 0 + 1 = 1.
    utils::disable_for(&mut app, seedling, 1);
    utils::run_ticks(&mut app, 3);
    assert_eq!(emitted(&app, seedling), Emitted::Reach(1));
}

#[test]
fn source_back_after_one_ring_receded_grows_from_ring_left() {
    let mut app = field_app();
    let (warren, _) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, warren), Emitted::Reach(3));

    // Out long enough for one ring to recede: 3 − 1 = 2 rings left, then a
    // cell a tick: 2 + 1 = 3.
    utils::disable_for(&mut app, warren, 2);
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, warren), Emitted::Reach(3));
}

#[test]
fn re_enabled_source_ignores_rival_cover_over_its_patch() {
    let mut app = field_app();
    utils::create_owned(&mut app, "bloom", 11, 10, 1);
    let (warren, _) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 8);

    // The rival's creep lies over the warren's rings but is not its own: its
    // own recede to nothing while it is out, and it regrows: 0 + 1 = 1.
    utils::disable_for(&mut app, warren, 8);
    utils::run_ticks(&mut app, 10);
    assert_eq!(emitted(&app, warren), Emitted::Reach(1));
}

#[test]
fn source_beyond_map_out_across_decay_reads_its_reach() {
    let mut app = field_app();
    let (warren, _) = utils::create_owned(&mut app, "vast_warren", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    let reach_read = |app: &App| {
        app.world()
            .get::<FieldSourcesComponent>(warren)
            .expect("a source carries its state")
            .0[0]
            .growth
            .reach()
            .expect("the warren has read its reach")
    };

    // Its creep covers the whole 32×32 map. Disabled, the creep recedes a
    // ring from the map's edge every two ticks, and the reach still lying
    // is read each time without a step per cell down from u32::MAX: the
    // nearest edge is 10 cells out, so the first recede leaves 10 − 1 = 9,
    // and three more leave 9 − 3 = 6.
    utils::disable_for(&mut app, warren, 6);
    utils::run_ticks(&mut app, 1);
    assert_eq!(reach_read(&app), 9);
    utils::run_ticks(&mut app, 6);
    assert_eq!(reach_read(&app), 6);

    // Back on, it spans its whole area at once.
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, warren), Emitted::Reach(u32::MAX));
}

#[test]
fn risen_source_grows_on_from_wider_patch_it_held() {
    let mut app = field_app();
    let (glimmer, _) = utils::create_unattended_rising(&mut app, "glimmer", 10, 20, 0);
    utils::run_ticks(&mut app, 1);
    // Rising, it holds a patch two cells out, past its start from inside.
    assert_eq!(emitted(&app, glimmer), Emitted::Reach(2));

    // Risen, it grows on from the patch: 2 + 1 = 3.
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, glimmer), Emitted::Reach(3));
}

#[test]
fn source_back_from_hiding_holding_patch_begins_fresh_cycle() {
    let mut app = field_app();
    let (smolder, _) = utils::create_owned(&mut app, "smolder", 10, 10, 0);
    // A cell every three ticks from inside: one cell out, a tick into the
    // next cycle.
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, smolder), Emitted::Reach(1));

    spawn::hide_entity(app.world_mut(), smolder, Inside::Nothing);
    spawn::place_back_beside(app.world_mut(), smolder, Beside::WentIn, Lean::WentIn);
    // Back and disabled, it holds two cells out; enabled again, its next cell
    // is a whole cycle of three away: 2 at the second tick, 3 at the third.
    utils::disable_for(&mut app, smolder, 2);
    utils::run_ticks(&mut app, 5);
    assert_eq!(emitted(&app, smolder), Emitted::Reach(2));
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, smolder), Emitted::Reach(3));
}

#[test]
fn source_changing_owner_hands_its_cover_to_new_owner() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (warren, warren_id) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    assert!(utils::covered_by(&app, creep, 13, 10, 0));

    owner_change::hand_over(app.world_mut(), warren, 1, warren_id, Lean::Nothing);
    // Its three rings change hands at once, and it holds them up for its new
    // owner from the next recompute.
    assert!(utils::covered_by(&app, creep, 13, 10, 1));
    assert!(!utils::covered_by(&app, creep, 13, 10, 0));
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, warren), Emitted::Reach(3));
    assert!(utils::covered_by(&app, creep, 13, 10, 1));
}

#[test]
fn source_changing_owner_leaves_old_owner_cover_its_other_sources_hold() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (warren, warren_id) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::create_owned(&mut app, "warren", 13, 10, 0);
    utils::run_ticks(&mut app, 4);

    // (12, 10) lies within both warrens' three rings: handed over, the one at
    // (10, 10) hands it over, and the other holds it up again for its owner.
    owner_change::hand_over(app.world_mut(), warren, 1, warren_id, Lean::Nothing);
    utils::run_ticks(&mut app, 1);
    assert!(utils::covered_by(&app, creep, 12, 10, 0));
    assert!(utils::covered_by(&app, creep, 12, 10, 1));
}

#[test]
fn field_marks_whose_cover_came_off_until_recompute_reads_it() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let lost_by = |app: &App| app.world().resource::<FieldGrid>().lost_by(creep);
    utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    assert_eq!(lost_by(&app), PlayerMask::EMPTY);

    // A clear where nothing lies takes nothing off; one by player 1 over
    // player 0's cover nobody holds up takes player 0's, until the next
    // recompute has read it.
    let act = |app: &mut App, player, action| {
        field_cover::apply_action(
            app.world_mut(),
            player,
            creep,
            CellPos::new(25, 25),
            1,
            action,
        );
    };
    act(&mut app, 1, FieldAction::Clear);
    assert_eq!(lost_by(&app), PlayerMask::EMPTY);
    act(&mut app, 0, FieldAction::Cover);
    act(&mut app, 1, FieldAction::Clear);
    assert_eq!(lost_by(&app), PlayerMask::of(0));
    utils::run_ticks(&mut app, 1);
    assert_eq!(lost_by(&app), PlayerMask::EMPTY);
}

#[test]
fn owner_changes_of_two_players_sources_mark_each_old_owner() {
    let mut app = field_app_with(utils::human_slots(4));
    let Fields { creep, .. } = fields(&app);
    let (west, west_id) = utils::create_owned(&mut app, "warren", 5, 10, 0);
    let (east, east_id) = utils::create_owned(&mut app, "warren", 25, 10, 3);
    utils::run_ticks(&mut app, 4);

    // In one tick player 1 takes player 0's warren and player 2 takes
    // player 3's: both old owners lose cover, the new ones lose none.
    owner_change::hand_over(app.world_mut(), west, 1, west_id, Lean::Nothing);
    owner_change::hand_over(app.world_mut(), east, 2, east_id, Lean::Nothing);
    assert_eq!(
        app.world().resource::<FieldGrid>().lost_by(creep),
        PlayerMask::of(0) | PlayerMask::of(3)
    );
}

#[test]
fn source_cleared_between_recomputes_regrows_from_what_lies() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (warren, _) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 4);

    // Cleared after its last disabled recompute, it is read again before it
    // grows: nothing lies around it, 0 + 1 = 1.
    utils::disable_for(&mut app, warren, 2);
    utils::run_ticks(&mut app, 3);
    field_cover::apply_action(
        app.world_mut(),
        1,
        creep,
        CellPos::new(10, 10),
        5,
        FieldAction::Clear,
    );
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, warren), Emitted::Reach(1));
}

#[test]
fn area_lowered_for_one_tick_keeps_reach_its_field_still_holds() {
    let mut app = field_app();
    let (mound, _) = utils::create_owned(&mut app, "mound", 10, 10, 0);
    utils::run_ticks(&mut app, 3);
    assert_eq!(emitted(&app, mound), Emitted::Reach(3));

    // One tick at 3 − 2 = 1: one ring recedes meanwhile, and restored it
    // grows on from what is left: 2 + 1 = 3.
    let dipped = utils::entity_buff_id(&app, "dipped_mound");
    utils::apply_buff(app.world_mut(), mound, dipped);
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, mound), Emitted::Reach(3));
}

#[test]
fn relocated_source_starts_over_where_it_lands() {
    let mut app = field_app();
    let (warren, _) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, warren), Emitted::Reach(3));

    spawn::relocate(app.world_mut(), &[(warren, CellPos::new(20, 20))]);
    let state = app
        .world()
        .get::<FieldSourcesComponent>(warren)
        .expect("a source carries its state")
        .0[0];
    assert_eq!(state.growth, Growth::Unread(FieldReach::Initial));
    // From inside, a cell a tick: 0 + 1 = 1.
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, warren), Emitted::Reach(1));
}

#[test]
fn source_changing_owner_with_nothing_lying_hands_over_no_cover() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (warren, warren_id) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 4);

    // Disabled and cleared, nothing of its creep lies around it; handed over
    // then, its footprint is no one's cover.
    utils::disable_for(&mut app, warren, 20);
    utils::run_ticks(&mut app, 1);
    field_cover::apply_action(
        app.world_mut(),
        1,
        creep,
        CellPos::new(10, 10),
        5,
        FieldAction::Clear,
    );
    utils::run_ticks(&mut app, 1);
    owner_change::hand_over(app.world_mut(), warren, 1, warren_id, Lean::Nothing);
    for x in 10..=13 {
        assert!(!utils::covered_by(&app, creep, x, 10, 0));
        assert!(!utils::covered_by(&app, creep, x, 10, 1));
    }
}

#[test]
fn owner_change_shares_cells_old_owner_other_working_source_holds() {
    let mut app = field_app();
    let moss = app
        .world()
        .resource::<ContentRegistry>()
        .field("moss")
        .expect("moss is registered");
    let (bed, _) = utils::create_owned(&mut app, "moss_bed", 10, 10, 0);
    let (neighbor, neighbor_id) = utils::create_owned(&mut app, "moss_bed", 12, 10, 0);
    utils::run_ticks(&mut app, 4);

    // The bed holds 10 − 3 = 7 to 10 + 3 = 13 up; the neighbor reaches 9 to
    // 15. Handed over, the neighbor's cells the bed holds gain player 1 and stay
    // player 0's; the rest pass to player 1 though moss never recedes.
    owner_change::hand_over(app.world_mut(), neighbor, 1, neighbor_id, Lean::Nothing);
    for x in 9..=13 {
        assert!(utils::covered_by(&app, moss, x, 10, 0));
        assert!(utils::covered_by(&app, moss, x, 10, 1));
    }
    for x in 14..=15 {
        assert!(!utils::covered_by(&app, moss, x, 10, 0));
        assert!(utils::covered_by(&app, moss, x, 10, 1));
    }
    // The bed lost nothing and keeps its three rings.
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, bed), Emitted::Reach(3));
}

#[test]
fn walking_source_keeps_reach_when_its_owner_loses_cover_elsewhere() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (crawler, crawler_id) = utils::create_owned(&mut app, "crawler", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, crawler), Emitted::Reach(2));

    utils::select(&mut app, crawler_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(20, 10),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY);
    // Every tick player 1 clears a patch of player 0's creep far off; the
    // walker holds up its whole two rings around wherever it stands.
    for _ in 0..12 {
        for (player, action) in [(0, FieldAction::Cover), (1, FieldAction::Clear)] {
            field_cover::apply_action(
                app.world_mut(),
                player,
                creep,
                CellPos::new(25, 25),
                1,
                action,
            );
        }
        utils::run_ticks(&mut app, 1);
        assert_eq!(emitted(&app, crawler), Emitted::Reach(2));
    }
    // Its middle walked from 10.5 at half a cell a tick for the thirteen
    // ticks since the move applied: 10.5 + 6.5 = 17.
    assert_eq!(utils::anchor_of(app.world(), crawler), CellPos::new(17, 10));
}

#[test]
fn source_cleared_before_owner_change_rereads_its_reach_for_new_owner() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (warren, warren_id) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    utils::disable_for(&mut app, warren, 20);
    utils::run_ticks(&mut app, 1);

    // Its creep cleared and its owner changed before the next recompute, it
    // reads as its new owner what lies around it: nothing.
    field_cover::apply_action(
        app.world_mut(),
        1,
        creep,
        CellPos::new(10, 10),
        5,
        FieldAction::Clear,
    );
    owner_change::hand_over(app.world_mut(), warren, 1, warren_id, Lean::Nothing);
    utils::run_ticks(&mut app, 1);
    let state = app
        .world()
        .get::<FieldSourcesComponent>(warren)
        .expect("a source carries its state")
        .0[0];
    assert_eq!(state.growth.reach(), Some(0));
}

#[test]
fn full_start_disabled_at_first_recompute_grows_from_what_it_placed() {
    let mut app = field_app();
    let (bed, _) = spawn::create_entity(
        app.world_mut(),
        "moss_bed",
        At::Cell(CellPos::new(10, 10)),
        Some(0),
        FieldReach::Full,
        Arrival::Standing { starts: &[] },
    )
    .expect("the moss bed fits");
    utils::disable_for(&mut app, bed, 3);

    // Disabled, it places nothing at its first recompute and reads its start
    // there: reach 0, a cell a tick once enabled.
    utils::run_ticks(&mut app, 1);
    let state = app
        .world()
        .get::<FieldSourcesComponent>(bed)
        .expect("a source carries its state")
        .0[0];
    assert_eq!(
        state.growth,
        Growth::Growing {
            reach: 0,
            countdown: 1
        }
    );
    // Disabled three more recomputes, then a cell a tick: 0 + 1 = 1.
    utils::run_ticks(&mut app, 3);
    assert_eq!(emitted(&app, bed), Emitted::Nothing);
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, bed), Emitted::Reach(1));
}

#[test]
fn rising_source_changing_owner_hands_over_its_patch() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (nest, nest_id) = utils::create_unattended_rising(&mut app, "nest", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, nest), Emitted::Reach(1));

    // Unread while it rises, it hands over the one-cell patch it put down.
    owner_change::hand_over(app.world_mut(), nest, 1, nest_id, Lean::Nothing);
    assert!(utils::covered_by(&app, creep, 11, 10, 1));
    assert!(!utils::covered_by(&app, creep, 11, 10, 0));
}

#[test]
fn shoved_source_keeps_its_reach() {
    let mut app = field_app();
    let (warren, _) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, warren), Emitted::Reach(3));

    // Pushed a cell aside it keeps its three rings, as walking would.
    spawn::shove(app.world_mut(), &[(warren, CellPos::new(11, 10))]);
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, warren), Emitted::Reach(3));
}

#[test]
fn held_patch_below_growth_regrows_from_what_still_lies() {
    let mut app = field_app();
    let (cinder, _) = utils::create_owned(&mut app, "cinder", 10, 10, 0);
    utils::run_ticks(&mut app, 6);
    assert_eq!(emitted(&app, cinder), Emitted::Reach(4));

    // Disabled for three recomputes holding two rings: one outer ring
    // recedes, 4 − 1 = 3, and its reach follows what lies, not the patch.
    utils::disable_for(&mut app, cinder, 2);
    utils::run_ticks(&mut app, 3);
    let state = app
        .world()
        .get::<FieldSourcesComponent>(cinder)
        .expect("a source carries its state")
        .0[0];
    assert_eq!(state.growth.reach(), Some(3));
    // Enabled again, it grows on from there: 3 + 1 = 4.
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, cinder), Emitted::Reach(4));
}

#[test]
fn instant_source_changing_owner_over_lowered_area_hands_over_what_still_lies() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (mound, mound_id) = utils::create_owned(&mut app, "instant_mound", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, mound), Emitted::Reach(3));

    // Sunk to 3 − 2 = 1, it holds one ring up; the outer two recede one in
    // two ticks, leaving creep out to 2 — which an owner change then hands
    // over.
    let sunken = utils::entity_buff_id(&app, "sunken_mound");
    utils::apply_buff(app.world_mut(), mound, sunken);
    utils::run_ticks(&mut app, 2);
    owner_change::hand_over(app.world_mut(), mound, 1, mound_id, Lean::Nothing);
    assert!(utils::covered_by(&app, creep, 12, 10, 1));
    assert!(!utils::covered_by(&app, creep, 12, 10, 0));
}

#[test]
fn owner_change_hands_over_cells_only_old_owner_sources_hold() {
    let mut app = field_app_with(utils::human_slots(3));
    let Fields { creep, .. } = fields(&app);
    let (warren, warren_id) = utils::create_owned(&mut app, "warren", 10, 10, 0);
    utils::create_owned(&mut app, "warren", 13, 10, 2);
    utils::run_ticks(&mut app, 4);

    // (12, 10) lies within player 2's warren too, but player 0 keeps only
    // what its own sources reach: it passes to player 1 alone.
    owner_change::hand_over(app.world_mut(), warren, 1, warren_id, Lean::Nothing);
    assert!(utils::covered_by(&app, creep, 12, 10, 1));
    assert!(!utils::covered_by(&app, creep, 12, 10, 0));
}

#[test]
fn owner_change_keeps_old_owner_cover_its_disabled_source_reaches() {
    let mut app = field_app();
    let moss = app
        .world()
        .resource::<ContentRegistry>()
        .field("moss")
        .expect("moss is registered");
    let (bed, bed_id) = utils::create_owned(&mut app, "moss_bed", 10, 10, 0);
    let (dormant, _) = utils::create_owned(&mut app, "moss_bed", 12, 10, 0);
    utils::run_ticks(&mut app, 4);
    utils::disable_for(&mut app, dormant, 10);
    utils::run_ticks(&mut app, 2);

    // The dormant bed holds nothing up, but its moss out to 12 − 3 = 9 is
    // still its owner's: shared there, and passed wholly from 8 down.
    owner_change::hand_over(app.world_mut(), bed, 1, bed_id, Lean::Nothing);
    for x in 9..=13 {
        assert!(utils::covered_by(&app, moss, x, 10, 0));
        assert!(utils::covered_by(&app, moss, x, 10, 1));
    }
    for x in 7..=8 {
        assert!(!utils::covered_by(&app, moss, x, 10, 0));
        assert!(utils::covered_by(&app, moss, x, 10, 1));
    }
    // Its moss whole, the dormant bed keeps its three rings.
    utils::run_ticks(&mut app, 1);
    let state = app
        .world()
        .get::<FieldSourcesComponent>(dormant)
        .expect("a source carries its state")
        .0[0];
    assert_eq!(state.growth.reach(), Some(3));
}

#[test]
fn risen_source_silent_while_rising_starts_at_its_growth_start() {
    let mut app = field_app();
    let (hive, _) = utils::create_unattended_rising(&mut app, "hive", 10, 20, 0);
    // Four ticks rising, projecting nothing.
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, hive), Emitted::Nothing);

    // Risen, it starts one cell out and grows a cell every two ticks: 1,
    // then 1 + 1 = 2.
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, hive), Emitted::Reach(1));
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, hive), Emitted::Reach(2));
}

#[test]
fn source_finishing_its_rise_disabled_keeps_patch_it_laid() {
    let mut app = field_app();
    let (mound, _) = utils::create_unattended_rising(&mut app, "dormant_mound", 10, 10, 0);
    utils::run_ticks(&mut app, 3);
    assert_eq!(emitted(&app, mound), Emitted::Reach(2));
    utils::disable_for(&mut app, mound, 3);

    // Risen disabled, it places nothing, but the two rings it laid while
    // rising still lie: its reach is 2, not 0.
    utils::run_ticks(&mut app, 2);
    let state = app
        .world()
        .get::<FieldSourcesComponent>(mound)
        .expect("a source carries its state")
        .0[0];
    assert_eq!(state.last_emitted, Emitted::Nothing);
    assert_eq!(
        state.growth,
        Growth::Growing {
            reach: 2,
            countdown: 1
        }
    );
    // Enabled again, it grows on from there: 2 + 1 = 3.
    utils::run_ticks(&mut app, 3);
    assert_eq!(emitted(&app, mound), Emitted::Reach(3));
}

#[test]
fn source_changing_into_wider_form_keeps_its_reach() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (sprout, _) = utils::create_owned(&mut app, "sprout", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    utils::order_morph(&mut app, sprout, "thicket");

    // Every tick player 1 clears a patch of player 0's creep far off. Become
    // a 3×3 thicket, the source keeps its three rings around the wider
    // footprint, and grows on a cell every four ticks from the landing: 3
    // four times, then 4.
    let mut seen = Vec::new();
    for _ in 0..5 {
        for (player, action) in [(0, FieldAction::Cover), (1, FieldAction::Clear)] {
            field_cover::apply_action(
                app.world_mut(),
                player,
                creep,
                CellPos::new(25, 25),
                1,
                action,
            );
        }
        utils::run_ticks(&mut app, 1);
        seen.push(emitted(&app, sprout));
    }
    assert_eq!(entity_def::type_name(app.world(), sprout), "thicket");
    assert_eq!(
        seen,
        [
            Emitted::Reach(3),
            Emitted::Reach(3),
            Emitted::Reach(3),
            Emitted::Reach(3),
            Emitted::Reach(4)
        ]
    );
}

#[test]
fn re_enabled_instant_source_covers_its_whole_area_at_once() {
    let mut app = field_app();
    let Fields { power, .. } = fields(&app);
    let (brazier, _) = utils::create_owned(&mut app, "brazier", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, brazier), Emitted::Reach(3));

    utils::disable_for(&mut app, brazier, 4);
    utils::run_ticks(&mut app, 5);
    assert_eq!(emitted(&app, brazier), Emitted::Nothing);
    assert!(!utils::covered_by(&app, power, 11, 10, 0));

    // Enabled again, its whole area of 3 at once: (13, 10) is covered.
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, brazier), Emitted::Reach(3));
    assert!(utils::covered_by(&app, power, 13, 10, 0));
}

#[test]
fn growth_over_lowered_area_comes_down_with_its_field() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (mound, _) = utils::create_owned(&mut app, "mound", 10, 10, 0);
    utils::run_ticks(&mut app, 3);
    assert_eq!(emitted(&app, mound), Emitted::Reach(3));

    // Six ticks at 3 − 2 = 1: the creep past it recedes a ring every two
    // ticks, down to the one ring the lowered area holds up.
    let sunken = utils::entity_buff_id(&app, "briefly_sunken_mound");
    utils::apply_buff(app.world_mut(), mound, sunken);
    utils::run_ticks(&mut app, 8);
    assert_eq!(emitted(&app, mound), Emitted::Reach(1));
    assert!(!utils::covered_by(&app, creep, 12, 10, 0));

    // The area back at 3, it regrows a cell a tick from that ring: 1 + 1 = 2.
    utils::run_ticks(&mut app, 1);
    assert_eq!(emitted(&app, mound), Emitted::Reach(2));
}

#[test]
fn fresh_instance_area_reads_type_base_under_its_owner_modifiers() {
    let mut app = field_app();
    let deep = app
        .world()
        .resource::<ContentRegistry>()
        .player_buff("deep_mounds")
        .expect("the buff is registered");
    buffs::apply_player_buff(app.world_mut(), 0, deep);

    let world = app.world();
    let registry = world.resource::<ContentRegistry>();
    let mound = registry.def(registry.type_id("mound").expect("the mound is registered"));
    let area = |owner| {
        let owned = entity_def::owner_entity_modifiers(world, owner);
        entity_def::owned_area_reach(registry, mound, &owned, mound.field_sources[0].area())
    };
    // A mound's spread of 3 under player 0's +2 is 3 + 2 = 5; player 1 lays
    // nothing over its units: 3.
    assert_eq!(area(0), 5);
    assert_eq!(area(1), 3);
}

#[test]
fn source_area_at_integer_limit_covers_map_it_stands_on() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (sprawl, _) = utils::create_owned(&mut app, "sprawl", 10, 10, 0);
    utils::run_ticks(&mut app, 1);

    // Its creep reaches every corner of the 32×32 map.
    assert_eq!(emitted(&app, sprawl), Emitted::Reach(u32::MAX));
    assert!(utils::covered_by(&app, creep, 0, 0, 0));
    assert!(utils::covered_by(&app, creep, 31, 31, 0));
}

#[test]
fn changed_form_grows_on_from_reach_its_old_form_had() {
    let mut app = field_app();
    let (bud, bud_id) = utils::create_owned(&mut app, "bud", 10, 10, 0);
    utils::run_ticks(&mut app, 4);
    assert_eq!(emitted(&app, bud), Emitted::Reach(3));

    utils::select(&mut app, bud_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Morph {
            type_name: "bloom".into(),
            flush: true,
        },
    );
    // The change lands with the command and the bloom's first growth step
    // follows the tick after.
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert_eq!(utils::count_of_type(app.world_mut(), "bloom"), 1);

    // The bloom takes over the bud's 3 and grows on: 3 + 1 = 4, where a
    // fresh one would stand at 0 + 1 = 1.
    assert_eq!(emitted(&app, bud), Emitted::Reach(4));
}

#[test]
fn fresh_instance_area_folds_each_stack_of_owner_buff() {
    let mut app = field_app();
    let deeper = app
        .world()
        .resource::<ContentRegistry>()
        .player_buff("deeper_mounds")
        .expect("the buff is registered");
    buffs::apply_player_buff(app.world_mut(), 0, deeper);
    buffs::apply_player_buff(app.world_mut(), 0, deeper);

    let world = app.world();
    let registry = world.resource::<ContentRegistry>();
    let mound = registry.def(registry.type_id("mound").expect("the mound is registered"));
    let owned = entity_def::owner_entity_modifiers(world, 0);
    // Two stacks of +2 on a spread of 3: 3 + 2 · 2 = 7.
    assert_eq!(
        entity_def::owned_area_reach(registry, mound, &owned, mound.field_sources[0].area()),
        7
    );
}

#[test]
fn changed_form_takes_over_each_field_whatever_order_it_lists_them() {
    let mut app = field_app();
    let (bud, bud_id) = utils::create_owned(&mut app, "twin_bud", 10, 10, 0);
    // A cell a tick from inside: creep up to its 3, power up to its 2.
    utils::run_ticks(&mut app, 4);

    utils::select(&mut app, bud_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Morph {
            type_name: "twin_bloom".into(),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert_eq!(utils::count_of_type(app.world_mut(), "twin_bloom"), 1);

    // The bloom lists power first: each takes over its own field's reach and
    // grows on — power 2 + 1 = 3, creep 3 + 1 = 4.
    let states = &app
        .world()
        .get::<FieldSourcesComponent>(bud)
        .expect("a source carries its state")
        .0;
    assert_eq!(states[0].last_emitted, Emitted::Reach(3));
    assert_eq!(states[1].last_emitted, Emitted::Reach(4));
}

#[test]
fn map_placed_source_stands_with_its_whole_field() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    utils::place(&mut app, "hive", 10, 10, 0);

    utils::run_ticks(&mut app, 1);

    assert!(utils::covered_by(&app, creep, 15, 10, 0));
}

#[test]
fn power_vanishes_on_tick_its_source_dies() {
    let mut app = field_app();
    let Fields { power, .. } = fields(&app);
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    utils::run_ticks(&mut app, 1);
    assert!(utils::covered_by(&app, power, 12, 10, 0));

    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 1);

    assert!(!utils::covered_by(&app, power, 12, 10, 0));
    assert!(!utils::covered_by(&app, power, 10, 10, 0));
}

#[test]
fn creep_recedes_from_edge_inward_after_its_source_dies() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let hive = utils::place(&mut app, "hive", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    assert!(utils::covered_by(&app, creep, 15, 10, 0));

    utils::deplete(&mut app, hive);
    utils::run_ticks(&mut app, 2);
    assert!(
        !utils::covered_by(&app, creep, 15, 10, 0),
        "outer ring gone first"
    );
    assert!(
        utils::covered_by(&app, creep, 12, 10, 0),
        "interior still stands"
    );

    utils::run_ticks(&mut app, 12);
    let grid = app.world().resource::<FieldGrid>();
    assert!(
        grid.cells(creep).all(|(_, mask)| mask.is_empty()),
        "nothing sustains it, so all of it recedes"
    );
}

#[test]
fn rising_source_projects_only_what_it_declares() {
    let mut app = field_app();
    let Fields { creep, power } = fields(&app);
    let builder = utils::create_owned(&mut app, "worker", 12, 13, 0).1;
    let electrician = utils::create_owned(&mut app, "worker", 20, 13, 0).1;
    build(&mut app, builder, "nest", 12, 10);
    build(&mut app, electrician, "pylon", 20, 10);
    // Long enough to raise both sites, far too short to finish either.
    utils::run_ticks(&mut app, utils::APPLY + 4);
    assert_eq!(utils::count_of_type(app.world_mut(), "nest"), 1);

    assert!(
        utils::covered_by(&app, creep, 13, 10, 0),
        "the nest shows its patch"
    );
    assert!(
        !utils::covered_by(&app, creep, 14, 10, 0),
        "and does not grow yet"
    );
    assert!(
        !utils::covered_by(&app, power, 21, 10, 0),
        "the pylon projects nothing"
    );
}

#[test]
fn placement_under_lifted_field_effect_keeps_its_share() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        // Half its health off creep, whole on it, the pool keeping its share.
        registry.register(
            building("shrub", 1, 6).with_field_effects([FieldEffect::new(
                creep,
                Relations::EVERY,
                Coverage::Any,
                Vec::new(),
                vec![EntityEffect::Modifiers(EntityModifiers::PoolMaximums {
                    modifiers: vec![modifier(
                        EntityStatId::MAX_HEALTH,
                        ModifierOp::PercentAdd,
                        "-0.5",
                    )],
                    pool_shift: PoolShift::Share,
                })],
                None,
            )]),
        );
    }
    let mut data = MapData::new("garden", Projection::Isometric, 16, 16, "land");
    data.add_player_slot((5, 5));
    for (type_name, cell) in [("nest", (5, 5)), ("shrub", (7, 5))] {
        data.add_placement(Placement {
            type_name: type_name.to_string(),
            cell,
            owner: Some(0),
            amount: None,
            pools: Vec::new(),
        });
    }
    map::instantiate_map(app.world_mut(), &data);

    // Placed before any field is computed, the shrub starts full at 50 of 50;
    // the creep covers it on the first tick and lifts the half, and the pool
    // keeps its share: 100 of 100.
    let shrub = app
        .world()
        .resource::<EntityIndex>()
        .alive_entries()
        .into_iter()
        .map(|(_, entity)| entity)
        .find(|&entity| entity_def::type_name(app.world(), entity) == "shrub")
        .expect("the shrub is placed");
    assert_eq!(utils::health_as_u32(&app, shrub), 50);
    utils::run_ticks(&mut app, 1);
    assert!(utils::covered_by(&app, creep, 7, 5, 0));
    assert_eq!(utils::health_as_u32(&app, shrub), 100);
}

#[test]
fn field_stops_at_terrain_it_does_not_name() {
    let mut app = field_app();
    let Fields { power, .. } = fields(&app);
    app.world_mut()
        .resource_mut::<ContentRegistry>()
        .register_terrain("water");
    let mut data = MapData::new("walled", Projection::Isometric, 16, 16, "land");
    for y in 0..16 {
        data.set_terrain((12, y), "water");
    }
    map::instantiate_map(app.world_mut(), &data);
    utils::create_owned(&mut app, "pylon", 10, 8, 0);

    utils::run_ticks(&mut app, 1);

    assert!(utils::covered_by(&app, power, 11, 8, 0));
    assert!(
        !utils::covered_by(&app, power, 12, 8, 0),
        "water never carries it"
    );
    assert!(!utils::covered_by(&app, power, 13, 8, 0), "nor is it leapt");
}

#[test]
fn field_on_any_terrain_crosses_every_terrain() {
    let mut app = field_app();
    let beam = {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        registry.register_terrain("water");
        let beam = registry.register_field(
            "beam",
            FieldDef::new(
                Terrains::Any,
                utils::GROUND.into(),
                FieldDecay::Instant,
                None,
                None,
                Detection::Blind,
            ),
        );
        registry.register(
            building("lamp", 1, 8).with_field_sources([FieldSourceDef::new(
                beam,
                Area::Around(Quantity::from(3)),
                FieldGrowth::Instant,
                Emission::Nothing,
                Emission::Nothing,
            )]),
        );
        beam
    };
    let mut data = MapData::new("walled", Projection::Isometric, 16, 16, "land");
    for y in 0..16 {
        data.set_terrain((12, y), "water");
    }
    map::instantiate_map(app.world_mut(), &data);
    utils::create_owned(&mut app, "lamp", 10, 8, 0);

    utils::run_ticks(&mut app, 1);

    // The same column that stops power carries a field on any terrain, over
    // the water and to the far bank.
    assert!(utils::covered_by(&app, beam, 12, 8, 0), "over the water");
    assert!(utils::covered_by(&app, beam, 13, 8, 0), "and past it");
}

//
// ─── Placement ────────────────────────────────────────────────────────────────
//

#[test]
fn placement_rules_read_coverage_and_relations() {
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    utils::create_owned(&mut app, "pylon", 20, 10, 0);
    utils::run_ticks(&mut app, 1);

    assert!(allows(&app, 0, "spore", 13, 10), "on creep");
    assert!(!allows(&app, 0, "spore", 16, 10), "off creep");
    assert!(allows(&app, 1, "spore", 13, 10), "anyone's creep will do");
    assert!(!allows(&app, 0, "bunker", 13, 10), "forbidden on creep");
    assert!(allows(&app, 0, "bunker", 16, 10));
    assert!(
        allows(&app, 0, "spire", 14, 10),
        "whole footprint within reach"
    );
    assert!(
        !allows(&app, 0, "spire", 15, 10),
        "one footprint cell short"
    );
    assert!(
        allows(&app, 0, "gateway", 23, 10),
        "one cell powered is enough for a rule asking for any"
    );
    assert!(!allows(&app, 0, "gateway", 24, 10));
    assert!(
        !allows(&app, 1, "gateway", 21, 10),
        "another's power does not count"
    );
}

#[test]
fn build_command_raises_site_only_where_fields_allow() {
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    let worker = utils::create_owned(&mut app, "worker", 14, 14, 0).1;

    build(&mut app, worker, "spore", 20, 20);
    utils::run_ticks(&mut app, utils::APPLY + 30);
    assert_eq!(
        utils::count_of_type(app.world_mut(), "spore"),
        0,
        "off creep"
    );

    build(&mut app, worker, "spore", 13, 12);
    utils::run_ticks(&mut app, utils::APPLY + 30);
    assert_eq!(
        utils::count_of_type(app.world_mut(), "spore"),
        1,
        "on creep"
    );
}

#[test]
fn fizzled_interim_change_returns_to_origin_even_off_its_field() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let hive = utils::place(&mut app, "hive", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    let (spore, spore_id) = utils::create_owned(&mut app, "spore", 13, 10, 0);
    // Standing where the tower's footprint would spread, so the landing is
    // refused when the change runs out.
    utils::create_owned(&mut app, "zergling", 12, 9, 1);

    utils::select(&mut app, spore_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Morph {
            type_name: "tower".into(),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert_eq!(utils::count_of_type(app.world_mut(), "pupa"), 1);

    // The hive dies while the pupa waits, and the creep under it recedes:
    // the spore could no longer be placed here. The refused landing still
    // returns to it.
    utils::deplete(&mut app, hive);
    utils::run_ticks(&mut app, 12);
    assert!(!covered_by_anyone(&app, creep, 13, 10), "creep is gone");
    assert_eq!(utils::count_of_type(app.world_mut(), "tower"), 0);
    assert_eq!(utils::count_of_type(app.world_mut(), "pupa"), 0);
    assert_eq!(utils::count_of_type(app.world_mut(), "spore"), 1);
    assert!(utils::order_queue_is_empty(app.world_mut(), spore));
}

#[test]
fn morph_landing_on_forbidden_field_fizzles() {
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    let (_, on_creep) = utils::create_owned(&mut app, "lander", 13, 10, 0);
    let (_, off_creep) = utils::create_owned(&mut app, "lander", 20, 20, 0);
    utils::run_ticks(&mut app, 1);

    for lander in [on_creep, off_creep] {
        utils::select(&mut app, lander);
        utils::push_command(
            &mut app,
            PlayerCommand::Morph {
                type_name: "bunker".into(),
                flush: true,
            },
        );
        utils::run_ticks(&mut app, utils::APPLY + 2);
    }

    assert_eq!(utils::count_of_type(app.world_mut(), "lander"), 1);
    assert_eq!(utils::count_of_type(app.world_mut(), "bunker"), 1);
    assert_eq!(utils::owned_of_type(app.world_mut(), "bunker", 0).len(), 1);
    let bunker = utils::single_owned_of_type(app.world_mut(), "bunker", 0);
    assert_eq!(utils::anchor_of(app.world(), bunker), CellPos::new(20, 20));
}

#[test]
fn trained_unit_lands_only_where_its_placement_rules_admit() {
    // A den at (17, 10) stands just off the creep a hive at (10, 10) spreads
    // four cells out, to (15, 10). The creeper it trains stands only on creep:
    // the first ring, (16, 9) to (18, 11), is bare, and the second ring's
    // creep cell nearest the den's middle, (15, 10), takes it.
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    let den = utils::place(&mut app, "den", 17, 10, 0);
    let den_id = entity_def::simulation_id(app.world(), den);
    utils::run_ticks(&mut app, 1);
    utils::push_command(
        &mut app,
        PlayerCommand::TrainEntity {
            trainer: den_id,
            type_name: "creeper".into(),
        },
    );
    utils::run_ticks(&mut app, 10);

    let creepers = utils::owned_of_type(app.world_mut(), "creeper", 0);
    assert_eq!(
        creepers
            .into_iter()
            .map(|creeper| utils::anchor_of(app.world(), creeper))
            .collect::<Vec<_>>(),
        vec![CellPos::new(15, 10)]
    );
}

//
// ─── Effects ──────────────────────────────────────────────────────────────────
//

#[test]
fn inside_effect_folds_into_stats_where_entity_stands() {
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    let on_creep = utils::create_owned(&mut app, "zergling", 13, 10, 1).0;
    let off_creep = utils::create_owned(&mut app, "zergling", 20, 20, 1).0;

    utils::run_ticks(&mut app, 1);

    assert_eq!(utils::effective_speed(&app, on_creep), FixedU64::ONE);
    assert_eq!(utils::effective_speed(&app, off_creep), utils::fixed("0.5"));
}

#[test]
fn one_entry_applies_each_side_where_entity_stands() {
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    let on_creep = utils::create_owned(&mut app, "skimmer", 13, 10, 1).0;
    let off_creep = utils::create_owned(&mut app, "skimmer", 20, 20, 1).0;

    utils::run_ticks(&mut app, 1);

    // 0.5 × (1 + 1) = 1 inside; 0.5 × (1 − 0.5) = 0.25 outside.
    assert_eq!(utils::effective_speed(&app, on_creep), FixedU64::ONE);
    assert_eq!(
        utils::effective_speed(&app, off_creep),
        utils::fixed("0.25")
    );
}

#[test]
fn hidden_body_takes_no_field_effects() {
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    let zergling = utils::create_owned(&mut app, "zergling", 13, 10, 1).0;
    spawn::hide_entity(app.world_mut(), zergling, Inside::Nothing);

    // On creep, but hidden: the base 0.5, not 0.5 × 2.
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::effective_speed(&app, zergling), utils::fixed("0.5"));
}

#[test]
fn hidden_body_takes_no_outside_effect_either() {
    let mut app = field_app();
    let probe = utils::create_owned(&mut app, "probe", 20, 20, 0).0;
    utils::run_ticks(&mut app, 1);
    // Off its owner's power, the probe stands frozen.
    assert_eq!(
        entity_def::operation(app.world(), probe),
        Operation::Disabled(Outage::Field)
    );

    // Hidden, it stands on no side of any field: the outside effect that froze
    // it no longer applies either.
    spawn::hide_entity(app.world_mut(), probe, Inside::Nothing);
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        entity_def::operation(app.world(), probe),
        Operation::Operating
    );
}

#[test]
fn own_field_modifier_ignores_rival_power() {
    let mut app = field_app();
    let acolyte = utils::create_owned(&mut app, "acolyte", 12, 10, 0).0;
    let rival_pylon = utils::create_owned(&mut app, "pylon", 10, 10, 1).0;
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        utils::effective_speed(&app, acolyte),
        utils::fixed("0.5"),
        "a rival's power is not its own"
    );

    utils::deplete(&mut app, rival_pylon);
    utils::create_owned(&mut app, "pylon", 10, 12, 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::effective_speed(&app, acolyte), FixedU64::ONE);
}

#[test]
fn checksum_ignores_field_coverage() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (_, overlord) = utils::create_owned(&mut app, "overlord", 20, 20, 0);
    utils::run_ticks(&mut app, 1);
    let before = checksum::state_checksum(app.world());

    utils::cast_at(&mut app, overlord, "spew", 24, 24);
    utils::run_ticks(&mut app, utils::APPLY + 1);

    assert!(
        utils::covered_by(&app, creep, 24, 24, 0),
        "the patch landed"
    );
    assert_eq!(checksum::state_checksum(app.world()), before);
}

#[test]
fn outside_effect_drains_health_each_tick() {
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    let sheltered = utils::create_owned(&mut app, "larva", 13, 10, 0).0;
    let exposed = utils::create_owned(&mut app, "larva", 20, 20, 0).0;

    utils::run_ticks(&mut app, 3);

    assert_eq!(utils::health_as_u32(&app, sheltered), 20);
    assert_eq!(utils::health_as_u32(&app, exposed), 17);
}

#[test]
fn effect_held_while_risen_spares_rising_entity() {
    let mut app = field_app();
    let rising = utils::create_crewed_rising(&mut app, "burrow", 20, 20, 0).0;
    let risen = utils::create_owned(&mut app, "burrow", 22, 22, 0).0;

    // Off the creep, one a tick for three ticks on the risen burrow alone.
    utils::run_ticks(&mut app, 3);
    assert_eq!(utils::health_as_u32(&app, rising), 20);
    assert_eq!(utils::health_as_u32(&app, risen), 17);
}

#[test]
fn landing_carries_pool_interim_lacked_under_origin_field_effects() {
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    let grub = utils::create_owned(&mut app, "glow_grub", 13, 10, 0).0;
    utils::run_ticks(&mut app, 1);
    // On creep: 40 + 40 = 80, then drained to 60.
    pools::drain(
        app.world_mut(),
        grub,
        PoolId::ENERGY,
        FixedU64::from_num(20),
    );

    // The creep's +40 is the grub's form's own: it does not leave while the
    // pupa is worn, so the 60 stands under 80 and lands by share on the
    // moth's 100: 60 × 100 / 80 = 75.
    utils::order_morph(&mut app, grub, "glow_moth");
    utils::run_ticks(&mut app, 11);
    assert_eq!(entity_def::type_name(app.world(), grub), "glow_moth");
    assert_eq!(utils::energy_as_u32(&app, grub), 75);
}

#[test]
fn landing_replays_pool_interim_lacked_before_any_pool_settles() {
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    let sporeling = utils::create_owned(&mut app, "sporeling", 13, 10, 0).0;
    utils::run_ticks(&mut app, 1);
    pools::drain(
        app.world_mut(),
        sporeling,
        PoolId::ENERGY,
        FixedU64::from_num(10),
    );
    // 30 of 40 energy recorded; the pod enters full at 200 and is wounded
    // to 110.
    utils::order_morph(&mut app, sporeling, "spore_moth");
    utils::run_ticks(&mut app, 1);
    utils::wound(&mut app, sporeling, "90");

    // Landing on creep, the 110 health holds the moth's +40 as the landing
    // finds it, so that part is the moth's own and is traded out of the
    // replay: 30 stands under the sporeling's 40, and lands by share on
    // 100 + 40 = 140: 30 × 140 / 40 = 105. The health lands at 110 × 100 /
    // 200 = 55, under the line, and the +40 leaves by difference:
    // 105 − 40 = 65 of 100.
    utils::run_ticks(&mut app, 10);
    assert_eq!(entity_def::type_name(app.world(), sporeling), "spore_moth");
    assert_eq!(utils::health_as_u32(&app, sporeling), 55);
    assert_eq!(utils::energy_as_u32(&app, sporeling), 65);
}

#[test]
fn landing_judges_trades_before_its_first_fold_moves_pools() {
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    let sporeling = utils::create_owned(&mut app, "sporeling", 13, 10, 0).0;
    utils::run_ticks(&mut app, 1);
    pools::drain(
        app.world_mut(),
        sporeling,
        PoolId::ENERGY,
        FixedU64::from_num(10),
    );
    // 30 of 40 energy recorded; the pod enters full at 200 and is wounded
    // to 50.
    utils::order_morph(&mut app, sporeling, "spore_wing");
    utils::run_ticks(&mut app, 1);
    utils::wound(&mut app, sporeling, "150");

    // The landing finds 50 health, so the +40 energy does not hold, as its
    // first fold judges; that fold then doubles the health maximum by share
    // (50 × 200 / 100 = 100). The trade is judged on the 50 too: no +40 to
    // trade out, and the 30 under 40 lands by share on 100: 75. The health
    // lands by share from 50 of 200: 50 of 200.
    utils::run_ticks(&mut app, 10);
    assert_eq!(entity_def::type_name(app.world(), sporeling), "spore_wing");
    assert_eq!(utils::health_as_u32(&app, sporeling), 50);
    assert_eq!(utils::energy_as_u32(&app, sporeling), 75);
}

#[test]
fn withering_off_field_kills_what_runs_dry() {
    let mut app = field_app();
    utils::place(&mut app, "hive", 10, 10, 0);
    let exposed = utils::create_owned(&mut app, "larva", 20, 20, 0).0;
    utils::record_announcements(&mut app);

    // Twenty health, one a tick off the creep: the nineteenth tick leaves one
    // and the twentieth empties the pool.
    utils::run_ticks(&mut app, 19);
    assert_eq!(utils::health_as_u32(&app, exposed), 1);
    utils::run_ticks(&mut app, 1);
    assert!(
        app.world()
            .resource::<utils::Announced>()
            .0
            .iter()
            .any(|event| matches!(
                event,
                SimulationEvent::EntityDied {
                    cause: DeathCause::Decayed,
                    ..
                }
            )),
        "a pool drained dry dies with nobody to blame"
    );
    utils::run_ticks(&mut app, 3);
    utils::assert_despawned(app.world_mut(), exposed);
}

#[test]
fn train_queued_on_unpowered_trainer_is_not_started_until_powered() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let (gateway, gateway_id) = utils::create_owned(&mut app, "gateway", 12, 10, 0);
    utils::run_ticks(&mut app, 1);
    utils::deplete(&mut app, pylon);

    utils::push_command(
        &mut app,
        PlayerCommand::TrainEntity {
            trainer: gateway_id,
            type_name: "zealot".into(),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    // Held means untouched: the entry waits unstarted, nothing prepared.
    assert_eq!(utils::train_queue_len(app.world(), gateway), 1);
    assert!(app.world().get::<TrainComponent>(gateway).is_none());

    // Powered, it starts: one tick of the four the zealot takes, then done.
    utils::create_owned(&mut app, "pylon", 10, 12, 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(training_progress(&app, gateway), 1);
    utils::run_ticks(&mut app, 3);
    assert_eq!(utils::count_of_type(app.world_mut(), "zealot"), 1);
}

#[test]
fn disabled_trainer_queues_commands_and_holds_queue_until_powered_again() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let (gateway, gateway_id) = utils::create_owned(&mut app, "gateway", 12, 10, 0);
    utils::run_ticks(&mut app, 1);

    utils::push_command(
        &mut app,
        PlayerCommand::TrainEntity {
            trainer: gateway_id,
            type_name: "zealot".into(),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert_eq!(utils::train_queue_len(app.world(), gateway), 1);
    // Two ticks of the four the zealot takes: the tick the command landed and
    // the one after.
    assert_eq!(training_progress(&app, gateway), 2);

    // Unpowered mid-training: the entry neither advances nor is lost, and its
    // progress stands where it was.
    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 20);
    assert_eq!(utils::count_of_type(app.world_mut(), "zealot"), 0);
    assert_eq!(utils::train_queue_len(app.world(), gateway), 1);
    assert_eq!(training_progress(&app, gateway), 2);

    // Unpowered, a new command still queues and waits with the first.
    utils::push_command(
        &mut app,
        PlayerCommand::TrainEntity {
            trainer: gateway_id,
            type_name: "zealot".into(),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert_eq!(utils::train_queue_len(app.world(), gateway), 2);
    assert_eq!(utils::count_of_type(app.world_mut(), "zealot"), 0);

    // Powered again, the held entry finishes in the two ticks it had left,
    // not four from scratch, and the second follows four ticks later.
    utils::create_owned(&mut app, "pylon", 10, 12, 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::count_of_type(app.world_mut(), "zealot"), 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::count_of_type(app.world_mut(), "zealot"), 1);
    utils::run_ticks(&mut app, 4);
    assert_eq!(utils::count_of_type(app.world_mut(), "zealot"), 2);
}

#[test]
fn buff_disabled_trainer_queues_command_and_holds_it() {
    let mut app = field_app();
    utils::create_owned(&mut app, "pylon", 10, 10, 0);
    let (gateway, gateway_id) = utils::create_owned(&mut app, "gateway", 12, 10, 0);
    utils::disable_for(&mut app, gateway, 12);
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        entity_def::operation(app.world(), gateway),
        Operation::Disabled(Outage::Buff)
    );

    // A buff outage is a field outage to the trainer: the command queues and
    // waits, nothing trains, and the work starts when the daze runs out —
    // twelve ticks after the tick it was applied in, then four of training.
    utils::push_command(
        &mut app,
        PlayerCommand::TrainEntity {
            trainer: gateway_id,
            type_name: "zealot".into(),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert_eq!(utils::train_queue_len(app.world(), gateway), 1);
    assert_eq!(utils::count_of_type(app.world_mut(), "zealot"), 0);
    utils::run_ticks(&mut app, 7);
    assert_eq!(
        entity_def::operation(app.world(), gateway),
        Operation::Disabled(Outage::Buff)
    );
    assert_eq!(utils::count_of_type(app.world_mut(), "zealot"), 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        entity_def::operation(app.world(), gateway),
        Operation::Operating
    );
    utils::run_ticks(&mut app, 4);
    assert_eq!(utils::count_of_type(app.world_mut(), "zealot"), 1);
}

#[test]
fn disabled_source_halts_its_field_when_declared() {
    let mut app = field_app();
    let (relay, _) = utils::create_owned(&mut app, "relay", 13, 10, 0);
    utils::run_ticks(&mut app, 1);
    let (gateway, _) = utils::create_owned(&mut app, "gateway", 15, 10, 0);
    utils::run_ticks(&mut app, 1);
    let Fields { power, .. } = fields(&app);
    assert!(utils::covered_by(&app, power, 15, 10, 0));
    assert_eq!(
        entity_def::operation(app.world(), gateway),
        Operation::Operating
    );

    // A rival hive's creep reaches under the relay: switched off, its power
    // goes at once, and the gateway stands disabled in turn.
    utils::place(&mut app, "hive", 10, 10, 1);
    utils::run_ticks(&mut app, 3);
    assert_eq!(
        entity_def::operation(app.world(), relay),
        Operation::Disabled(Outage::Field)
    );
    assert!(!utils::covered_by(&app, power, 15, 10, 0));
    assert_eq!(
        entity_def::operation(app.world(), gateway),
        Operation::Disabled(Outage::Field)
    );
}

#[test]
fn partly_covered_footprint_stands_on_one_side_of_entry() {
    let mut app = field_app();
    // The kiln spans the powered column x = 13 and the unpowered x = 14;
    // the pyre, the unpowered x = 6 and the powered x = 7.
    utils::place(&mut app, "pylon", 10, 10, 0);
    let kiln = utils::place(&mut app, "kiln", 13, 10, 0);
    let pyre = utils::place(&mut app, "pyre", 6, 10, 0);
    utils::run_ticks(&mut app, 3);
    let Fields { power, .. } = fields(&app);
    assert!(utils::covered_by(&app, power, 13, 10, 0));
    assert!(!utils::covered_by(&app, power, 14, 10, 0));
    assert!(!utils::covered_by(&app, power, 6, 10, 0));
    assert!(utils::covered_by(&app, power, 7, 10, 0));

    // The kiln is inside where any cell is powered: it mends and does not
    // waste.
    assert_eq!(
        entity_def::effective_stat(app.world(), kiln, EntityStatId::HEALTH_REGEN),
        Some(FixedU64::ONE)
    );
    assert_eq!(
        entity_def::effective_stat(app.world(), kiln, EntityStatId::HEALTH_DRAIN),
        Some(FixedU64::ZERO)
    );
    // The pyre is inside only where every cell is, so it stands outside:
    // it wastes and does not mend.
    assert_eq!(
        entity_def::effective_stat(app.world(), pyre, EntityStatId::HEALTH_REGEN),
        Some(FixedU64::ZERO)
    );
    assert_eq!(
        entity_def::effective_stat(app.world(), pyre, EntityStatId::HEALTH_DRAIN),
        Some(FixedU64::ONE)
    );
}

#[test]
fn form_field_effects_are_judged_on_that_form_footprint() {
    let mut app = field_app();
    // A pylon at (3, 9) powers three cells around itself, up to the column
    // x = 6. The kiln's 2×2 on (6..7, 9..10) spans the powered column x = 6
    // and the unpowered x = 7. A one-cell ember with its middle where the
    // kiln's is, (7, 10), lies halfway between four cells and takes the one
    // nearest the kiln's anchor: (6, 9), powered — not (7, 10), which a half
    // rounded up would give.
    utils::place(&mut app, "pylon", 3, 9, 0);
    let kiln = utils::place(&mut app, "kiln", 6, 9, 0);
    utils::run_ticks(&mut app, 3);

    let world = app.world();
    let ember = world
        .resource::<ContentRegistry>()
        .entity("ember")
        .expect("the ember is registered");
    assert_eq!(
        fields::entity_modifiers_of(world, kiln, ember),
        vec![EntityModifiers::Stats(vec![modifier(
            EntityStatId::HEALTH_REGEN,
            ModifierOp::FlatAdd,
            "1"
        )])]
    );
}

#[test]
fn coverage_decides_what_partly_powered_footprint_answers() {
    let mut app = field_app();
    // A pylon at (10, 10) powers three cells around itself, so the columns
    // x = 7 and x = 13 are powered and x = 6 and x = 14 are not. Each
    // building spans a powered and an unpowered column: two of its four
    // cells are powered and two are not.
    utils::place(&mut app, "pylon", 10, 10, 0);
    let forge = utils::place(&mut app, "forge", 13, 10, 0);
    let chapel = utils::place(&mut app, "chapel", 6, 10, 0);
    utils::run_ticks(&mut app, 3);
    let Fields { power, .. } = fields(&app);
    assert!(utils::covered_by(&app, power, 13, 10, 0));
    assert!(!utils::covered_by(&app, power, 14, 10, 0));
    assert!(!utils::covered_by(&app, power, 6, 10, 0));
    assert!(utils::covered_by(&app, power, 7, 10, 0));

    // The forge stands inside power where ANY cell is powered, and two of
    // its cells are, so it runs.
    assert_eq!(
        entity_def::operation(app.world(), forge),
        Operation::Operating
    );
    // The chapel stands inside only where EVERY cell is powered, and two of
    // its cells are not, so it idles.
    assert_eq!(
        entity_def::operation(app.world(), chapel),
        Operation::Disabled(Outage::Field)
    );
}

#[test]
fn disabled_source_holds_declared_patch() {
    let mut app = field_app();
    let (lantern, _) = utils::create_owned(&mut app, "lantern", 13, 10, 0);
    utils::run_ticks(&mut app, 2);
    let Fields { power, .. } = fields(&app);
    assert!(utils::covered_by(&app, power, 16, 10, 0));

    // Switched off by the rival's creep, the lantern holds one cell of power
    // around itself and no more: (14, 10) is a cell out, (15, 10) two.
    utils::place(&mut app, "hive", 10, 10, 1);
    utils::run_ticks(&mut app, 3);
    assert_eq!(
        entity_def::operation(app.world(), lantern),
        Operation::Disabled(Outage::Field)
    );
    assert!(utils::covered_by(&app, power, 14, 10, 0));
    assert!(!utils::covered_by(&app, power, 15, 10, 0));
}

#[test]
fn disabled_source_keeps_projecting_when_declared() {
    let mut app = field_app();
    let (beacon, _) = utils::create_owned(&mut app, "beacon", 13, 10, 0);
    utils::run_ticks(&mut app, 2);
    let Fields { creep, .. } = fields(&app);
    assert!(utils::covered_by(&app, creep, 16, 10, 0));

    // The rival's creep switches the beacon off, but its own creep is
    // declared to project on regardless.
    utils::place(&mut app, "hive", 10, 10, 1);
    utils::run_ticks(&mut app, 3);
    assert_eq!(
        entity_def::operation(app.world(), beacon),
        Operation::Disabled(Outage::Field)
    );
    assert!(utils::covered_by(&app, creep, 16, 10, 0));
}

#[test]
fn disabled_cannon_does_not_fire() {
    let mut app = field_app();
    utils::create_owned(&mut app, "cannon", 12, 10, 0);
    let dummy = utils::create_owned(&mut app, "dummy", 14, 10, 1).0;

    utils::run_ticks(&mut app, 20);
    assert_eq!(
        utils::health_as_u32(&app, dummy),
        100,
        "unpowered, it holds fire"
    );

    utils::create_owned(&mut app, "pylon", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    // Two-tick volleys of 10, the first landing a tick after acquisition:
    // nine hits in twenty ticks.
    assert_eq!(utils::health_as_u32(&app, dummy), 10, "powered, it fights");
}

#[test]
fn disabled_prerequisite_still_satisfies_requirements() {
    let mut app = field_app();
    utils::create_owned(&mut app, "gateway", 12, 10, 0);
    utils::run_ticks(&mut app, 1);

    assert!(requirements::met(
        app.world(),
        0,
        None,
        &[Requirement::EntityType("gateway".to_string())],
    ));
}

//
// ─── Gates ──────────────────────────────────────────────────────────────────
//

#[test]
fn disabled_cannon_refuses_attack_command() {
    let mut app = field_app();
    let (cannon, cannon_id) = utils::create_owned(&mut app, "cannon", 12, 10, 0);
    let (dummy, dummy_id) = utils::create_owned(&mut app, "dummy", 14, 10, 1);
    utils::run_ticks(&mut app, 1);

    utils::attack(&mut app, cannon_id, dummy_id);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(
        utils::order_queue_is_empty(app.world_mut(), cannon),
        "unpowered, the order is refused"
    );

    utils::create_owned(&mut app, "pylon", 10, 10, 0);
    utils::attack(&mut app, cannon_id, dummy_id);
    utils::run_ticks(&mut app, utils::APPLY + 8);
    // Five two-tick volleys of 10 land in the eight ticks after the command
    // takes effect.
    assert_eq!(
        utils::health_as_u32(&app, dummy),
        50,
        "powered, it takes the order"
    );
}

#[test]
fn attacking_cannon_losing_power_drops_its_target_in_one_tick() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let (cannon, cannon_id) = utils::create_owned(&mut app, "cannon", 12, 10, 0);
    let (dummy, dummy_id) = utils::create_owned(&mut app, "dummy", 14, 10, 1);
    utils::run_ticks(&mut app, 1);
    utils::attack(&mut app, cannon_id, dummy_id);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(!utils::order_queue_is_empty(app.world_mut(), cannon));

    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 1);

    assert!(
        utils::order_queue_is_empty(app.world_mut(), cannon),
        "the attack is canceled the tick power goes"
    );
    let health = utils::health(&app, dummy);
    utils::run_ticks(&mut app, 20);
    assert_eq!(
        utils::health(&app, dummy),
        health,
        "and nothing fires after"
    );
}

#[test]
fn disabled_gateway_refuses_morph_command() {
    let mut app = field_app();
    let (gateway, gateway_id) = utils::create_owned(&mut app, "gateway", 12, 10, 0);
    utils::run_ticks(&mut app, 1);

    utils::select(&mut app, gateway_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Morph {
            type_name: "warp_gate".into(),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 12);

    assert!(utils::order_queue_is_empty(app.world_mut(), gateway));
    assert_eq!(utils::count_of_type(app.world_mut(), "warp_gate"), 0);
}

#[test]
fn morphing_gateway_losing_power_still_lands() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let (gateway, gateway_id) = utils::create_owned(&mut app, "gateway", 12, 10, 0);
    utils::run_ticks(&mut app, 1);
    utils::select(&mut app, gateway_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Morph {
            type_name: "warp_gate".into(),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert!(!utils::order_queue_is_empty(app.world_mut(), gateway));

    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 12);

    assert_eq!(utils::count_of_type(app.world_mut(), "warp_gate"), 1);
}

#[test]
fn disabled_changing_gateway_refuses_training() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let (gateway, gateway_id) = utils::create_owned(&mut app, "gateway", 12, 10, 0);
    utils::run_ticks(&mut app, 1);
    utils::select(&mut app, gateway_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Morph {
            type_name: "warp_gate".into(),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 2);
    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 1);

    // Switched off and changing form: the change is what makes it busy, so
    // the training a switched-off gateway would otherwise queue is refused.
    utils::push_command(
        &mut app,
        PlayerCommand::TrainEntity {
            trainer: gateway_id,
            type_name: "zealot".into(),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert_eq!(utils::train_queue_len(app.world(), gateway), 0);
}

#[test]
fn change_under_way_lands_while_queued_change_is_swept() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let (gateway, gateway_id) = utils::create_owned(&mut app, "gateway", 12, 10, 0);
    utils::run_ticks(&mut app, 1);
    utils::select(&mut app, gateway_id);
    for flush in [true, false] {
        utils::push_command(
            &mut app,
            PlayerCommand::Morph {
                type_name: "warp_gate".into(),
                flush,
            },
        );
    }
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert_eq!(entity_def::orders(app.world(), gateway).len(), 2);

    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 1);
    assert_matches!(
        entity_def::orders(app.world(), gateway).as_slice(),
        [Order::Morph { .. }],
        "the queued change is swept and leaves the one under way alone"
    );

    utils::run_ticks(&mut app, 12);
    assert_eq!(utils::count_of_type(app.world_mut(), "warp_gate"), 1);
}

#[test]
fn disabled_probe_refuses_move_command() {
    let mut app = field_app();
    let (probe, probe_id) = utils::create_owned(&mut app, "probe", 20, 20, 0);
    utils::run_ticks(&mut app, 1);

    utils::select(&mut app, probe_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(24, 20),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 4);

    assert!(utils::order_queue_is_empty(app.world_mut(), probe));
    assert_eq!(utils::anchor_of(app.world(), probe), CellPos::new(20, 20));
}

#[test]
fn probe_losing_power_drops_queued_moves_in_one_tick() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let (probe, probe_id) = utils::create_owned(&mut app, "probe", 8, 10, 0);
    utils::run_ticks(&mut app, 1);
    utils::select(&mut app, probe_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(12, 10),
            flush: true,
        },
    );
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(12, 11),
            flush: false,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(!utils::order_queue_is_empty(app.world_mut(), probe));

    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 1);

    assert!(
        utils::order_queue_is_empty(app.world_mut(), probe),
        "both walks are canceled together"
    );
}

#[test]
fn building_probe_losing_power_finishes_its_site() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let probe_id = utils::create_owned(&mut app, "probe", 11, 10, 0).1;
    utils::run_ticks(&mut app, 1);
    build(&mut app, probe_id, "gateway", 12, 11);
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert_eq!(utils::count_of_type(app.world_mut(), "gateway"), 1);
    assert!(
        !requirements::met(
            app.world(),
            0,
            None,
            &[Requirement::EntityType("gateway".to_string())],
        ),
        "the site is still rising"
    );

    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 6);

    assert!(
        requirements::met(
            app.world(),
            0,
            None,
            &[Requirement::EntityType("gateway".to_string())],
        ),
        "the frozen probe raised it to the end"
    );
}

#[test]
fn build_under_way_completes_while_queued_build_is_swept() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let (probe, probe_id) = utils::create_owned(&mut app, "probe", 11, 10, 0);
    utils::run_ticks(&mut app, 1);
    // A site raised and being worked, with a second build queued behind it.
    build(&mut app, probe_id, "gateway", 12, 11);
    utils::push_command(
        &mut app,
        PlayerCommand::BuildEntity {
            builder: probe_id,
            type_name: "gateway".into(),
            anchor: utils::cell(12, 14),
            flush: false,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert_eq!(utils::count_of_type(app.world_mut(), "gateway"), 1);
    assert_eq!(entity_def::orders(app.world(), probe).len(), 2);

    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 1);
    assert_matches!(
        entity_def::orders(app.world(), probe).as_slice(),
        [Order::Build { .. }],
        "the queued build, with nothing raised, is swept; the one under way stays"
    );

    // The first site finishes and nothing else is raised.
    utils::run_ticks(&mut app, 6);
    assert!(utils::order_queue_is_empty(app.world_mut(), probe));
    assert_eq!(utils::count_of_type(app.world_mut(), "gateway"), 1);
    assert!(requirements::met(
        app.world(),
        0,
        None,
        &[Requirement::EntityType("gateway".to_string())],
    ));
}

#[test]
fn researcher_losing_power_holds_progress_until_powered_again() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let (library, library_id) = utils::create_owned(&mut app, "library", 12, 10, 0);
    let lore = utils::research_id(&app, "lore");
    utils::run_ticks(&mut app, 1);

    utils::push_command(
        &mut app,
        PlayerCommand::StartResearch {
            researcher: library_id,
            research: lore,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    // Two ticks of the ten: the tick the command landed and the one after.
    assert_eq!(research_progress(&app, library), 2);

    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 20);
    assert_eq!(research_progress(&app, library), 2, "held, not lost");
    assert!(
        !app.world()
            .resource::<PlayerResearch>()
            .is_completed(0, lore)
    );

    // Powered again, the eight ticks left finish it.
    utils::create_owned(&mut app, "pylon", 10, 12, 0);
    utils::run_ticks(&mut app, 7);
    assert!(
        !app.world()
            .resource::<PlayerResearch>()
            .is_completed(0, lore)
    );
    utils::run_ticks(&mut app, 1);
    assert!(
        app.world()
            .resource::<PlayerResearch>()
            .is_completed(0, lore)
    );
}

#[test]
fn disabled_hangar_refuses_load_and_unload() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let (hangar, hangar_id) = utils::create_owned(&mut app, "hangar", 12, 10, 0);
    let (_, rider_id) = utils::create_owned(&mut app, "zealot", 10, 12, 0);
    let (_, waiting_id) = utils::create_owned(&mut app, "zealot", 10, 13, 0);
    utils::run_ticks(&mut app, 1);
    utils::select(&mut app, rider_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Board {
            target: hangar_id,
            flush: true,
        },
    );
    utils::run_until_aboard(&mut app, hangar, 1, 40);

    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 1);

    utils::push_command(
        &mut app,
        PlayerCommand::Unload {
            holder: hangar_id,
            at: None,
            flush: true,
        },
    );
    utils::push_command(
        &mut app,
        PlayerCommand::Load {
            holder: hangar_id,
            target: waiting_id,
            flush: false,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(
        utils::order_queue_is_empty(app.world_mut(), hangar),
        "a dark hangar neither opens its door nor fetches anyone"
    );
    assert_eq!(utils::passengers_of(app.world(), hangar).len(), 1);
}

#[test]
fn disabled_battery_gun_stays_idle() {
    let mut app = field_app();
    utils::create_owned(&mut app, "battery", 12, 10, 0);
    let dummy = utils::create_owned(&mut app, "dummy", 14, 10, 1).0;

    utils::run_ticks(&mut app, 20);
    assert_eq!(
        utils::health_as_u32(&app, dummy),
        100,
        "unpowered, the gun is idle"
    );

    utils::create_owned(&mut app, "pylon", 10, 10, 0);
    utils::run_ticks(&mut app, 20);
    // Two-tick volleys of 10, the first landing a tick after acquisition:
    // nine hits in twenty ticks.
    assert_eq!(
        utils::health_as_u32(&app, dummy),
        10,
        "powered, the gun works"
    );
}

#[test]
fn script_view_reads_disabled_structure() {
    let mut app = field_app();
    let gateway_id = utils::create_owned(&mut app, "gateway", 12, 10, 0).1;
    utils::run_ticks(&mut app, 1);
    let gateway_view = |app: &App| {
        ai::game_view(
            app.world(),
            0,
            "conclave",
            AiVision::Omniscient,
            AiDetection::Detectors,
        )
        .my_entities
        .into_iter()
        .find(|entity| entity.id == gateway_id.0)
        .expect("the gateway is the player's")
    };
    assert!(
        gateway_view(&app).disabled,
        "dark, the brain reads it disabled"
    );

    utils::create_owned(&mut app, "pylon", 10, 10, 0);
    utils::run_ticks(&mut app, 1);
    assert!(!gateway_view(&app).disabled, "powered, it does not");
}

#[test]
fn walking_builder_losing_power_gives_up_its_build() {
    let mut app = field_app();
    let pylon = utils::create_owned(&mut app, "pylon", 10, 10, 0).0;
    let (probe, probe_id) = utils::create_owned(&mut app, "probe", 8, 10, 0);
    utils::run_ticks(&mut app, 1);
    build(&mut app, probe_id, "pylon", 20, 10);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(!utils::order_queue_is_empty(app.world_mut(), probe));

    utils::deplete(&mut app, pylon);
    utils::run_ticks(&mut app, 1);

    assert!(
        utils::order_queue_is_empty(app.world_mut(), probe),
        "a build with no site raised is canceled with the walk"
    );
    // The depleted pylon lingers its one dying tick; no site takes its place.
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::count_of_type(app.world_mut(), "pylon"), 0);
}

#[test]
fn cannon_site_neither_fires_nor_takes_attack_orders() {
    let mut app = field_app();
    utils::create_owned(&mut app, "pylon", 10, 10, 0);
    let probe_id = utils::create_owned(&mut app, "probe", 11, 10, 0).1;
    let (dummy, dummy_id) = utils::create_owned(&mut app, "dummy", 14, 12, 1);
    utils::run_ticks(&mut app, 1);
    build(&mut app, probe_id, "cannon", 12, 12);
    utils::run_ticks(&mut app, utils::APPLY + 2);
    let site = utils::single_owned_of_type(app.world_mut(), "cannon", 0);
    let site_id = entity_def::simulation_id(app.world(), site);

    utils::attack(&mut app, site_id, dummy_id);
    utils::run_ticks(&mut app, utils::APPLY + 6);

    assert!(
        utils::order_queue_is_empty(app.world_mut(), site),
        "a site takes no orders"
    );
    assert_eq!(utils::health_as_u32(&app, dummy), 100, "and fires nothing");

    utils::run_ticks(&mut app, 20);
    // Of the 2·APPLY + 28 ticks since the build command, the site took its
    // twenty and acquisition its one; four two-tick volleys of 10 land in
    // the rest.
    assert_eq!(utils::health_as_u32(&app, dummy), 60, "finished, it fights");
}

#[test]
fn probe_mends_disabled_gateway() {
    let mut app = field_app();
    utils::create_owned(&mut app, "pylon", 8, 10, 0);
    let probe_id = utils::create_owned(&mut app, "probe", 10, 10, 0).1;
    let (gateway, gateway_id) = utils::create_owned(&mut app, "gateway", 13, 10, 0);
    utils::run_ticks(&mut app, 1);
    assert_eq!(
        entity_def::operation(app.world(), gateway),
        Operation::Disabled(Outage::Field),
        "the gateway stands past the pylon's reach"
    );
    utils::wound(&mut app, gateway, "40");

    utils::select(&mut app, probe_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Repair {
            target: gateway_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 12);

    assert_eq!(
        utils::health_as_u32(&app, gateway),
        100,
        "dark, it is mended all the same"
    );
}

#[test]
fn probe_sent_to_disabled_crystal_follows_it_instead_of_harvesting() {
    let mut app = field_app();
    utils::create_owned(&mut app, "pylon", 8, 10, 0);
    // The probe has no sight of its own; the cannon keeps the crystal in view.
    utils::create_owned(&mut app, "cannon", 12, 13, 0);
    let (probe, probe_id) = utils::create_owned(&mut app, "probe", 10, 10, 0);
    let (crystal, crystal_id) =
        utils::create_entity(app.world_mut(), "crystal", utils::cell(15, 10), None)
            .expect("the crystal fits");
    app.world_mut()
        .get_mut::<ResourceSourceComponent>(crystal)
        .unwrap()
        .amount = 50;
    utils::run_ticks(&mut app, 1);

    utils::send_to(&mut app, probe_id, crystal_id);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    let orders = entity_def::orders(app.world(), probe);
    assert!(
        orders
            .iter()
            .any(|order| matches!(order, Order::Follow { .. })),
        "a dark crystal yields nothing, so the click falls through to following it"
    );
    assert!(
        !orders
            .iter()
            .any(|order| matches!(order, Order::Harvest { .. })),
        "and no harvest is queued"
    );

    // Powers the crystal and the probe's approach alike.
    utils::create_owned(&mut app, "pylon", 13, 11, 0);
    utils::send_to(&mut app, probe_id, crystal_id);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(
        entity_def::orders(app.world(), probe)
            .iter()
            .any(|order| matches!(order, Order::Harvest { .. })),
        "powered, it is worked"
    );
}

#[test]
fn zealot_refuses_to_board_disabled_hangar() {
    let mut app = field_app();
    let (zealot, zealot_id) = utils::create_owned(&mut app, "zealot", 10, 10, 0);
    let (hangar, hangar_id) = utils::create_owned(&mut app, "hangar", 14, 10, 0);
    utils::run_ticks(&mut app, 1);

    utils::select(&mut app, zealot_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Board {
            target: hangar_id,
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(
        utils::order_queue_is_empty(app.world_mut(), zealot),
        "a dark hangar opens no door"
    );

    utils::create_owned(&mut app, "pylon", 14, 12, 0);
    utils::select(&mut app, zealot_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Board {
            target: hangar_id,
            flush: true,
        },
    );
    utils::run_until_aboard(&mut app, hangar, 1, 40);
}

#[test]
fn walker_disabled_mid_tick_takes_no_further_step() {
    let mut app = field_app();
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        let dazed = registry.register_entity_buff(
            "dazed",
            EntityBuffDef {
                effects: vec![EntityEffect::Disable],
                lasting: Lasting::For(10),
                stack_rule: StackRule::Refresh,
                interrupted_by: Vec::new(),
            },
        );
        let stun = registry.register_skill(
            "stun",
            SkillDef {
                cooldown: 1,
                caster: SkillCaster::Entity {
                    costs: Vec::new(),
                    casting: Casting::Instant,
                    effect: EntityCastEffect::ApplyBuff {
                        buff: dazed,
                        on: Recipient::Standing {
                            whom: Whom {
                                relations: Relations::EVERY,
                                kinds: Kinds::Any,
                            },
                            reach: Reach::Wherever,
                        },
                    },
                },
                requires: Vec::new(),
            },
        );
        registry.register(
            EntityTypeDef::new("stunner")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(20))
                .with_skills([stun]),
        );
        registry
            .register(utils::walker("strider", utils::GROUND_DOMAIN).with_pool(Pool::health(20)));
    }
    // The stunner has the lower id, so its cast lands in the tick's process
    // pass before the walker's turn, after both were prepared.
    let (_, stunner_id) = utils::create_owned(&mut app, "stunner", 2, 2, 0);
    let (walker, walker_id) = utils::create_owned(&mut app, "strider", 5, 5, 0);
    utils::select(&mut app, walker_id);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(5, 15),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 2);
    utils::cast_on(&mut app, stunner_id, "stun", walker_id);

    // The tick the stun lands, the walker takes no step after it.
    let mut before = utils::position_of(app.world(), walker);
    for _ in 0..utils::APPLY + 2 {
        utils::run_ticks(&mut app, 1);
        let after = utils::position_of(app.world(), walker);
        let operation = entity_def::operation(app.world(), walker);
        if matches!(operation, Operation::Disabled(_)) {
            assert_eq!(after, before);
            return;
        }
        before = after;
    }
    panic!("the stun lands within the command delay");
}

//
// ─── Casts ──────────────────────────────────────────────────────────────────
//

#[test]
fn ground_cast_covers_cells_that_then_decay_unsustained() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (_, overlord) = utils::create_owned(&mut app, "overlord", 20, 20, 0);

    utils::cast_at(&mut app, overlord, "spew", 24, 20);
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(utils::covered_by(&app, creep, 24, 20, 0));
    assert!(utils::covered_by(&app, creep, 25, 20, 0));
    assert!(!utils::covered_by(&app, creep, 26, 20, 0));

    utils::run_ticks(&mut app, 6);
    assert!(
        !covered_by_anyone(&app, creep, 24, 20),
        "nothing sustains it"
    );
}

#[test]
fn field_cast_around_caster_covers_from_its_whole_footprint() {
    // The pit covers (10..12, 10..12). Its ooze, around 1 cell, reaches out from
    // that footprint, 1 past each edge: x 12 + 1 = 13 takes creep, 14 does
    // not, and 10 − 1 = 9 takes it, 8 does not.
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let pit = utils::place(&mut app, "ooze_pit", 10, 10, 0);
    let pit_id = entity_def::simulation_id(app.world(), pit);

    utils::cast_self(&mut app, pit_id, "ooze");
    utils::run_ticks(&mut app, utils::APPLY);

    assert!(utils::covered_by(&app, creep, 13, 11, 0));
    assert!(!covered_by_anyone(&app, creep, 14, 11));
    assert!(utils::covered_by(&app, creep, 9, 11, 0));
    assert!(!covered_by_anyone(&app, creep, 8, 11));
}

#[test]
fn reach_zero_ground_cast_asks_ally_off_its_cell() {
    // The seed reaches 0: the seeder must stand on the cell (12, 8) it seeds.
    // An idle allied seeder holds that cell; the seeder asks it off rather
    // than stopping beside it, steps on and seeds.
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let (ally, _) = utils::create_owned(&mut app, "seeder", 12, 8, 0);
    let (seeder, seeder_id) = utils::create_owned(&mut app, "seeder", 8, 8, 0);

    utils::cast_at(&mut app, seeder_id, "seed", 12, 8);
    // It stands on the cell after eleven ticks and seeds after thirteen; the
    // creep, sustained by nothing, decays on the next.
    utils::run_ticks(&mut app, 13);

    assert!(utils::covered_by(&app, creep, 12, 8, 0), "the seed landed");
    assert_eq!(utils::anchor_of(app.world(), seeder), CellPos::new(12, 8));
    // The ally makes way to the nearest cell not behind the seeder's heading
    // east, the first of that ring's ties: one north, (12, 7).
    assert_eq!(utils::anchor_of(app.world(), ally), CellPos::new(12, 7));
}

#[test]
fn wide_caster_seeds_cell_anchored_on_it() {
    // Under the continuous model a 2×2 seeder anchored at (8, 8), its middle
    // (9, 9), seeds the cell (14, 8) with reach 0: its anchor must be that
    // cell. It walks east and stops on the first step its anchor rounds
    // onto 14 — its middle at 14.5, the low corner 14.5 − 1 = 13.5 rounding
    // half up — and its middle stays at 8 + 2/2 = 9 on y: anchored on the
    // cell, not centered on it at 8.5.
    let mut app = field_app();
    utils::install_map(&mut app, Projection::Isometric, MovementModel::Continuous);
    let Fields { creep, .. } = fields(&app);
    let (seeder, seeder_id) = utils::create_owned(&mut app, "wide_seeder", 8, 8, 0);

    utils::cast_at(&mut app, seeder_id, "seed", 14, 8);
    // It stands there after fourteen ticks and seeds after sixteen; the
    // creep, sustained by nothing, decays two ticks on.
    utils::run_ticks(&mut app, 16);

    assert!(utils::covered_by(&app, creep, 14, 8, 0), "the seed landed");
    assert_eq!(utils::anchor_of(app.world(), seeder), CellPos::new(14, 8));
    assert_eq!(
        utils::position_of(app.world(), seeder),
        utils::point("14.5", "9")
    );
}

#[test]
fn cast_cover_lies_only_on_terrain_field_names() {
    // A column of water at x 12. Creep, land only, spewed at the water cell
    // (12, 8) around 1 cell: the walk starts there, but the water itself
    // takes none; the land beside it, (11, 8) and (13, 8), takes it.
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    app.world_mut()
        .resource_mut::<ContentRegistry>()
        .register_terrain("water");
    let mut data = MapData::new("walled", Projection::Isometric, 32, 32, "land");
    for y in 0..32 {
        data.set_terrain((12, y), "water");
    }
    map::instantiate_map(app.world_mut(), &data);
    let (_, overlord) = utils::create_owned(&mut app, "overlord", 8, 8, 0);

    utils::cast_at(&mut app, overlord, "spew", 12, 8);
    utils::run_ticks(&mut app, utils::APPLY);

    assert!(!covered_by_anyone(&app, creep, 12, 8), "water takes none");
    assert!(utils::covered_by(&app, creep, 11, 8, 0));
    assert!(utils::covered_by(&app, creep, 13, 8, 0));
}

#[test]
fn ground_cast_clears_orphaned_coverage() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    let hive = utils::place(&mut app, "hive", 10, 10, 0);
    let (_, overlord) = utils::create_owned(&mut app, "overlord", 20, 20, 0);
    utils::run_ticks(&mut app, 1);

    // Sustained creep shrugs the cast off.
    utils::cast_at(&mut app, overlord, "scour", 13, 10);
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(utils::covered_by(&app, creep, 13, 10, 0));

    // Orphaned creep goes.
    utils::deplete(&mut app, hive);
    utils::run_ticks(&mut app, 1);
    utils::cast_at(&mut app, overlord, "scour", 11, 10);
    utils::run_ticks(&mut app, utils::APPLY);
    assert!(!covered_by_anyone(&app, creep, 11, 10));
    assert!(!covered_by_anyone(&app, creep, 13, 10));
}

//
// ─── Vision ─────────────────────────────────────────────────────────────────
//

#[test]
fn watching_field_reveals_covered_cells_to_whoever_covers_them() {
    let mut app = field_app();
    let (_, overlord) = utils::create_owned(&mut app, "overlord", 20, 20, 0);

    // Nothing of player 0's sees out to (24, 20) before the creep gets there.
    utils::run_ticks(&mut app, 1);
    assert_eq!(seen_by(&app, 0, 24, 20), CellVisibility::Unexplored);

    utils::cast_at(&mut app, overlord, "spew", 24, 20);
    // One tick past the command's own delay: a cast is an order, so the
    // creep is laid in the order phase, which the tick's fog pass has
    // already run.
    utils::run_ticks(&mut app, utils::APPLY + 1);

    // The spreader sees its creep; the rival, with no creep there, does not.
    assert_eq!(seen_by(&app, 0, 24, 20), CellVisibility::Visible);
    assert_eq!(seen_by(&app, 1, 24, 20), CellVisibility::Unexplored);

    // Once the creep has receded the cell is only remembered.
    utils::run_ticks(&mut app, 8);
    assert_eq!(seen_by(&app, 0, 24, 20), CellVisibility::Explored);
}

#[test]
fn standing_source_keeps_its_creep_in_sight() {
    let mut app = field_app();
    let Fields { creep, .. } = fields(&app);
    // The hive has no sight of its own; its creep is what watches.
    utils::place(&mut app, "hive", 10, 10, 0);
    utils::run_ticks(&mut app, 12);

    assert!(utils::covered_by(&app, creep, 14, 10, 0));
    assert_eq!(seen_by(&app, 0, 14, 10), CellVisibility::Visible);
    assert_eq!(seen_by(&app, 1, 14, 10), CellVisibility::Unexplored);
    assert!(!covered_by_anyone(&app, creep, 17, 10));
    assert_eq!(seen_by(&app, 0, 17, 10), CellVisibility::Unexplored);
}

#[test]
fn ally_sees_through_watched_field_and_enemy_does_not() {
    let mut app = field_app_with(vec![
        PlayerSlot::occupied(0, PlayerType::Human, None, Some(1)),
        PlayerSlot::occupied(1, PlayerType::Human, None, Some(1)),
        PlayerSlot::occupied(2, PlayerType::Human, None, Some(2)),
    ]);
    let (_, overlord) = utils::create_owned(&mut app, "overlord", 20, 20, 0);

    utils::cast_at(&mut app, overlord, "spew", 24, 20);
    // One tick past the command's own delay: a cast is an order, so the
    // creep is laid in the order phase, which the tick's fog pass has
    // already run.
    utils::run_ticks(&mut app, utils::APPLY + 1);

    // The creep is player 0's alone, so only player 0's own grid is stamped;
    // the ally reads it through team vision, the enemy never does.
    assert_eq!(seen_by(&app, 1, 24, 20), CellVisibility::Unexplored);
    assert!(team_sees(&app, 0, 24, 20));
    assert!(team_sees(&app, 1, 24, 20));
    assert!(!team_sees(&app, 2, 24, 20));
}

#[test]
fn covered_cells_are_those_someone_covers() {
    let mut app = field_app();
    utils::create_owned(&mut app, "flare_post", 10, 10, 0);
    utils::run_ticks(&mut app, 1);

    let world = app.world();
    let flare = world.resource::<ContentRegistry>().field("flare").unwrap();
    let covered: Vec<(u32, u32, PlayerMask)> = world
        .resource::<FieldGrid>()
        .covered_cells(flare)
        .map(|(cell, covering)| (cell.x, cell.y, covering))
        .collect();

    // The flare's two-cell diamond around (10, 10), row by row, all of it
    // player 0's; the grid's other cells, covered by no one, are left out.
    let own = PlayerMask::of(0);
    assert_eq!(
        covered,
        vec![
            (10, 8, own),
            (9, 9, own),
            (10, 9, own),
            (11, 9, own),
            (8, 10, own),
            (9, 10, own),
            (10, 10, own),
            (11, 10, own),
            (12, 10, own),
            (9, 11, own),
            (10, 11, own),
            (11, 11, own),
            (10, 12, own),
        ]
    );
}

#[test]
fn field_watching_for_allies_stamps_each_ally() {
    let mut app = field_app_with(vec![
        PlayerSlot::occupied(0, PlayerType::Human, None, Some(1)),
        PlayerSlot::occupied(1, PlayerType::Human, None, Some(1)),
        PlayerSlot::occupied(2, PlayerType::Human, None, Some(2)),
    ]);
    utils::create_owned(&mut app, "lantern_post", 10, 10, 0);
    utils::run_ticks(&mut app, 1);

    // The post has no sight of its own; its lantern, two cells out, is
    // stamped on its owner's and its ally's own grids, never the enemy's.
    assert_eq!(seen_by(&app, 0, 12, 10), CellVisibility::Visible);
    assert_eq!(seen_by(&app, 1, 12, 10), CellVisibility::Visible);
    assert_eq!(seen_by(&app, 2, 12, 10), CellVisibility::Unexplored);
}

#[test]
fn field_watching_for_every_relation_reveals_to_every_player() {
    let mut app = field_app();
    utils::create_owned(&mut app, "flare_post", 10, 10, 0);
    utils::run_ticks(&mut app, 1);

    // The post has no sight of its own; its flare, two cells out, is lit
    // for the rival who covers none of it as much as for its owner.
    assert_eq!(seen_by(&app, 0, 12, 10), CellVisibility::Visible);
    assert_eq!(seen_by(&app, 1, 12, 10), CellVisibility::Visible);
    assert_eq!(seen_by(&app, 1, 13, 10), CellVisibility::Unexplored);
}

#[test]
fn field_watching_nothing_reveals_nothing() {
    let mut app = field_app();
    let Fields { power, .. } = fields(&app);
    utils::place(&mut app, "pylon", 10, 10, 0);
    utils::run_ticks(&mut app, utils::APPLY);

    // Powered, but the pylon has no sight and power watches nothing.
    assert!(utils::covered_by(&app, power, 12, 10, 0));
    assert_eq!(seen_by(&app, 0, 12, 10), CellVisibility::Unexplored);
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// The registered field handles, in the order the fixture registers them.
struct Fields {
    creep: FieldId,
    power: FieldId,
}

/// What the first field source of `entity` put on the grid at the last
/// recompute.
fn emitted(app: &App, entity: Entity) -> Emitted {
    app.world()
        .get::<FieldSourcesComponent>(entity)
        .expect("a source carries its state")
        .0[0]
        .last_emitted
}

/// The fixture's field handles, read back from the registry.
fn fields(app: &App) -> Fields {
    let registry = app.world().resource::<ContentRegistry>();
    Fields {
        creep: registry.field("creep").unwrap(),
        power: registry.field("power").unwrap(),
    }
}

/// A square structure of `side` cells that takes `rise_time` ticks to rise.
fn building(name: &str, side: u32, rise_time: u32) -> EntityTypeDef {
    EntityTypeDef::new(name)
        .with_location(
            utils::GROUND_DOMAIN,
            CellSize::new(side, side),
            Solidity::Solid,
            Occupancy::Static,
            utils::GROUND,
        )
        .with_pool(Pool::health(100))
        .with_dying(1, [])
        .with_rise(rise_time, utils::rise_initial_pools(&[PoolId::HEALTH]))
}

/// One stat modifier, its magnitude as a decimal string.
fn modifier(stat: EntityStatId, op: ModifierOp, magnitude: &str) -> EntityModifier {
    EntityModifier {
        stat,
        op,
        magnitude: utils::signed_fixed(magnitude),
    }
}

/// App with two rival players and field content: a creep field that grows,
/// recedes and is watched by whoever spreads it, a power field that appears
/// and vanishes at once and watches nothing, a lantern watched for its
/// lighter's side, and a flare watched for anyone.
fn field_app() -> App {
    field_app_with(utils::human_slots(2))
}

/// [`field_app`] over the given seats, for suites that need teams.
fn field_app_with(slots: Vec<PlayerSlot>) -> App {
    let mut app = utils::make_app(slots);
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        let creep = registry.register_field(
            "creep",
            FieldDef::new(
                Terrains::Only(utils::LAND.into()),
                utils::GROUND.into(),
                FieldDecay::Gradual { cycle: 2 },
                Some(FieldWatch::new(Relation::Own.into())),
                None,
                Detection::Blind,
            ),
        );
        let power = registry.register_field(
            "power",
            FieldDef::new(
                Terrains::Only(utils::LAND.into()),
                utils::GROUND.into(),
                FieldDecay::Instant,
                None,
                None,
                Detection::Blind,
            ),
        );
        // Moss lies where it grew until something clears it.
        let moss = registry.register_field(
            "moss",
            FieldDef::new(
                Terrains::Only(utils::LAND.into()),
                utils::GROUND.into(),
                FieldDecay::Never,
                None,
                None,
                Detection::Blind,
            ),
        );
        // A lantern lights its patch for its lighter's side.
        let lantern = registry.register_field(
            "lantern",
            FieldDef::new(
                Terrains::Any,
                utils::GROUND.into(),
                FieldDecay::Instant,
                Some(FieldWatch::new(Relations::FRIENDLY)),
                None,
                Detection::Blind,
            ),
        );
        // A flare lights its patch for every player, whoever lit it.
        let flare = registry.register_field(
            "flare",
            FieldDef::new(
                Terrains::Any,
                utils::GROUND.into(),
                FieldDecay::Instant,
                Some(FieldWatch::new(Relations::EVERY)),
                None,
                Detection::Blind,
            ),
        );

        // Creep sources: a hive that grows from one ring outward and a nest
        // that shows a patch while still rising.
        registry.register(
            building("hive", 2, 4).with_field_sources([FieldSourceDef::new(
                creep,
                Area::Around(Quantity::from(4)),
                FieldGrowth::Gradual {
                    cycle: 2,
                    starts_at: Area::Around(Quantity::from(1)),
                },
                Emission::Nothing,
                Emission::Full,
            )]),
        );
        registry.register(
            building("nest", 1, 6).with_field_sources([FieldSourceDef::new(
                creep,
                Area::Around(Quantity::from(3)),
                FieldGrowth::Gradual {
                    cycle: 1,
                    starts_at: Area::Around(Quantity::from(1)),
                },
                Emission::Held(Area::Around(Quantity::from(1))),
                Emission::Full,
            )]),
        );
        // Sources whose areas read stats: a signal whose power reach a buff
        // lengthens, a mound whose creep a buff shrinks, and a `glow_post` that
        // holds a patch as wide as its glow while disabled.
        let signal_reach = registry.register_entity_stat("signal_reach", FixedU64::ZERO);
        let mound_spread = registry.register_entity_stat("mound_spread", FixedU64::ZERO);
        let glow = registry.register_entity_stat("glow", FixedU64::ZERO);
        registry.register(
            building("signal", 1, 2)
                .with_stat(signal_reach, FixedU64::from_num(2))
                .with_field_sources([FieldSourceDef::new(
                    power,
                    Area::Around(Quantity::Stat(signal_reach)),
                    FieldGrowth::Instant,
                    Emission::Nothing,
                    Emission::Full,
                )]),
        );
        registry.register(
            building("mound", 1, 2)
                .with_stat(mound_spread, FixedU64::from_num(3))
                .with_field_sources([FieldSourceDef::new(
                    creep,
                    Area::Around(Quantity::Stat(mound_spread)),
                    FieldGrowth::Gradual {
                        cycle: 1,
                        starts_at: Area::Inside,
                    },
                    Emission::Nothing,
                    Emission::Full,
                )]),
        );
        registry.register(
            building("glow_post", 1, 2)
                .with_stat(glow, FixedU64::from_num(2))
                .with_field_sources([FieldSourceDef::new(
                    power,
                    Area::Around(Quantity::from(4)),
                    FieldGrowth::Instant,
                    Emission::Nothing,
                    Emission::Held(Area::Around(Quantity::Stat(glow))),
                )]),
        );
        let flat = |stat, magnitude, lasting| EntityBuffDef {
            effects: vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                modifier(stat, ModifierOp::FlatAdd, magnitude),
            ]))],
            lasting,
            stack_rule: StackRule::Ignore,
            interrupted_by: Vec::new(),
        };
        registry.register_entity_buff("stronger_signal", flat(signal_reach, "2", Lasting::Forever));
        registry.register_entity_buff("sunken_mound", flat(mound_spread, "-2", Lasting::Forever));
        registry.register_entity_buff("brighter_glow", flat(glow, "1", Lasting::Forever));
        registry.register_entity_buff("blinding_glow", flat(glow, "3", Lasting::Forever));
        registry.register_player_buff(
            "deep_mounds",
            PlayerBuffDef {
                player_modifiers: Vec::new(),
                entity_modifiers: vec![EntityModifiers::Stats(vec![modifier(
                    mound_spread,
                    ModifierOp::FlatAdd,
                    "2",
                )])],
                duration: None,
                stack_rule: StackRule::Ignore,
            },
        );
        registry.register_player_buff(
            "deeper_mounds",
            PlayerBuffDef {
                player_modifiers: Vec::new(),
                entity_modifiers: vec![EntityModifiers::Stats(vec![modifier(
                    mound_spread,
                    ModifierOp::FlatAdd,
                    "2",
                )])],
                duration: None,
                stack_rule: StackRule::StackToCap(2),
            },
        );
        registry.register_entity_buff("dipped_mound", flat(mound_spread, "-2", Lasting::For(1)));
        registry.register_entity_buff(
            "briefly_sunken_mound",
            flat(mound_spread, "-2", Lasting::For(6)),
        );
        // Sources of three cells that hold up nothing while disabled: a
        // warren of creep growing a cell a tick, which recedes ring by ring; a
        // seedling of power growing a cell a tick, and a brazier of power lit
        // whole, both going at once.
        let dark = |field, growth| {
            FieldSourceDef::new(
                field,
                Area::Around(Quantity::from(3)),
                growth,
                Emission::Nothing,
                Emission::Nothing,
            )
        };
        let gradual = FieldGrowth::Gradual {
            cycle: 1,
            starts_at: Area::Inside,
        };
        registry.register(building("warren", 1, 2).with_field_sources([dark(creep, gradual)]));
        registry.register(building("seedling", 1, 2).with_field_sources([dark(power, gradual)]));
        registry.register(
            building("brazier", 1, 2).with_field_sources([dark(power, FieldGrowth::Instant)]),
        );
        // Sources growing a cell a tick from inside. A bud of creep changes
        // into a wider bloom; a twin bud projecting creep then power changes
        // into a twin bloom listing power then creep.
        let growing = |field, cells: u32| {
            FieldSourceDef::new(
                field,
                Area::Around(Quantity::from(cells)),
                FieldGrowth::Gradual {
                    cycle: 1,
                    starts_at: Area::Inside,
                },
                Emission::Nothing,
                Emission::Full,
            )
        };
        registry.register(
            building("bud", 1, 2)
                .with_field_sources([growing(creep, 3)])
                .with_morphs([MorphTransition::new(
                    "bloom",
                    MorphCourse::direct(MorphInterrupted::Reverts),
                    Quantity::from(1),
                    MorphPlacement::Revalidate,
                    MorphCancel::Forfeit,
                    MorphReason::Change,
                    Vec::new(),
                    Vec::new(),
                    [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
                )]),
        );
        registry.register(building("bloom", 1, 2).with_field_sources([growing(creep, 6)]));
        registry.register(
            building("twin_bud", 1, 2)
                .with_field_sources([growing(creep, 3), growing(power, 2)])
                .with_morphs([MorphTransition::new(
                    "twin_bloom",
                    MorphCourse::direct(MorphInterrupted::Reverts),
                    Quantity::from(1),
                    MorphPlacement::Revalidate,
                    MorphCancel::Forfeit,
                    MorphReason::Change,
                    Vec::new(),
                    Vec::new(),
                    [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
                )]),
        );
        registry.register(
            building("twin_bloom", 1, 2).with_field_sources([growing(power, 5), growing(creep, 5)]),
        );
        // A mound of creep that shows a one-cell patch while it rises and
        // starts three cells out once it stands.
        registry.register(building("nesting_mound", 1, 4).with_field_sources([
            FieldSourceDef::new(
                creep,
                Area::Around(Quantity::from(4)),
                FieldGrowth::Gradual {
                    cycle: 1,
                    starts_at: Area::Around(Quantity::from(3)),
                },
                Emission::Held(Area::Around(Quantity::from(1))),
                Emission::Nothing,
            ),
        ]));
        // A cinder of creep growing a cell a tick from inside, that holds a
        // patch two cells out while disabled.
        registry.register(
            building("cinder", 1, 2).with_field_sources([FieldSourceDef::new(
                creep,
                Area::Around(Quantity::from(4)),
                FieldGrowth::Gradual {
                    cycle: 1,
                    starts_at: Area::Inside,
                },
                Emission::Nothing,
                Emission::Held(Area::Around(Quantity::from(2))),
            )]),
        );
        // A smolder of creep growing a cell every three ticks from inside,
        // holding a patch two cells out while disabled; a glimmer of creep
        // growing a cell a tick from inside, holding a patch two cells out
        // while it rises; and a vast warren whose creep reaches as far as an
        // area can say, holding up nothing while disabled.
        registry.register(
            building("smolder", 1, 2).with_field_sources([FieldSourceDef::new(
                creep,
                Area::Around(Quantity::from(4)),
                FieldGrowth::Gradual {
                    cycle: 3,
                    starts_at: Area::Inside,
                },
                Emission::Nothing,
                Emission::Held(Area::Around(Quantity::from(2))),
            )]),
        );
        registry.register(
            building("glimmer", 1, 4).with_field_sources([FieldSourceDef::new(
                creep,
                Area::Around(Quantity::from(4)),
                FieldGrowth::Gradual {
                    cycle: 1,
                    starts_at: Area::Inside,
                },
                Emission::Held(Area::Around(Quantity::from(2))),
                Emission::Nothing,
            )]),
        );
        registry.register(
            building("vast_warren", 1, 2).with_field_sources([FieldSourceDef::new(
                creep,
                Area::Around(Quantity::from(u32::MAX)),
                FieldGrowth::Instant,
                Emission::Nothing,
                Emission::Nothing,
            )]),
        );
        // A moss bed growing a cell a tick from inside up to three, holding
        // up nothing while disabled.
        registry.register(
            building("moss_bed", 1, 2).with_field_sources([FieldSourceDef::new(
                moss,
                Area::Around(Quantity::from(3)),
                FieldGrowth::Gradual {
                    cycle: 1,
                    starts_at: Area::Inside,
                },
                Emission::Nothing,
                Emission::Nothing,
            )]),
        );
        // A mound of creep growing a cell a tick from inside up to four,
        // holding two rings while it rises and nothing while disabled, on
        // moss that never recedes.
        registry.register(building("dormant_mound", 1, 4).with_field_sources([
            FieldSourceDef::new(
                moss,
                Area::Around(Quantity::from(4)),
                FieldGrowth::Gradual {
                    cycle: 1,
                    starts_at: Area::Inside,
                },
                Emission::Held(Area::Around(Quantity::from(2))),
                Emission::Nothing,
            ),
        ]));
        // A sprout of creep three cells out from the start, growing a cell
        // every four ticks, that changes into a 3×3 thicket growing on to six.
        let slow_creep = |cells: u32, start: u32| {
            FieldSourceDef::new(
                creep,
                Area::Around(Quantity::from(cells)),
                FieldGrowth::Gradual {
                    cycle: 4,
                    starts_at: Area::Around(Quantity::from(start)),
                },
                Emission::Nothing,
                Emission::Full,
            )
        };
        registry.register(
            building("sprout", 1, 2)
                .with_field_sources([slow_creep(3, 3)])
                .with_morphs([MorphTransition::new(
                    "thicket",
                    MorphCourse::direct(MorphInterrupted::Reverts),
                    Quantity::from(1),
                    MorphPlacement::Revalidate,
                    MorphCancel::Forfeit,
                    MorphReason::Change,
                    Vec::new(),
                    Vec::new(),
                    [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
                )]),
        );
        registry.register(building("thicket", 3, 2).with_field_sources([slow_creep(6, 0)]));
        // An instant mound of creep whose area reads its mound spread.
        registry.register(
            building("instant_mound", 1, 2)
                .with_stat(mound_spread, FixedU64::from_num(3))
                .with_field_sources([FieldSourceDef::new(
                    creep,
                    Area::Around(Quantity::Stat(mound_spread)),
                    FieldGrowth::Instant,
                    Emission::Nothing,
                    Emission::Full,
                )]),
        );
        // A crawler walking with creep two cells out, grown from the start.
        registry.register(
            utils::walker("crawler", utils::GROUND_DOMAIN).with_field_sources([
                FieldSourceDef::new(
                    creep,
                    Area::Around(Quantity::from(2)),
                    FieldGrowth::Gradual {
                        cycle: 6,
                        starts_at: Area::Around(Quantity::from(2)),
                    },
                    Emission::Nothing,
                    Emission::Full,
                ),
            ]),
        );
        // A sprawl whose creep reaches as far as an area can say.
        registry.register(
            building("sprawl", 1, 2).with_field_sources([FieldSourceDef::new(
                creep,
                Area::Around(Quantity::from(u32::MAX)),
                FieldGrowth::Instant,
                Emission::Nothing,
                Emission::Full,
            )]),
        );

        // Creep readers: a spore that needs creep under its whole footprint, a
        // spire that needs it under a 2×2 one, a bunker that refuses it.
        // The spore may also grow into a tower through a pupa: a form change
        // that starts on creep and may end after the creep is gone.
        registry.register(
            building("spore", 1, 2)
                .with_field_placement([FieldPlacement::Requires {
                    field: creep,
                    of: Relations::EVERY,
                    coverage: Coverage::Every,
                }])
                .with_morphs([MorphTransition::new(
                    "tower",
                    MorphCourse::via(
                        "pupa",
                        [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
                        ViaInterrupted::reverts([(
                            PoolId::HEALTH,
                            RevertCarry::Carry(PoolCarry::Shift(PoolShift::Share)),
                        )]),
                    ),
                    Quantity::from(10),
                    MorphPlacement::Revalidate,
                    MorphCancel::Refundable,
                    MorphReason::Change,
                    Vec::new(),
                    Vec::new(),
                    [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
                )]),
        );
        registry.register(building("pupa", 1, 2));
        // A sporeling growing into a spore moth through a pod holding no
        // energy; the spore moth holds 40 more energy on creep while it has at
        // least 60 health.
        registry.register(
            EntityTypeDef::new("sporeling")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(40))
                .with_pool(Pool::energy(40))
                .with_morphs([
                    MorphTransition::new(
                        "spore_moth",
                        MorphCourse::via(
                            "spore_pod",
                            [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
                            ViaInterrupted::reverts([(
                                PoolId::HEALTH,
                                RevertCarry::Carry(PoolCarry::Shift(PoolShift::Share)),
                            )]),
                        ),
                        Quantity::from(10),
                        MorphPlacement::Reserve,
                        MorphCancel::Forfeit,
                        MorphReason::Change,
                        Vec::new(),
                        Vec::new(),
                        [
                            (PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share)),
                            (PoolId::ENERGY, PoolCarry::Shift(PoolShift::Share)),
                        ],
                    ),
                    MorphTransition::new(
                        "spore_wing",
                        MorphCourse::via(
                            "spore_pod",
                            [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
                            ViaInterrupted::reverts([(
                                PoolId::HEALTH,
                                RevertCarry::Carry(PoolCarry::Shift(PoolShift::Share)),
                            )]),
                        ),
                        Quantity::from(10),
                        MorphPlacement::Reserve,
                        MorphCancel::Forfeit,
                        MorphReason::Change,
                        Vec::new(),
                        Vec::new(),
                        [
                            (PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share)),
                            (PoolId::ENERGY, PoolCarry::Shift(PoolShift::Share)),
                        ],
                    ),
                ]),
        );
        registry.register(
            EntityTypeDef::new("spore_pod")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(200)),
        );
        // A spore wing holding its health maximum doubled by share on creep,
        // and 40 more energy there while it has at least 60 health.
        registry.register(
            EntityTypeDef::new("spore_wing")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(100))
                .with_pool(Pool::energy(100))
                .with_field_effects([
                    FieldEffect::new(
                        creep,
                        Relations::EVERY,
                        Coverage::Every,
                        vec![EntityEffect::Modifiers(EntityModifiers::PoolMaximums {
                            modifiers: vec![modifier(
                                EntityStatId::MAX_HEALTH,
                                ModifierOp::PercentAdd,
                                "1",
                            )],
                            pool_shift: PoolShift::Share,
                        })],
                        Vec::new(),
                        None,
                    ),
                    FieldEffect::new(
                        creep,
                        Relations::EVERY,
                        Coverage::Every,
                        vec![EntityEffect::Modifiers(EntityModifiers::PoolMaximums {
                            modifiers: vec![modifier(
                                EntityStatId::MAX_ENERGY,
                                ModifierOp::FlatAdd,
                                "40",
                            )],
                            pool_shift: PoolShift::Difference,
                        })],
                        Vec::new(),
                        Some(Requirement::Health(Bound::Amount(Threshold::AtLeast(
                            FixedU64::from_num(60),
                        )))),
                    ),
                ]),
        );
        registry.register(
            EntityTypeDef::new("spore_moth")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(100))
                .with_pool(Pool::energy(100))
                .with_field_effects([FieldEffect::new(
                    creep,
                    Relations::EVERY,
                    Coverage::Every,
                    vec![EntityEffect::Modifiers(EntityModifiers::PoolMaximums {
                        modifiers: vec![modifier(
                            EntityStatId::MAX_ENERGY,
                            ModifierOp::FlatAdd,
                            "40",
                        )],
                        pool_shift: PoolShift::Difference,
                    })],
                    Vec::new(),
                    Some(Requirement::Health(Bound::Amount(Threshold::AtLeast(
                        FixedU64::from_num(60),
                    )))),
                )]),
        );
        // A grub holding twice the energy on creep, growing into a moth
        // through a pupa that holds none.
        registry.register(
            EntityTypeDef::new("glow_grub")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(20))
                .with_pool(Pool::energy(40))
                .with_field_effects([FieldEffect::new(
                    creep,
                    Relations::EVERY,
                    Coverage::Every,
                    vec![EntityEffect::Modifiers(EntityModifiers::PoolMaximums {
                        modifiers: vec![modifier(
                            EntityStatId::MAX_ENERGY,
                            ModifierOp::FlatAdd,
                            "40",
                        )],
                        pool_shift: PoolShift::Difference,
                    })],
                    Vec::new(),
                    None,
                )])
                .with_morphs([MorphTransition::new(
                    "glow_moth",
                    MorphCourse::via(
                        "glow_pupa",
                        [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
                        ViaInterrupted::reverts([(
                            PoolId::HEALTH,
                            RevertCarry::Carry(PoolCarry::Shift(PoolShift::Share)),
                        )]),
                    ),
                    Quantity::from(10),
                    MorphPlacement::Reserve,
                    MorphCancel::Forfeit,
                    MorphReason::Change,
                    Vec::new(),
                    Vec::new(),
                    [
                        (PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share)),
                        (PoolId::ENERGY, PoolCarry::Shift(PoolShift::Share)),
                    ],
                )]),
        );
        registry.register(
            EntityTypeDef::new("glow_pupa")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(20)),
        );
        registry.register(
            EntityTypeDef::new("glow_moth")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(20))
                .with_pool(Pool::energy(100)),
        );
        registry.register(building("tower", 3, 2));
        // A den trains creepers, which stand only on creep.
        registry.register(building("den", 1, 2).with_trainer(["creeper"]));
        registry.register(
            utils::walker("creeper", utils::GROUND_DOMAIN)
                .with_train_time(2)
                .with_field_placement([FieldPlacement::Requires {
                    field: creep,
                    of: Relations::EVERY,
                    coverage: Coverage::Every,
                }]),
        );
        registry.register(building("spire", 2, 2).with_field_placement([
            FieldPlacement::Requires {
                field: creep,
                of: Relations::EVERY,
                coverage: Coverage::Every,
            },
        ]));
        registry.register(
            building("bunker", 1, 2)
                .with_field_placement([FieldPlacement::Forbids { field: creep }]),
        );
        registry.register(building("lander", 1, 2).with_morphs([MorphTransition::new(
            "bunker",
            MorphCourse::direct(MorphInterrupted::Reverts),
            Quantity::from(1),
            MorphPlacement::Revalidate,
            MorphCancel::Forfeit,
            MorphReason::Change,
            Vec::new(),
            Vec::new(),
            [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
        )]));
        // Creep effects: a zergling twice as fast on anyone's creep, a larva
        // that withers off it, and a burrow that withers off it once risen.
        registry.register(
            utils::walker("zergling", utils::GROUND_DOMAIN).with_field_effects([FieldEffect::new(
                creep,
                Relations::EVERY,
                Coverage::Any,
                vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                    modifier(EntityStatId::SPEED, ModifierOp::PercentAdd, "1.0"),
                ]))],
                Vec::new(),
                None,
            )]),
        );
        // A skimmer, twice as fast on creep and half as fast off it, from one
        // entry stating both sides.
        registry.register(
            utils::walker("skimmer", utils::GROUND_DOMAIN).with_field_effects([FieldEffect::new(
                creep,
                Relations::EVERY,
                Coverage::Any,
                vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                    modifier(EntityStatId::SPEED, ModifierOp::PercentAdd, "1.0"),
                ]))],
                vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                    modifier(EntityStatId::SPEED, ModifierOp::PercentAdd, "-0.5"),
                ]))],
                None,
            )]),
        );
        registry.register(
            EntityTypeDef::new("larva")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(20))
                .with_dying(1, [])
                .with_field_effects([FieldEffect::new(
                    creep,
                    Relations::EVERY,
                    Coverage::Any,
                    Vec::new(),
                    vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                        modifier(EntityStatId::HEALTH_DRAIN, ModifierOp::FlatAdd, "1"),
                    ]))],
                    None,
                )]),
        );

        registry.register(
            EntityTypeDef::new("burrow")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_rise(4, utils::rise_initial_pools(&[PoolId::HEALTH]))
                .with_pool(Pool::health(20))
                .with_dying(1, [])
                .with_field_effects([FieldEffect::new(
                    creep,
                    Relations::EVERY,
                    Coverage::Any,
                    Vec::new(),
                    vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                        modifier(EntityStatId::HEALTH_DRAIN, ModifierOp::FlatAdd, "1"),
                    ]))],
                    Some(Requirement::Risen),
                )]),
        );

        // Power: a pylon; a relay, a lantern and a beacon that an enemy's
        // creep under them switches off — the relay then drops its power, the
        // lantern holds one cell of it, the beacon's own creep projects on;
        // and structures that need its owner's power under their anchor and
        // stand disabled outside it. The gateway may turn into a warp gate; a
        // probe raises and mends them, gathers crystal, and is itself frozen
        // off its owner's power; a hangar shelters zealots.
        registry.register_tag("structure");
        registry.register_resource("crystal");
        let unpowered_idles = || {
            FieldEffect::new(
                power,
                Relation::Own.into(),
                Coverage::Any,
                Vec::new(),
                vec![EntityEffect::Disable],
                None,
            )
        };
        registry.register(
            building("pylon", 1, 8).with_field_sources([FieldSourceDef::new(
                power,
                Area::Around(Quantity::from(3)),
                FieldGrowth::Instant,
                Emission::Nothing,
                Emission::Nothing,
            )]),
        );
        registry.register(building("lantern_post", 1, 8).with_field_sources([
            FieldSourceDef::new(
                lantern,
                Area::Around(Quantity::from(2)),
                FieldGrowth::Instant,
                Emission::Nothing,
                Emission::Nothing,
            ),
        ]));
        registry.register(
            building("flare_post", 1, 8).with_field_sources([FieldSourceDef::new(
                flare,
                Area::Around(Quantity::from(2)),
                FieldGrowth::Instant,
                Emission::Nothing,
                Emission::Nothing,
            )]),
        );
        registry.register(
            building("relay", 1, 8)
                .with_field_sources([FieldSourceDef::new(
                    power,
                    Area::Around(Quantity::from(3)),
                    FieldGrowth::Instant,
                    Emission::Nothing,
                    Emission::Nothing,
                )])
                .with_field_effects([FieldEffect::new(
                    creep,
                    Relation::Enemy.into(),
                    Coverage::Any,
                    vec![EntityEffect::Disable],
                    Vec::new(),
                    None,
                )]),
        );
        registry.register(
            building("lantern", 1, 8)
                .with_field_sources([FieldSourceDef::new(
                    power,
                    Area::Around(Quantity::from(3)),
                    FieldGrowth::Instant,
                    Emission::Nothing,
                    Emission::Held(Area::Around(Quantity::from(1))),
                )])
                .with_field_effects([FieldEffect::new(
                    creep,
                    Relation::Enemy.into(),
                    Coverage::Any,
                    vec![EntityEffect::Disable],
                    Vec::new(),
                    None,
                )]),
        );
        registry.register(
            building("beacon", 1, 8)
                .with_field_sources([FieldSourceDef::new(
                    creep,
                    Area::Around(Quantity::from(3)),
                    FieldGrowth::Instant,
                    Emission::Nothing,
                    Emission::Full,
                )])
                .with_field_effects([FieldEffect::new(
                    creep,
                    Relation::Enemy.into(),
                    Coverage::Any,
                    vec![EntityEffect::Disable],
                    Vec::new(),
                    None,
                )]),
        );
        registry.register(
            utils::walker("zealot", utils::GROUND_DOMAIN)
                .with_train_time(4)
                .with_stat(EntityStatId::CARGO_SIZE, FixedU64::ONE),
        );
        // Two by two, one switched off unless ANY cell is powered and one
        // unless EVERY is: the same ground answers differently, which is the
        // whole of what the coverage knob buys.
        registry.register(
            building("forge", 2, 4)
                .with_tags(["structure"])
                .with_field_effects([unpowered_idles()]),
        );
        // Two by two, each mending inside power and wasting outside it from
        // one entry: inside where ANY cell is powered, and where EVERY is.
        let mends_or_wastes = |coverage| {
            FieldEffect::new(
                power,
                Relation::Own.into(),
                coverage,
                vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                    modifier(EntityStatId::HEALTH_REGEN, ModifierOp::FlatAdd, "1"),
                ]))],
                vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                    modifier(EntityStatId::HEALTH_DRAIN, ModifierOp::FlatAdd, "1"),
                ]))],
                None,
            )
        };
        registry
            .register(building("kiln", 2, 4).with_field_effects([mends_or_wastes(Coverage::Any)]));
        // One by one, mending only with every cell powered.
        registry.register(
            building("ember", 1, 4).with_field_effects([FieldEffect::new(
                power,
                Relation::Own.into(),
                Coverage::Every,
                vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                    modifier(EntityStatId::HEALTH_REGEN, ModifierOp::FlatAdd, "1"),
                ]))],
                Vec::new(),
                None,
            )]),
        );
        registry.register(
            building("pyre", 2, 4).with_field_effects([mends_or_wastes(Coverage::Every)]),
        );
        registry.register(
            building("chapel", 2, 4)
                .with_tags(["structure"])
                .with_field_effects([FieldEffect::new(
                    power,
                    Relation::Own.into(),
                    Coverage::Every,
                    Vec::new(),
                    vec![EntityEffect::Disable],
                    None,
                )]),
        );
        registry.register(
            building("gateway", 2, 4)
                .with_tags(["structure"])
                .with_trainer(["zealot"])
                .with_field_placement([FieldPlacement::Requires {
                    field: power,
                    of: Relation::Own.into(),
                    coverage: Coverage::Any,
                }])
                .with_morphs([MorphTransition::new(
                    "warp_gate",
                    MorphCourse::direct(MorphInterrupted::Reverts),
                    Quantity::from(10),
                    MorphPlacement::Revalidate,
                    MorphCancel::Forfeit,
                    MorphReason::Change,
                    Vec::new(),
                    Vec::new(),
                    [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
                )])
                .with_field_effects([unpowered_idles()]),
        );
        registry.register(building("warp_gate", 2, 4).with_field_effects([unpowered_idles()]));
        // A library researches lore, a battery fights through a turret, and an
        // acolyte runs twice as fast inside its own player's power.
        let lore = registry.register_research(
            "lore",
            ResearchDef::new(
                price::from(Vec::<(String, u32)>::new()),
                10,
                None,
                Vec::new(),
            ),
        );
        registry.register(
            building("library", 2, 4)
                .with_researcher([lore])
                .with_field_effects([unpowered_idles()]),
        );
        let battery_gun = registry.register_turret(
            "battery_gun",
            TurretDef::new(
                Weapon::new(utils::GROUND, Delivery::Instant, None, Slain::Remains),
                TurretStats::default(),
                WeaponConduct::Halts,
            ),
        );
        registry.register(
            building("battery", 1, 2)
                .with_sight_range(8)
                .with_stat(EntityStatId::AIM_RATE, FixedU64::from_num(360))
                .with_stat(EntityStatId::ATTACK_ARC, FixedU64::from_num(360))
                .with_stat(EntityStatId::DAMAGE, FixedU64::from_num(10))
                .with_stat(EntityStatId::ATTACK_RANGE, FixedU64::from_num(6))
                .with_stat(EntityStatId::ACQUIRE_RANGE, FixedU64::from_num(6))
                .with_stat(EntityStatId::ATTACK_PERIOD, FixedU64::from_num(2))
                .with_stat(EntityStatId::DAMAGE_POINT, FixedU64::ONE)
                .with_turrets([TurretMount::new(
                    battery_gun,
                    CellPos::new(0, 0),
                    CellSize::ONE,
                )])
                .with_field_effects([unpowered_idles()]),
        );
        registry.register(
            utils::walker("acolyte", utils::GROUND_DOMAIN).with_field_effects([FieldEffect::new(
                power,
                Relation::Own.into(),
                Coverage::Any,
                vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                    modifier(EntityStatId::SPEED, ModifierOp::PercentAdd, "1.0"),
                ]))],
                Vec::new(),
                None,
            )]),
        );
        registry.register(
            building("cannon", 1, 20)
                .with_attack(utils::weapon(utils::GROUND), 10, 6, 6, 2, 1)
                .with_sight_range(8)
                .with_field_effects([unpowered_idles()]),
        );
        registry.register(
            building("hangar", 2, 2)
                .with_stat(EntityStatId::CARGO_CAPACITY, FixedU64::from_num(4))
                .with_stat(EntityStatId::LOAD_RANGE, FixedU64::from_num(2))
                .with_stat(EntityStatId::UNLOAD_RANGE, FixedU64::ONE)
                .with_stat(EntityStatId::LOAD_PERIOD, FixedU64::ONE)
                .with_stat(EntityStatId::UNLOAD_PERIOD, FixedU64::ONE)
                .with_transporter(
                    Kinds::types(["zealot"]),
                    Relation::Own.into(),
                    PassengerFate::Eject,
                    PassengerConduct::Shelter,
                )
                .with_field_effects([unpowered_idles()]),
        );
        // A crystal yields to nobody while no power covers it.
        registry.register(
            EntityTypeDef::new("crystal")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_resource_source("crystal", DepletionPolicy::Persist)
                .with_field_effects([FieldEffect::new(
                    power,
                    Relations::EVERY,
                    Coverage::Any,
                    Vec::new(),
                    vec![EntityEffect::Disable],
                    None,
                )]),
        );
        registry.register(
            utils::walker("probe", utils::GROUND_DOMAIN)
                .with_stat(EntityStatId::BUILD_RANGE, FixedU64::from_num(3))
                .with_stat(EntityStatId::REPAIR_SPEED, FixedU64::ONE)
                .with_stat(EntityStatId::REPAIR_RANGE, FixedU64::from_num(2))
                .with_stat(EntityStatId::HARVEST_RANGE, FixedU64::ONE)
                .with_builder(
                    ["pylon", "gateway", "cannon"],
                    BuilderAttendance::Crew(WorkPresence::Present {
                        crew: CrewLimit::ONE,
                    }),
                )
                .with_repairer(
                    Kinds::tags(["structure"]),
                    RepairRate::PerTick(FixedU64::from_num(5)),
                    WorkPresence::Present {
                        crew: CrewLimit::ONE,
                    },
                    false,
                    RepairCost::Free,
                    None,
                )
                .with_resource_carrier([(
                    "crystal",
                    HarvestData::new(
                        5,
                        5,
                        2,
                        WorkPresence::Present {
                            crew: CrewLimit::ONE,
                        },
                        Banking::Carried,
                        Kinds::Any,
                    ),
                )])
                .with_field_effects([unpowered_idles()]),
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
                .with_pool(Pool::health(100))
                .with_dying(1, []),
        );

        // Casts: an overlord spews a creep patch on a cell; a scourer clears one.
        let spew = registry.register_skill(
            "spew",
            SkillDef {
                cooldown: 1,
                caster: SkillCaster::Entity {
                    costs: Vec::new(),
                    casting: Casting::Instant,
                    effect: EntityCastEffect::Field {
                        at: Spot::Ground {
                            reach: Reach::Wherever,
                        },
                        field: creep,
                        area: Area::Around(Quantity::from(1)),
                        action: FieldAction::Cover,
                    },
                },
                requires: Vec::new(),
            },
        );
        let scour = registry.register_skill(
            "scour",
            SkillDef {
                cooldown: 1,
                caster: SkillCaster::Entity {
                    costs: Vec::new(),
                    casting: Casting::Instant,
                    effect: EntityCastEffect::Field {
                        at: Spot::Ground {
                            reach: Reach::Wherever,
                        },
                        field: creep,
                        area: Area::Around(Quantity::from(2)),
                        action: FieldAction::Clear,
                    },
                },
                requires: Vec::new(),
            },
        );
        registry
            .register(utils::walker("overlord", utils::GROUND_DOMAIN).with_skills([spew, scour]));
        // A walker that seeds creep on the very cell it stands on: reach 0.
        let seed = registry.register_skill(
            "seed",
            SkillDef {
                cooldown: 1,
                caster: SkillCaster::Entity {
                    costs: Vec::new(),
                    casting: Casting::Instant,
                    effect: EntityCastEffect::Field {
                        at: Spot::Ground {
                            reach: Reach::Within(Area::Around(Quantity::from(0))),
                        },
                        field: creep,
                        area: Area::Around(Quantity::from(0)),
                        action: FieldAction::Cover,
                    },
                },
                requires: Vec::new(),
            },
        );
        registry.register(utils::walker("seeder", utils::GROUND_DOMAIN).with_skills([seed]));
        registry.register(
            EntityTypeDef::new("wide_seeder")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::new(2, 2),
                    Solidity::Solid,
                    Occupancy::Claim(Outline::Circle {
                        radius: FixedU64::ONE,
                    }),
                    utils::GROUND,
                )
                .with_movement(
                    utils::movement(),
                    utils::fixed("0.5"),
                    FixedU64::ONE,
                    FixedU64::from_num(360),
                    FixedU64::from_num(360),
                )
                .with_skills([seed]),
        );
        // A 3×3 pit that oozes creep around itself.
        let ooze = registry.register_skill(
            "ooze",
            SkillDef {
                cooldown: 1,
                caster: SkillCaster::Entity {
                    costs: Vec::new(),
                    casting: Casting::Instant,
                    effect: EntityCastEffect::Field {
                        at: Spot::Caster,
                        field: creep,
                        area: Area::Around(Quantity::from(1)),
                        action: FieldAction::Cover,
                    },
                },
                requires: Vec::new(),
            },
        );
        registry.register(
            EntityTypeDef::new("ooze_pit")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::new(3, 3),
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(100))
                .with_skills([ooze]),
        );

        registry.register(
            utils::walker("worker", utils::GROUND_DOMAIN)
                .with_stat(EntityStatId::BUILD_RANGE, FixedU64::from_num(3))
                .with_builder(
                    ["spore", "bunker", "gateway", "pylon", "hive", "nest"],
                    BuilderAttendance::Crew(WorkPresence::Present {
                        crew: CrewLimit::ONE,
                    }),
                ),
        );
    }
    app.world_mut().resource::<ContentRegistry>().validate();
    utils::start_game(&mut app);
    app
}

/// What `player` currently knows of the cell, on its own, without allies.
fn seen_by(app: &App, player: PlayerId, x: u32, y: u32) -> CellVisibility {
    app.world().resource::<VisibilityGrid>().get(player, x, y)
}

/// Ticks the researcher has put into its research.
fn research_progress(app: &App, researcher: Entity) -> u32 {
    app.world()
        .get::<ResearchComponent>(researcher)
        .expect("a working researcher carries its progress")
        .progress
}

/// Ticks the trainer has put into the front entry of its queue.
fn training_progress(app: &App, trainer: Entity) -> u32 {
    app.world()
        .get::<TrainComponent>(trainer)
        .expect("a working trainer carries its progress")
        .progress
}

/// Whether `player` or any ally currently sees the cell.
fn team_sees(app: &App, player: PlayerId, x: u32, y: u32) -> bool {
    let world = app.world();
    world
        .resource::<VisibilityGrid>()
        .is_visible_to(world.resource::<GameSession>(), player, x, y)
}

/// Whether anyone covers the cell in `field`.
fn covered_by_anyone(app: &App, field: FieldId, x: u32, y: u32) -> bool {
    !app.world()
        .resource::<FieldGrid>()
        .covered(field, CellPos::new(x, y))
        .is_empty()
}

/// Whether the field rules let `player` place `type_name` with its anchor on the cell.
fn allows(app: &App, player: PlayerId, type_name: &str, x: u32, y: u32) -> bool {
    let world = app.world();
    let def = world
        .resource::<ContentRegistry>()
        .entity(type_name)
        .unwrap();
    fields::allows_placement(world, Some(player), def, CellPos::new(x, y))
}

/// Orders `builder` to raise `type_name` with its anchor on the cell.
fn build(
    app: &mut App,
    worker: ferrets_simulation::simulation_id::SimulationId,
    type_name: &str,
    x: u32,
    y: u32,
) {
    utils::push_command(
        app,
        PlayerCommand::BuildEntity {
            builder: worker,
            type_name: type_name.into(),
            anchor: utils::cell(x, y),
            flush: true,
        },
    );
}
