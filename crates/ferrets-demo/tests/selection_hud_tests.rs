//! What the selection HUD shows a seat and lets it do.

mod utils;

use std::assert_matches;

use rstest::rstest;

use bevy::{
    ecs::{change_detection::Tick, system::RunSystemOnce},
    picking::{hover::Hovered, pointer::PointerButton},
    prelude::*,
    state::app::StatesPlugin,
    ui::{InteractionDisabled, Pressed},
};

use ferrets_bevy::{
    content::{
        coverage::Coverage,
        entity_buffs::{EntityBuffDef, Lasting},
        entity_effect::EntityEffect,
        entity_modifiers::EntityModifiers,
        entity_stats::EntityStatId,
        entity_type_def::EntityTypeDef,
        location::{Occupancy, Solidity},
        morph::{
            MorphCancel, MorphCourse, MorphInterrupted, MorphPlacement, MorphReason,
            MorphTransition, PoolCarry,
        },
        pool::Pool,
        pool_def::PoolId,
        pool_shift::PoolShift,
        quantity::Quantity,
        registry::ContentRegistry,
        requirement::{Bound, Requirement, Threshold},
        skills::{Casting, EntityCastEffect, Recipient, SkillCaster, SkillDef},
        stack_rule::StackRule,
        stats::{EntityModifier, ModifierOp},
        terrains::Terrains,
    },
    geometry::cell_size::CellSize,
    input::PendingInput,
    math::FixedU64,
    navgrid::{layer_mask::LayerMask, terrain_mask::TerrainMask},
    netplay::NetworkActive,
    simulation::{
        beside::Lean,
        command::{PlayerCommand, SelectMode, SkillCasterRef, SkillTarget},
        components::{
            entity_info::EntityInfoComponent,
            entity_skills::SkillsComponent,
            field_source::FieldReach,
            hidden::Inside,
            last_hit,
            order_queue::OrderQueueComponent,
            rise::{self, RiseAttendance, RiseOrigin, RisingComponent},
            train::TrainQueueComponent,
            warp::WarpComponent,
        },
        control_groups::ControlGroups,
        entity_index::EntityIndex,
        events::DeathCause,
        game_loop::{self, buffs::Bearing},
        movement_model::MovementModel,
        order::{MoveGoal, Order},
        owner_change,
        player_research::PlayerResearch,
        resources::PlayerResources,
        selection::Selection,
        session::{GameResult, GameSession, Winner, local_role::LocalRole, player_id::PlayerId},
        simulation_id::SimulationId,
        spawn, supply,
        visibility::Sighting,
    },
};
use ferrets_demo::{
    button::{self, Activation},
    hud::{self, SelectionText, SupplyText},
    input::{
        self, AimHover, AimVerdict, DragStart, InputMode, Inspected, LastClick, LastRecall,
        Leading, SentWarp, TargetedOrder, Warp, WarpClick, WarpsSent, Yielders,
    },
    minimap::{Looking, Minimap},
    render::{FogReveal, Ghosts, ObserverPerspective, Puffs, Relocated, Sighted, SkillPulses},
    sound::PlayingCue,
    states::GameState,
};

//
// ─── Selection panel ────────────────────────────────────────────────────────
//

#[test]
fn panel_names_own_pick_and_reports_its_health() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    spawn_panel(&mut app);
    let (_, grunt) = utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    utils::select(&mut app, grunt, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);

    let shown = panel_text(&mut app);
    assert!(shown.contains("Grunt"), "the pick is named: {shown:?}");
    assert!(
        shown.contains("Health: "),
        "a pick in sight reports its health: {shown:?}"
    );
}

#[test]
fn panel_names_ground_under_pick() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    spawn_panel(&mut app);
    let (_, grunt) = utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    utils::select(&mut app, grunt, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    let shown = panel_text(&mut app);
    assert_eq!(
        panel_field(&shown, "Terrain"),
        Some("Terrain: Land"),
        "{shown:?}"
    );

    // The sea's top rows are deep water.
    let (_, naga) = utils::create_entity(app.world_mut(), "naga", utils::cell(5, 5), Some(0))
        .expect("the demo content defines a naga");
    utils::select(&mut app, naga, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    let shown = panel_text(&mut app);
    assert_eq!(
        panel_field(&shown, "Terrain"),
        Some("Terrain: Deep Water"),
        "{shown:?}"
    );

    // A 2×2 stilt walker over row 11, the sea's last shallow row, and row
    // 12, the land below it: both terrains, in name order.
    let (_, walker) =
        utils::create_entity(app.world_mut(), "stilt_walker", utils::cell(5, 11), Some(0))
            .expect("the demo content defines a stilt walker");
    utils::select(&mut app, walker, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    let shown = panel_text(&mut app);
    assert_eq!(
        panel_field(&shown, "Terrain"),
        Some("Terrain: Land, Shallow Water"),
        "{shown:?}"
    );
}

#[test]
fn panel_lines_label_each_field() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    spawn_panel(&mut app);
    let (_, grunt) = utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    utils::select(&mut app, grunt, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);

    // The name, then its vitals, then where it stands and how: each field
    // labeled, fields on a line set apart by a bar.
    assert_eq!(
        panel_text(&mut app),
        "Grunt #1\nHealth: 60/60 | Attack: 10 | Speed: 0.30\nTerrain: Land | Stance: Defend"
    );
}

#[test]
fn panel_reports_energy_against_its_maximum() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    spawn_panel(&mut app);
    let (_, archer) = utils::create_entity(app.world_mut(), "archer", utils::cell(20, 20), Some(0))
        .expect("the demo content defines an archer");
    utils::select(&mut app, archer, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);

    // An archer trains at a quarter of its 60: 15, and four ticks of 0.1
    // regeneration still read 15.
    let shown = panel_text(&mut app);
    assert!(
        shown.contains("Energy: 15/60"),
        "the energy reads against its maximum: {shown:?}"
    );
}

#[test]
fn panel_names_rising_entity_by_what_brought_it_in() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    spawn_panel(&mut app);
    let (farm, farm_id) =
        utils::create_rising(app.world_mut(), "farm", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a farm");
    let warp_gate = app
        .world()
        .resource::<ContentRegistry>()
        .type_id("warp_gate")
        .expect("the demo content defines a warp gate");
    let raise_burrow = app
        .world()
        .resource::<ContentRegistry>()
        .skill("raise_burrow")
        .expect("the demo content defines raise_burrow");
    utils::select(&mut app, farm_id, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    // The panel read straight after each origin is set, with no tick between
    // to judge the farm by it.
    for (origin, words) in [
        (
            RiseOrigin::Warped {
                warper_type: warp_gate,
                payer: 0,
                ready_at: 0,
            },
            "Warping in",
        ),
        (
            RiseOrigin::Summoned {
                skill: raise_burrow,
            },
            "Summoning",
        ),
    ] {
        app.world_mut()
            .get_mut::<RisingComponent>(farm)
            .expect("a rising entity carries its rising state")
            .origin = origin;

        let shown = panel_text(&mut app);
        assert!(shown.contains(words), "{origin:?} reads {words}: {shown:?}");
    }
}

#[test]
fn panel_names_rising_entity_and_buff_outage_as_simulation_judges_them() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    spawn_panel(&mut app);
    let (farm, farm_id) =
        utils::create_rising(app.world_mut(), "farm", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a farm");
    utils::select(&mut app, farm_id, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);

    let shown = panel_text(&mut app);
    assert_eq!(
        panel_field(&shown, "Status"),
        Some("Status: Under construction"),
        "a rising entity reads under construction: {shown:?}"
    );

    rise::mark_as_risen(app.world_mut(), farm);
    let stunned = {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        registry.register_entity_buff(
            "stunned",
            EntityBuffDef {
                effects: vec![EntityEffect::Disable],
                lasting: Lasting::Forever,
                stack_rule: StackRule::Ignore,
                interrupted_by: Vec::new(),
            },
        )
    };
    assert_eq!(
        game_loop::buffs::apply_entity_buff(app.world_mut(), farm, stunned),
        Bearing::Borne
    );
    let shown = panel_text(&mut app);
    assert_eq!(
        panel_field(&shown, "Status"),
        Some("Status: Disabled"),
        "a buff outage reads disabled: {shown:?}"
    );
    assert_eq!(
        panel_field(&shown, "Buffs"),
        Some("Buffs: Stunned"),
        "{shown:?}"
    );
}

#[test]
fn supply_readout_rounds_and_turns_red_on_what_it_shows() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    app.world_mut()
        .spawn((SupplyText, Text::new(""), TextColor::default()));
    utils::create_entity(app.world_mut(), "farm", utils::cell(24, 24), Some(0))
        .expect("the demo content defines a farm");
    let (grunt, _) = utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    let laden = {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        registry.register_entity_buff(
            "laden",
            EntityBuffDef {
                effects: vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                    EntityModifier {
                        stat: EntityStatId::SUPPLY_COST,
                        op: ModifierOp::FlatAdd,
                        magnitude: "4.5".parse().expect("4.5 is a value"),
                    },
                ]))],
                lasting: Lasting::Forever,
                stack_rule: StackRule::Ignore,
                interrupted_by: Vec::new(),
            },
        )
    };
    assert_eq!(
        game_loop::buffs::apply_entity_buff(app.world_mut(), grunt, laden),
        Bearing::Borne
    );
    utils::run_ticks(&mut app, 1);
    assert_eq!(supply::provided(app.world(), 0), FixedU64::from_num(6));
    assert_eq!(supply::used(app.world(), 0), utils::fixed("5.5"));

    // A grunt's 1 + 4.5 = 5.5 used, read as 6, against the farm's 6: red on
    // what is shown, though 5.5 of 6 would still admit a half.
    app.world_mut()
        .run_system_once(hud::update_supply)
        .expect("the supply system runs");
    let mut query = app.world_mut().query::<(&Text, &TextColor, &SupplyText)>();
    let (text, color, _) = query.single(app.world()).expect("one readout");
    assert_eq!(text.0, "Supply: 6/6");
    assert_eq!(color.0, Color::srgb(1.0, 0.35, 0.3));
}

#[test]
fn panel_names_pick_simulation_holds_disabled() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    spawn_panel(&mut app);
    // A gateway with no power of its own under it stands switched off.
    let (_, gateway) =
        utils::create_entity(app.world_mut(), "gateway", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a gateway");
    utils::select(&mut app, gateway, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);

    let shown = panel_text(&mut app);
    assert!(
        shown.contains("Disabled"),
        "an unpowered gateway reads disabled: {shown:?}"
    );
}

#[test]
fn panel_withholds_live_values_once_rival_pick_leaves_sight() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    spawn_panel(&mut app);
    // A rival's unit, lit by a scout of the side's own: what the side does not
    // own, it reads only while it makes it out.
    utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    let (entity, grunt) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(22, 20), Some(1))
            .expect("the demo content defines a grunt");
    utils::run_ticks(&mut app, 2);
    utils::select(&mut app, grunt, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    // The stamp the sighting pass would write for a lit rival, by hand: the
    // panel reads the stamp, and an entity never stamped reads as unseen.
    app.world_mut()
        .entity_mut(entity)
        .insert(Sighted(Sighting::Seen));
    assert!(panel_text(&mut app).contains("Health: "));

    app.world_mut()
        .entity_mut(entity)
        .insert(Sighted(Sighting::Unseen));

    let shown = panel_text(&mut app);
    assert!(
        shown.contains("Out of sight"),
        "the panel says the side has lost it: {shown:?}"
    );
    assert!(
        !shown.contains("Health: "),
        "health is not read off an entity the side cannot see: {shown:?}"
    );
    assert!(
        !shown.contains("Speed"),
        "nor is anything else live: {shown:?}"
    );
}

#[test]
fn glimpsed_rival_pick_withholds_live_values_too() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    spawn_panel(&mut app);
    utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    let (entity, grunt) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(22, 20), Some(1))
            .expect("the demo content defines a grunt");
    utils::run_ticks(&mut app, 2);
    utils::select(&mut app, grunt, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);

    // A glimpse places an entity without making it out, so it reads no better
    // than an unseen one.
    app.world_mut()
        .entity_mut(entity)
        .insert(Sighted(Sighting::Glimpsed));

    let shown = panel_text(&mut app);
    assert!(shown.contains("Out of sight"), "{shown:?}");
    assert!(!shown.contains("Health: "), "{shown:?}");
}

#[test]
fn panel_reports_own_pick_that_carries_no_sighting() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    spawn_panel(&mut app);
    let (entity, grunt) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a grunt");
    utils::select(&mut app, grunt, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);

    // A worker down a mine or inside the site it raises is off the map, and
    // the sighting rule calls that unseen for its own side too. Its owner
    // still knows what it has.
    app.world_mut()
        .entity_mut(entity)
        .insert(Sighted(Sighting::Unseen));

    let shown = panel_text(&mut app);
    assert!(
        shown.contains("Health: "),
        "a side reads its own wherever they are: {shown:?}"
    );
    assert!(
        !shown.contains("Out of sight"),
        "and is never told it has lost them: {shown:?}"
    );
}

