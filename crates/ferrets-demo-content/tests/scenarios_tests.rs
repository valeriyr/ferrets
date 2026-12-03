//! The demo's scenarios: each is found by its own name, and the story
//! mission's script loads against the real demo content and resolves to
//! victory once a training camp and three archers are fielded, defeat once
//! everything is gone.

mod utils;

use ferrets_bevy::{
    geometry::{
        cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize, projection::Projection,
    },
    script::{
        ai::view::{
            content::ContentView,
            game::{EntityView, GameView, Whereabouts},
        },
        engine::{ScriptEngine, lua::LuaEngine},
        scenario::{Outcome, ScenarioRuntime},
    },
    simulation::movement_model::MovementModel,
};
use ferrets_demo_content::scenarios::{self, build_army};

#[test]
fn mission_wins_with_camp_and_three_archers() {
    let mut runtime = load_mission();

    let status = runtime
        .evaluate(&view_with(vec![
            entity("training_camp", false),
            entity("archer", false),
            entity("archer", false),
            entity("archer", false),
        ]))
        .expect("evaluate");

    assert_eq!(status.outcome, Outcome::Victory);
    assert!(
        status.objectives.iter().all(|objective| objective.done),
        "a victory is every objective done, not a majority of them"
    );
}

#[test]
fn mission_is_ongoing_before_army_is_ready() {
    let mut runtime = load_mission();

    let status = runtime
        .evaluate(&view_with(vec![
            entity("town_hall", false),
            entity("training_camp", false),
            entity("archer", false),
        ]))
        .expect("evaluate");

    assert_eq!(status.outcome, Outcome::Ongoing);
}

#[test]
fn mission_is_lost_when_everything_is_gone() {
    let mut runtime = load_mission();

    let status = runtime.evaluate(&view_with(Vec::new())).expect("evaluate");

    assert_eq!(status.outcome, Outcome::Defeat);
}

#[test]
fn catalogue_lists_build_army() {
    assert_eq!(scenarios::names().collect::<Vec<_>>(), [build_army::NAME]);
}

#[test]
fn every_scenario_is_found_by_its_name() {
    for name in scenarios::names() {
        for (projection, movement_model) in utils::RULES {
            let scenario = scenarios::by_name(name, projection, movement_model)
                .unwrap_or_else(|| panic!("'{name}' is not found"));
            assert_eq!(scenario.name, name);
        }
    }
}

#[test]
fn every_scenario_map_is_built_under_projection_and_movement_model_asked_for() {
    for name in scenarios::names() {
        for (projection, movement_model) in utils::RULES {
            let scenario =
                scenarios::by_name(name, projection, movement_model).expect("listed scenario");
            assert_eq!(scenario.map.projection(), projection, "{name}");
            assert_eq!(scenario.map.movement_model(), movement_model, "{name}");
        }
    }
}

#[test]
fn unknown_name_finds_no_scenario() {
    assert_eq!(
        scenarios::by_name("nowhere", Projection::Isometric, MovementModel::Cell),
        None
    );
}

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// Loads the mission against a `ContentView` built from the real demo content,
/// proving script and content agree.
fn load_mission() -> Box<dyn ScenarioRuntime> {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let view = ContentView::from_registry(&registry, MovementModel::Continuous);
    LuaEngine
        .load_scenario(
            &build_army::mission(Projection::Isometric, MovementModel::Cell).script,
            &view,
        )
        .expect("mission loads")
}

fn entity(type_name: &str, rising: bool) -> EntityView {
    EntityView {
        id: 1,
        type_name: type_name.to_string(),
        whereabouts: Whereabouts::Standing(CellRect::new(CellPos::new(0, 0), CellSize::new(1, 1))),
        health: Some(1),
        energy: None,
        damage: None,
        armor: None,
        idle: true,
        concealed: false,
        buffs: Vec::new(),
        carrying: None,
        train_queue: Vec::new(),
        rising,
        disabled: false,
        stance: None,
        resource_amount: None,
        passengers: Vec::new(),
        broodlings: Vec::new(),
        bred_by: None,
        lifetime_left: None,
    }
}

fn view_with(my_entities: Vec<EntityView>) -> GameView {
    GameView {
        tick: 0,
        player: 0,
        race: "human".to_string(),
        map_width: 32,
        map_height: 32,
        resources: Vec::new(),
        supply_provided: 0,
        supply_used: 0,
        researched: Vec::new(),
        researching: Vec::new(),
        my_entities,
        ally_entities: Vec::new(),
        enemy_entities: Vec::new(),
        neutral_entities: Vec::new(),
        glimpses: Vec::new(),
        remains: Vec::new(),
    }
}
