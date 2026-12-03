//! The mission's map: a small field with the lone player's base, a gold
//! mine within reach and a small wood grove.

use ferrets_bevy::{
    geometry::projection::Projection,
    simulation::{map_data::MapData, movement_model::MovementModel, session::player_id::PlayerId},
};

use crate::maps;

/// The mission map's name.
pub const NAME: &str = "build_army";

/// The lone human player of this mission.
pub const PLAYER: PlayerId = 0;

/// The human's base cell; also where the camera opens.
const START: (u32, u32) = (6, 6);

/// The mission's map under `projection` and `movement_model`.
pub fn data(projection: Projection, movement_model: MovementModel) -> MapData {
    let mut map = MapData::new(NAME, projection, 32, 32, "land");
    map.add_relief(maps::GROUND, 1);
    map.set_movement_model(movement_model);
    map.add_player_slot(START);

    // The mission's authored base, plus a gold mine within reach and a small
    // wood grove.
    map.add_placement(maps::place("town_hall", START, Some(PLAYER), None));
    map.add_placement(maps::place(
        "peasant",
        (START.0 + 3, START.1),
        Some(PLAYER),
        None,
    ));
    map.add_placement(maps::place(
        "peasant",
        (START.0 + 3, START.1 + 1),
        Some(PLAYER),
        None,
    ));
    map.add_placement(maps::place("gold_mine", (13, 6), None, Some(5000)));
    for cell in [(5, 13), (6, 13), (5, 14), (6, 14)] {
        map.add_placement(maps::place("tree", cell, None, Some(400)));
    }

    map
}
