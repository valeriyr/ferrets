//! The demo story mission: a single human player whose objectives and
//! win/loss are decided by a Lua scenario script.

use ferrets_bevy::{
    geometry::projection::Projection,
    simulation::{
        movement_model::MovementModel,
        resources::StartingStock,
        scenario::{Scenario, ScenarioPlayer},
        session::player_type::PlayerType,
    },
};

use crate::{maps::build_army, ruleset};

/// The mission's name.
pub const NAME: &str = "build_army";

/// The scenario script, after the undefined-name guard. The engine holds the
/// objective list (id + label, fixing the display order); the script only
/// reports which are met and the overall outcome, evaluated on the integer
/// view every `period` ticks inside the deterministic tick loop.
///
/// Win by fielding a training camp and three archers; lose if every unit is gone.
const SCRIPT: &str = concat!(
    undefined_names_fail!(),
    include_str!("../lua/scenarios/build_army.lua")
);

/// The `build_army` mission.
///
/// The starting stockpile is enough to build the camp (200 gold, 100 wood)
/// and train three archers (240 gold) without harvesting, so the objective is
/// the point rather than the economy.
pub fn mission(projection: Projection, movement_model: MovementModel) -> Scenario {
    let map = build_army::data(projection, movement_model);

    Scenario {
        name: NAME.to_string(),
        players: vec![ScenarioPlayer {
            seat: build_army::PLAYER,
            player_type: PlayerType::Human,
            race: Some("human".to_string()),
            team: None,
        }],
        judged_player: build_army::PLAYER,
        map,
        stockpile: vec![
            StartingStock {
                player: build_army::PLAYER,
                resource: "gold".to_string(),
                amount: 600,
            },
            StartingStock {
                player: build_army::PLAYER,
                resource: "wood".to_string(),
                amount: 200,
            },
        ],
        script: SCRIPT.to_string(),
        // The mission states its own, as any scenario may: a scripted fight
        // need not hold the same number of bodies a skirmish does.
        rules: ruleset::demo(),
    }
}