#[test]
fn panel_keeps_own_pick_that_goes_off_map() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    spawn_panel(&mut app);
    let (entity, grunt) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a grunt");
    utils::select(&mut app, grunt, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    assert!(panel_text(&mut app).contains("Health: "));

    // Into a mine or aboard a wagon, the pick stays a pick: its side reads it
    // where it is.
    spawn::hide_entity(app.world_mut(), entity, Inside::Nothing);
    let shown = panel_text(&mut app);
    assert!(
        shown.contains("Health: "),
        "a side reads its own off the map too: {shown:?}"
    );
}

#[test]
fn panel_reads_selection_only_while_seat_commands() {
    for (seat, named, left_out) in [
        (Seat::Commanding, "Grunt", "Barracks"),
        (Seat::Watching(Watcher::Observer), "Barracks", "Grunt"),
        (Seat::Watching(Watcher::Defeated), "Barracks", "Grunt"),
        (Seat::Watching(Watcher::Decided), "Barracks", "Grunt"),
    ] {
        let mut app = match seat {
            Seat::Commanding => card_app(),
            Seat::Watching(watcher) => watcher_app(watcher),
        };
        spawn_panel(&mut app);
        let (_, grunt) =
            utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
                .expect("the demo content defines a grunt");
        let (_, barracks) =
            utils::create_entity(app.world_mut(), "barracks", utils::cell(24, 20), Some(0))
                .expect("the demo content defines a barracks");
        app.world_mut()
            .resource_mut::<Selection>()
            .set(0, vec![grunt]);
        app.world_mut().insert_resource(Inspected(vec![barracks]));

        let shown = panel_text(&mut app);
        assert!(shown.contains(named), "{seat:?}: {shown:?}");
        assert!(!shown.contains(left_out), "{seat:?}: {shown:?}");
    }
}

//
// ─── Command card ───────────────────────────────────────────────────────────
//

#[test]
fn rebuilding_command_card_leaves_one_button_of_each_kind() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    app.world_mut().init_resource::<Inspected>();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    // A barracks trains and a blacksmith researches, so one card carries both
    // of the cancel buttons the rebuild has to clear.
    let (_, barracks) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a barracks");
    app.world_mut().insert_resource(Leading(Some(barracks)));

    // Three builds of the same card: the first raises the buttons, and each
    // rebuild must clear what the last one left behind.
    for _ in 0..3 {
        app.world_mut().resource_mut::<Leading>().set_changed();
        app.world_mut()
            .run_system_once(hud::update_command_card)
            .expect("the command card system runs");
    }

    assert_eq!(
        count(&mut app, |button| matches!(
            button,
            hud::CardButton::CancelTrain
        )),
        1,
        "one cancel-training button stands, whatever the card rebuilt"
    );
    assert_eq!(
        count(&mut app, |button| matches!(
            button,
            hud::CardButton::Train(_)
        )),
        1,
        "and the train button it sits beside is not doubled either"
    );

    // The same for a card whose building researches rather than trains.
    let (_, blacksmith) =
        utils::create_entity(app.world_mut(), "blacksmith", utils::cell(26, 26), Some(0))
            .expect("the demo content defines a blacksmith");
    for _ in 0..3 {
        app.world_mut().insert_resource(Leading(Some(blacksmith)));
        app.world_mut()
            .run_system_once(hud::update_command_card)
            .expect("the command card system runs");
    }
    assert_eq!(
        count(&mut app, |button| matches!(
            button,
            hud::CardButton::CancelResearch
        )),
        1,
        "one cancel-research button stands, whatever the card rebuilt"
    );
    assert_eq!(
        count(&mut app, |button| matches!(
            button,
            hud::CardButton::CancelTrain
        )),
        0,
        "and the trainer's button went with the card that carried it"
    );
}

#[test]
fn pressing_cancel_unit_sends_one_command_for_leading_trainer() {
    let mut app = card_input_app();
    let (_, barracks) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a barracks");
    app.world_mut().insert_resource(Leading(Some(barracks)));

    push_card(&mut app, hud::CardButton::CancelTrain);

    assert_eq!(
        app.world().resource::<PendingInput>().queued(),
        [PlayerCommand::CancelTrain {
            trainer: barracks,
            slot: 0,
        }],
        "slot 0 is the unit in progress"
    );
}

#[test]
fn stop_comes_last_on_card_of_walker_and_is_never_refused() {
    let mut app = card_input_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));

    // A walking grunt holds an order Stop drops: its card offers Stop, last
    // and not refused.
    let (entity, grunt) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a grunt");
    hold_walk(&mut app, entity);
    lead(&mut app, vec![grunt]);
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    judge_card(&mut app);
    let card = app
        .world_mut()
        .query_filtered::<&Children, With<hud::CommandCard>>()
        .single(app.world())
        .expect("one command card")
        .to_vec();
    let buttons: Vec<hud::CardButton> = card
        .iter()
        .map(|&child| {
            app.world()
                .get::<hud::CardButton>(child)
                .expect("a card child is a button")
                .clone()
        })
        .collect();
    assert_eq!(
        (
            buttons
                .iter()
                .filter(|button| **button == hud::CardButton::Stop)
                .count(),
            buttons.last()
        ),
        (1, Some(&hud::CardButton::Stop))
    );
    assert!(!refused(&mut app, |button| matches!(
        button,
        hud::CardButton::Stop
    )));
}

#[test]
fn stop_comes_and_goes_with_order_to_stop() {
    let mut app = card_input_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    let (entity, grunt) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a grunt");
    lead(&mut app, vec![grunt]);
    // One system run again and again, so the card sees the leading entity
    // unchanged after the first run.
    let card = app.world_mut().register_system(hud::update_command_card);
    let stops = |app: &mut App| {
        app.world_mut()
            .run_system(card)
            .expect("the command card system runs");
        app.world_mut().flush();
        count(app, |button| matches!(button, hud::CardButton::Stop))
    };

    // An idle grunt has nothing to stop; a walk brings Stop, and the walk
    // gone takes it away.
    let idle = stops(&mut app);
    hold_walk(&mut app, entity);
    let walking = stops(&mut app);
    app.world_mut()
        .get_mut::<OrderQueueComponent>(entity)
        .expect("simulation entities carry an order queue")
        .0
        .clear();
    assert_eq!((idle, walking, stops(&mut app)), (0, 1, 0));
}

#[test]
fn stop_is_absent_while_every_order_survives_it() {
    let mut app = card_input_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));

    // A blacksmith researching holds nothing Stop drops: its card has no
    // Stop.
    let (entity, blacksmith) =
        utils::create_entity(app.world_mut(), "blacksmith", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a blacksmith");
    hold_research(&mut app, entity);
    lead(&mut app, vec![blacksmith]);
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");

    assert_eq!(
        count(&mut app, |button| matches!(button, hud::CardButton::Stop)),
        0
    );
}

#[test]
fn stop_shows_for_order_queued_ahead_of_one_that_goes_on() {
    let mut app = card_input_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));

    // A barracks to lift off, a training queued behind: the training goes on
    // through Stop, the lift-off drops, so the card offers Stop.
    let (entity, barracks) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a barracks");
    let mut queue = app
        .world_mut()
        .get_mut::<OrderQueueComponent>(entity)
        .expect("simulation entities carry an order queue");
    queue.push(
        Order::Morph {
            type_name: "barracks_aloft".to_string(),
        },
        None,
    );
    queue.push(Order::Train, None);
    lead(&mut app, vec![barracks]);
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");

    assert_eq!(
        count(&mut app, |button| matches!(button, hud::CardButton::Stop)),
        1
    );
}

// A blacksmith researching leads a selection holding a walking grunt: the
// grunt's walk brings Stop only while the grunt is one Stop commands, the
// player's own, on the map and alive.
#[rstest]
// The player's own grunt walking on the map brings Stop.
#[case::own_walker(0, stay, 1)]
// Player 1's grunt is not the player's to stop.
#[case::other_players_walker(1, stay, 0)]
// A grunt aboard a zeppelin is off the map, which Stop skips.
#[case::walker_aboard(0, board, 0)]
// A slain grunt dying is no longer alive.
#[case::walker_dying(0, slay, 0)]
fn stop_follows_walking_body_behind_researching_leader(
    #[case] walker_owner: PlayerId,
    #[case] fate: fn(&mut App, Entity, SimulationId),
    #[case] stops: usize,
) {
    let mut app = card_input_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    let (smithy, blacksmith) =
        utils::create_entity(app.world_mut(), "blacksmith", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a blacksmith");
    let (walker, grunt) = utils::create_entity(
        app.world_mut(),
        "grunt",
        utils::cell(24, 24),
        Some(walker_owner),
    )
    .expect("the demo content defines a grunt");
    hold_research(&mut app, smithy);
    hold_walk(&mut app, walker);
    fate(&mut app, walker, grunt);
    lead(&mut app, vec![blacksmith, grunt]);
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");

    assert_eq!(
        count(&mut app, |button| matches!(button, hud::CardButton::Stop)),
        stops
    );
}

#[test]
fn card_led_by_other_players_body_stays_put_beside_own_walker() {
    let mut app = card_input_app();
    let card = app
        .world_mut()
        .spawn((hud::CommandCard, Node::default()))
        .id();

    // Player 1's grunt leads a selection holding player 0's walking grunt:
    // the card shows no buttons and is not rebuilt again and again, so what
    // it holds stays.
    let (_, foreign) = utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(1))
        .expect("the demo content defines a grunt");
    let (walker, grunt) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(24, 24), Some(0))
            .expect("the demo content defines a grunt");
    hold_walk(&mut app, walker);
    lead(&mut app, vec![foreign, grunt]);
    let update = app.world_mut().register_system(hud::update_command_card);
    let run = |app: &mut App| {
        app.world_mut()
            .run_system(update)
            .expect("the command card system runs");
        app.world_mut().flush();
    };
    run(&mut app);
    let kept = app.world_mut().spawn(ChildOf(card)).id();
    run(&mut app);

    assert!(app.world().get_entity(kept).is_ok());
}

#[test]
fn pressing_stop_sends_one_stop() {
    let mut app = card_input_app();
    let (entity, grunt) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a grunt");
    hold_walk(&mut app, entity);
    lead(&mut app, vec![grunt]);

    push_card(&mut app, hud::CardButton::Stop);

    assert_eq!(
        app.world().resource::<PendingInput>().queued(),
        [PlayerCommand::Stop]
    );
}

#[test]
fn stop_key_sends_one_stop() {
    let mut app = card_app();
    let (_, grunt) = utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, vec![grunt]);

    press_stop_key(&mut app);

    assert_eq!(
        app.world().resource::<PendingInput>().queued(),
        [PlayerCommand::Stop]
    );
}

#[test]
fn stop_key_with_empty_selection_sends_nothing() {
    let mut app = card_app();

    press_stop_key(&mut app);

    assert!(app.world().resource::<PendingInput>().queued().is_empty());
}

#[test]
fn pressing_cancel_research_on_idle_researcher_sends_nothing() {
    let mut app = card_input_app();
    let (_, blacksmith) =
        utils::create_entity(app.world_mut(), "blacksmith", utils::cell(24, 24), Some(0))
            .expect("the demo content defines a blacksmith");
    app.world_mut().insert_resource(Leading(Some(blacksmith)));

    push_card(&mut app, hud::CardButton::CancelResearch);

    assert!(
        app.world().resource::<PendingInput>().queued().is_empty(),
        "a researcher working nothing has no topic to name"
    );
}

#[test]
fn pressing_cancel_research_names_topic_from_researcher_own_queue() {
    let mut app = card_input_app();
    let (entity, blacksmith) =
        utils::create_entity(app.world_mut(), "blacksmith", utils::cell(24, 24), Some(0))
            .expect("the demo content defines a blacksmith");
    let iron = app
        .world()
        .resource::<ContentRegistry>()
        .research("iron_weapons")
        .expect("the demo content defines iron weapons");
    app.world_mut()
        .get_mut::<OrderQueueComponent>(entity)
        .expect("simulation entities carry an order queue")
        .push(Order::Research { research: iron }, None);
    app.world_mut().insert_resource(Leading(Some(blacksmith)));

    push_card(&mut app, hud::CardButton::CancelResearch);

    assert_eq!(
        app.world().resource::<PendingInput>().queued(),
        [PlayerCommand::CancelResearch {
            researcher: blacksmith,
            research: iron,
        }],
    );
}

