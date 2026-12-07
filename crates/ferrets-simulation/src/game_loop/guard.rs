//! Guard order implementation.
//! Called by [`super::orders`] as part of the shared order lifecycle.

use bevy_ecs::{entity::Entity, world::World};

use super::{
    acquire, attack_move,
    chase::{self, Destination},
    movement,
    orders::{Processing, Refusal},
};
use crate::{
    components::{
        guard::GuardComponent,
        order_queue::{CancelPolicy, OrderState},
    },
    entity_def,
    entity_index::EntityIndex,
    order::Order,
    session::GameSession,
    visibility::{self, Senses},
};

/// How close a guard stays to the entity it guards, in grid cells.
const GUARD_DISTANCE: u32 = 2;

/// Whether `entity` may start a Guard: it may walk (see
/// [`movement::may_walk`]), and the ward is there and not hostile.
pub fn can_start(world: &World, entity: Entity, order: &Order) -> Result<(), Refusal> {
    let ward = order
        .guard_target()
        .expect("Guard order must have a target");
    movement::may_walk(world, entity)?;
    let Some(ward) = world.resource::<EntityIndex>().interactable(world, ward) else {
        return Err(Refusal::TargetGone);
    };
    if entity_def::relation(world, entity, ward).is_enemy() {
        return Err(Refusal::TargetUnfit);
    }
    Ok(())
}

/// Called once when a Guard order becomes the front `New` entry.
///
/// Inserts the driver component and returns `InProcessing`, or `Finished`
/// immediately when the order cannot start — see [`can_start`].
pub fn prepare(entity: Entity, order: &Order, world: &mut World) -> OrderState {
    if can_start(world, entity, order).is_err() {
        return OrderState::Finished;
    }
    world.entity_mut(entity).insert(GuardComponent::default());
    OrderState::InProcessing
}

/// Called when a Guard order resumes from `Suspended`. The catch-up marker
/// resets so the next move re-paths from wherever the fight ended.
pub fn prepare_suspended(entity: Entity, _order: &Order, world: &mut World) -> OrderState {
    if let Some(mut driver) = world.entity_mut(entity).get_mut::<GuardComponent>() {
        driver.last_chase = None;
    }
    OrderState::InProcessing
}

/// Called for every Guard entry that has a cancel policy.
///
/// A guard stops immediately under both policies.
pub fn cancel_processing(
    entity: Entity,
    _order: &Order,
    _policy: CancelPolicy,
    _entry_state: OrderState,
    world: &mut World,
) -> Processing {
    world.entity_mut(entity).remove::<GuardComponent>();
    Processing::state(OrderState::Finished)
}

/// Whether a Guard can stand through a soft cancel: never — it drops like any
/// order a player's next command replaces.
pub fn survives_soft_cancel() -> bool {
    false
}

/// Advance a Guard order by one tick.
///
/// Each tick:
/// 1. If the guarded entity is gone, the guard's player can no longer make it
///    out, or it has turned hostile, the order finishes.
/// 2. On due ticks, scan for an engagement — whoever recently hit the ward
///    first, then the guard's own surroundings — and suspend into a leashed
///    attack on a hit.
/// 3. Otherwise stay within guard distance of the ward, chasing it as it
///    moves; an unreachable ward finishes the order.
pub fn process(entity: Entity, order: &Order, world: &mut World) -> Processing {
    let ward_id = order
        .guard_target()
        .expect("Guard order must have a target");

    let Some(mut driver) = world.entity_mut(entity).take::<GuardComponent>() else {
        return Processing::state(OrderState::Finished);
    };

    let Some(ward) = world.resource::<EntityIndex>().interactable(world, ward_id) else {
        return Processing::state(OrderState::Finished);
    };
    // Guarding what the guard's player can no longer make out would be a
    // tracking beacon through fog or cloak, so the order lapses with the sight
    // — judged as the command that gave it was.
    if let Some(owner) = entity_def::owner(world, entity)
        && !visibility::sees(world, owner, ward, Senses::SeatDeclared)
    {
        return Processing::state(OrderState::Finished);
    }
    // A ward that changed hands to a hostile side is no longer one to guard:
    // the order is judged again every tick, as it was at its start.
    if entity_def::relation(world, entity, ward).is_enemy() {
        return Processing::state(OrderState::Finished);
    }

    let id = entity_def::simulation_id(world, entity);
    let tick = world.resource::<GameSession>().tick();
    if acquire::due(id, tick)
        && let Some(attack) = engagement(world, entity, ward)
    {
        world.entity_mut(entity).insert(driver);
        return Processing::suspend(attack);
    }

    match chase::advance_to_entity(&mut driver.last_chase, world, entity, ward, GUARD_DISTANCE) {
        Destination::OutOfReach => Processing::state(OrderState::Finished),
        Destination::Walk(move_order) => {
            world.entity_mut(entity).insert(driver);
            Processing::suspend(move_order)
        }
        Destination::Arrived => {
            chase::face_entity(world, entity, ward);
            world.entity_mut(entity).insert(driver);
            Processing::state(OrderState::InProcessing)
        }
    }
}

/// Called each tick while this order's `Move` sub-order runs (see
/// [`super::orders::watch_tick`]): scan while catching up to the ward.
pub fn watch(entity: Entity, order: &Order, front: &Order, world: &mut World) -> Option<Order> {
    if !matches!(front, Order::Move { .. }) {
        return None;
    }
    let id = entity_def::simulation_id(world, entity);
    let tick = world.resource::<GameSession>().tick();
    if !acquire::due(id, tick) {
        return None;
    }
    let ward = order
        .guard_target()
        .expect("Guard order must have a target");
    let ward = world.resource::<EntityIndex>().interactable(world, ward)?;
    engagement(world, entity, ward)
}

/// The guard's engagement: the ward's fresh attacker when it qualifies for
/// the guard's own acquisition scan, otherwise whatever that scan finds.
fn engagement(world: &World, entity: Entity, ward: Entity) -> Option<Order> {
    // Answer the ward's attacker first — that is what a guard exists for. The
    // hint is only a candidate, still subject to range and hostility.
    // A guard walks on its ward's behalf, so it stops for anything it carries a
    // weapon for, as far off as any of it notices.
    let reach = entity_def::weapon_targets(world, entity);
    let notice = entity_def::notice_range(world, entity);
    if let Some(attacker) = acquire::fresh_attacker(world, ward)
        && let Some(attack) = attack_move::engagement_on(world, entity, reach, notice, attacker)
    {
        return Some(attack);
    }
    attack_move::engagement(world, entity, reach, notice)
}
