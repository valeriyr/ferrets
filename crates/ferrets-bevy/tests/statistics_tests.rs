//! Statistics beyond the demo: same-tick kills, allied fire, skill damage, passengers lost unseen.

mod utils;

use bevy::prelude::*;

use ferrets_content::{
    attack::Slain,
    entity_type_def::{EntityTypeDef, EntityTypeId},
    kinds::Kinds,
    location::{Occupancy, Solidity},
    pool::Pool,
    registry::ContentRegistry,
    relation::Relation,
    skills::{Casting, EntityCastEffect, Reach, Recipient, SkillCaster, SkillDef, SkillId, Whom},
};
use ferrets_geometry::cell_size::CellSize;
use ferrets_math::FixedU64;
use ferrets_simulation::{
    beside::Lean,
    command::{PlayerCommand, SkillCasterRef, SkillTarget},
    components::field_source::FieldReach,
    events::DeathCause,
    game_loop::damage,
    owner_change,
    session::{player_slot::PlayerSlot, player_type::PlayerType},
    spawn,
    statistics::Statistics,
    strike::Source,
};

//
// ─── Production ─────────────────────────────────────────────────────────────
//

#[test]
fn entity_killed_same_tick_still_counts_as_produced() {
    let mut app = utils::orders_app();
    let world = app.world_mut();
    let (_, trainer) =
        utils::create_entity(world, "barracks", utils::cell(10, 10), Some(0)).unwrap();
    let (entity, _) = spawn::spawn_trained(
        world,
        "soldier",
        spawn::At::Cell(utils::cell(4, 4)),
        0,
        FieldReach::Initial,
        trainer,
    )
    .unwrap();
    let (_, killer) = utils::create_entity(world, "soldier", utils::cell(6, 4), Some(1)).unwrap();
    utils::despawn_killed(world, entity, killer, Some(1));
    utils::run_ticks(&mut app, 1);

    let soldier = type_id(&app, "soldier");
    let statistics = app.world().resource::<Statistics>();
    assert_eq!(
        statistics.player(0).produced(soldier),
        1,
        "made and lost inside one tick is still made"
    );
    assert_eq!(statistics.player(0).lost(soldier), 1);
}

//
// ─── Losses and kills ───────────────────────────────────────────────────────
//

#[test]
fn allied_fire_counts_loss_without_kill_credit() {
    let mut app = utils::transport_app();
    let world = app.world_mut();
    let (entity, _) = utils::create_entity(world, "rifleman", utils::cell(4, 4), Some(0)).unwrap();
    let (_, ally) = utils::create_entity(world, "rifleman", utils::cell(6, 4), Some(1)).unwrap();

    utils::despawn_killed(world, entity, ally, Some(1));
    utils::run_ticks(&mut app, 1);

    let rifleman = type_id(&app, "rifleman");
    let statistics = app.world().resource::<Statistics>();
    assert_eq!(statistics.player(0).lost(rifleman), 1);
    assert_eq!(
        statistics.player(1).killed(rifleman),
        0,
        "downing an ally's earns no kill"
    );
}

#[test]
fn allied_damage_is_taken_but_not_dealt() {
    let mut app = utils::transport_app();
    let world = app.world_mut();
    let (entity, _) = utils::create_entity(world, "rifleman", utils::cell(4, 4), Some(0)).unwrap();
    let (_, ally) = utils::create_entity(world, "rifleman", utils::cell(6, 4), Some(1)).unwrap();

    damage::apply(
        world,
        Source {
            entity: ally,
            side: Some(1),
        },
        entity,
        FixedU64::from_num(10),
        Slain::Remains,
    );
    utils::run_ticks(&mut app, 1);

    let statistics = app.world().resource::<Statistics>();
    assert_eq!(statistics.player(0).damage_taken(), FixedU64::from_num(10));
    assert_eq!(
        statistics.player(1).damage_dealt(),
        FixedU64::ZERO,
        "splash on an ally is not damage dealt to enemies"
    );
}

#[test]
fn canceled_transport_takes_passengers_without_loss_or_kill() {
    let mut app = utils::transport_app();
    let (wagon_entity, wagon) = utils::create_owned(&mut app, "wagon", 10, 10, 0);
    let (_, rider) = utils::create_owned(&mut app, "rifleman", 12, 10, 0);
    utils::send_to(&mut app, rider, wagon);
    utils::run_until_aboard(&mut app, wagon_entity, 1, 30);

    spawn::despawn_entity(app.world_mut(), wagon_entity, DeathCause::Canceled);
    utils::run_ticks(&mut app, 1);

    let statistics = app.world().resource::<Statistics>();
    assert_eq!(
        statistics.player(0).lost(type_id(&app, "rifleman")),
        0,
        "no enemy took it, so nobody lost it and nobody killed it"
    );
}