#[test]
fn rising_card_offers_cancel_unless_it_is_summon() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    let (farm, farm_id) =
        utils::create_rising(app.world_mut(), "farm", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a farm");
    let raise_burrow = app
        .world()
        .resource::<ContentRegistry>()
        .skill("raise_burrow")
        .expect("the demo content defines raise_burrow");
    app.world_mut().insert_resource(Leading(Some(farm_id)));

    let warp_gate = app
        .world()
        .resource::<ContentRegistry>()
        .type_id("warp_gate")
        .expect("the demo content defines a warp gate");
    // A founded site or a unit warping in can be called off; a summon is a
    // cast that has landed.
    for (origin, buttons) in [
        (RiseOrigin::Founded { payer: Some(0) }, 1),
        (
            RiseOrigin::Warped {
                warper_type: warp_gate,
                payer: 0,
                ready_at: 0,
            },
            1,
        ),
        (
            RiseOrigin::Summoned {
                skill: raise_burrow,
            },
            0,
        ),
    ] {
        app.world_mut()
            .get_mut::<RisingComponent>(farm)
            .expect("a rising entity carries its rising state")
            .origin = origin;
        app.world_mut().resource_mut::<Leading>().set_changed();
        app.world_mut()
            .run_system_once(hud::update_command_card)
            .expect("the command card system runs");
        assert_eq!(
            count(&mut app, |button| matches!(
                button,
                hud::CardButton::CancelBuild
            )),
            buttons,
            "{origin:?}"
        );
    }
}

#[test]
fn card_buttons_act_on_release() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    let (_, barracks) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a barracks");
    app.world_mut().insert_resource(Leading(Some(barracks)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");

    let mut query = app
        .world_mut()
        .query_filtered::<&Activation, With<hud::CardButton>>();
    let edges: Vec<Activation> = query.iter(app.world()).copied().collect();
    // A fresh barracks: train a marine, lift off, cancel the unit in
    // training.
    assert_eq!(edges, vec![Activation::Release; 3]);
}

#[test]
fn cancel_buttons_refuse_with_nothing_to_call_off() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));

    // A barracks with nothing queued: the cancel-unit button is raised with
    // the card and refused by the availability pass, since there is nothing
    // to call off; one entry queued brings it back.
    let (entity, barracks) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a barracks");
    app.world_mut().insert_resource(Leading(Some(barracks)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    assert!(!refused(&mut app, |button| matches!(
        button,
        hud::CardButton::CancelTrain
    )));

    judge_card(&mut app);
    assert!(
        refused(&mut app, |button| matches!(
            button,
            hud::CardButton::CancelTrain
        )),
        "an empty train queue is nothing to call off"
    );

    app.world_mut()
        .get_mut::<TrainQueueComponent>(entity)
        .expect("a trainer carries a train queue")
        .0
        .push_back("grunt".to_string());
    judge_card(&mut app);
    assert!(
        !refused(&mut app, |button| matches!(
            button,
            hud::CardButton::CancelTrain
        )),
        "one entry queued is one to call off"
    );

    // The same for a researcher, whose topic sits in its order queue.
    let (entity, blacksmith) =
        utils::create_entity(app.world_mut(), "blacksmith", utils::cell(26, 26), Some(0))
            .expect("the demo content defines a blacksmith");
    app.world_mut().insert_resource(Leading(Some(blacksmith)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    assert!(!refused(&mut app, |button| matches!(
        button,
        hud::CardButton::CancelResearch
    )));

    judge_card(&mut app);
    assert!(
        refused(&mut app, |button| matches!(
            button,
            hud::CardButton::CancelResearch
        )),
        "a researcher working nothing has nothing to call off"
    );

    let iron = app
        .world()
        .resource::<ContentRegistry>()
        .research("iron_weapons")
        .expect("the demo content defines iron weapons");
    app.world_mut()
        .get_mut::<OrderQueueComponent>(entity)
        .expect("simulation entities carry an order queue")
        .push(Order::Research { research: iron }, None);
    judge_card(&mut app);
    assert!(
        !refused(&mut app, |button| matches!(
            button,
            hud::CardButton::CancelResearch
        )),
        "a topic under way is one to call off"
    );
}

#[test]
fn hovered_card_button_names_its_price_or_what_it_lacks() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));

    // A factory with no tech lab docked and no siege tech: the tank's button
    // is refused and says what either branch would take; the wraith's is live
    // and says what it costs — 150 gold, 100 wood and 90 ticks, 4.5 Seconds.
    let (_, factory) =
        utils::create_entity(app.world_mut(), "factory", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a factory");
    app.world_mut().insert_resource(Leading(Some(factory)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");

    let buttons: Vec<Entity> = app
        .world_mut()
        .query::<(Entity, &hud::CardButton)>()
        .iter(app.world())
        .filter_map(|(entity, button)| {
            matches!(button, hud::CardButton::Train(_)).then_some(entity)
        })
        .collect();
    assert_eq!(buttons.len(), 2, "a tank and a wraith");
    assert_eq!(
        hover_each(&mut app, |button| matches!(
            button,
            hud::CardButton::Train(_)
        )),
        vec![
            "150 Gold, 100 Wood, 4.5 Seconds".to_string(),
            "Needs (a Tech Lab docked or Siege Tech)".to_string(),
        ]
    );

    // Nothing hovered, nothing said.
    for button in &buttons {
        app.world_mut().entity_mut(*button).insert(Hovered(false));
    }
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "");
}

#[test]
fn hovered_skill_names_its_cost_or_why_it_cannot_cast() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    let (archer, archer_id) =
        utils::create_entity(app.world_mut(), "archer", utils::cell(20, 20), Some(0))
            .expect("the demo content defines an archer");
    app.world_mut().insert_resource(Leading(Some(archer_id)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    hover_only(&mut app, |button| {
        matches!(button, hud::CardButton::Skill(_))
    });

    // Battle focus: 30 energy, and 80 ticks of cooldown, 4 Seconds.
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "30 Energy, 4 Seconds Cooldown");

    let battle_focus = app
        .world()
        .resource::<ContentRegistry>()
        .skill("battle_focus")
        .expect("the demo content defines battle focus");
    app.world_mut()
        .get_mut::<SkillsComponent>(archer)
        .expect("an archer carries its skills")
        .start_cooldown(battle_focus, 80);
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "Cooling down");

    app.world_mut()
        .get_mut::<SkillsComponent>(archer)
        .unwrap()
        .reset_cooldown(battle_focus);
    // Led by a rising entity: whatever the skill, it cannot cast yet.
    let (_, farm_id) = utils::create_rising(app.world_mut(), "farm", utils::cell(28, 20), Some(0))
        .expect("the demo content defines a farm");
    app.world_mut().insert_resource(Leading(Some(farm_id)));
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "Still under construction");

    app.world_mut().insert_resource(Leading(Some(archer_id)));
    let stunned = {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        registry.register_entity_buff(
            "stunned",
            EntityBuffDef {
                effects: vec![EntityEffect::Disable],
                lasting: Lasting::Forever,
                stack_rule: StackRule::Ignore,
                interrupted_by: Vec::new(),
            },
        )
    };
    assert_eq!(
        game_loop::buffs::apply_entity_buff(app.world_mut(), archer, stunned),
        Bearing::Borne
    );
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "Switched off");
    // Switched off while cooling down: the caster's state is named first.
    app.world_mut()
        .get_mut::<SkillsComponent>(archer)
        .unwrap()
        .start_cooldown(battle_focus, 80);
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "Switched off");

    // Led by something that knows no battle focus, or by nothing at all.
    let (_, grunt_id) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(24, 20), Some(0))
            .expect("the demo content defines a grunt");
    app.world_mut().insert_resource(Leading(Some(grunt_id)));
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "It cannot cast this");
    app.world_mut().insert_resource(Leading(None));
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "Nothing selected can cast it");
}

#[test]
fn hovered_skill_names_ground_it_needs() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    let (_, naga_id) = utils::create_entity(app.world_mut(), "naga", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a naga");
    app.world_mut().insert_resource(Leading(Some(naga_id)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    hover_only(&mut app, |button| {
        matches!(button, hud::CardButton::Skill(_))
    });

    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "Needs standing on Deep Water (Ground)");
}

#[test]
fn armed_skill_names_why_it_refuses_hovered_target() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    let (_, shaman_id) =
        utils::create_entity(app.world_mut(), "shaman", utils::cell(30, 30), Some(0))
            .expect("the demo content defines a shaman");
    let (_, barracks_id) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a barracks");
    let second_wind = app
        .world()
        .resource::<ContentRegistry>()
        .skill("second_wind")
        .expect("the demo content defines second wind");
    app.world_mut().insert_resource(Leading(Some(shaman_id)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    app.world_mut()
        .insert_resource(InputMode::Targeting(TargetedOrder::Skill(second_wind)));

    // Second wind mends only the biological: a barracks is not one.
    app.world_mut()
        .insert_resource(AimHover(Some(SkillTarget::Entity(barracks_id))));
    app.world_mut()
        .run_system_once(input::judge_aim)
        .expect("the aim judge runs");
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "Not something it can be cast on");

    // Over nothing, the line has no refusal to name.
    app.world_mut().insert_resource(AimHover(None));
    app.world_mut()
        .run_system_once(input::judge_aim)
        .expect("the aim judge runs");
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "");
}

#[test]
fn hovered_aim_past_transient_reach_reads_out_of_reach() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    let (_, huntress_id) =
        utils::create_entity(app.world_mut(), "huntress", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a huntress");
    // A second huntress sees round the far cell, so the landing is sighted.
    utils::create_entity(app.world_mut(), "huntress", utils::cell(32, 20), Some(0))
        .expect("the demo content defines a huntress");
    utils::run_ticks(&mut app, 1);
    let dash = app
        .world()
        .resource::<ContentRegistry>()
        .skill("dash")
        .expect("the demo content defines dash");
    app.world_mut().insert_resource(Leading(Some(huntress_id)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    app.world_mut()
        .insert_resource(InputMode::Targeting(TargetedOrder::Skill(dash)));

    // Ten cells off, past its four: cast transient, it never walks there.
    app.world_mut()
        .insert_resource(AimHover(Some(SkillTarget::Cell(utils::cell(30, 20)))));
    app.world_mut()
        .run_system_once(input::judge_aim)
        .expect("the aim judge runs");
    assert_eq!(
        *app.world().resource::<AimVerdict>(),
        AimVerdict::OutOfReach
    );
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "Out of reach");

    // Three cells off, within it.
    app.world_mut()
        .insert_resource(AimHover(Some(SkillTarget::Cell(utils::cell(23, 20)))));
    app.world_mut()
        .run_system_once(input::judge_aim)
        .expect("the aim judge runs");
    assert_eq!(*app.world().resource::<AimVerdict>(), AimVerdict::Takes);
}

#[test]
fn armed_skill_stays_armed_while_its_leader_can_cast_it() {
    let mut app = card_app();
    let (archer, archer_id) =
        utils::create_entity(app.world_mut(), "archer", utils::cell(20, 20), Some(0))
            .expect("the demo content defines an archer");
    let (_, other_id) =
        utils::create_entity(app.world_mut(), "archer", utils::cell(24, 20), Some(0))
            .expect("the demo content defines an archer");
    let (_, grunt_id) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(28, 20), Some(0))
            .expect("the demo content defines a grunt");
    let battle_focus = app
        .world()
        .resource::<ContentRegistry>()
        .skill("battle_focus")
        .expect("the demo content defines battle focus");
    let armed = || InputMode::Targeting(TargetedOrder::Skill(battle_focus));
    let is_armed = |app: &App| {
        matches!(
            *app.world().resource::<InputMode>(),
            InputMode::Targeting(TargetedOrder::Skill(skill)) if skill == battle_focus
        )
    };
    let disarm = |app: &mut App| {
        app.world_mut()
            .run_system_once(input::disarm_lost_caster)
            .expect("the disarm system runs");
    };
    app.world_mut().insert_resource(armed());

    // Led by an archer, then by another: both cast it, so it stays armed.
    app.world_mut().insert_resource(Leading(Some(archer_id)));
    disarm(&mut app);
    assert!(is_armed(&app));
    app.world_mut().insert_resource(Leading(Some(other_id)));
    disarm(&mut app);
    assert!(is_armed(&app));

    // Led by a grunt, whose type carries no battle focus: disarmed.
    app.world_mut().insert_resource(Leading(Some(grunt_id)));
    disarm(&mut app);
    assert!(!is_armed(&app));

    // Armed again, its archer taken by player 1: disarmed.
    app.world_mut().insert_resource(armed());
    app.world_mut().insert_resource(Leading(Some(archer_id)));
    owner_change::hand_over(app.world_mut(), archer, 1, SimulationId(999), Lean::Nothing);
    disarm(&mut app);
    assert!(!is_armed(&app));
}

#[test]
fn hovered_skill_names_health_it_costs() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    let frenzy_ritual = app
        .world()
        .resource::<ContentRegistry>()
        .research("frenzy_ritual")
        .expect("the demo content defines the frenzy ritual");
    app.world_mut()
        .resource_mut::<PlayerResearch>()
        .mark_completed(0, frenzy_ritual);
    let (_, grunt) = utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    app.world_mut().insert_resource(Leading(Some(grunt)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    hover_only(&mut app, |button| {
        matches!(button, hud::CardButton::Skill(_))
    });

    // Blood rite: 10 gold and 8 health, and 160 ticks of cooldown, 8 Seconds.
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "10 Gold, 8 Health, 8 Seconds Cooldown");
}

