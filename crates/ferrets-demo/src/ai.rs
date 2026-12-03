//! The demo's AIs: each race's brain ([`ferrets_demo_content::race`]) and
//! the fortress's, installed for every AI slot this node computes, and the
//! senses each declares.

use std::collections::BTreeMap;

use bevy::prelude::*;

use ferrets_bevy::{
    ai::{self, AiRuntimes},
    content::registry::ContentRegistry,
    script::{
        ai::view::content::ContentView,
        engine::{ScriptEngine, lua::LuaEngine},
    },
    simulation::{
        movement_model::MovementModel,
        session::{
            GameSession, ai_detection::AiDetection, ai_vision::AiVision, player_id::PlayerId,
        },
    },
};
use ferrets_demo_content::{brains, race};

/// The vision and detection the race's demo brain declares — filled into the
/// seat, so every node (and a replay) resolves the brain's commands
/// identically. A race with no brain observes through the fog and detects
/// through its detectors. `model` is the movement model of the map played.
pub fn race_senses(
    race: &str,
    registry: &ContentRegistry,
    model: MovementModel,
) -> (AiVision, AiDetection) {
    match race::by_name(race) {
        Some(race) => brain_senses(&race.brain(), registry, model),
        None => (AiVision::Filtered, AiDetection::Detectors),
    }
}

/// The vision and detection the fortress brain declares, for the environment
/// seats it drives.
pub fn environment_senses(
    registry: &ContentRegistry,
    model: MovementModel,
) -> (AiVision, AiDetection) {
    brain_senses(brains::FORTRESS, registry, model)
}

/// Builds one demo-AI runtime per AI slot this node sources (which nodes those
/// are follows the session's AI hosting mode) and installs them: the fortress
/// brain for environment slots, the race's dedicated brain for the rest. A
/// race with no brain idles on unmanned input; a script failure degrades to
/// idle AI slots — logged, never a stalled game. `model` is the movement model
/// of the map played.
pub fn install_demo_ai(world: &mut World, model: MovementModel) {
    let ai_players = ai::sourced_ai_players(world);
    if ai_players.is_empty() {
        return;
    }

    let environments: Vec<PlayerId> = {
        let session = world.resource::<GameSession>();
        session.environment_slots().map(|slot| slot.id()).collect()
    };

    let content = ContentView::from_registry(world.resource::<ContentRegistry>(), model);
    let mut runtimes = BTreeMap::new();
    for (player, race) in ai_players {
        let script = if environments.contains(&player) {
            brains::FORTRESS.to_string()
        } else {
            match race::by_name(&race) {
                Some(race) => race.brain(),
                None => {
                    eprintln!("no demo ai for race '{race}'; the slot idles");
                    continue;
                }
            }
        };
        match LuaEngine.load_ai(&script, &content) {
            Ok(runtime) => {
                runtimes.insert(player, runtime);
            }
            Err(error) => {
                eprintln!("demo ai failed to load: {error}");
                return;
            }
        }
    }
    ai::install_ai_runtimes(world, AiRuntimes(runtimes));
}

/// The vision and detection `script` declares. A brain that fails to load
/// (reported when the brains install) observes through the fog and detects
/// through its detectors.
fn brain_senses(
    script: &str,
    registry: &ContentRegistry,
    model: MovementModel,
) -> (AiVision, AiDetection) {
    let content = ContentView::from_registry(registry, model);
    match LuaEngine.load_ai(script, &content) {
        Ok(runtime) => (runtime.vision(), runtime.detection()),
        Err(_) => (AiVision::Filtered, AiDetection::Detectors),
    }
}