#[test]
fn passengers_barred_at_owner_change_are_uncredited_losses() {
    let mut app = utils::transport_app();
    let (wagon_entity, wagon) = utils::create_owned(&mut app, "wagon", 10, 10, 0);
    let (_, rider) = utils::create_owned(&mut app, "rifleman", 12, 10, 0);
    let (_, taker) = utils::create_owned(&mut app, "rifleman", 20, 20, 2);
    utils::send_to(&mut app, rider, wagon);
    utils::run_until_aboard(&mut app, wagon_entity, 1, 30);

    // Handed to player 2, the wagon bars player 0's rider and destroys it.
    owner_change::hand_over(app.world_mut(), wagon_entity, 2, taker, Lean::Nothing);
    utils::run_ticks(&mut app, 1);

    let statistics = app.world().resource::<Statistics>();
    assert_eq!(
        statistics.player(0).lost(type_id(&app, "rifleman")),
        1,
        "a passenger barred at an owner change is its owner's loss"
    );
    assert_eq!(
        statistics.player(2).killed(type_id(&app, "rifleman")),
        0,
        "and nobody's kill"
    );
}

#[test]
fn passenger_barred_at_owner_change_stays_uncredited_when_holder_is_killed_same_tick() {
    let mut app = utils::transport_app();
    let (wagon_entity, wagon) = utils::create_owned(&mut app, "wagon", 10, 10, 0);
    let (_, rider) = utils::create_owned(&mut app, "rifleman", 12, 10, 0);
    let (_, taker) = utils::create_owned(&mut app, "rifleman", 20, 20, 2);
    let (_, killer) = utils::create_owned(&mut app, "rifleman", 22, 20, 2);
    utils::send_to(&mut app, rider, wagon);
    utils::run_until_aboard(&mut app, wagon_entity, 1, 30);

    // Handed over and then killed in one tick: the rider was lost to the owner
    // change, not to the kill that came after it.
    owner_change::hand_over(app.world_mut(), wagon_entity, 2, taker, Lean::Nothing);
    spawn::despawn_killed(
        app.world_mut(),
        wagon_entity,
        killer,
        Some(2),
        Slain::Remains,
    );
    utils::run_ticks(&mut app, 1);

    let statistics = app.world().resource::<Statistics>();
    assert_eq!(statistics.player(0).lost(type_id(&app, "rifleman")), 1);
    assert_eq!(statistics.player(2).killed(type_id(&app, "rifleman")), 0);
}

#[test]
fn passenger_of_transport_removed_unannounced_is_no_loss() {
    let mut app = utils::transport_app();
    let (wagon_entity, wagon) = utils::create_owned(&mut app, "wagon", 10, 10, 0);
    let (_, rider) = utils::create_owned(&mut app, "rifleman", 12, 10, 0);
    utils::send_to(&mut app, rider, wagon);
    utils::run_until_aboard(&mut app, wagon_entity, 1, 30);

    spawn::destroy_entity(app.world_mut(), wagon_entity);
    utils::run_ticks(&mut app, 3);

    // The wagon dies unannounced, so the rider it takes with it is no loss.
    let statistics = app.world().resource::<Statistics>();
    assert_eq!(statistics.player(0).lost(type_id(&app, "rifleman")), 0);
}

//
// ─── Damage ─────────────────────────────────────────────────────────────────
//

#[test]
fn skill_damage_counts_like_weapon_hit() {
    let (mut app, smite) = enemy_skill_app();
    let world = app.world_mut();
    let (_, mage) = utils::create_entity(world, "mage", utils::cell(4, 4), Some(0)).unwrap();
    let (_, victim) = utils::create_entity(world, "victim", utils::cell(5, 4), Some(1)).unwrap();

    utils::push_command(
        &mut app,
        PlayerCommand::UseSkill {
            skill: smite,
            caster: SkillCasterRef::Entity(mage),
            target: Some(SkillTarget::Entity(victim)),
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);

    let statistics = app.world().resource::<Statistics>();
    assert_eq!(
        statistics.player(0).damage_dealt(),
        FixedU64::from_num(5),
        "a skill's damage lands like a weapon's"
    );
    assert_eq!(statistics.player(1).damage_taken(), FixedU64::from_num(5));
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// The type handle `type_name` resolves to.
fn type_id(app: &App, type_name: &str) -> EntityTypeId {
    app.world()
        .resource::<ContentRegistry>()
        .type_id(type_name)
        .expect("test content registers the type")
}

/// Two players, and a `mage` whose one skill deals 5 damage to an enemy, which
/// no demo skill does.
fn enemy_skill_app() -> (App, SkillId) {
    let mut app = utils::make_app(vec![
        PlayerSlot::occupied(0, PlayerType::Human, None, None),
        PlayerSlot::occupied(1, PlayerType::Human, None, None),
    ]);
    let smite = {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        let smite = registry.register_skill(
            "smite",
            SkillDef {
                cooldown: 5,
                caster: SkillCaster::Entity {
                    costs: Vec::new(),
                    casting: Casting::Instant,
                    effect: EntityCastEffect::Damage {
                        amount: FixedU64::from_num(5),
                        on: Recipient::Standing {
                            whom: Whom {
                                relations: Relation::Enemy.into(),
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
            EntityTypeDef::new("mage")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(50))
                // A named target must be in sight for the cast to be allowed at
                // all, so the caster needs eyes.
                .with_sight_range(8)
                .with_skills([smite]),
        );
        registry.register(
            EntityTypeDef::new("victim")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(50)),
        );
        smite
    };
    app.world_mut().resource::<ContentRegistry>().validate();
    utils::start_game(&mut app);
    (app, smite)
}
