//! The demo's live map: the placeholder a game starts from, and the map a
//! running game opened on (see [`ferrets_demo_content::maps`]).

use ferrets_bevy::{
    geometry::projection::Projection,
    simulation::{
        map::Map, map_data::MapData, movement_model::MovementModel, session::GameSession,
    },
};
use ferrets_demo_content::maps::{self, skirmish};

use crate::scenario::CurrentScenario;

/// The map the running game opened on: a loaded scenario carries its own, and
/// any other game names one this game knows, built under the projection and
/// movement model of `live`, the map the game plays on.
pub fn opened(
    session: &GameSession,
    scenario: Option<&CurrentScenario>,
    live: &Map,
) -> Option<MapData> {
    match scenario {
        Some(scenario) => Some(scenario.0.map.clone()),
        None => maps::by_name(session.map(), live.projection(), live.movement_model()),
    }
}

/// Builds the live demo map, empty of placements — the placeholder standing in
/// before a game instantiates its own map from loaded content. Its throwaway
/// registry is loaded from the demo content, so the vocabulary the map is
/// seeded against cannot drift from the one the game plays with.
pub fn build() -> Map {
    let registry = ferrets_demo_content::load().expect("demo content must load");
    Map::from_data(
        &skirmish::data(Projection::Isometric, MovementModel::Cell),
        &registry,
    )
}
