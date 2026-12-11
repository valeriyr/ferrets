//! Content handles by name.

use bevy::prelude::App;

use ferrets_bevy::{
    content::{
        entity_type_def::EntityTypeId, pool_def::PoolId, registry::ContentRegistry,
        research::ResearchId, skills::SkillId,
    },
    simulation::{
        entity_def, entity_index::EntityIndex, session::player_id::PlayerId,
        simulation_id::SimulationId,
    },
};

/// Every alive `type_name` `owner` holds, in id order.
pub fn entities(app: &App, owner: PlayerId, type_name: &str) -> Vec<SimulationId> {
    let world = app.world();
    let type_id = world
        .resource::<ContentRegistry>()
        .type_id(type_name)
        .unwrap_or_else(|| panic!("'{type_name}' is a demo type"));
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

/// The research named `name`.
pub fn research_id(app: &App, name: &str) -> ResearchId {
    app.world()
        .resource::<ContentRegistry>()
        .research(name)
        .unwrap_or_else(|| panic!("'{name}' is a demo research"))
}

/// The skill named `name`.
pub fn skill_id(app: &App, name: &str) -> SkillId {
    app.world()
        .resource::<ContentRegistry>()
        .skill(name)
        .unwrap_or_else(|| panic!("'{name}' is a demo skill"))
}

/// The demo entity type named `name`.
pub fn entity_type_id(app: &App, name: &str) -> EntityTypeId {
    app.world()
        .resource::<ContentRegistry>()
        .type_id(name)
        .unwrap_or_else(|| panic!("'{name}' is a demo type"))
}

/// The pool named `name`.
pub fn pool_id(app: &App, name: &str) -> PoolId {
    app.world()
        .resource::<ContentRegistry>()
        .pool(name)
        .unwrap_or_else(|| panic!("'{name}' is a demo pool"))
}
