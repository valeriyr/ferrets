//! The one place a hit turns into lost health.
//!
//! Both delivery paths — a hit that lands at the damage point and one that lands
//! from a projectile — resolve and apply damage here, so the armor and
//! damage-class rules cannot diverge between them.

use bevy_ecs::{entity::Entity, world::World};
use ferrets_math::FixedU64;

use crate::{
    components::{
        entity_info::EntityInfoComponent,
        last_hit,
        pools::{self, PoolsComponent},
        tags::TagsComponent,
    },
    entity_def,
    events::{EventRecord, SimulationEvent},
    session::GameSession,
    spawn,
    strike::{self, Source, Strike},
};
use ferrets_content::{
    attack::Slain, entity_buffs::Interruption, entity_stats::EntityStatId, pool_def::PoolId,
    registry::ContentRegistry,
};

use super::buffs;

/// The damage `strike` deals to `target` at full strength.
///
/// See [`resolve_scaled`] for the calculation; a direct hit is simply an unscaled
/// one.
pub fn resolve(world: &World, strike: &Strike, target: Entity) -> FixedU64 {
    resolve_scaled(world, strike, target, FixedU64::ONE)
}

/// The damage `strike` deals to `target` at `fraction` of full strength: its
/// damage plus any bonus its firing type declares against the target's tags or
/// type, scaled by the fraction, less the target's flat armor in full, floored
/// at `1`.
pub fn resolve_scaled(
    world: &World,
    strike: &Strike,
    target: Entity,
    fraction: FixedU64,
) -> FixedU64 {
    let target_ref = world.entity(target);
    let target_type = target_ref
        .get::<EntityInfoComponent>()
        .map_or("", |info| info.type_name());
    let target_tags = target_ref.get::<TagsComponent>();
    let bonus = strike::attacker_def(world.resource::<ContentRegistry>(), strike)
        .bonus_against(target_type, |tag| {
            target_tags.is_some_and(|tags| tags.contains(tag))
        });
    let armor =
        entity_def::effective_stat(world, target, EntityStatId::ARMOR).unwrap_or(FixedU64::ZERO);
    let dealt = (strike.damage + FixedU64::from_num(bonus)).saturating_mul(fraction);
    dealt.saturating_sub(armor).max(FixedU64::ONE)
}

/// Applies `amount` to `target`, recording and crediting `source`, and starts
/// the target dying when its pool empties.
///
/// `slain` is what the weapon behind the hit leaves of a body it brings down;
/// it travels with the death rather than being looked up at it, because the
/// weapon that fired a shot may be gone by the time the shot lands.
///
/// No-op for a target with no health pool.
pub fn apply(world: &mut World, source: Source, target: Entity, amount: FixedU64, slain: Slain) {
    let tick = world.resource::<GameSession>().tick();
    if !entity_def::has_pool(world, target, PoolId::HEALTH) {
        return;
    }
    pools::drain(world, target, PoolId::HEALTH, amount);
    let died = world
        .get::<PoolsComponent>(target)
        .expect("a simulation entity carries a pool store")
        .emptied(PoolId::HEALTH);
    last_hit::record(world, target, source.entity, tick);
    buffs::interrupt_entity_buffs(world, target, Interruption::Hit);

    let target_owner = entity_def::owner(world, target);
    let position = entity_def::whereabouts(world, target);
    let target_id = entity_def::simulation_id(world, target);
    world
        .resource_mut::<EventRecord>()
        .emit(SimulationEvent::DamageLanded {
            target: target_id,
            target_owner,
            source,
            amount,
            position,
        });

    if died {
        spawn::despawn_killed(world, target, source.entity, source.side, slain);
    }
}
