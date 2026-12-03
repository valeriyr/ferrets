//! The demo's scenarios.

pub mod build_army;

use ferrets_bevy::{
    geometry::projection::Projection,
    simulation::{movement_model::MovementModel, scenario::Scenario},
};

/// Builds a scenario under a projection and a movement model.
type Constructor = fn(Projection, MovementModel) -> Scenario;

/// Every scenario this game knows: its name and its constructor.
const ALL: [(&str, Constructor); 1] = [(build_army::NAME, build_army::mission)];

/// The names of every scenario this game knows.
pub fn names() -> impl Iterator<Item = &'static str> {
    ALL.iter().map(|(name, _)| *name)
}

/// The scenario this game knows by `name`, if any, under `projection` and
/// `movement_model`.
pub fn by_name(
    name: &str,
    projection: Projection,
    movement_model: MovementModel,
) -> Option<Scenario> {
    ALL.iter()
        .find(|(known, _)| *known == name)
        .map(|(_, mission)| mission(projection, movement_model))
}
