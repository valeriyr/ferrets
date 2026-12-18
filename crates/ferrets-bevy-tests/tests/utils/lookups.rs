//! Content handles by name.

use bevy::prelude::App;

use ferrets_bevy::{
    content::{
        entity_buffs::EntityBuffId, entity_type_def::EntityTypeId, pool_def::PoolId,
        registry::ContentRegistry, research::ResearchId, skills::SkillId,
    },
    simulation::{
        entity_def, entity_index::EntityIndex, session::player_id::PlayerId,
        simulation_id::SimulationId,
    },
};

//
// ─── Bodies ───────────────────────────────────────────────────────────────────
//

/// Every alive `type_name` `owner` holds, in id order.
pub fn entities(app: &App, owner: PlayerId, type_name: &str) -> Vec<SimulationId> {
    let world = app.world();
    let type_id = world
        .resource::<ContentRegistry>()
        .type_id(type_name)
        .unwrap_or_else(|| panic!("'{type_name}' is a type"));
    world
        .resource::<EntityIndex>()
        .alive_entries()
        .into_iter()
        .filter(|&(_, entity)| {
            entity_def::type_id(world, entity) == type_id
                && entity_def::owner(world, entity) == Some(owner)
        })
        .map(|(id, _)| id)
        .collect()
}

/// The `N` alive `type_name` `owner` holds, in id order.
///
/// Panics if `owner` holds another number of them.
pub fn entities_n<const N: usize>(
    app: &App,
    owner: PlayerId,
    type_name: &str,
) -> [SimulationId; N] {
    let found = entities(app, owner, type_name);
    found.try_into().unwrap_or_else(|found: Vec<_>| {
        panic!(
            "player {owner} holds {} '{type_name}', not {N}",
            found.len()
        )
    })
}

/// The one alive `type_name` `owner` holds.
///
/// Panics if `owner` holds none or several.
pub fn entity(app: &App, owner: PlayerId, type_name: &str) -> SimulationId {
    let found = entities(app, owner, type_name);
    let [single] = found[..] else {
        panic!("player {owner} holds {} '{type_name}'", found.len());
    };
    single
}

/// The one alive `type_name` nobody owns.
///
/// Panics if there is none, or several.
pub fn neutral(app: &App, type_name: &str) -> SimulationId {
    let world = app.world();
    let type_id = entity_type_id(app, type_name);
    let found: Vec<SimulationId> = world
        .resource::<EntityIndex>()
        .alive_entries()
        .into_iter()
        .filter(|&(_, entity)| {
            entity_def::type_id(world, entity) == type_id
                && entity_def::owner(world, entity).is_none()
        })
        .map(|(id, _)| id)
        .collect();
    let [single] = found[..] else {
        panic!("{} '{type_name}' nobody owns", found.len());
    };
    single
}

/// The `N` remains lying on the map, in id order.
///
/// Panics if another number of them lie there.
pub fn remains_n<const N: usize>(app: &App) -> [SimulationId; N] {
    super::reads::remains(app)
        .try_into()
        .unwrap_or_else(|found: Vec<_>| panic!("{} remains lie on the map, not {N}", found.len()))
}

//
// ─── Content ids ──────────────────────────────────────────────────────────────
//

/// The entity buff named `name`.
pub fn entity_buff_id(app: &App, name: &str) -> EntityBuffId {
    app.world()
        .resource::<ContentRegistry>()
        .entity_buff(name)
        .unwrap_or_else(|| panic!("'{name}' is an entity buff"))
}

/// The entity type named `name`.
pub fn entity_type_id(app: &App, name: &str) -> EntityTypeId {
    app.world()
        .resource::<ContentRegistry>()
        .type_id(name)
        .unwrap_or_else(|| panic!("'{name}' is a type"))
}

/// The pool named `name`.
pub fn pool_id(app: &App, name: &str) -> PoolId {
    app.world()
        .resource::<ContentRegistry>()
        .pool(name)
        .unwrap_or_else(|| panic!("'{name}' is a pool"))
}

/// The research named `name`.
pub fn research_id(app: &App, name: &str) -> ResearchId {
    app.world()
        .resource::<ContentRegistry>()
        .research(name)
        .unwrap_or_else(|| panic!("'{name}' is a research"))
}

/// The skill named `name`.
pub fn skill_id(app: &App, name: &str) -> SkillId {
    app.world()
        .resource::<ContentRegistry>()
        .skill(name)
        .unwrap_or_else(|| panic!("'{name}' is a skill"))
}
