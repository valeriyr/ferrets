//! Buff contracts: what the buff and stat-fold helpers are given.

use ferrets_content::{
    entity_buffs::{EntityBuffDef, Lasting},
    entity_effect::EntityEffect,
    entity_modifiers::EntityModifiers,
    entity_stats::EntityStatId,
    pool::Pool,
    registry::ContentRegistry,
    stack_rule::StackRule,
    stats::{EntityModifier, ModifierOp},
};
use ferrets_geometry::cell_pos::CellPos;
use ferrets_math::FixedI64;
use ferrets_simulation::{
    components::field_source::FieldReach,
    game_loop::{buffs, stats},
    player_stats::PlayerStats,
    spawn::{self, Arrival, At},
};

mod utils;

//
// ─── Contracts ────────────────────────────────────────────────────────────────
//

#[test]
#[should_panic(expected = "remove_entity_buff is given a buff its entity bears")]
fn removing_buff_entity_does_not_bear_panics() {
    let mut world = utils::world([Pool::health(100)]);
    let frenzy = world
        .resource_mut::<ContentRegistry>()
        .register_entity_buff(
            "frenzy",
            EntityBuffDef {
                effects: vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
                    damage_percent(),
                ]))],
                lasting: Lasting::For(3),
                stack_rule: StackRule::Refresh,
                interrupted_by: Vec::new(),
            },
        );
    let unit = utils::spawn_unit(&mut world, 5, 5);

    buffs::remove_entity_buff(&mut world, unit, frenzy);
}

#[test]
#[should_panic(expected = "a set of stats laid over an entity names no pool maximum")]
fn stats_set_naming_pool_maximum_panics() {
    let mut world = utils::world([Pool::health(100)]);
    let (unit, _) = spawn::create_entity(
        &mut world,
        "unit",
        At::Cell(CellPos::new(5, 5)),
        Some(0),
        FieldReach::Initial,
        Arrival::Standing { starts: &[] },
    )
    .expect("the world registers a unit");

    // A pool maximum moves only in a set that names its pool shift.
    world.resource_mut::<PlayerStats>().add_entity_modifiers(
        0,
        EntityModifiers::Stats(vec![EntityModifier {
            stat: EntityStatId::MAX_HEALTH,
            op: ModifierOp::FlatAdd,
            magnitude: FixedI64::from_num(10),
        }]),
    );
    stats::recompute_stats_of(&mut world, unit);
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// +100% damage.
fn damage_percent() -> EntityModifier {
    EntityModifier {
        stat: EntityStatId::DAMAGE,
        op: ModifierOp::PercentAdd,
        magnitude: FixedI64::from_num(1),
    }
}
