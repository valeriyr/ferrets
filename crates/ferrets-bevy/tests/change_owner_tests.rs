//! Change owner: a cast handing its aim, and what rides inside, to its player.

use bevy::prelude::*;
use ferrets_content::{
    area::Area,
    brood::OrphanFate,
    build::BuilderAttendance,
    cost::Cost,
    entity_modifiers::EntityModifiers,
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    kinds::Kinds,
    location::{Occupancy, Solidity},
    player_buffs::PlayerBuffDef,
    pool::Pool,
    pool_def::PoolId,
    price::Price,
    quantity::Quantity,
    registry::ContentRegistry,
    relation::{Relation, Relations},
    research::ResearchDef,
    skills::{
        Casting, EntityCastEffect, OwnerChangeScope, PaymentPoint, Reach, SkillCaster, SkillDef,
        SupplyCap, Whom,
    },
    stack_rule::StackRule,
    stats::{EntityModifier, ModifierOp},
    transport::{PassengerConduct, PassengerFate},
    work::{Attachment, BerthStance, CrewLimit, WorkPresence},
};
use ferrets_geometry::cell_size::CellSize;
use ferrets_math::FixedU64;
use ferrets_simulation::{
    command::{PlayerCommand, SelectMode, SkillCasterRef, SkillTarget},
    entity_def,
    entity_index::EntityIndex,
    events::SimulationEvent,
    session::{GameSession, player_id::PlayerId, player_slot::PlayerSlot, player_type::PlayerType},
    simulation_id::SimulationId,
    statistics::Statistics,
    supply,
};

mod utils;

//
// ─── Taking ─────────────────────────────────────────────────────────────────
//

#[test]
fn domination_hands_enemy_unit_to_caster_owner() {
    let mut app = app();
    utils::record_announcements(&mut app);
    let (binder, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 8, 5, 1);

    cast(&mut app, binder_id, "domination", soldier_id);

    assert_eq!(entity_def::owner(app.world(), soldier), Some(0));
    // 200 - 100 the cast costs.
    assert_eq!(utils::energy_as_u32(&app, binder), 100);
    assert!(
        app.world()
            .resource::<utils::Announced>()
            .0
            .iter()
            .any(|event| matches!(
                event,
                SimulationEvent::EntityOwnerChanged { entity, from: Some(1), to: 0, by, .. }
                    if *entity == soldier_id && *by == binder_id
            )),
        "the owner change is announced, by the binder"
    );
}