#[test]
fn cooldowns_leave_last_selections_skill_buttons_alone_until_card_rebuilds() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    let (_, grunt) = utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    app.world_mut().insert_resource(Leading(Some(grunt)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    let before = skill_button_labels(&mut app);

    // The selection moves to a caster without the grunt's blood rite before
    // the card is rebuilt for it.
    let (_, necromancer) =
        utils::create_entity(app.world_mut(), "necromancer", utils::cell(24, 20), Some(0))
            .expect("the demo content defines a necromancer");
    app.world_mut().insert_resource(Leading(Some(necromancer)));
    app.world_mut()
        .run_system_once(hud::update_skill_cooldowns)
        .expect("the cooldown labels update");

    assert_eq!(skill_button_labels(&mut app), before);
}

#[test]
fn cooldown_writes_only_skill_buttons_label() {
    let mut app = card_app();
    let (_, grunt) = utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    app.world_mut().insert_resource(Leading(Some(grunt)));
    let blood_rite = app
        .world()
        .resource::<ContentRegistry>()
        .skill("blood_rite")
        .expect("the demo content defines blood rite");
    let skill_button = app
        .world_mut()
        .spawn((
            hud::CardButton::Skill(blood_rite),
            children![button::label("", 15.0), Text::new("Q")],
        ))
        .id();

    app.world_mut()
        .run_system_once(hud::update_skill_cooldowns)
        .expect("the cooldown labels update");

    let children: Vec<Entity> = app
        .world()
        .get::<Children>(skill_button)
        .expect("a labeled button")
        .to_vec();
    let text = |child: Entity| app.world().get::<Text>(child).map(|text| text.0.clone());
    assert_eq!(text(children[0]), Some("Blood Rite".to_string()));
    assert_eq!(text(children[1]), Some("Q".to_string()));
}

#[test]
fn cooldown_writes_only_player_skill_buttons_label() {
    let mut app = card_app();
    let war_drums = app
        .world()
        .resource::<ContentRegistry>()
        .skill("war_drums")
        .expect("the demo content defines war drums");
    let skill_button = app
        .world_mut()
        .spawn((
            hud::CardButton::PlayerSkill(war_drums),
            children![button::label("", 15.0), Text::new("W")],
        ))
        .id();

    app.world_mut()
        .run_system_once(hud::update_player_skill_cooldown)
        .expect("the cooldown label updates");

    let children: Vec<Entity> = app
        .world()
        .get::<Children>(skill_button)
        .expect("a labeled button")
        .to_vec();
    let text = |child: Entity| app.world().get::<Text>(child).map(|text| text.0.clone());
    assert_eq!(text(children[0]), Some("War Drums".to_string()));
    assert_eq!(text(children[1]), Some("W".to_string()));
}

#[test]
fn leading_entity_changing_owner_loses_its_skill_buttons() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    // One system kept across runs, so it rebuilds only on what changed.
    let card = app.world_mut().register_system(hud::update_command_card);
    let (archer, archer_id) =
        utils::create_entity(app.world_mut(), "archer", utils::cell(20, 20), Some(0))
            .expect("the demo content defines an archer");
    app.world_mut().insert_resource(Leading(Some(archer_id)));
    for _ in 0..2 {
        app.world_mut()
            .run_system(card)
            .expect("the command card system runs");
    }
    assert_eq!(skill_button_labels(&mut app).len(), 1, "battle focus");

    // Taken by player 1 while still leading the selection: its card is
    // rebuilt as another side's, with no skills to offer.
    owner_change::hand_over(app.world_mut(), archer, 1, SimulationId(999), Lean::Nothing);
    app.world_mut()
        .run_system(card)
        .expect("the command card system runs");
    assert!(skill_button_labels(&mut app).is_empty());
}

#[test]
fn hovered_player_skill_names_its_price_and_cooldown() {
    let mut app = card_app();
    app.world_mut().insert_resource(Leading(None));
    app.world_mut()
        .run_system_once(hud::set_up_hud)
        .expect("the HUD sets up");
    app.world_mut()
        .resource_mut::<PlayerResources>()
        .add(0, "gold", 50);
    hover_only(&mut app, |button| {
        matches!(button, hud::CardButton::PlayerSkill(_))
    });

    // War drums: 50 gold, and 300 ticks of cooldown, 15 Seconds.
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "50 Gold, 15 Seconds Cooldown");
}

