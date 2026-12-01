//! The shipped story mission: its script loads against the real demo content
//! and resolves to victory once a training camp and three archers are fielded,
//! defeat once everything is gone.

use ferrets_demo::{content::CONTENT, scenario::builtin_mission};
use ferrets_geometry::{
    cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize, projection::Projection,
};
use ferrets_script::{
    ai::view::{
        content::ContentView,
        game::{EntityView, GameView, Whereabouts},
    },
    content,
    engine::{ScriptEngine, lua::LuaEngine},
    scenario::Outcome,
};
use ferrets_simulation::movement_model::MovementModel;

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

//
// ─── Helpers ────────────────────────────────────────────────────────────────
//

/// Loads the mission against a `ContentView` built from the real demo content,
/// proving script and content agree.
fn load_mission() -> Box<dyn ferrets_script::scenario::ScenarioRuntime> {
    let registry = content::load(&LuaEngine, CONTENT).expect("demo content loads");
    let view = ContentView::from_registry(&registry, MovementModel::Continuous);
    LuaEngine
        .load_scenario(
            &builtin_mission(Projection::Isometric, MovementModel::Cell).script,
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
