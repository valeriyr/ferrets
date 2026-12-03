//! The demo's maps: each is found by its own name, built under the projection
//! and movement model asked for, and stands on the demo content's vocabulary.

mod utils;

use ferrets_bevy::{
    geometry::projection::Projection,
    simulation::{map::Map, movement_model::MovementModel},
};
use ferrets_demo_content::maps::{self, build_army, skirmish};

#[test]
fn catalogue_lists_skirmish_and_build_army() {
    assert_eq!(
        maps::names().collect::<Vec<_>>(),
        [skirmish::NAME, build_army::NAME]
    );
}

#[test]
fn every_map_is_found_by_its_name() {
    for name in maps::names() {
        for (projection, movement_model) in utils::RULES {
            let data = maps::by_name(name, projection, movement_model)
                .unwrap_or_else(|| panic!("'{name}' is not found"));
            assert_eq!(data.name(), name);
        }
    }
}

#[test]
fn every_map_is_built_under_projection_and_movement_model_asked_for() {
    for name in maps::names() {
        for (projection, movement_model) in utils::RULES {
            let data = maps::by_name(name, projection, movement_model).expect("listed map");
            assert_eq!(data.projection(), projection, "{name}");
            assert_eq!(data.movement_model(), movement_model, "{name}");
        }
    }
}

#[test]
fn unknown_name_finds_no_map() {
    assert_eq!(
        maps::by_name("nowhere", Projection::Isometric, MovementModel::Cell),
        None
    );
}

#[test]
fn every_map_builds_against_demo_content() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    for name in maps::names() {
        let data =
            maps::by_name(name, Projection::Isometric, MovementModel::Cell).expect("listed map");
        // Panics naming the map on a terrain or layer the content lacks.
        Map::from_data(&data, &registry);
        for placement in data.placements() {
            assert!(
                registry.entity(&placement.type_name).is_some(),
                "'{name}' places unknown '{}'",
                placement.type_name
            );
        }
    }
}

#[test]
fn map_layers_name_demo_content_layers() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    for name in [maps::GROUND, maps::AIR] {
        assert!(registry.layer(name).is_some(), "{name}");
    }
}
