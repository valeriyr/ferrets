//! Entity skills: lethal costs, buff recipients and aim refusals.

use bevy::prelude::*;
use ferrets_content::{
    area::Area,
    cost::Cost,
    detection::Detection,
    entity_buffs::EntityBuffId,
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    kinds::{Kind, Kinds},
    location::{Occupancy, Solidity},
    pool::{Pool, PoolInitial},
    pool_def::PoolId,
    quantity::Quantity,
    registry::ContentRegistry,
    relation::{Relation, Relations},
    skills::{Casting, EntityCastEffect, Reach, Recipient, SkillCaster, SkillDef, Spot, Whom},
    stats::ModifierOp,
};
use ferrets_geometry::{cell_pos::CellPos, cell_size::CellSize};
use ferrets_math::FixedU64;
use ferrets_simulation::{
    command::SkillTarget,
    components::entity_skills::SkillsComponent,
    entity_def,
    game_loop::{
        self,
        buffs::Bearing,
        cast::{self, AimRefusal, CastAim},
    },
    session::{player_slot::PlayerSlot, player_type::PlayerType},
};

mod utils;

//
// ─── Resource and health costs ──────────────────────────────────────────────
//

#[test]
fn skill_with_lethal_health_cost_is_refused() {
    let mut app = app();
    let (mage, mage_id) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(5, 5), Some(0)).unwrap();

    // The cost equals the mage's full health: surviving on zero is not
    // surviving, so the cast is refused.
    let base = utils::effective_damage(&app, mage);
    utils::cast_self(&mut app, mage_id, "last_rite");
    utils::run_ticks(&mut app, 5);

    assert_eq!(
        utils::effective_damage(&app, mage),
        base,
        "the refused cast applied nothing"
    );
    assert_eq!(
        utils::health_as_u32(&app, mage),
        50,
        "the refused cast paid nothing"
    );
}

//
// ─── What a buff can land on ────────────────────────────────────────────────
//

#[test]
fn buff_cast_on_target_lacking_its_stat_is_refused_and_costs_nothing() {
    let mut app = app();
    let (mage, mage_id) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(5, 5), Some(0)).unwrap();
    let (totem, totem_id) =
        utils::create_entity(app.world_mut(), "totem", utils::cell(7, 5), Some(0)).unwrap();

    // The totem has no damage for frenzy to move: no buff lands, the 10
    // energy stays in the mage's full 100, and the skill is still ready.
    utils::cast_on(&mut app, mage_id, "empower", totem_id);
    utils::run_ticks(&mut app, utils::APPLY + 2);
    let frenzy = frenzy(&app);
    assert!(!entity_def::bears(app.world(), totem, frenzy));
    assert_eq!(utils::energy_as_u32(&app, mage), 100);
    let empower = utils::skill_id(&app, "empower");
    assert!(
        app.world()
            .get::<SkillsComponent>(mage)
            .unwrap()
            .ready(empower)
    );
}

#[test]
fn buff_cast_on_rising_entity_carrying_its_stat_lands() {
    let mut app = app();
    let (_, mage_id) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(5, 5), Some(0)).unwrap();
    let (rising, rising_id) = utils::create_crewed_rising(&mut app, "mage", 7, 5, 0);

    utils::cast_on(&mut app, mage_id, "empower", rising_id);
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert!(entity_def::bears(app.world(), rising, frenzy(&app)));
}

#[test]
fn applying_buff_to_entity_lacking_its_stat_is_uncarried() {
    let mut app = app();
    let (totem, _) =
        utils::create_entity(app.world_mut(), "totem", utils::cell(7, 5), Some(0)).unwrap();
    let (mage, _) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(5, 5), Some(0)).unwrap();
    let frenzy = frenzy(&app);

    assert_eq!(
        game_loop::buffs::apply_entity_buff(app.world_mut(), totem, frenzy),
        Bearing::Uncarried
    );
    assert!(!entity_def::bears(app.world(), totem, frenzy));
    assert_eq!(
        game_loop::buffs::apply_entity_buff(app.world_mut(), mage, frenzy),
        Bearing::Borne
    );
}

//
// ─── Why an aim is refused ───────────────────────────────────────────────
//

