//! Tick counter advancement — the final step of each simulation tick.

use bevy_ecs::world::World;

use crate::session::GameSession;

/// Advances the simulation tick counter by one.
pub fn tick(world: &mut World) {
    world.resource_mut::<GameSession>().advance_tick();
}