#[test]
fn domination_takes_neutral_unit() {
    let mut app = app();
    let (_, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    let (stray, stray_id) =
        utils::create_entity(app.world_mut(), "soldier", utils::cell(8, 5), None).unwrap();

    cast(&mut app, binder_id, "domination", stray_id);

    assert_eq!(entity_def::owner(app.world(), stray), Some(0));
}

#[test]
fn persuasion_takes_ally_unit() {
    let mut app = app();
    let (_, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 8, 5, 2);

    cast(&mut app, binder_id, "persuasion", soldier_id);

    assert_eq!(entity_def::owner(app.world(), soldier), Some(0));
}

#[test]
fn change_owner_never_takes_what_its_kinds_leave_out() {
    let mut app = app();
    let (binder, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    let (hero, hero_id) = utils::create_owned(&mut app, "hero", 8, 5, 1);

    cast(&mut app, binder_id, "domination", hero_id);

    assert_eq!(entity_def::owner(app.world(), hero), Some(1));
    assert_eq!(
        utils::energy_as_u32(&app, binder),
        200,
        "a refused cast costs nothing"
    );
}

#[test]
fn domination_never_takes_ally_unit() {
    let mut app = app();
    let (binder, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 8, 5, 2);

    cast(&mut app, binder_id, "domination", soldier_id);

    assert_eq!(entity_def::owner(app.world(), soldier), Some(2));
    assert_eq!(utils::energy_as_u32(&app, binder), 200);
}

#[test]
fn taken_unit_takes_new_owner_upgrades_at_next_tick() {
    let mut app = app();
    let (_, school_id) = utils::create_owned(&mut app, "school", 2, 12, 0);
    let (_, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 8, 5, 1);
    let drill = utils::research_id(&app, "drill");
    utils::push_command(
        &mut app,
        PlayerCommand::StartResearch {
            researcher: school_id,
            research: drill,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 5 + 2);
    let base = utils::effective_speed(&app, soldier);

    // A tick at a time, until the tick the soldier is taken in has run.
    utils::cast_on(&mut app, binder_id, "domination", soldier_id);
    for _ in 0..utils::APPLY + 2 {
        if entity_def::owner(app.world(), soldier) == Some(0) {
            break;
        }
        utils::run_ticks(&mut app, 1);
    }
    assert_eq!(entity_def::owner(app.world(), soldier), Some(0));

    // Folded before the cast took it: still its old owner's speed.
    assert_eq!(utils::effective_speed(&app, soldier), base);
    // Player 0's drill, +100%, from the next tick's fold.
    utils::run_ticks(&mut app, 1);
    assert_eq!(utils::effective_speed(&app, soldier), base + base);
}

#[test]
fn delayed_change_owner_refused_at_landing_once_cap_is_full() {
    let mut app = app();
    utils::create_owned(&mut app, "farm", 2, 2, 0);
    let (slow, slow_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    let (_, quick_id) = utils::create_owned(&mut app, "binder", 5, 7, 0);
    garrison_for_zero(&mut app, 2);
    let (first, first_id) = utils::create_owned(&mut app, "soldier", 8, 5, 1);
    let (second, second_id) = utils::create_owned(&mut app, "soldier", 8, 7, 1);

    // 4 + 4 = 8 of 10: the first soldier's 2 fits as the slow cast starts.
    // The quick cast lands during its wind-up and fills the cap, 10 of 10.
    utils::cast_on(&mut app, slow_id, "slow_conversion", first_id);
    utils::run_ticks(&mut app, 2);
    cast(&mut app, quick_id, "domination", second_id);
    utils::run_ticks(&mut app, 6);

    // Judged again as it lands: refused, and nothing was paid.
    assert_eq!(entity_def::owner(app.world(), second), Some(0));
    assert_eq!(entity_def::owner(app.world(), first), Some(1));
    assert_eq!(utils::energy_as_u32(&app, slow), 200);
    assert_eq!(supply_of(&app, 0), (10, 10));
}

#[test]
fn delayed_change_owner_cut_short_when_target_turns_friendly() {
    let mut app = app();
    let (slow, slow_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    let (_, ally_binder_id) = utils::create_owned(&mut app, "binder", 5, 8, 2);
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 8, 6, 1);

    // The slow cast starts as the order lands; in that tick player 2, on
    // player 0's team, takes the soldier with an instant cast.
    utils::cast_on(&mut app, slow_id, "slow_conversion", soldier_id);
    let at = app.world().resource::<GameSession>().tick() + utils::APPLY;
    let take = PlayerCommand::UseSkill {
        skill: utils::skill_id(&app, "domination"),
        caster: SkillCasterRef::Entity(ally_binder_id),
        target: Some(SkillTarget::Entity(soldier_id)),
    };
    utils::run_ticks_commanding(&mut app, utils::APPLY + 2, 2, at, vec![take]);

    // An ally's now: the wind-up is cut short the next tick, three ticks
    // before it would have landed.
    assert_eq!(entity_def::owner(app.world(), soldier), Some(2));
    assert!(utils::order_queue_is_empty(app.world(), slow));
    utils::run_ticks(&mut app, 5);
    assert_eq!(entity_def::owner(app.world(), soldier), Some(2));
    assert_eq!(utils::energy_as_u32(&app, slow), 200);
}

//
// ─── Passengers ─────────────────────────────────────────────────────────────
//

#[test]
fn domination_takes_passengers_whom_admits_and_leaves_rest_to_boarding() {
    let mut app = app();
    let (_, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    let (wagon, wagon_id) = utils::create_owned(&mut app, "wagon", 8, 5, 1);
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 9, 5, 1);
    let (hero, hero_id) = utils::create_owned(&mut app, "hero", 8, 6, 1);
    board_as(&mut app, 1, &[soldier_id, hero_id], wagon_id);
    assert!(entity_def::hidden(app.world(), soldier) && entity_def::hidden(app.world(), hero));

    cast(&mut app, binder_id, "domination", wagon_id);

    assert_eq!(entity_def::owner(app.world(), wagon), Some(0));
    // The soldier is taken with it and stays aboard; the hero, which the
    // skill's kinds leave out, stays its owner's, and the wagon's friendly
    // boarding no longer admits it: it is set down.
    assert_eq!(entity_def::owner(app.world(), soldier), Some(0));
    assert!(entity_def::hidden(app.world(), soldier));
    assert_eq!(entity_def::owner(app.world(), hero), Some(1));
    assert!(!entity_def::hidden(app.world(), hero));
}

#[test]
fn target_scope_takes_carrier_alone() {
    let mut app = app();
    // Room for the wagon under the conversion's cap.
    utils::create_owned(&mut app, "farm", 2, 2, 0);
    let (_, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    let (wagon, wagon_id) = utils::create_owned(&mut app, "wagon", 8, 5, 1);
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 9, 5, 1);
    board_as(&mut app, 1, &[soldier_id], wagon_id);

    cast(&mut app, binder_id, "conversion", wagon_id);

    assert_eq!(entity_def::owner(app.world(), wagon), Some(0));
    assert_eq!(entity_def::owner(app.world(), soldier), Some(1));
    assert!(
        !entity_def::hidden(app.world(), soldier),
        "the wagon's new owner does not admit the soldier, so it is set down"
    );
}

//
// ─── Supply ─────────────────────────────────────────────────────────────────
//

#[test]
fn capped_conversion_takes_unit_that_fills_headroom_exactly() {
    let mut app = app();
    utils::create_owned(&mut app, "farm", 2, 2, 0);
    let (_, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    garrison_for_zero(&mut app, 3);
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 8, 5, 1);

    cast(&mut app, binder_id, "conversion", soldier_id);

    // 2 for the binder, 6 for three soldiers, 2 for the one taken: 10 of 10.
    assert_eq!(entity_def::owner(app.world(), soldier), Some(0));
    assert_eq!(supply_of(&app, 0), (10, 10));
}

#[test]
fn capped_conversion_refuses_unit_past_headroom() {
    let mut app = app();
    utils::create_owned(&mut app, "farm", 2, 2, 0);
    let (binder, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    garrison_for_zero(&mut app, 4);
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 8, 5, 1);

    cast(&mut app, binder_id, "conversion", soldier_id);

    // 2 + 8 = 10 of 10 used: the soldier's 2 does not fit.
    assert_eq!(entity_def::owner(app.world(), soldier), Some(1));
    assert_eq!(utils::energy_as_u32(&app, binder), 200);
}

#[test]
fn uncapped_domination_lands_past_cap() {
    let mut app = app();
    utils::create_owned(&mut app, "farm", 2, 2, 0);
    let (_, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    garrison_for_zero(&mut app, 4);
    let (soldier, soldier_id) = utils::create_owned(&mut app, "soldier", 8, 5, 1);

    cast(&mut app, binder_id, "domination", soldier_id);

    // 10 used of 10, plus the soldier's 2.
    assert_eq!(entity_def::owner(app.world(), soldier), Some(0));
    assert_eq!(supply_of(&app, 0), (12, 10));
}

#[test]
fn capped_seizure_weighs_carrier_with_its_passengers() {
    let mut app = app();
    utils::create_owned(&mut app, "farm", 2, 2, 0);
    let (binder, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    garrison_for_zero(&mut app, 2);
    let (wagon, wagon_id) = utils::create_owned(&mut app, "wagon", 8, 5, 1);
    let (_, soldier_id) = utils::create_owned(&mut app, "soldier", 9, 5, 1);
    board_as(&mut app, 1, &[soldier_id], wagon_id);

    cast(&mut app, binder_id, "seizure", wagon_id);

    // 2 + 4 = 6 of 10 used: the wagon's 3 alone would fit, the wagon and its
    // soldier's 3 + 2 = 5 do not.
    assert_eq!(entity_def::owner(app.world(), wagon), Some(1));
    assert_eq!(utils::energy_as_u32(&app, binder), 200);
}

#[test]
fn capped_conversion_weighs_brood_that_goes_with_breeder() {
    let mut app = app();
    utils::create_owned(&mut app, "farm", 2, 2, 0);
    let (binder, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    garrison_for_zero(&mut app, 3);
    let (nest, nest_id) = utils::create_owned(&mut app, "nest", 9, 4, 1);
    utils::run_ticks(&mut app, 4);
    assert_eq!(utils::count_of_type(app.world_mut(), "chick"), 2);

    cast(&mut app, binder_id, "conversion", nest_id);

    // 2 + 6 = 8 of 10 used: the nest's 2 alone would fit, the nest and the
    // two chicks it hands over with it, 2 + 1 + 1 = 4, do not.
    assert_eq!(entity_def::owner(app.world(), nest), Some(1));
    assert_eq!(utils::energy_as_u32(&app, binder), 200);
}

#[test]
fn capped_conversion_takes_broodling_that_perishes_at_cap() {
    let mut app = app();
    utils::create_owned(&mut app, "farm", 2, 2, 0);
    let (binder, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    garrison_for_zero(&mut app, 4);
    utils::create_owned(&mut app, "nest", 9, 4, 1);
    utils::run_ticks(&mut app, 4);
    let chick = utils::owned_of_type(app.world_mut(), "chick", 1)[0];
    let chick_id = entity_def::simulation_id(app.world(), chick);
    // 2 + 8 = 10 of 10: no headroom left.
    assert_eq!(supply_of(&app, 0), (10, 10));

    cast(&mut app, binder_id, "conversion", chick_id);

    // Its nest stays player 1's, so the chick dies orphaned and holds none of
    // player 0's supply: the cast lands, 200 - 100 = 100 energy left.
    assert!(!utils::alive(&app, chick_id));
    assert_eq!(utils::energy_as_u32(&app, binder), 100);
    assert_eq!(supply_of(&app, 0), (10, 10));
}

#[test]
fn capped_conversion_takes_unit_holding_no_supply_over_cap() {
    let mut app = app();
    utils::create_owned(&mut app, "farm", 2, 2, 0);
    let (_, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    garrison_for_zero(&mut app, 6);
    let (shrine, shrine_id) = utils::create_owned(&mut app, "shrine", 8, 5, 1);
    // 2 + 12 = 14 of 10: over the cap.
    assert_eq!(supply_of(&app, 0), (14, 10));

    cast(&mut app, binder_id, "conversion", shrine_id);

    // The shrine holds no supply, so the cap holds nothing back.
    assert_eq!(entity_def::owner(app.world(), shrine), Some(0));
    assert_eq!(supply_of(&app, 0), (14, 10));
}

#[test]
fn capped_conversion_counts_supply_taken_unit_provides() {
    let mut app = app();
    utils::create_owned(&mut app, "farm", 2, 2, 0);
    let (_, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    garrison_for_zero(&mut app, 4);
    let (drover, drover_id) = utils::create_owned(&mut app, "drover", 8, 5, 1);

    cast(&mut app, binder_id, "conversion", drover_id);

    // 10 of 10 used: the drover's 2 fits beside the 4 it provides, 12 of 14.
    assert_eq!(entity_def::owner(app.world(), drover), Some(0));
    assert_eq!(supply_of(&app, 0), (12, 14));
}

#[test]
fn capped_conversion_leaves_out_queue_change_of_hands_empties() {
    let mut app = app();
    utils::create_owned(&mut app, "farm", 2, 2, 0);
    utils::create_owned(&mut app, "farm", 2, 12, 1);
    let (_, binder_id) = utils::create_owned(&mut app, "binder", 5, 5, 0);
    garrison_for_zero(&mut app, 3);
    let (camp, camp_id) = utils::create_owned(&mut app, "camp", 8, 5, 1);
    let at = app.world().resource::<GameSession>().tick() + utils::APPLY;
    let soldier = || PlayerCommand::TrainEntity {
        trainer: camp_id,
        type_name: "soldier".into(),
    };
    utils::run_ticks_commanding(
        &mut app,
        utils::APPLY + 2,
        1,
        at,
        vec![soldier(), soldier()],
    );
    assert_eq!(utils::train_queue_len(app.world(), camp), 2);

    cast(&mut app, binder_id, "conversion", camp_id);

    // 8 of 10 used: the camp's 2 fits; the 2 + 2 its queue reserved go with
    // the queue.
    assert_eq!(entity_def::owner(app.world(), camp), Some(0));
    assert_eq!(utils::train_queue_len(app.world(), camp), 0);
    assert_eq!(supply_of(&app, 0), (10, 10));
}

//
// ─── Credit ─────────────────────────────────────────────────────────────────
//

#[test]
fn site_risen_and_taken_in_one_tick_counts_for_builder() {
    let mut app = app();
    let (_, mason_id) = utils::create_owned(&mut app, "mason", 8, 8, 1);
    // Created after the mason, so its cast runs after the mason's work in a
    // tick's orders.
    let (_, binder_id) = utils::create_owned(&mut app, "binder", 5, 8, 0);
    let at = app.world().resource::<GameSession>().tick() + utils::APPLY;
    let build = PlayerCommand::BuildEntity {
        builder: mason_id,
        type_name: "shrine".into(),
        anchor: utils::cell(9, 8),
        flush: true,
    };
    utils::run_ticks_commanding(&mut app, utils::APPLY + 1, 1, at, vec![build]);
    let shrine = only_of_type(&app, "shrine");

    // The cast lands `APPLY` ticks after it is sent: sent with that many
    // ticks of work left, it lands in the tick the shrine rises.
    for _ in 0..6 {
        if utils::rise_progress(&app, shrine) == Some(6 - utils::APPLY) {
            break;
        }
        utils::run_ticks(&mut app, 1);
    }
    assert_eq!(utils::rise_progress(&app, shrine), Some(6 - utils::APPLY));
    let shrine_id = entity_def::simulation_id(app.world(), shrine);
    utils::cast_on(&mut app, binder_id, "domination", shrine_id);
    let mut rising_before = true;
    for _ in 0..utils::APPLY + 2 {
        if entity_def::owner(app.world(), shrine) != Some(1) {
            break;
        }
        rising_before = utils::rise_progress(&app, shrine).is_some();
        utils::run_ticks(&mut app, 1);
    }

    // Still rising before the tick that took it, risen after it.
    assert!(rising_before);
    assert_eq!(utils::rise_progress(&app, shrine), None);
    // Risen for player 1, then taken: the production is player 1's.
    let shrine_type = entity_def::type_id(app.world(), shrine);
    let statistics = app.world().resource::<Statistics>();
    assert_eq!(statistics.player(1).produced(shrine_type), 1);
    assert_eq!(statistics.player(0).produced(shrine_type), 0);
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// App with three players — 0 and 2 on one team, 1 on another — and the
/// owner change roster:
///
/// - `binder`: a walking caster with 200 energy, sight 10 and supply 2,
///   carrying `domination` (enemies and neutrals, infantry, vehicles or
///   structures, with their passengers, past the cap), `conversion`
///   (enemies, infantry, vehicles or structures, alone, held to the cap),
///   `seizure`
///   (enemies, infantry or vehicles, with their passengers, held to the cap)
///   and `persuasion` (allies, anything, alone, past the cap), each costing
///   100 energy and reaching six cells, instant; and `slow_conversion` (as
///   `conversion`, landing 5 ticks after it starts, paid when it lands).
/// - `soldier`: infantry, supply 2, cargo 1, trained in 100 ticks. `hero`:
///   untagged, supply 2, cargo 1. `drover`: infantry, supply 2, providing 4.
/// - `camp`: a walking vehicle training soldiers, supply 2.
/// - `school`: a building researching `drill` (free, 5 ticks), which doubles
///   the speed of every unit of the player that researched it.
/// - `nest`: a 3×3 structure, supply 2, breeding up to two `chick`s (infantry,
///   supply 1 each) a tick apart into its berths, which perish orphaned.
/// - `shrine`: a structure rising in 6 ticks of work. `mason`: a walker
///   building shrines, working beside the site.
/// - `wagon`: a vehicle carrying anything, boarding friendly, ejecting the
///   rest, supply 3.
/// - `farm`: a building providing 10 supply.
fn app() -> App {
    let mut app = utils::make_app(vec![
        PlayerSlot::occupied(0, PlayerType::Human, None, Some(1)),
        PlayerSlot::occupied(1, PlayerType::Human, None, Some(2)),
        PlayerSlot::occupied(2, PlayerType::Human, None, Some(1)),
    ]);
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        registry.register_tag("infantry");
        registry.register_tag("vehicle");
        registry.register_tag("structure");
        let reaches = Kinds::tags(["infantry", "vehicle"]);
        let enemies = Relations::from(Relation::Enemy);
        let domination = registry.register_skill(
            "domination",
            change_owner(
                enemies | Relation::Neutral,
                Kinds::tags(["infantry", "vehicle", "structure"]),
                OwnerChangeScope::TargetWithPassengers,
                SupplyCap::Uncapped,
                Casting::Instant,
            ),
        );
        let conversion = registry.register_skill(
            "conversion",
            change_owner(
                enemies,
                Kinds::tags(["infantry", "vehicle", "structure"]),
                OwnerChangeScope::Target,
                SupplyCap::Capped,
                Casting::Instant,
            ),
        );
        let seizure = registry.register_skill(
            "seizure",
            change_owner(
                enemies,
                reaches,
                OwnerChangeScope::TargetWithPassengers,
                SupplyCap::Capped,
                Casting::Instant,
            ),
        );
        let persuasion = registry.register_skill(
            "persuasion",
            change_owner(
                Relation::Ally.into(),
                Kinds::Any,
                OwnerChangeScope::Target,
                SupplyCap::Uncapped,
                Casting::Instant,
            ),
        );
        let slow_conversion = registry.register_skill(
            "slow_conversion",
            change_owner(
                enemies,
                Kinds::tags(["infantry", "vehicle", "structure"]),
                OwnerChangeScope::Target,
                SupplyCap::Capped,
                Casting::Delayed {
                    point: Quantity::from(5),
                    period: Quantity::from(6),
                    pays: PaymentPoint::AtLanding,
                },
            ),
        );
        registry.register(
            utils::walker("binder", utils::GROUND_DOMAIN)
                .with_pool(Pool::health(40))
                .with_pool(Pool::energy(200))
                .with_sight_range(10)
                .with_stat(EntityStatId::SUPPLY_COST, FixedU64::from_num(2))
                .with_skills([domination, conversion, seizure, persuasion, slow_conversion]),
        );
        let rider = |name: &str| {
            utils::walker(name, utils::GROUND_DOMAIN)
                .with_pool(Pool::health(30))
                .with_dying(1, [])
                .with_sight_range(4)
                .with_stat(EntityStatId::SUPPLY_COST, FixedU64::from_num(2))
                .with_stat(EntityStatId::CARGO_SIZE, FixedU64::ONE)
        };
        registry.register(
            rider("soldier")
                .with_tags(["infantry"])
                .with_train_time(100),
        );
        registry.register(rider("hero"));
        registry.register(
            rider("drover")
                .with_tags(["infantry"])
                .with_stat(EntityStatId::SUPPLY_PROVIDED, FixedU64::from_num(4)),
        );
        registry.register(
            utils::walker("camp", utils::GROUND_DOMAIN)
                .with_pool(Pool::health(50))
                .with_dying(1, [])
                .with_sight_range(4)
                .with_stat(EntityStatId::SUPPLY_COST, FixedU64::from_num(2))
                .with_trainer(["soldier"])
                .with_tags(["vehicle"]),
        );
        registry.register(
            utils::walker("wagon", utils::GROUND_DOMAIN)
                .with_pool(Pool::health(60))
                .with_dying(1, [])
                .with_sight_range(4)
                .with_stat(EntityStatId::SUPPLY_COST, FixedU64::from_num(3))
                .with_stat(EntityStatId::CARGO_CAPACITY, FixedU64::from_num(4))
                .with_stat(EntityStatId::LOAD_RANGE, FixedU64::from_num(2))
                .with_stat(EntityStatId::UNLOAD_RANGE, FixedU64::ONE)
                .with_stat(EntityStatId::LOAD_PERIOD, FixedU64::ONE)
                .with_stat(EntityStatId::UNLOAD_PERIOD, FixedU64::ONE)
                .with_transporter(
                    Kinds::Any,
                    Relations::FRIENDLY,
                    PassengerFate::Eject,
                    PassengerConduct::Shelter,
                )
                .with_tags(["vehicle"]),
        );
        registry.register(
            EntityTypeDef::new("nest")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::new(3, 3),
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(100))
                .with_stat(EntityStatId::SUPPLY_COST, FixedU64::from_num(2))
                .with_berths(utils::brood_berths(2))
                .with_breeder("chick", Quantity::from(1), 2, 0, OrphanFate::Perish)
                .with_tags(["structure"]),
        );
        registry.register(
            EntityTypeDef::new("chick")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(10))
                .with_dying(1, [])
                .with_stat(EntityStatId::SUPPLY_COST, FixedU64::ONE)
                .with_broodling(Attachment::new("brood", BerthStance::Still))
                .with_tags(["infantry"]),
        );
        registry.register(
            utils::building("shrine")
                .with_pool(Pool::health(50))
                .with_rise(6, utils::rise_initial_pools(&[PoolId::HEALTH]))
                .with_tags(["structure"]),
        );
        registry.register(
            utils::walker("mason", utils::GROUND_DOMAIN)
                .with_pool(Pool::health(20))
                .with_dying(1, [])
                .with_sight_range(4)
                .with_stat(EntityStatId::BUILD_RANGE, FixedU64::ONE)
                .with_builder(
                    ["shrine"],
                    BuilderAttendance::Crew(WorkPresence::Present {
                        crew: CrewLimit::ONE,
                    }),
                ),
        );
        // Doubles the speed of every unit its researching player owns.
        let drilled = registry.register_player_buff(
            "drilled",
            PlayerBuffDef {
                player_modifiers: Vec::new(),
                entity_modifiers: vec![EntityModifiers::Stats(vec![EntityModifier {
                    stat: EntityStatId::SPEED,
                    op: ModifierOp::PercentAdd,
                    magnitude: utils::signed_fixed("1"),
                }])],
                duration: None,
                stack_rule: StackRule::Ignore,
            },
        );
        let drill = registry.register_research(
            "drill",
            ResearchDef::new(Price::new(), 5, Some(drilled), Vec::new()),
        );
        registry.register(utils::building("school").with_researcher([drill]));
        registry.register(
            utils::building("farm")
                .with_stat(EntityStatId::SUPPLY_PROVIDED, FixedU64::from_num(10)),
        );
    }
    app.world_mut().resource::<ContentRegistry>().validate();
    utils::start_game(&mut app);
    app
}

/// An entity skill cast as `casting`, costing 100 energy, that takes, within
/// six cells, what `relations` and `kinds` name.
fn change_owner(
    relations: Relations,
    kinds: Kinds,
    scope: OwnerChangeScope,
    supply: SupplyCap,
    casting: Casting,
) -> SkillDef {
    SkillDef {
        cooldown: 1,
        caster: SkillCaster::Entity {
            costs: vec![Cost::Energy(FixedU64::from_num(100))],
            casting,
            effect: EntityCastEffect::ChangeOwner {
                whom: Whom { relations, kinds },
                reach: Reach::Within(Area::Around(Quantity::from(6))),
                scope,
                supply,
            },
        },
        requires: Vec::new(),
    }
}

/// Commands `caster` to cast `skill` on `target`, and lets the cast land.
fn cast(app: &mut App, caster: SimulationId, skill: &str, target: SimulationId) {
    utils::cast_on(app, caster, skill, target);
    utils::run_ticks(app, utils::APPLY + 2);
}

/// Has `player`, not the local one, board its `units` into `holder` by its
/// own command, and gives the boarding time to go through.
fn board_as(app: &mut App, player: PlayerId, units: &[SimulationId], holder: SimulationId) {
    let at = app.world().resource::<GameSession>().tick() + utils::APPLY;
    let mut commands: Vec<PlayerCommand> = units
        .iter()
        .map(|&id| PlayerCommand::SelectById {
            id,
            mode: SelectMode::Add,
        })
        .collect();
    commands.push(PlayerCommand::Board {
        target: holder,
        flush: true,
    });
    utils::run_ticks_commanding(app, 2 * utils::APPLY + 15, player, at, commands);
}

/// Sets `count` soldiers of player 0 down in a row at the map's far edge.
fn garrison_for_zero(app: &mut App, count: u32) {
    for column in 0..count {
        utils::create_owned(app, "soldier", 20 + column, 20, 0);
    }
}

/// `player`'s supply as `(used, provided)`.
fn supply_of(app: &App, player: PlayerId) -> (u32, u32) {
    let supply = supply::displayed(app.world(), player);
    (supply.used, supply.provided)
}

/// The one alive entity of `type_name`.
fn only_of_type(app: &App, type_name: &str) -> Entity {
    let world = app.world();
    let type_id = world
        .resource::<ContentRegistry>()
        .type_id(type_name)
        .expect("the type is registered");
    let found: Vec<Entity> = world
        .resource::<EntityIndex>()
        .alive_entries()
        .into_iter()
        .map(|(_, entity)| entity)
        .filter(|&entity| entity_def::type_id(world, entity) == type_id)
        .collect();
    let [entity] = found[..] else {
        panic!("one '{type_name}' stands, found {}", found.len());
    };
    entity
}