#[test]
fn hovered_build_buttons_name_their_price_and_time() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    app.world_mut()
        .resource_mut::<PlayerResources>()
        .add(0, "gold", 1000);
    let (_, drone) = utils::create_entity(app.world_mut(), "drone", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a drone");
    app.world_mut().insert_resource(Leading(Some(drone)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");

    // A tunnel is 100 gold and 50 wood in 80 ticks, 4 Seconds; a warren 150 gold
    // and 150 wood in 100, 5 Seconds; a spawning pit 200 gold and 100 wood in 120,
    // 6 Seconds; a tumor 25 gold in 40, 2 Seconds; a hatchery 400 gold in 200, 10 Seconds.
    // With no spawning pit or hive standing, the acid nest and the tusker cavern
    // name what they need.
    assert_eq!(
        hover_each(&mut app, |button| matches!(
            button,
            hud::CardButton::Build(_)
        )),
        vec![
            "100 Gold, 50 Wood, 4 Seconds".to_string(),
            "150 Gold, 150 Wood, 5 Seconds".to_string(),
            "200 Gold, 100 Wood, 6 Seconds".to_string(),
            "25 Gold, 2 Seconds".to_string(),
            "400 Gold, 10 Seconds".to_string(),
            "Needs a Hive".to_string(),
            "Needs a Spawning Pit".to_string(),
        ]
    );
}

#[test]
fn hovered_morph_names_its_price() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    app.world_mut()
        .resource_mut::<PlayerResources>()
        .add(0, "gold", 100);
    app.world_mut()
        .resource_mut::<PlayerResources>()
        .add(0, "wood", 100);
    let (_, tower) =
        utils::create_entity(app.world_mut(), "watch_tower", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a watch tower");
    utils::select(&mut app, tower, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut().insert_resource(Leading(Some(tower)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    hover_only(&mut app, |button| {
        matches!(button, hud::CardButton::Morph(_))
    });

    // Into a guard tower: 80 gold and 20 wood, and 60 ticks at 20 a second.
    judge_card(&mut app);
    assert_eq!(hint_text(&mut app), "80 Gold, 20 Wood, 3 Seconds");
}

#[test]
fn build_button_asks_nothing_of_ground_before_site_is_placed() {
    // On a field of land, a finished tunnel at (0, 0) never walks and stands
    // where a tunnel anchored at (0, 0) would rise: the card has no site yet,
    // so the button stands and its hint is the price — 100 gold, 50 wood, 80
    // ticks at 20 a second.
    let mut app = with_card_resources(utils::land_app_as(
        LocalRole::Player(0),
        MovementModel::Cell,
    ));
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    let (_, tunnel) = utils::create_entity(app.world_mut(), "tunnel", utils::cell(0, 0), Some(0))
        .expect("the demo content defines a tunnel");
    utils::select(&mut app, tunnel, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut().insert_resource(Leading(Some(tunnel)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    hover_only(&mut app, |button| {
        matches!(button, hud::CardButton::Build(_))
    });

    judge_card(&mut app);

    assert!(!refused(&mut app, |button| matches!(
        button,
        hud::CardButton::Build(_)
    )));
    assert_eq!(hint_text(&mut app), "100 Gold, 50 Wood, 4 Seconds");
}

#[test]
fn tunnel_under_construction_refuses_its_build_button() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    let (_, drone) = utils::create_entity(app.world_mut(), "drone", utils::cell(10, 20), Some(0))
        .expect("the demo content defines a drone");
    let (_, tunnel) = spawn::spawn_founded(
        app.world_mut(),
        "tunnel",
        spawn::At::Cell(utils::cell(20, 20)),
        Some(0),
        FieldReach::Initial,
        drone,
        RiseAttendance::Unattended { founder: drone },
        &[],
    )
    .expect("the tunnel fits at (20, 20)");
    utils::select(&mut app, tunnel, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut().insert_resource(Leading(Some(tunnel)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    hover_only(&mut app, |button| {
        matches!(button, hud::CardButton::Build(_))
    });

    judge_card(&mut app);

    assert!(refused(&mut app, |button| matches!(
        button,
        hud::CardButton::Build(_)
    )));
    assert_eq!(hint_text(&mut app), "Still under construction");
}

#[test]
fn bound_tunnel_refuses_its_build_button_naming_its_other_end() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    let (_, tunnel) = utils::create_entity(app.world_mut(), "tunnel", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a tunnel");
    spawn::spawn_founded(
        app.world_mut(),
        "tunnel",
        spawn::At::Cell(utils::cell(30, 20)),
        Some(0),
        FieldReach::Initial,
        tunnel,
        RiseAttendance::Unattended { founder: tunnel },
        &[],
    )
    .expect("the other end fits at (30, 20)");
    utils::select(&mut app, tunnel, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut().insert_resource(Leading(Some(tunnel)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    hover_only(&mut app, |button| {
        matches!(button, hud::CardButton::Build(_))
    });

    judge_card(&mut app);

    assert!(refused(&mut app, |button| matches!(
        button,
        hud::CardButton::Build(_)
    )));
    assert_eq!(hint_text(&mut app), "Already bound to its other end");
}

#[test]
fn unload_on_empty_burrow_is_refused() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    let (_, burrow) = utils::create_entity(app.world_mut(), "burrow", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a burrow");
    utils::select(&mut app, burrow, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut().insert_resource(Leading(Some(burrow)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    assert_eq!(refused_count(&mut app, unload), 0, "not judged yet");

    judge_card(&mut app);

    assert_eq!(
        count(&mut app, unload),
        2,
        "unload in place and unload to a point"
    );
    assert_eq!(
        refused_count(&mut app, unload),
        2,
        "nobody inside to let out"
    );

    // Pressed and let go through the pointer, a refused button is never
    // pushed: nothing is sent and nothing is armed.
    utils::count_pushes(&mut app);
    app.world_mut().add_observer(hud::card_input);
    for entity in buttons_of(&mut app, unload) {
        utils::press(&mut app, entity, PointerButton::Primary);
        utils::release(&mut app, entity, PointerButton::Primary);
    }
    assert_eq!(utils::pushes(&app), 0);
    assert!(app.world().resource::<PendingInput>().queued().is_empty());
    assert_matches!(app.world().resource::<InputMode>(), InputMode::Normal);
}

#[test]
fn warp_button_stands_while_another_selected_gate_may_warp() {
    let mut app = card_app();
    let (cooling_id, ready_id) = warp_card(&mut app);

    // Led by a cooling gate alone, no warp button stands; with a ready gate of
    // its type selected beside it, the zealot's does.
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, vec![cooling_id]);
    judge_card(&mut app);
    let alone = open_warp_buttons(&mut app);
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, vec![cooling_id, ready_id]);
    judge_card(&mut app);
    let beside = open_warp_buttons(&mut app);
    assert_eq!((alone, beside), (0, 1));
}

#[test]
fn warp_hint_names_leaders_refusal_only_while_no_gate_may_warp() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    let (leader_id, ready_id) = warp_card(&mut app);
    let leader = app
        .world()
        .resource::<EntityIndex>()
        .alive(leader_id)
        .expect("the leading gate stands");

    // Led by a cooling gate alone: its refusal.
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, vec![leader_id]);
    let alone = hover_each(&mut app, |button| {
        matches!(button, hud::CardButton::Warp(_))
    });
    // With a ready gate beside it: what the warp-in costs.
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, vec![leader_id, ready_id]);
    let beside = hover_each(&mut app, |button| {
        matches!(button, hud::CardButton::Warp(_))
    });
    // Led by a ready gate whose own warp-in is on its way, alone.
    let tick = app.world().resource::<GameSession>().tick();
    app.world_mut()
        .get_mut::<WarpComponent>(leader)
        .expect("a warp gate keeps its cooldown")
        .ready_at = 0;
    app.world_mut()
        .resource_mut::<WarpsSent>()
        .0
        .push(SentWarp {
            warper: leader_id,
            tick,
            cooldown_end: 0,
        });
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, vec![leader_id]);
    let sent = hover_each(&mut app, |button| {
        matches!(button, hud::CardButton::Warp(_))
    });
    // The zealot's and the stalker's, sorted; the stalker's 50 wood is more
    // than the player holds. The cooling leader's refusal for both; beside a
    // ready gate the zealot's price, 100 gold and 60 ticks, 3 Seconds, and the
    // leader's refusal for the stalker no gate may warp; alone again and
    // ready, the zealot's warp-in on its way and the stalker's price unmet.
    assert_eq!(
        (alone, beside, sent),
        (
            vec!["Cooling down".to_string(), "Cooling down".to_string()],
            vec![
                "100 Gold, 3 Seconds".to_string(),
                "Cooling down".to_string()
            ],
            vec![
                "Not enough resources".to_string(),
                "Warp-in on its way".to_string()
            ],
        )
    );
}

#[test]
fn pressing_warp_gates_warp_button_arms_warp_placement() {
    let mut app = card_input_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    let (_, gate) =
        utils::create_entity(app.world_mut(), "warp_gate", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a warp gate");
    utils::select(&mut app, gate, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut().insert_resource(Leading(Some(gate)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");

    // A warp gate trains nothing: its card lists warp buttons alone, the
    // zealot first.
    assert_eq!(
        count(&mut app, |button| matches!(
            button,
            hud::CardButton::Train(_)
        )),
        0
    );
    let first = buttons_of(&mut app, |button| {
        matches!(button, hud::CardButton::Warp(_))
    })[0];
    app.world_mut().trigger(button::Pushed { entity: first });

    assert!(app.world().resource::<PendingInput>().queued().is_empty());
    let mode = app.world().resource::<InputMode>();
    assert_matches!(mode, InputMode::PlacingWarp(unit) if unit == "zealot");
}

#[test]
fn refused_button_names_ground_and_layers_it_needs() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    register_diver(&mut app);
    let (_, diver_id) =
        utils::create_entity(app.world_mut(), "diver", utils::cell(20, 20), Some(0))
            .expect("the fixture registers a diver");
    app.world_mut().insert_resource(Leading(Some(diver_id)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    hover_only(&mut app, |button| {
        matches!(button, hud::CardButton::Morph(_))
    });

    // On land on the ground layer: touching either water on any layer is
    // unmet, the terrains in name order and the layers left unsaid as they
    // are all of them; not standing anywhere on the map on the ground layer
    // is unmet too, its layer named.
    judge_card(&mut app);
    assert_eq!(
        hint_text(&mut app),
        "Needs touching Deep Water or Shallow Water and not standing on the map (Ground)"
    );
}

#[test]
fn self_cast_its_buff_would_not_hold_on_is_refused_with_reason() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    register_diver(&mut app);
    let (_, dipper_id) =
        utils::create_entity(app.world_mut(), "dipper", utils::cell(20, 20), Some(0))
            .expect("the fixture registers a dipper");
    app.world_mut().insert_resource(Leading(Some(dipper_id)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    hover_only(&mut app, |button| {
        matches!(button, hud::CardButton::Skill(_))
    });

    // `dip` asks nothing, but on land the buff it puts on its caster would
    // not hold: the button is refused and says so.
    judge_card(&mut app);
    assert!(refused(&mut app, |button| matches!(
        button,
        hud::CardButton::Skill(_)
    )));
    assert_eq!(hint_text(&mut app), "The buff would not hold there");
}

#[test]
fn refused_button_names_unmet_part_of_requirement_tree() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    register_totem(&mut app);
    let (totem, totem_id) =
        utils::create_entity(app.world_mut(), "totem", utils::cell(20, 20), Some(0))
            .expect("the fixture registers a totem");
    // Hit this tick, and given an order it has not started.
    let tick = app.world().resource::<GameSession>().tick();
    last_hit::record(app.world_mut(), totem, totem_id, tick);
    app.world_mut()
        .get_mut::<OrderQueueComponent>(totem)
        .unwrap()
        .push(
            Order::Morph {
                type_name: "watch_tower".to_string(),
            },
            None,
        );
    app.world_mut().insert_resource(Leading(Some(totem_id)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    hover_only(&mut app, |button| {
        matches!(button, hud::CardButton::Morph(_))
    });

    // An `any` with no branch met names each branch; one with a branch met
    // (health at least a tenth) says nothing; an `all` names each unmet
    // branch and not the met one (sight at least 1). Under 0.34 of the
    // health reads 34%; 40 ticks idle is 2 seconds, 200 unhurt 10 seconds.
    judge_card(&mut app);
    assert_eq!(
        hint_text(&mut app),
        "Needs (a Spawning Pit or Frenzy Ritual) and health under 34% and energy at least 50 and Sight Range at least 99 and standing idle and 2 seconds idle and 10 seconds unhurt"
    );

    // Led by nothing, the button names the change it cannot start.
    app.world_mut().insert_resource(Leading(None));
    judge_card(&mut app);
    assert_eq!(
        hint_text(&mut app),
        "Nothing selected can become a Watch Tower now"
    );
}

#[test]
fn hovered_researches_name_their_price_and_time() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    let (_, blacksmith) =
        utils::create_entity(app.world_mut(), "blacksmith", utils::cell(26, 26), Some(0))
            .expect("the demo content defines a blacksmith");
    app.world_mut().insert_resource(Leading(Some(blacksmith)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");

    // Iron weapons: 100 gold, 50 wood and 200 ticks, 10 Seconds; vitality drill:
    // 80 gold, 40 wood and 160 ticks, 8 Seconds.
    assert_eq!(
        hover_each(&mut app, |button| matches!(
            button,
            hud::CardButton::Research(_)
        )),
        vec![
            "100 Gold, 50 Wood, 10 Seconds".to_string(),
            "80 Gold, 40 Wood, 8 Seconds".to_string(),
        ]
    );
}

#[test]
fn pressing_card_buttons_sends_their_commands() {
    let mut app = card_input_app();
    let (_, barracks) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a barracks");
    app.world_mut().insert_resource(Leading(Some(barracks)));
    let (iron, war_drums) = {
        let registry = app.world().resource::<ContentRegistry>();
        (
            registry
                .research("iron_weapons")
                .expect("the demo content defines iron weapons"),
            registry
                .skill("war_drums")
                .expect("the demo content defines war drums"),
        )
    };

    for (button, command) in [
        (
            hud::CardButton::Train("grunt".to_string()),
            PlayerCommand::TrainEntity {
                trainer: barracks,
                type_name: "grunt".to_string(),
            },
        ),
        (
            hud::CardButton::Research(iron),
            PlayerCommand::StartResearch {
                researcher: barracks,
                research: iron,
            },
        ),
        (
            hud::CardButton::Morph("guard_tower".to_string()),
            PlayerCommand::Morph {
                type_name: "guard_tower".to_string(),
                flush: true,
            },
        ),
        (
            hud::CardButton::PlayerSkill(war_drums),
            PlayerCommand::UseSkill {
                skill: war_drums,
                caster: SkillCasterRef::Player,
                target: None,
            },
        ),
        (
            hud::CardButton::CancelBuild,
            PlayerCommand::CancelBuild { site: barracks },
        ),
        (
            hud::CardButton::CancelMorph,
            PlayerCommand::CancelMorph { entity: barracks },
        ),
        (
            hud::CardButton::Unload,
            PlayerCommand::Unload {
                holder: barracks,
                at: None,
                flush: true,
            },
        ),
    ] {
        app.world_mut().insert_resource(PendingInput::default());
        push_card(&mut app, button.clone());

        assert_eq!(
            app.world().resource::<PendingInput>().queued(),
            [command],
            "{button:?}"
        );
        assert_matches!(app.world().resource::<InputMode>(), InputMode::Normal);
    }
}

#[test]
fn pressing_card_buttons_that_aim_arms_their_mode_and_sends_nothing() {
    let mut app = card_input_app();
    let (_, barracks) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a barracks");
    app.world_mut().insert_resource(Leading(Some(barracks)));

    push_card(&mut app, hud::CardButton::Load);
    assert_matches!(
        app.world().resource::<InputMode>(),
        InputMode::Targeting(TargetedOrder::Load)
    );

    push_card(&mut app, hud::CardButton::UnloadTo);
    assert_matches!(
        app.world().resource::<InputMode>(),
        InputMode::Targeting(TargetedOrder::Unload)
    );

    push_card(&mut app, hud::CardButton::Build("farm".to_string()));
    assert_matches!(
        app.world().resource::<InputMode>(),
        InputMode::PlacingBuild(site) if site == "farm"
    );

    assert!(app.world().resource::<PendingInput>().queued().is_empty());
}

#[test]
fn pressing_self_cast_skill_casts_from_every_selected_caster() {
    let mut app = card_input_app();
    let (_, first) = utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    let (_, second) = utils::create_entity(app.world_mut(), "grunt", utils::cell(22, 20), Some(0))
        .expect("the demo content defines a grunt");
    utils::select(&mut app, first, SelectMode::Replace);
    utils::select(&mut app, second, SelectMode::Add);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut().insert_resource(Leading(Some(first)));
    let blood_rite = app
        .world()
        .resource::<ContentRegistry>()
        .skill("blood_rite")
        .expect("the demo content defines blood rite");

    push_card(&mut app, hud::CardButton::Skill(blood_rite));

    let cast = |caster| PlayerCommand::UseSkill {
        skill: blood_rite,
        caster: SkillCasterRef::Entity(caster),
        target: None,
    };
    assert_eq!(
        app.world().resource::<PendingInput>().queued(),
        [cast(first), cast(second)]
    );
    assert_matches!(app.world().resource::<InputMode>(), InputMode::Normal);
}

#[test]
fn pressing_targeted_skill_arms_its_targeting() {
    let mut app = card_input_app();
    let (_, shaman) = utils::create_entity(app.world_mut(), "shaman", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a shaman");
    utils::select(&mut app, shaman, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut().insert_resource(Leading(Some(shaman)));
    let withering = app
        .world()
        .resource::<ContentRegistry>()
        .skill("withering")
        .expect("the demo content defines withering");

    push_card(&mut app, hud::CardButton::Skill(withering));

    assert!(app.world().resource::<PendingInput>().queued().is_empty());
    assert_matches!(
        app.world().resource::<InputMode>(),
        InputMode::Targeting(TargetedOrder::Skill(skill)) if *skill == withering
    );
}

#[test]
fn pressing_brood_button_selects_whole_brood() {
    let mut app = card_input_app();
    let (_, hatchery) =
        utils::create_entity(app.world_mut(), "hatchery", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a hatchery");
    let (_, larva) = utils::create_entity(app.world_mut(), "larva", utils::cell(26, 26), Some(0))
        .expect("the demo content defines a larva");
    app.world_mut().insert_resource(Leading(Some(hatchery)));

    push_card(&mut app, hud::CardButton::SelectBrood);

    // The hall has not bred yet: the larva is its whole brood.
    assert_eq!(
        app.world().resource::<PendingInput>().queued(),
        [PlayerCommand::SelectByIds {
            ids: vec![larva],
            mode: SelectMode::Replace,
        }]
    );
}

#[test]
fn brood_button_comes_and_goes_with_brood_while_leader_stays() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    let (_, hatchery) =
        utils::create_entity(app.world_mut(), "hatchery", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a hatchery");
    // The hall breeds its first larva on its first tick.
    utils::run_ticks(&mut app, 1);
    remove_brood(&mut app);
    app.world_mut().insert_resource(Leading(Some(hatchery)));
    let card = app.world_mut().register_system(hud::update_command_card);
    let brood_button = |button: &hud::CardButton| matches!(button, hud::CardButton::SelectBrood);

    app.world_mut()
        .run_system(card)
        .expect("the card system runs");
    assert_eq!(count(&mut app, brood_button), 0, "no brood yet");

    utils::create_entity(app.world_mut(), "larva", utils::cell(26, 26), Some(0))
        .expect("the demo content defines a larva");
    app.world_mut()
        .run_system(card)
        .expect("the card system runs");
    assert_eq!(count(&mut app, brood_button), 1, "the first broodling");

    remove_brood(&mut app);
    app.world_mut()
        .run_system(card)
        .expect("the card system runs");
    assert_eq!(count(&mut app, brood_button), 0, "the last one gone");
}

#[test]
fn cancel_morph_button_comes_and_goes_with_change_of_form() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut()
        .resource_mut::<PlayerResources>()
        .add(0, "gold", 100);
    app.world_mut()
        .resource_mut::<PlayerResources>()
        .add(0, "wood", 100);
    let (_, tower) =
        utils::create_entity(app.world_mut(), "watch_tower", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a watch tower");
    utils::select(&mut app, tower, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut().insert_resource(Leading(Some(tower)));
    let card = app.world_mut().register_system(hud::update_command_card);
    let cancel_morph = |button: &hud::CardButton| matches!(button, hud::CardButton::CancelMorph);

    app.world_mut()
        .run_system(card)
        .expect("the card system runs");
    assert_eq!(count(&mut app, cancel_morph), 0, "no change under way");

    utils::push_command(
        &mut app,
        PlayerCommand::Morph {
            type_name: "guard_tower".to_string(),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut()
        .run_system(card)
        .expect("the card system runs");
    assert_eq!(count(&mut app, cancel_morph), 1, "the change began");

    utils::push_command(&mut app, PlayerCommand::CancelMorph { entity: tower });
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut()
        .run_system(card)
        .expect("the card system runs");
    assert_eq!(count(&mut app, cancel_morph), 0, "the change called off");
}

#[test]
fn held_card_button_names_its_price_after_pointer_slides_off() {
    let mut app = card_app();
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().spawn((hud::CardHint, Text::new("")));
    let (_, factory) =
        utils::create_entity(app.world_mut(), "factory", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a factory");
    app.world_mut().insert_resource(Leading(Some(factory)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    let wraith = buttons_of(&mut app, |button| {
        *button == hud::CardButton::Train("wraith".to_string())
    });
    app.world_mut()
        .entity_mut(wraith[0])
        .insert((Hovered(false), Pressed));

    judge_card(&mut app);

    // A wraith: 150 gold, 100 wood and 90 ticks, 4.5 Seconds.
    assert_eq!(hint_text(&mut app), "150 Gold, 100 Wood, 4.5 Seconds");
}

//
// ─── Player controls ────────────────────────────────────────────────────────
//

#[test]
fn player_controls_show_only_while_local_seat_commands() {
    for (seat, shown) in [
        (Seat::Commanding, Visibility::Inherited),
        (Seat::Watching(Watcher::Observer), Visibility::Hidden),
        (Seat::Watching(Watcher::Defeated), Visibility::Hidden),
        (Seat::Watching(Watcher::Decided), Visibility::Hidden),
    ] {
        let mut app = match seat {
            Seat::Commanding => card_app(),
            Seat::Watching(watcher) => watcher_app(watcher),
        };
        let roster = app
            .world_mut()
            .spawn((hud::GroupRoster, Visibility::Inherited))
            .id();
        let skills = app
            .world_mut()
            .spawn((hud::PlayerSkillBar, Visibility::Inherited))
            .id();

        app.world_mut()
            .run_system_once(hud::show_player_controls)
            .expect("the controls system runs");

        for entity in [roster, skills] {
            assert_eq!(
                app.world().get::<Visibility>(entity),
                Some(&shown),
                "{seat:?}"
            );
        }
    }
}

#[test]
fn watcher_card_and_chip_pushes_send_nothing() {
    for watcher in [Watcher::Observer, Watcher::Defeated, Watcher::Decided] {
        let mut app = watcher_app(watcher);
        app.add_plugins((StatesPlugin, ferrets_demo::screen_buttons));
        app.insert_state(GameState::InGame);
        let (_, barracks) =
            utils::create_entity(app.world_mut(), "barracks", utils::cell(20, 20), Some(0))
                .expect("the demo content defines a barracks");
        app.world_mut().insert_resource(Leading(Some(barracks)));
        let card = app.world_mut().spawn(hud::CardButton::CancelTrain).id();
        let chip = app.world_mut().spawn(hud::GroupButton { group: 0 }).id();

        for entity in [card, chip] {
            app.world_mut().trigger(button::Pushed { entity });
            app.world_mut().flush();
        }

        assert!(
            app.world().resource::<PendingInput>().queued().is_empty(),
            "{watcher:?}"
        );
    }
}

#[test]
fn watcher_command_card_holds_no_buttons() {
    for watcher in [Watcher::Observer, Watcher::Defeated, Watcher::Decided] {
        let mut app = watcher_app(watcher);
        let (_, barracks) =
            utils::create_entity(app.world_mut(), "barracks", utils::cell(20, 20), Some(0))
                .expect("the demo content defines a barracks");
        app.world_mut().insert_resource(Leading(Some(barracks)));
        // A card button left from when the seat commanded.
        let card = app
            .world_mut()
            .spawn((hud::CommandCard, Node::default()))
            .with_child(hud::CardButton::CancelTrain)
            .id();

        app.world_mut()
            .run_system_once(hud::update_command_card)
            .expect("the command card system runs");

        assert!(
            app.world()
                .get::<Children>(card)
                .is_none_or(|children| children.is_empty()),
            "{watcher:?}"
        );
    }
}

#[test]
fn pressing_roster_chip_recalls_its_group() {
    let mut app = card_app();
    app.world_mut().add_observer(hud::group_roster_input);
    let chip = app.world_mut().spawn(hud::GroupButton { group: 2 }).id();

    app.world_mut().trigger(button::Pushed { entity: chip });

    assert_eq!(
        app.world().resource::<PendingInput>().queued(),
        [PlayerCommand::RecallGroup {
            group: 2,
            mode: SelectMode::Replace,
        }]
    );
}

#[test]
fn watcher_hint_line_says_nothing_and_card_stays_unjudged() {
    for watcher in [Watcher::Observer, Watcher::Defeated, Watcher::Decided] {
        let mut app = watcher_app(watcher);
        let (_, barracks) =
            utils::create_entity(app.world_mut(), "barracks", utils::cell(20, 20), Some(0))
                .expect("the demo content defines a barracks");
        app.world_mut().insert_resource(Leading(Some(barracks)));
        app.world_mut()
            .spawn((hud::CardHint, Text::new("50 Gold, 15 Seconds Cooldown")));
        // A card button left from when the seat commanded, nothing to call off.
        let cancel = app
            .world_mut()
            .spawn((hud::CardButton::CancelTrain, Hovered(true)))
            .id();

        judge_card(&mut app);

        assert_eq!(hint_text(&mut app), "", "{watcher:?}");
        assert!(
            !app.world().entity(cancel).contains::<InteractionDisabled>(),
            "{watcher:?}"
        );
    }
}

#[test]
fn watching_seat_lets_go_of_held_controls_and_disarms() {
    for watcher in [Watcher::Observer, Watcher::Defeated, Watcher::Decided] {
        let mut app = watcher_app(watcher);
        let (chip, card, leave) = hold_controls(&mut app);

        app.world_mut()
            .run_system_once(hud::stand_down_controls)
            .expect("the stand-down system runs");

        assert!(
            !app.world().entity(chip).contains::<Pressed>(),
            "{watcher:?}"
        );
        assert!(
            !app.world().entity(card).contains::<Pressed>(),
            "{watcher:?}"
        );
        // Leave serves a watcher too, and keeps its hold.
        assert!(
            app.world().entity(leave).contains::<Pressed>(),
            "{watcher:?}"
        );
        assert_matches!(app.world().resource::<InputMode>(), InputMode::Normal);
        assert_matches!(app.world().resource::<AimVerdict>(), AimVerdict::Idle);
    }
}

#[test]
fn commanding_seat_keeps_held_controls_and_armed_order() {
    let mut app = card_app();
    let (chip, card, leave) = hold_controls(&mut app);

    app.world_mut()
        .run_system_once(hud::stand_down_controls)
        .expect("the stand-down system runs");

    for entity in [chip, card, leave] {
        assert!(app.world().entity(entity).contains::<Pressed>());
    }
    assert_matches!(
        app.world().resource::<InputMode>(),
        InputMode::Targeting(TargetedOrder::Load)
    );
    assert_matches!(app.world().resource::<AimVerdict>(), AimVerdict::OutOfReach);
}

#[test]
fn game_ending_clears_its_input_and_view_state() {
    // An id from a game, to lead with, and a minimap built for one.
    let (_, barracks) = utils::create_entity(
        card_app().world_mut(),
        "barracks",
        utils::cell(20, 20),
        Some(0),
    )
    .expect("the demo content defines a barracks");
    let mut view = utils::view_app();
    utils::compose_minimap(&mut view);
    let built = view
        .world_mut()
        .remove_resource::<Minimap>()
        .expect("a composed minimap");
    let mut app = App::new();
    app.add_plugins((StatesPlugin, ferrets_demo::per_game_resets));
    app.insert_state(GameState::InGame);
    let world = app.world_mut();
    world.insert_resource(built);
    *world.resource_mut::<Leading>() = Leading(Some(barracks));
    *world.resource_mut::<Inspected>() = Inspected(vec![barracks]);
    *world.resource_mut::<InputMode>() = InputMode::Targeting(TargetedOrder::Load);
    *world.resource_mut::<AimVerdict>() = AimVerdict::OutOfReach;
    *world.resource_mut::<AimHover>() = AimHover(Some(SkillTarget::Entity(barracks)));
    *world.resource_mut::<WarpClick>() = WarpClick(Some(Warp {
        leading: barracks,
        type_name: "grunt".to_string(),
        anchor: utils::cell(22, 20),
    }));
    *world.resource_mut::<WarpsSent>() = WarpsSent(vec![SentWarp {
        warper: barracks,
        tick: 40,
        cooldown_end: 90,
    }]);
    *world.resource_mut::<Yielders>() = Yielders {
        clearing: vec![barracks],
        parting: vec![barracks],
    };
    *world.resource_mut::<ObserverPerspective>() = ObserverPerspective(Some(1));
    *world.resource_mut::<FogReveal>() = FogReveal::Revealed;
    let cue = world.spawn(PlayingCue).id();
    let before = per_game_ticks(world);

    world
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Menu);
    app.update();

    let world = app.world();
    // Every per-game resource the demo exports is written back on leaving,
    // the ones seeded above and the ones this test leaves at their default
    // alike; the crate's own fire list is pinned by the sound suite.
    for ((name, was), (_, now)) in before.iter().zip(per_game_ticks(world)) {
        assert_ne!(*was, now, "{name} resets on leaving a game");
    }
    assert_matches!(world.resource::<InputMode>(), InputMode::Normal);
    assert_matches!(world.resource::<AimVerdict>(), AimVerdict::Idle);
    assert_eq!(world.resource::<Leading>().0, None);
    assert_eq!(world.resource::<Inspected>().0, Vec::new());
    assert_eq!(world.resource::<AimHover>().0, None);
    assert_eq!(world.resource::<WarpClick>().0, None);
    assert_eq!(world.resource::<WarpsSent>().0, Vec::new());
    let yielders = world.resource::<Yielders>();
    assert_eq!(
        (&yielders.clearing, &yielders.parting),
        (&Vec::new(), &Vec::new())
    );
    assert_eq!(world.resource::<ObserverPerspective>().0, None);
    assert_eq!(*world.resource::<FogReveal>(), FogReveal::Fogged);
    assert!(!world.contains_resource::<Minimap>());
    assert!(world.get_entity(cue).is_err());
}

#[test]
fn chip_keeps_its_entity_while_its_group_changes_size() {
    let mut app = card_app();
    let roster = app
        .world_mut()
        .spawn((hud::GroupRoster, Node::default()))
        .id();
    let roster_pass = app.world_mut().register_system(hud::update_group_roster);
    let (_, first) = utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
        .expect("the demo content defines a grunt");
    let (_, second) = utils::create_entity(app.world_mut(), "grunt", utils::cell(22, 20), Some(0))
        .expect("the demo content defines a grunt");
    utils::select(&mut app, first, SelectMode::Replace);
    utils::push_command(&mut app, PlayerCommand::AssignGroup { group: 0 });
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut()
        .run_system(roster_pass)
        .expect("the roster pass runs");
    let [chip] = roster_chips(&app, roster)[..] else {
        panic!("one chip on the roster");
    };
    assert_eq!(chip_text(&app, chip), "1: 1");

    utils::select(&mut app, second, SelectMode::Replace);
    utils::push_command(&mut app, PlayerCommand::AppendGroup { group: 0 });
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut()
        .run_system(roster_pass)
        .expect("the roster pass runs");

    // The chip a press may be holding is relabeled, not replaced.
    assert_eq!(roster_chips(&app, roster), vec![chip]);
    assert_eq!(chip_text(&app, chip), "1: 2");
}

#[test]
fn roster_holds_chips_only_for_local_player() {
    for (seat, chips) in [
        (Seat::Commanding, 1),
        (Seat::Watching(Watcher::Observer), 0),
    ] {
        let mut app = match seat {
            Seat::Commanding => card_app(),
            Seat::Watching(watcher) => watcher_app(watcher),
        };
        let roster = app
            .world_mut()
            .spawn((hud::GroupRoster, Node::default()))
            .id();
        let (_, grunt) =
            utils::create_entity(app.world_mut(), "grunt", utils::cell(20, 20), Some(0))
                .expect("the demo content defines a grunt");
        app.world_mut()
            .resource_mut::<ControlGroups>()
            .assign(0, 0, vec![grunt]);

        app.world_mut()
            .run_system_once(hud::update_group_roster)
            .expect("the roster pass runs");
        app.world_mut().flush();

        assert_eq!(roster_chips(&app, roster).len(), chips, "{seat:?}");
    }
}

#[test]
fn roster_keeps_chips_in_group_order_and_drops_emptied_group() {
    let mut app = card_app();
    let roster = app
        .world_mut()
        .spawn((hud::GroupRoster, Node::default()))
        .id();
    let roster_pass = app.world_mut().register_system(hud::update_group_roster);
    let [first, second, third] = [20, 22, 24].map(|x| {
        utils::create_entity(app.world_mut(), "grunt", utils::cell(x, 20), Some(0))
            .expect("the demo content defines a grunt")
            .1
    });
    utils::select(&mut app, first, SelectMode::Replace);
    utils::push_command(&mut app, PlayerCommand::AssignGroup { group: 0 });
    utils::select(&mut app, third, SelectMode::Replace);
    utils::push_command(&mut app, PlayerCommand::AssignGroup { group: 2 });
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut()
        .run_system(roster_pass)
        .expect("the roster pass runs");
    let [one, three] = roster_chips(&app, roster)[..] else {
        panic!("two chips on the roster");
    };
    assert_eq!(chip_texts(&app, roster), ["1: 1", "3: 1"]);

    // Group 1 fills between the two shown.
    utils::select(&mut app, second, SelectMode::Replace);
    utils::push_command(&mut app, PlayerCommand::AssignGroup { group: 1 });
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut()
        .run_system(roster_pass)
        .expect("the roster pass runs");
    let chips = roster_chips(&app, roster);
    assert_eq!((chips.len(), chips[0], chips[2]), (3, one, three));
    assert_eq!(chip_texts(&app, roster), ["1: 1", "2: 1", "3: 1"]);
    let two = chips[1];

    // An empty selection assigned to group 0 empties it.
    utils::select(&mut app, second, SelectMode::Remove);
    utils::push_command(&mut app, PlayerCommand::AssignGroup { group: 0 });
    utils::run_ticks(&mut app, utils::APPLY + 1);
    app.world_mut()
        .run_system(roster_pass)
        .expect("the roster pass runs");
    assert_eq!(roster_chips(&app, roster), vec![two, three]);
    assert_eq!(chip_texts(&app, roster), ["2: 1", "3: 1"]);
}

#[test]
fn watcher_holding_card_button_pushes_nothing_on_its_release() {
    for (seat, after_release) in [
        (Seat::Commanding, 1),
        (Seat::Watching(Watcher::Defeated), 0),
        (Seat::Watching(Watcher::Decided), 0),
    ] {
        let mut app = match seat {
            Seat::Commanding => card_app(),
            Seat::Watching(watcher) => watcher_app(watcher),
        };
        utils::count_pushes(&mut app);
        let card = app
            .world_mut()
            .spawn((
                hud::CardButton::CancelTrain,
                button::widget(Activation::Release, button::BUILD),
            ))
            .id();
        app.world_mut().flush();
        utils::press(&mut app, card, PointerButton::Primary);

        app.world_mut()
            .run_system_once(hud::stand_down_controls)
            .expect("the stand-down system runs");
        utils::release(&mut app, card, PointerButton::Primary);

        assert_eq!(utils::pushes(&app), after_release, "{seat:?}");
    }
}

#[test]
fn help_line_offers_each_seat_only_what_it_can_do() {
    let orders = "LMB select (Shift add, dbl-click all of type) | RMB move/harvest/attack\nA/R/G/T/B/Q orders | S stop | X stance | 1-0 groups (Ctrl set)\nMinimap: LMB look (drag pans), RMB order | V reveal | P pause | -/= speed | . step | ] seek\nI smoothing | M sound | F1 debug | F2 spawn | F3 layer";
    let watching = "LMB inspect (Shift toggle, drag box)\nMinimap: LMB look (drag pans) | V reveal | P pause | -/= speed | . step | ] seek\nI smoothing | M sound | F1 debug | F3 layer";
    // A networked session refuses step and seek.
    let orders_networked = "LMB select (Shift add, dbl-click all of type) | RMB move/harvest/attack\nA/R/G/T/B/Q orders | S stop | X stance | 1-0 groups (Ctrl set)\nMinimap: LMB look (drag pans), RMB order | V reveal | P pause | -/= speed\nI smoothing | M sound | F1 debug | F2 spawn | F3 layer";
    let watching_networked = "LMB inspect (Shift toggle, drag box)\nMinimap: LMB look (drag pans) | V reveal | P pause | -/= speed\nI smoothing | M sound | F1 debug | F3 layer";
    for (seat, leader, link, help) in [
        // A barracks both trains and changes form: the later hint stands.
        (
            Seat::Commanding,
            Some(("barracks", 0)),
            Link::Local,
            "Change: Click a command-card button",
        ),
        (
            Seat::Commanding,
            Some(("grunt", 0)),
            Link::Local,
            "Skill: Click a command-card button",
        ),
        // An enemy's barracks offers no orders of its own.
        (Seat::Commanding, Some(("barracks", 1)), Link::Local, orders),
        (Seat::Commanding, None, Link::Local, orders),
        (Seat::Commanding, None, Link::Networked, orders_networked),
        (
            Seat::Watching(Watcher::Observer),
            None,
            Link::Local,
            watching,
        ),
        (
            Seat::Watching(Watcher::Observer),
            None,
            Link::Networked,
            watching_networked,
        ),
        // The trainer the seat led before its defeat.
        (
            Seat::Watching(Watcher::Defeated),
            Some(("barracks", 0)),
            Link::Local,
            watching,
        ),
        // The trainer the seat led when the game was decided.
        (
            Seat::Watching(Watcher::Decided),
            Some(("barracks", 0)),
            Link::Local,
            watching,
        ),
    ] {
        let mut app = match seat {
            Seat::Commanding => card_app(),
            Seat::Watching(watcher) => watcher_app(watcher),
        };
        let leading = leader.map(|(type_name, owner)| {
            utils::create_entity(app.world_mut(), type_name, utils::cell(20, 20), Some(owner))
                .expect("the demo content defines the leader")
                .1
        });
        app.world_mut().insert_resource(Leading(leading));
        match link {
            Link::Local => {}
            Link::Networked => app.world_mut().insert_resource(NetworkActive),
        }
        app.world_mut().spawn((hud::HelpText, Text::default()));

        app.world_mut()
            .run_system_once(hud::update_help)
            .expect("the help system runs");

        let mut query = app
            .world_mut()
            .query_filtered::<&Text, With<hud::HelpText>>();
        assert_eq!(
            query.single(app.world()).expect("one help line").0,
            help,
            "{seat:?} {leader:?} {link:?}"
        );
    }
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// Spawns the panel node the selection system writes into, standing in for the
/// HUD setup a real game does on entering the scene.
fn spawn_panel(app: &mut App) {
    // A commanding seat reads neither; a seat that does not command reads them.
    app.world_mut().init_resource::<Inspected>();
    app.world_mut().init_resource::<ObserverPerspective>();
    app.world_mut().spawn((SelectionText, Text::new("")));
}

/// Runs the selection system and reads back what it wrote.
fn panel_text(app: &mut App) -> String {
    app.world_mut()
        .run_system_once(hud::update_selection)
        .expect("the selection system runs");
    let mut query = app.world_mut().query::<(&Text, &SelectionText)>();
    let (text, _) = query.single(app.world()).expect("one panel");
    text.0.clone()
}

/// How many card buttons are of the kind.
fn count(app: &mut App, kind: impl Fn(&hud::CardButton) -> bool) -> usize {
    app.world_mut()
        .query::<&hud::CardButton>()
        .iter(app.world())
        .filter(|button| kind(button))
        .count()
}

/// How many card buttons of the kind refuse clicks.
fn refused_count(app: &mut App, kind: impl Fn(&hud::CardButton) -> bool) -> usize {
    app.world_mut()
        .query_filtered::<&hud::CardButton, With<InteractionDisabled>>()
        .iter(app.world())
        .filter(|button| kind(button))
        .count()
}

/// Whether the one card button of the kind refuses clicks.
fn refused(app: &mut App, kind: impl Fn(&hud::CardButton) -> bool) -> bool {
    assert_eq!(count(app, &kind), 1, "one button of the kind on the card");
    refused_count(app, kind) == 1
}

/// Either unload button.
fn unload(button: &hud::CardButton) -> bool {
    matches!(button, hud::CardButton::Unload | hud::CardButton::UnloadTo)
}

/// The card buttons of the kind.
fn buttons_of(app: &mut App, kind: impl Fn(&hud::CardButton) -> bool) -> Vec<Entity> {
    app.world_mut()
        .query::<(Entity, &hud::CardButton)>()
        .iter(app.world())
        .filter_map(|(entity, button)| kind(button).then_some(entity))
        .collect()
}

/// A card app whose card buttons act when pushed.
fn card_input_app() -> App {
    let mut app = card_app();
    app.world_mut().add_observer(hud::card_input);
    app
}

/// Selects `selection` for player 0, led by its first.
fn lead(app: &mut App, selection: Vec<SimulationId>) {
    app.world_mut()
        .insert_resource(Leading(selection.first().copied()));
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, selection);
}

/// Takes `entity` aboard a zeppelin of player 0, as boarding does.
fn board(app: &mut App, entity: Entity, _: SimulationId) {
    let (_, zeppelin) =
        utils::create_entity(app.world_mut(), "zeppelin", utils::cell(28, 28), Some(0))
            .expect("the demo content defines a zeppelin");
    spawn::hide_entity(app.world_mut(), entity, Inside::Transporter(zeppelin));
}

/// Leaves `entity` alive on the map.
fn stay(_: &mut App, _: Entity, _: SimulationId) {}

/// Slays `entity`, which begins its dying phase.
fn slay(app: &mut App, entity: Entity, _: SimulationId) {
    spawn::despawn_entity(app.world_mut(), entity, DeathCause::Decayed);
}

/// Puts the research of iron weapons in `entity`'s queue.
fn hold_research(app: &mut App, entity: Entity) {
    let iron = app
        .world()
        .resource::<ContentRegistry>()
        .research("iron_weapons")
        .expect("the demo content defines iron weapons");
    app.world_mut()
        .get_mut::<OrderQueueComponent>(entity)
        .expect("simulation entities carry an order queue")
        .push(Order::Research { research: iron }, None);
}

/// Puts a walk to (20, 10) in `entity`'s queue.
fn hold_walk(app: &mut App, entity: Entity) {
    app.world_mut()
        .get_mut::<OrderQueueComponent>(entity)
        .expect("simulation entities carry an order queue")
        .push(
            Order::Move {
                goal: MoveGoal::Position(utils::pos(20, 10)),
            },
            None,
        );
}

/// Presses `S` and runs the stop key system once.
fn press_stop_key(app: &mut App) {
    let mut keys = ButtonInput::<KeyCode>::default();
    keys.press(KeyCode::KeyS);
    app.world_mut().insert_resource(keys);
    app.world_mut()
        .run_system_once(input::stop_input)
        .expect("the stop key system runs");
}

/// Spawns a card button of the kind and pushes it.
fn push_card(app: &mut App, kind: hud::CardButton) {
    let entity = app.world_mut().spawn(kind).id();
    app.world_mut().trigger(button::Pushed { entity });
    app.world_mut().flush();
}

/// Every larva on the map.
fn brood_entities(app: &mut App) -> Vec<Entity> {
    let larva = app
        .world()
        .resource::<ContentRegistry>()
        .type_id("larva")
        .expect("the demo content defines a larva");
    app.world_mut()
        .query::<(Entity, &EntityInfoComponent)>()
        .iter(app.world())
        .filter_map(|(entity, info)| (info.type_id() == larva).then_some(entity))
        .collect()
}

/// Takes player 0's brood off the map, through the tick that ends its dying.
fn remove_brood(app: &mut App) {
    for entity in brood_entities(app) {
        spawn::destroy_entity(app.world_mut(), entity);
    }
    // A larva's dying lasts a second, 20 ticks.
    utils::run_ticks(app, 20);
    assert!(brood_entities(app).is_empty(), "the brood is gone");
}

/// Runs the availability pass that judges the card's buttons.
fn judge_card(app: &mut App) {
    app.world_mut()
        .run_system_once(hud::update_card_availability)
        .expect("the availability system runs");
}

/// A headless game with the resources the command-card input systems take.
fn card_app() -> App {
    with_card_resources(utils::demo_map_app(MovementModel::Cell))
}

/// `app` with the resources the command card systems read.
fn with_card_resources(mut app: App) -> App {
    app.world_mut().init_resource::<Inspected>();
    app.world_mut().init_resource::<ObserverPerspective>();
    app.world_mut().init_resource::<InputMode>();
    app.world_mut().init_resource::<AimHover>();
    app.world_mut().init_resource::<AimVerdict>();
    app
}

/// What the card's hint line reads.
fn hint_text(app: &mut App) -> String {
    let mut query = app.world_mut().query::<(&Text, &hud::CardHint)>();
    let (text, _) = query.single(app.world()).expect("one hint line");
    text.0.clone()
}

/// What the hint line reads with each card button of the kind hovered in
/// turn, sorted.
fn hover_each(app: &mut App, kind: impl Fn(&hud::CardButton) -> bool) -> Vec<String> {
    let buttons = buttons_of(app, kind);
    let mut hints: Vec<String> = Vec::new();
    for hovered in &buttons {
        for button in &buttons {
            app.world_mut()
                .entity_mut(*button)
                .insert(Hovered(button == hovered));
        }
        judge_card(app);
        hints.push(hint_text(app));
    }
    hints.sort();
    hints
}

/// Registers the `totem`: a ground piece with 100 health, 40 energy and sight
/// 5, whose one change of form, into a watch tower, requires any of a
/// spawning pit or the frenzy ritual; any of health at least a tenth or the
/// frenzy ritual; all of health under 0.34 of its maximum, energy at least 50,
/// sight at least 99 and sight at least 1; standing idle; 40 ticks idle; and
/// 200 ticks unhurt.
fn register_totem(app: &mut App) {
    let (land, ground) = {
        let registry = app.world().resource::<ContentRegistry>();
        (
            registry.domain("land").expect("the demo declares land"),
            registry.layer("ground").expect("the demo declares ground"),
        )
    };
    let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
    let frenzy_ritual = registry
        .research("frenzy_ritual")
        .expect("the demo content defines the frenzy ritual");
    registry.register(
        EntityTypeDef::new("totem")
            .with_location(
                land,
                CellSize::ONE,
                Solidity::Solid,
                Occupancy::Static,
                ground,
            )
            .with_pool(Pool::health(100))
            .with_pool(Pool::energy(40))
            .with_stat(EntityStatId::SIGHT_RANGE, FixedU64::from_num(5))
            .with_morphs([MorphTransition::new(
                "watch_tower",
                MorphCourse::direct(MorphInterrupted::Reverts),
                Quantity::from(10),
                MorphPlacement::Reserve,
                MorphCancel::Refundable,
                MorphReason::Change,
                Vec::new(),
                [
                    Requirement::Any(vec![
                        Requirement::EntityType("spawning_pit".to_string()),
                        Requirement::Research(frenzy_ritual),
                    ]),
                    Requirement::Any(vec![
                        Requirement::Health(Bound::Share(Threshold::AtLeast(utils::fixed("0.1")))),
                        Requirement::Research(frenzy_ritual),
                    ]),
                    Requirement::All(vec![
                        Requirement::Health(Bound::Share(Threshold::Under(utils::fixed("0.34")))),
                        Requirement::Energy(Bound::Amount(Threshold::AtLeast(FixedU64::from_num(
                            50,
                        )))),
                        Requirement::Stat {
                            stat: EntityStatId::SIGHT_RANGE,
                            bound: Bound::Amount(Threshold::AtLeast(FixedU64::from_num(99))),
                        },
                        Requirement::Stat {
                            stat: EntityStatId::SIGHT_RANGE,
                            bound: Bound::Amount(Threshold::AtLeast(FixedU64::ONE)),
                        },
                    ]),
                    Requirement::Idle,
                    Requirement::IdleFor(40),
                    Requirement::UnhurtFor(200),
                ],
                [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
            )]),
    );
}

/// Registers the `diver`: a ground piece with 100 health whose one change of
/// form, into a watch tower, requires touching shallow or deep water on any
/// layer, and not standing anywhere on the map on the ground layer; and the
/// `dipper`, a ground piece with 100 health casting `dip`, which puts on
/// itself `soaked`, held while standing on shallow water on the ground layer,
/// and asks nothing. The registry is validated with them in.
fn register_diver(app: &mut App) {
    let (ground_domain, ground, air, shallow, deep) = {
        let registry = app.world().resource::<ContentRegistry>();
        (
            registry.domain("ground").expect("the demo declares ground"),
            registry.layer("ground").expect("the demo declares ground"),
            registry.layer("air").expect("the demo declares air"),
            registry
                .terrain("shallow_water")
                .expect("the demo declares shallow water"),
            registry
                .terrain("deep_water")
                .expect("the demo declares deep water"),
        )
    };
    let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
    registry.register(
        EntityTypeDef::new("diver")
            .with_location(
                ground_domain,
                CellSize::ONE,
                Solidity::Solid,
                Occupancy::Static,
                ground,
            )
            .with_pool(Pool::health(100))
            .with_morphs([MorphTransition::new(
                "watch_tower",
                MorphCourse::direct(MorphInterrupted::Reverts),
                Quantity::from(10),
                MorphPlacement::Reserve,
                MorphCancel::Refundable,
                MorphReason::Change,
                Vec::new(),
                [
                    Requirement::Over {
                        terrains: Terrains::Only(TerrainMask::from(shallow) | deep),
                        coverage: Coverage::Any,
                        layers: LayerMask::from(ground) | air,
                    },
                    Requirement::Unless(Box::new(Requirement::Over {
                        terrains: Terrains::Any,
                        coverage: Coverage::Every,
                        layers: ground.into(),
                    })),
                ],
                [(PoolId::HEALTH, PoolCarry::Shift(PoolShift::Share))],
            )]),
    );
    let soaked = registry.register_entity_buff(
        "soaked",
        EntityBuffDef {
            effects: vec![EntityEffect::Conceal],
            lasting: Lasting::While(Requirement::Over {
                terrains: Terrains::Only(shallow.into()),
                coverage: Coverage::Every,
                layers: ground.into(),
            }),
            stack_rule: StackRule::Ignore,
            interrupted_by: Vec::new(),
        },
    );
    let dip = registry.register_skill(
        "dip",
        SkillDef {
            cooldown: 10,
            caster: SkillCaster::Entity {
                costs: Vec::new(),
                casting: Casting::Instant,
                effect: EntityCastEffect::ApplyBuff {
                    buff: soaked,
                    on: Recipient::Caster,
                },
            },
            requires: Vec::new(),
        },
    );
    registry.register(
        EntityTypeDef::new("dipper")
            .with_location(
                ground_domain,
                CellSize::ONE,
                Solidity::Solid,
                Occupancy::Static,
                ground,
            )
            .with_pool(Pool::health(100))
            .with_skills([dip]),
    );
    registry.validate();
}

/// The field of the panel's text labeled `label`: the part of a line between
/// its ` | ` separators that starts with the label.
fn panel_field<'a>(shown: &'a str, label: &str) -> Option<&'a str> {
    shown
        .lines()
        .flat_map(|line| line.split(" | "))
        .find(|field| field.starts_with(&format!("{label}: ")))
}

/// Hovers the one card button of the kind, and no other.
fn hover_only(app: &mut App, kind: impl Fn(&hud::CardButton) -> bool) {
    let hovered = buttons_of(app, kind);
    assert_eq!(hovered.len(), 1, "one button of the kind on the card");
    let buttons: Vec<Entity> = app
        .world_mut()
        .query_filtered::<Entity, With<Hovered>>()
        .iter(app.world())
        .collect();
    for button in buttons {
        app.world_mut()
            .entity_mut(button)
            .insert(Hovered(button == hovered[0]));
    }
}

/// The text on each skill button of the card, in query order.
fn skill_button_labels(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let children: Vec<Entity> = world
        .query::<(&hud::CardButton, &Children)>()
        .iter(world)
        .filter(|(button, _)| matches!(button, hud::CardButton::Skill(_)))
        .flat_map(|(_, children)| children.iter().collect::<Vec<_>>())
        .collect();
    children
        .into_iter()
        .filter_map(|child| world.get::<Text>(child).map(|text| text.0.clone()))
        .collect()
}

/// How many warp buttons on the card take clicks.
fn open_warp_buttons(app: &mut App) -> usize {
    let warp = |button: &hud::CardButton| matches!(button, hud::CardButton::Warp(_));
    count(app, warp) - refused_count(app, warp)
}

/// A command card led by a warp gate of player 0 at (20, 20) that cools down
/// for good, beside a ready one at (26, 20), both powered, with 500 gold to
/// spend: the cooling gate's id, then the ready one's.
fn warp_card(app: &mut App) -> (SimulationId, SimulationId) {
    app.world_mut().spawn((hud::CommandCard, Node::default()));
    app.world_mut().init_resource::<WarpsSent>();
    let (cooling, cooling_id) =
        utils::create_entity(app.world_mut(), "warp_gate", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a warp gate");
    let (_, ready_id) =
        utils::create_entity(app.world_mut(), "warp_gate", utils::cell(26, 20), Some(0))
            .expect("the demo content defines a warp gate");
    // A pylon powers both gates, which stand idle unpowered.
    utils::create_entity(app.world_mut(), "pylon", utils::cell(24, 23), Some(0))
        .expect("the demo content defines a pylon");
    app.world_mut()
        .resource_mut::<PlayerResources>()
        .add(0, "gold", 500);
    utils::run_ticks(app, 1);
    app.world_mut()
        .get_mut::<WarpComponent>(cooling)
        .expect("a warp gate keeps its cooldown")
        .ready_at = u32::MAX;
    app.world_mut().insert_resource(Leading(Some(cooling_id)));
    app.world_mut()
        .run_system_once(hud::update_command_card)
        .expect("the command card system runs");
    (cooling_id, ready_id)
}

/// A seat that does not command.
#[derive(Clone, Copy, Debug)]
enum Watcher {
    /// Watching from no seat.
    Observer,
    /// Player 0, out of the game.
    Defeated,
    /// Player 0, live in a game that has a result.
    Decided,
}

/// Whether the local seat commands.
#[derive(Clone, Copy, Debug)]
enum Seat {
    /// Player 0, live in an undecided game.
    Commanding,
    /// A seat that does not command.
    Watching(Watcher),
}

/// A headless game with the card resources, watched from `watcher`.
fn watcher_app(watcher: Watcher) -> App {
    match watcher {
        Watcher::Observer => with_card_resources(utils::demo_map_app_as(
            LocalRole::Observer,
            MovementModel::Cell,
        )),
        Watcher::Defeated => {
            let mut app = card_app();
            defeat(&mut app);
            app
        }
        Watcher::Decided => {
            let mut app = card_app();
            decide(&mut app);
            app
        }
    }
}

/// Ends the game with player 0, the local seat, the winner.
fn decide(app: &mut App) {
    let mut session = app.world_mut().resource_mut::<GameSession>();
    session.finish(GameResult::Victory {
        winner: Winner::Player(0),
    });
    assert!(session.local_plays());
}

/// Puts player 0, the local seat, out of the game.
fn defeat(app: &mut App) {
    let mut session = app.world_mut().resource_mut::<GameSession>();
    let from = session.tick() + 1;
    session.eliminate_player(0, from);
    utils::run_ticks(app, 1);
    assert!(!app.world().resource::<GameSession>().local_plays());
}

/// A held roster chip, card button and Leave button, with a load armed and
/// its aim judged out of reach.
fn hold_controls(app: &mut App) -> (Entity, Entity, Entity) {
    let chip = app
        .world_mut()
        .spawn((hud::GroupButton { group: 0 }, Pressed))
        .id();
    let card = app
        .world_mut()
        .spawn((hud::CardButton::CancelTrain, Pressed))
        .id();
    let leave = app.world_mut().spawn((hud::LeaveButton, Pressed)).id();
    app.world_mut()
        .insert_resource(InputMode::Targeting(TargetedOrder::Load));
    app.world_mut().insert_resource(AimVerdict::OutOfReach);
    (chip, card, leave)
}

/// Whether the session runs over a network.
#[derive(Clone, Copy, Debug)]
enum Link {
    /// A game on this node alone.
    Local,
    /// A game linked to other nodes.
    Networked,
}

/// The roster's chips, in order.
fn roster_chips(app: &App, roster: Entity) -> Vec<Entity> {
    app.world()
        .get::<Children>(roster)
        .map_or(Vec::new(), |chips| chips.to_vec())
}

/// What each of the roster's chips reads, in order.
fn chip_texts(app: &App, roster: Entity) -> Vec<String> {
    roster_chips(app, roster)
        .into_iter()
        .map(|chip| chip_text(app, chip))
        .collect()
}

/// What `chip`'s label reads.
fn chip_text(app: &App, chip: Entity) -> String {
    let label = app.world().get::<Children>(chip).expect("a labeled chip")[0];
    app.world()
        .get::<Text>(label)
        .expect("a label text")
        .0
        .clone()
}

/// The last change tick of each per-game input and view resource, by name.
fn per_game_ticks(world: &World) -> [(&'static str, Tick); 18] {
    fn changed<R: Resource>(world: &World) -> (&'static str, Tick) {
        let ticks = world
            .get_resource_change_ticks::<R>()
            .expect("per_game_resets inits every per-game resource");
        (std::any::type_name::<R>(), ticks.changed)
    }
    [
        changed::<DragStart>(world),
        changed::<InputMode>(world),
        changed::<Yielders>(world),
        changed::<WarpClick>(world),
        changed::<WarpsSent>(world),
        changed::<AimHover>(world),
        changed::<AimVerdict>(world),
        changed::<Leading>(world),
        changed::<Inspected>(world),
        changed::<LastClick>(world),
        changed::<LastRecall>(world),
        changed::<Ghosts>(world),
        changed::<FogReveal>(world),
        changed::<ObserverPerspective>(world),
        changed::<SkillPulses>(world),
        changed::<Puffs>(world),
        changed::<Relocated>(world),
        changed::<Looking>(world),
    ]
}
