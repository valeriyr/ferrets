//! The demo's story mission played: the [`Scenario`] of
//! [`build_army::mission`] requested, started and spawned.
//!
//! Selecting "Scenario" in the menu inserts [`ScenarioRequested`]; the
//! menu-side [`start_scenario`] then configures the session, loads the
//! scenario runtime, and enters the game. On entering,
//! [`spawn_scenario_scene`] builds the declared scene.

use bevy::prelude::*;

use ferrets_bevy::{install_game_resources, install_scenario_runtime, instantiate_scenario};
use ferrets_content::registry::ContentRegistry;
use ferrets_demo_content::scenarios::build_army;
use ferrets_script::{
    ai::view::content::ContentView,
    engine::{ScriptEngine, lua::LuaEngine},
};
use ferrets_simulation::{
    scenario::Scenario,
    session::{
        GameSession, ai_hosting::AiHosting, authority::Authority, drop_policy::DropPolicy,
        finish_policy::FinishPolicy, local_role::LocalRole, player_slot,
    },
};

use crate::{ai, settings::Settings, setup, states::GameState};

/// Inserted by the menu to request the scenario; consumed by [`start_scenario`].
#[derive(Resource)]
pub struct ScenarioRequested;

/// The scenario the current game runs: the scene spawner builds from it and a
/// recording embeds it. Absent outside a scenario game.
#[derive(Resource)]
pub struct CurrentScenario(pub Scenario);

/// Configures a single-player scripted session for the `build_army` mission,
/// loads the scenario runtime, and enters the game. Runs in the menu so a load
/// failure leaves the menu alive.
pub fn start_scenario(world: &mut World) {
    if world.remove_resource::<ScenarioRequested>().is_none() {
        return;
    }

    let settings = *world.resource::<Settings>();
    let scenario = build_army::mission(settings.view.projection(), settings.movement_model);
    let content =
        ContentView::from_registry(world.resource::<ContentRegistry>(), settings.movement_model);
    let runtime = match LuaEngine.load_scenario(&scenario.script, &content) {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("failed to load scenario script: {error}");
            return;
        }
    };

    {
        let (environment_vision, environment_detection) =
            ai::environment_senses(world.resource::<ContentRegistry>(), settings.movement_model);
        let mut session = world.resource_mut::<GameSession>();
        session.configure(
            LocalRole::Player(scenario.judged_player),
            player_slot::scenario_slots(&scenario, environment_vision, environment_detection),
            scenario.map.name(),
            Authority::Host {
                ai_hosting: AiHosting::Replicated,
            },
            DropPolicy::Automatic,
            FinishPolicy::Scripted,
            scenario.rules,
        );
    }
    install_game_resources(world);
    install_scenario_runtime(world, runtime, scenario.judged_player);
    world.insert_resource(CurrentScenario(scenario));

    world
        .resource_mut::<NextState<GameState>>()
        .set(GameState::InGame);
}

/// Builds the loaded scenario's scene — map, base, resources, stockpile — and
/// starts the simulation. The scenario's script then drives the objectives and
/// outcome.
pub fn spawn_scenario_scene(world: &mut World) {
    let scenario = world.resource::<CurrentScenario>().0.clone();
    instantiate_scenario(world, &scenario);
    setup::seed_player_stats(world);
    ferrets_bevy::start_game(world);
}
