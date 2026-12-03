//! The demo's maps: the skirmish field every lobby game plays on, and the
//! mission's own.

pub mod build_army;
pub mod skirmish;

use ferrets_bevy::{
    geometry::projection::Projection,
    simulation::{
        map_data::{MapData, Placement},
        movement_model::MovementModel,
        session::player_id::PlayerId,
    },
};

/// The demo's navigation layers, by content name.
pub const GROUND: &str = "ground";
pub const AIR: &str = "air";

/// Builds a map under a projection and a movement model.
type Constructor = fn(Projection, MovementModel) -> MapData;

/// Every map this game knows: its name and its constructor.
const ALL: [(&str, Constructor); 2] = [
    (skirmish::NAME, skirmish::data),
    (build_army::NAME, build_army::data),
];

/// The names of every map this game knows.
pub fn names() -> impl Iterator<Item = &'static str> {
    ALL.iter().map(|(name, _)| *name)
}

/// The map this game knows by `name`, if any, under `projection` and
/// `movement_model`.
pub fn by_name(
    name: &str,
    projection: Projection,
    movement_model: MovementModel,
) -> Option<MapData> {
    ALL.iter()
        .find(|(known, _)| *known == name)
        .map(|(_, data)| data(projection, movement_model))
}

/// A placement of `type_name` on `cell`, at its pools' declared starting
/// values.
fn place(
    type_name: &str,
    cell: (u32, u32),
    owner: Option<PlayerId>,
    amount: Option<u32>,
) -> Placement {
    Placement {
        type_name: type_name.to_string(),
        cell,
        owner,
        amount,
        pools: Vec::new(),
    }
}
