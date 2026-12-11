//! Health regeneration while an entity rises.

mod utils;

use bevy::prelude::*;
use ferrets_content::{
    entity_buffs::{EntityBuffDef, Lasting},
    entity_effect::EntityEffect,
    entity_modifiers::EntityModifiers,
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    location::{Occupancy, Solidity},
    pool::{Pool, PoolInitial},
    pool_def::PoolId,
    registry::ContentRegistry,
    requirement::Requirement,
    stack_rule::StackRule,
};
use ferrets_geometry::cell_size::CellSize;
use ferrets_math::FixedU64;
use ferrets_simulation::session::{player_slot::PlayerSlot, player_type::PlayerType};

//
// ─── Rising ─────────────────────────────────────────────────────────────────
//

#[test]
fn rising_entity_regenerates_by_its_own_rate() {
    let mut app = app();
    let (troll, _) = utils::create_crewed_rising(&mut app, "troll", 5, 5, 0);
    utils::wound(&mut app, troll, "10");

    // The troll's own rate holds while rising: four ticks at 0.5 restore two
    // points.
    utils::run_ticks(&mut app, 4);
    assert_eq!(utils::health_as_u32(&app, troll), 32);
}

#[test]
fn rising_entity_does_not_regenerate_by_rate_held_while_risen() {
    let mut app = app();
    let (rising, _) = utils::create_crewed_rising(&mut app, "hut", 5, 5, 0);
    let (risen, _) = utils::create_owned(&mut app, "hut", 7, 5, 0);
    utils::wound(&mut app, rising, "10");
    utils::wound(&mut app, risen, "10");

    // `knitting` holds once risen: the risen hut mends 0.5 a tick, 30 → 32
    // in four ticks; the rising one holds at 30.
    utils::run_ticks(&mut app, 4);
    assert_eq!(utils::health_as_u32(&app, rising), 30);
    assert_eq!(utils::health_as_u32(&app, risen), 32);
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// One human player, a `troll` that regenerates half a point per tick toward
/// its 40, and a `hut` (40 health) whose passive `knitting` regenerates half
/// a point per tick once it has risen.
fn app() -> App {
    let mut app = utils::make_app(vec![PlayerSlot::occupied(0, PlayerType::Human, None, None)]);
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        registry.register(
            EntityTypeDef::new("troll")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_rise(4, utils::rise_initial_pools(&[PoolId::HEALTH]))
                .with_pool(Pool::builtin(
                    PoolId::HEALTH,
                    FixedU64::from_num(40),
                    utils::fixed("0.5"),
                    FixedU64::ZERO,
                    PoolInitial::Full,
                ))
                .with_dying(3, []),
        );
        let knitting = registry.register_entity_buff(
            "knitting",
            EntityBuffDef {
                effects: vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                    utils::flat(EntityStatId::HEALTH_REGEN, "0.5"),
                ]))],
                lasting: Lasting::While(Requirement::Risen),
                stack_rule: StackRule::Ignore,
                interrupted_by: Vec::new(),
            },
        );
        registry.register(
            EntityTypeDef::new("hut")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_rise(4, utils::rise_initial_pools(&[PoolId::HEALTH]))
                .with_pool(Pool::health(40))
                .with_passives([knitting]),
        );
    }
    app.world_mut().resource::<ContentRegistry>().validate();
    utils::start_game(&mut app);
    app
}
