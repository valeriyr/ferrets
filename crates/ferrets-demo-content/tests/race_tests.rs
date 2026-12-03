//! The demo content's races: each is defined by the content, its brain loads
//! against it, and its starting base stands on it.

use ferrets_bevy::{
    script::{
        ai::view::content::ContentView,
        engine::{ScriptEngine, lua::LuaEngine},
    },
    simulation::movement_model::MovementModel,
};
use ferrets_demo_content::race;

#[test]
fn catalogue_lists_seven_races() {
    assert_eq!(
        race::names().collect::<Vec<_>>(),
        [
            "human", "orc", "swarm", "conclave", "elves", "terran", "undead"
        ]
    );
}

#[test]
fn every_race_is_found_by_its_name() {
    for name in race::names() {
        let race = race::by_name(name).unwrap_or_else(|| panic!("'{name}' is not found"));
        assert_eq!(race.name, name);
    }
}

#[test]
fn unknown_name_finds_no_race() {
    assert!(race::by_name("nobody").is_none());
}

#[test]
fn every_race_is_defined_by_content() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    for name in race::names() {
        assert!(registry.has_race(name), "{name}");
    }
}

#[test]
fn every_race_brain_loads() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let content = ContentView::from_registry(&registry, MovementModel::Continuous);

    for name in race::names() {
        let race = race::by_name(name).expect("listed race");
        let runtime = LuaEngine
            .load_ai(&race.brain(), &content)
            .unwrap_or_else(|error| panic!("'{name}' brain fails to load: {error}"));
        assert_eq!(runtime.name(), name);
        assert_eq!(runtime.period(), 20);
    }
}

#[test]
fn every_race_starts_with_its_own_hall_and_worker() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    for name in race::names() {
        let race = race::by_name(name).expect("listed race");
        for type_name in [race.hall, race.worker] {
            let def = registry
                .entity(type_name)
                .unwrap_or_else(|| panic!("'{name}' starts with unknown '{type_name}'"));
            assert_eq!(def.race.as_deref(), Some(name), "{type_name}");
        }
    }
}