#[test]
fn aim_without_target_is_unaimed() {
    let mut app = app();
    let (mage, _) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(5, 5), Some(0)).unwrap();

    assert_eq!(aim(&app, mage, "empower", None), Err(AimRefusal::Unaimed));
}

#[test]
fn aim_at_cell_off_map_is_off_map() {
    let mut app = app();
    let (mage, _) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(5, 5), Some(0)).unwrap();

    // The map is 32 cells a side: cell (40, 5) lies past its edge, (7, 5) on it.
    assert_eq!(
        aim(
            &app,
            mage,
            "sweep",
            Some(SkillTarget::Cell(utils::cell(40, 5)))
        ),
        Err(AimRefusal::OffMap)
    );
    assert_eq!(
        aim(
            &app,
            mage,
            "sweep",
            Some(SkillTarget::Cell(utils::cell(7, 5)))
        ),
        Ok(CastAim::Cell(CellPos::new(7, 5)))
    );
}

#[test]
fn aim_at_target_out_of_sight_is_unseen() {
    let mut app = app();
    let (mage, _) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(5, 5), Some(0)).unwrap();
    let (_, stray_id) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(25, 25), None).unwrap();
    utils::run_ticks(&mut app, 1);

    // 20 cells off, past the mage's sight of 4.
    assert_eq!(
        aim(&app, mage, "empower", Some(SkillTarget::Entity(stray_id))),
        Err(AimRefusal::Unseen)
    );
}

#[test]
fn aim_at_ownerless_target_of_own_only_skill_is_wrong_relation() {
    let mut app = app();
    let (mage, _) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(5, 5), Some(0)).unwrap();
    let (_, stray_id) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(7, 5), None).unwrap();
    // One tick for the fog to make the stray out: none stands seen before it.
    utils::run_ticks(&mut app, 1);

    assert_eq!(
        aim(&app, mage, "bless", Some(SkillTarget::Entity(stray_id))),
        Err(AimRefusal::WrongRelation)
    );
}

#[test]
fn aim_at_type_skill_does_not_name_is_wrong_kind() {
    let mut app = app();
    let (mage, _) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(5, 5), Some(0)).unwrap();
    let (_, totem_id) =
        utils::create_entity(app.world_mut(), "totem", utils::cell(7, 5), Some(0)).unwrap();

    assert_eq!(
        aim(&app, mage, "bless", Some(SkillTarget::Entity(totem_id))),
        Err(AimRefusal::WrongKind)
    );
}

#[test]
fn aim_at_target_lacking_buff_stat_is_uncarried() {
    let mut app = app();
    let (mage, _) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(5, 5), Some(0)).unwrap();
    let (_, totem_id) =
        utils::create_entity(app.world_mut(), "totem", utils::cell(7, 5), Some(0)).unwrap();

    assert_eq!(
        aim(&app, mage, "empower", Some(SkillTarget::Entity(totem_id))),
        Err(AimRefusal::Uncarried)
    );
}

