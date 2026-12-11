//! Player buffs: their player arm on the owner, their entity arm on its units.

mod utils;

use bevy::prelude::*;
use ferrets_content::{
    entity_modifiers::EntityModifiers,
    entity_stats::EntityStatId,
    player_buffs::PlayerBuffDef,
    player_stats::PlayerStatId,
    registry::ContentRegistry,
    stack_rule::StackRule,
    stats::{EntityModifier, ModifierOp, PlayerModifier},
};
use ferrets_math::{FixedI64, FixedU64};
use ferrets_simulation::{game_loop, player_stats::PlayerStats};

//
// ─── Player-level buffs ──────────────────────────────────────────────────────
//

#[test]
fn player_buff_mixes_both_arms() {
    let mut app = utils::player_effects_app();
    app.world_mut().resource_mut::<PlayerStats>().set_base(
        0,
        PlayerStatId::MAX_SUPPLY,
        FixedU64::from_num(10),
    );
    let (runner, _) = utils::create_owned(&mut app, "runner", 5, 5, 0);
    utils::run_ticks(&mut app, 1);
    let base = utils::effective_speed(&app, runner);

    let rally = app
        .world_mut()
        .resource_mut::<ContentRegistry>()
        .register_player_buff(
            "rally",
            PlayerBuffDef {
                player_modifiers: vec![PlayerModifier {
                    stat: PlayerStatId::MAX_SUPPLY,
                    op: ModifierOp::FlatAdd,
                    magnitude: FixedI64::from_num(5),
                }],
                entity_modifiers: vec![EntityModifiers::Stats(vec![speed_percent("1")])],
                duration: Some(5),
                stack_rule: StackRule::Refresh,
            },
        );
    game_loop::buffs::apply_player_buff(app.world_mut(), 0, rally);
    utils::run_ticks(&mut app, 1);

    assert_eq!(
        utils::effective_speed(&app, runner),
        base + base,
        "the entity arm reaches the owned unit"
    );
    assert_eq!(
        max_supply(&app),
        Some(FixedU64::from_num(15)),
        "the player arm lifts the owner's own ceiling"
    );

    utils::run_ticks(&mut app, 6);
    assert_eq!(
        utils::effective_speed(&app, runner),
        base,
        "the entity arm reverts when the buff expires"
    );
    assert_eq!(
        max_supply(&app),
        Some(FixedU64::from_num(10)),
        "the player arm reverts with it"
    );
}

//
// ─── Helpers ─────────────────────────────────────────────────────────────────
//

/// Player 0's effective supply ceiling.
fn max_supply(app: &App) -> Option<FixedU64> {
    app.world()
        .resource::<PlayerStats>()
        .effective(0, PlayerStatId::MAX_SUPPLY)
}

fn speed_percent(magnitude: &str) -> EntityModifier {
    EntityModifier {
        stat: EntityStatId::SPEED,
        op: ModifierOp::PercentAdd,
        magnitude: utils::signed_fixed(magnitude),
    }
}
