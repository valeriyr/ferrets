//! The demo's fortress brain loads against the demo content.

use ferrets_bevy::{
    script::{
        ai::view::content::ContentView,
        engine::{ScriptEngine, lua::LuaEngine},
    },
    simulation::movement_model::MovementModel,
};
use ferrets_demo_content::brains;

#[test]
fn fortress_brain_loads() {
    let registry = ferrets_demo_content::load().expect("demo content");
    let content = ContentView::from_registry(&registry, MovementModel::Continuous);

    let runtime = LuaEngine
        .load_ai(brains::FORTRESS, &content)
        .expect("fortress brain loads");
    assert_eq!(runtime.name(), "fortress");
}