#[test]
fn aim_heal_at_target_without_health_is_uncarried() {
    let mut app = app();
    let (mage, _) =
        utils::create_entity(app.world_mut(), "mage", utils::cell(5, 5), Some(0)).unwrap();
    let (_, banner_id) =
        utils::create_entity(app.world_mut(), "banner", utils::cell(7, 5), Some(0)).unwrap();
    let (totem, totem_id) =
        utils::create_entity(app.world_mut(), "totem", utils::cell(5, 7), Some(0)).unwrap();

    assert_eq!(
        aim(&app, mage, "mend", Some(SkillTarget::Entity(banner_id))),
        Err(AimRefusal::Uncarried)
    );
    assert_eq!(
        aim(&app, mage, "mend", Some(SkillTarget::Entity(totem_id))),
        Ok(CastAim::Entity(totem))
    );
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// One human player and a `mage`, sight 4, whose `last_rite` puts the +100%
/// damage buff `frenzy` on itself for its whole 50 health; `empower` (10
/// energy) casts `frenzy` on another of anyone's, and `bless` on another of the
/// caster's own mages; `mend` is a 10-point heal on anyone's, and `sweep` a
/// watch over a cell. A `totem` stands with health and no damage, a `banner`
/// with neither.
fn app() -> App {
    let mut app = utils::make_app(vec![PlayerSlot::occupied(0, PlayerType::Human, None, None)]);
    let frenzy = utils::register_entity_buff(
        &mut app,
        "frenzy",
        EntityStatId::DAMAGE,
        ModifierOp::PercentAdd,
        "1",
        Some(20),
    );
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        let last_rite = registry.register_skill(
            "last_rite",
            SkillDef {
                cooldown: 5,
                caster: SkillCaster::Entity {
                    costs: vec![Cost::Health(FixedU64::from_num(50))],
                    casting: Casting::Instant,
                    effect: EntityCastEffect::ApplyBuff {
                        buff: frenzy,
                        on: Recipient::Caster,
                    },
                },
                requires: Vec::new(),
            },
        );
        let empower = registry.register_skill(
            "empower",
            SkillDef {
                cooldown: 5,
                caster: SkillCaster::Entity {
                    costs: vec![Cost::Energy(FixedU64::from_num(10))],
                    casting: Casting::Instant,
                    effect: EntityCastEffect::ApplyBuff {
                        buff: frenzy,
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
        let bless = registry.register_skill(
            "bless",
            SkillDef {
                cooldown: 5,
                caster: SkillCaster::Entity {
                    costs: Vec::new(),
                    casting: Casting::Instant,
                    effect: EntityCastEffect::ApplyBuff {
                        buff: frenzy,
                        on: Recipient::Standing {
                            whom: Whom {
                                relations: Relation::Own.into(),
                                kinds: Kinds::only([Kind::Type("mage".to_string())]),
                            },
                            reach: Reach::Wherever,
                        },
                    },
                },
                requires: Vec::new(),
            },
        );
        let mend = registry.register_skill(
            "mend",
            SkillDef {
                cooldown: 5,
                caster: SkillCaster::Entity {
                    costs: Vec::new(),
                    casting: Casting::Instant,
                    effect: EntityCastEffect::Heal {
                        amount: FixedU64::from_num(10),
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
        let sweep = registry.register_skill(
            "sweep",
            SkillDef {
                cooldown: 5,
                caster: SkillCaster::Entity {
                    costs: Vec::new(),
                    casting: Casting::Instant,
                    effect: EntityCastEffect::Watch {
                        at: Spot::Ground {
                            reach: Reach::Wherever,
                        },
                        area: Area::Around(Quantity::from(2)),
                        duration: Quantity::from(5),
                        detection: Detection::Blind,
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
                .with_rise(
                    4,
                    utils::rise_initial_pools(&[PoolId::HEALTH, PoolId::ENERGY]),
                )
                .with_pool(Pool::health(50))
                .with_attack(utils::weapon(utils::GROUND), 10, 1, 1, 4, 2)
                .with_stat(EntityStatId::SIGHT_RANGE, FixedU64::from_num(4))
                .with_pool(Pool::builtin(
                    PoolId::ENERGY,
                    FixedU64::from_num(100),
                    FixedU64::from_num(1),
                    FixedU64::ZERO,
                    PoolInitial::Full,
                ))
                .with_skills([last_rite, empower, bless, mend, sweep]),
        );
        registry.register(
            EntityTypeDef::new("totem")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(50)),
        );
        registry.register(EntityTypeDef::new("banner").with_location(
            utils::GROUND_DOMAIN,
            CellSize::ONE,
            Solidity::Solid,
            Occupancy::Static,
            utils::GROUND,
        ));
    }
    app.world_mut().resource::<ContentRegistry>().validate();
    utils::start_game(&mut app);
    app
}

/// The fixture's damage buff.
fn frenzy(app: &App) -> EntityBuffId {
    utils::entity_buff_id(app, "frenzy")
}

/// What `cast::aim` makes of player 0's `caster` aiming `skill` at `target`.
fn aim(
    app: &App,
    caster: Entity,
    skill: &str,
    target: Option<SkillTarget>,
) -> Result<CastAim, AimRefusal> {
    cast::aim(app.world(), 0, caster, utils::skill_id(app, skill), target)
}
