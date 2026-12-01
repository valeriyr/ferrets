//! Contact resolution for the continuous movement model: gathers the
//! bodies, lets the physics settle their contacts, and commits each body's
//! new place, its claim following it.

use bevy_ecs::{entity::Entity, world::World};
use ferrets_physics::{body::Body, resolve};

use crate::{
    entity_def,
    entity_index::EntityIndex,
    grid_mark::Plane,
    map::Map,
    movement_model::{self, MovementModel},
};

/// Resolves body contact between continuous movers: gathers every body with
/// what it is doing, read once, settles their contacts in one pass (see
/// [`resolve::settle`]), and commits each changed place, the body's claim
/// following it. A no-op under the cell model.
pub fn resolve(world: &mut World) {
    match world.resource::<Map>().movement_model() {
        MovementModel::Cell => return,
        MovementModel::Continuous => {}
    }

    // Gathered in simulation-id order, each body beside the entity it is.
    let (holders, bodies): (Vec<Entity>, Vec<Body>) = gathered(world).into_iter().unzip();
    let settled = resolve::settle(
        &bodies,
        |first, second| entity_def::meeting(world, holders[first], holders[second]),
        world.resource::<Map>().nav_grid(),
    );

    for ((&entity, body), committed) in holders.iter().zip(&bodies).zip(settled) {
        if committed == body.location {
            continue;
        }
        assert!(
            {
                let hierarchy = world.resource::<Map>().hierarchy();
                hierarchy.is_dirty_at(committed.anchor(), body.mover)
                    || hierarchy
                        .region_of(committed.anchor(), body.mover)
                        .is_some()
            },
            "a body stands on an anchor in a region of its shape, unless this \
             tick's changes left its own cluster stale"
        );
        movement_model::move_body(world, entity, committed);
    }
}

/// Every body contact meets, with the entity it is or holds it, in
/// simulation-id order: the body of each entity standing on the grid that
/// claims its cells on the claim plane, walking or not, and after it the
/// ground the entity reserves for a form met as a circle
/// ([`entity_def::reserved_body`]).
fn gathered(world: &World) -> Vec<(Entity, Body)> {
    world
        .resource::<EntityIndex>()
        .alive_entries()
        .into_iter()
        .filter(|&(_, entity)| entity_def::stands_on_grid(world, entity))
        .flat_map(|(_, entity)| {
            let def = entity_def::of(world, entity);
            let form = entity_def::form(world, def);
            let on_claim_plane = match form.plane() {
                Plane::Claim => true,
                Plane::Static => false,
            };
            let claims = on_claim_plane && form.solidity().claims_cells();
            let own = claims.then(|| entity_def::body(world, entity));
            let reserved = entity_def::reserved_body(world, entity);
            own.into_iter()
                .chain(reserved)
                .map(move |body| (entity, body))
        })
        .collect()
}
