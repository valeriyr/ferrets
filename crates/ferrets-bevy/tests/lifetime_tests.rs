//! Timed life beyond the demo: a fractional life, remains on expiry, a life shortened past nothing.

use bevy::prelude::*;
use ferrets_content::{
    entity_modifiers::EntityModifiers,
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    location::{Occupancy, Solidity},
    player_buffs::PlayerBuffDef,
    pool::Pool,
    registry::ContentRegistry,
    stack_rule::StackRule,
    stats::{EntityModifier, ModifierOp},
};
use ferrets_geometry::cell_size::CellSize;
use ferrets_math::{FixedI64, FixedU64};
use ferrets_simulation::{
    buffs_store::Term,
    entity_index::EntityIndex,
    player_buffs::PlayerBuffs,
    session::{player_id::PlayerId, player_slot::PlayerSlot, player_type::PlayerType},
};

mod utils;

//
// ─── Expiry ─────────────────────────────────────────────────────────────────
//

#[test]
fn fractional_life_rounds_up_to_whole_tick() {
    let mut app = app();
    let (_, summon) = utils::create_owned(&mut app, "brief_wisp", 5, 5, 0);

    // 9.25 ticks, rounded up to 10: standing on the ninth, gone on the tenth.
    utils::run_ticks(&mut app, 9);
    assert!(
        app.world()
            .resource::<EntityIndex>()
            .alive(summon)
            .is_some()
    );
    utils::run_ticks(&mut app, 1);
    assert!(
        app.world()
            .resource::<EntityIndex>()
            .alive(summon)
            .is_none()
    );
}

#[test]
fn expiry_leaves_remains_type_declares() {
    let mut app = app();
    utils::create_owned(&mut app, "wisp_of_ten", 5, 5, 0);

    // Ten ticks to expire, then the two-tick dying phase the type declares.
    utils::run_ticks(&mut app, 13);

    assert_eq!(
        app.world()
            .resource::<EntityIndex>()
            .remains_entries()
            .len(),
        1,
        "the type leaves a body for a life that ran out, so expiry leaves one"
    );
}

//
// ─── Buffs move a standing life ─────────────────────────────────────────────
//

#[test]
fn buff_shortening_life_past_nothing_ends_it_at_once() {
    let mut app = app();
    let withering = app
        .world()
        .resource::<ContentRegistry>()
        .player_buff("withering")
        .expect("the buff is registered");
    app.world_mut().resource_mut::<PlayerBuffs>().apply(
        PlayerId::from(0u8),
        withering,
        StackRule::Ignore,
        Term::Forever,
    );
    let (_, summon) = utils::create_owned(&mut app, "wisp_of_ten", 5, 5, 0);

    // 10 - 20 folds below nothing, and the age is compared against what is
    // left: a life a buff has taken past its end is over on the first tick
    // rather than wrapping round into a long one.
    utils::run_ticks(&mut app, 1);

    assert!(
        app.world()
            .resource::<EntityIndex>()
            .alive(summon)
            .is_none(),
        "a life shortened past nothing ends at once rather than standing for good"
    );
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// App with one human player, a `wisp_of_ten` standing ten ticks and leaving a
/// `bones` body behind, a `brief_wisp` standing 9.25, and a `withering` player
/// buff shortening every timed life by twenty.
fn app() -> App {
    let mut app = utils::make_app(vec![PlayerSlot::occupied(0, PlayerType::Human, None, None)]);
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        registry.register(
            EntityTypeDef::new("bones")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Passable,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_tags(["remains"])
                .with_stat(EntityStatId::LIFETIME, FixedU64::from_num(400)),
        );
        registry.register(
            EntityTypeDef::new("wisp_of_ten")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(20))
                .with_stat(EntityStatId::LIFETIME, FixedU64::from_num(10))
                .with_dying(2, utils::leaves("bones")),
        );
        registry.register(
            EntityTypeDef::new("brief_wisp")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(20))
                .with_stat(EntityStatId::LIFETIME, utils::fixed("9.25")),
        );
        registry.register_player_buff(
            "withering",
            PlayerBuffDef {
                player_modifiers: Vec::new(),
                entity_modifiers: vec![EntityModifiers::Stats(vec![EntityModifier {
                    stat: EntityStatId::LIFETIME,
                    op: ModifierOp::FlatAdd,
                    magnitude: FixedI64::from_num(-20),
                }])],
                duration: None,
                stack_rule: StackRule::Ignore,
            },
        );
    }
    app.world_mut().resource::<ContentRegistry>().validate();
    utils::start_game(&mut app);
    app
}
