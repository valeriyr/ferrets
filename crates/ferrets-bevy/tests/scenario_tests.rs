//! The scenario check: with a runtime installed it evaluates the scripted
//! objectives inside the tick, publishes progress, and ends the session on
//! victory or defeat; without one it stays out of the way, and `Scripted` also
//! stands down the built-in last-standing check. Instantiating a scenario
//! builds exactly the scene it declares.

mod utils;

use bevy::prelude::*;

use ferrets_bevy::{
    map,
    scenario::{self, ScenarioObjectives},
};
use ferrets_content::{
    entity_buffs::{EntityBuffDef, Lasting},
    entity_effect::EntityEffect,
    entity_modifiers::EntityModifiers,
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    location::{Occupancy, Solidity},
    pool::{Pool, PoolInitial},
    pool_shift::PoolShift,
    registry::ContentRegistry,
    requirement::{Bound, Requirement, Threshold},
    stack_rule::StackRule,
};
use ferrets_geometry::{cell_pos::CellPos, cell_size::CellSize, projection::Projection};
use ferrets_script::{
    ai::view::content::ContentView,
    engine::{ScriptEngine, lua::LuaEngine},
};
use ferrets_simulation::{
    components::{entity_info::EntityInfoComponent, resource::ResourceSourceComponent},
    map::Map,
    map_data::{MapData, Placement},
    resources::{PlayerResources, StartingStock},
    ruleset::{RemainsLimit, Ruleset},
    scenario::{Scenario, ScenarioPlayer},
    session::{
        GameResult, GameSession, Winner, finish_policy::FinishPolicy, player_slot::PlayerSlot,
        player_type::PlayerType,
    },
};

//
// ─── Outcome and progress ─────────────────────────────────────────────────────
//

#[test]
fn victory_once_objectives_are_met() {
    let mut app = utils::orders_app();
    app.world_mut()
        .resource_mut::<GameSession>()
        .set_finish_policy(FinishPolicy::Scripted);
    install_army(&mut app);

    let world = app.world_mut();
    utils::create_entity(world, "barracks", utils::cell(5, 5), Some(0)).unwrap();
    utils::create_entity(world, "soldier", utils::cell(10, 10), Some(0)).unwrap();
    utils::create_entity(world, "soldier", utils::cell(12, 10), Some(0)).unwrap();
    utils::create_entity(world, "soldier", utils::cell(14, 10), Some(0)).unwrap();

    utils::run_ticks(&mut app, 1);

    assert_eq!(
        app.world().resource::<GameSession>().result(),
        Some(GameResult::Victory {
            winner: Winner::Player(0)
        }),
    );
}

#[test]
fn defeat_when_no_units_remain() {
    let mut app = utils::orders_app();
    app.world_mut()
        .resource_mut::<GameSession>()
        .set_finish_policy(FinishPolicy::Scripted);
    install_army(&mut app);

    // Player 0 fields nothing, so the failure condition trips immediately.
    utils::run_ticks(&mut app, 1);

    assert_eq!(
        app.world().resource::<GameSession>().result(),
        Some(GameResult::Defeat),
    );
}

#[test]
fn objectives_reflect_partial_progress() {
    let mut app = utils::orders_app();
    app.world_mut()
        .resource_mut::<GameSession>()
        .set_finish_policy(FinishPolicy::Scripted);
    install_army(&mut app);

    let world = app.world_mut();
    utils::create_entity(world, "barracks", utils::cell(5, 5), Some(0)).unwrap();
    utils::create_entity(world, "soldier", utils::cell(10, 10), Some(0)).unwrap();

    utils::run_ticks(&mut app, 1);

    // Barracks built, but only one of three soldiers: still in progress.
    assert_eq!(app.world().resource::<GameSession>().result(), None);
    let objectives = &app.world().resource::<ScenarioObjectives>().0;
    let done: Vec<(&str, bool)> = objectives
        .iter()
        .map(|objective| (objective.id.as_str(), objective.done))
        .collect();
    assert_eq!(done, vec![("barracks", true), ("soldiers", false)]);
}

//
// ─── Standing down ────────────────────────────────────────────────────────────
//

#[test]
fn no_evaluation_without_scenario_installed() {
    let mut app = utils::orders_app();
    app.world_mut()
        .resource_mut::<GameSession>()
        .set_finish_policy(FinishPolicy::Scripted);

    // A full army, but no scenario runtime: the check must not run.
    let world = app.world_mut();
    utils::create_entity(world, "barracks", utils::cell(5, 5), Some(0)).unwrap();
    utils::create_entity(world, "soldier", utils::cell(10, 10), Some(0)).unwrap();
    utils::create_entity(world, "soldier", utils::cell(12, 10), Some(0)).unwrap();
    utils::create_entity(world, "soldier", utils::cell(14, 10), Some(0)).unwrap();

    utils::run_ticks(&mut app, 3);

    assert_eq!(app.world().resource::<GameSession>().result(), None);
}

#[test]
fn scripted_policy_stands_down_last_standing() {
    let mut app = utils::orders_app();
    app.world_mut()
        .resource_mut::<GameSession>()
        .set_finish_policy(FinishPolicy::Scripted);

    // Only player 0 has a unit. Under LastStanding this is an immediate win for 0;
    // under Scripted the built-in check stays out, and no scenario decides it.
    let world = app.world_mut();
    utils::create_entity(world, "soldier", utils::cell(10, 10), Some(0)).unwrap();

    utils::run_ticks(&mut app, 2);

    assert_eq!(app.world().resource::<GameSession>().result(), None);
}

//
// ─── Scene instantiation ──────────────────────────────────────────────────────
//

#[test]
fn instantiate_builds_declared_scene() {
    let mut app = utils::orders_app();

    scenario::instantiate_scenario(app.world_mut(), &scene_scenario());

    let map = app.world().resource::<Map>();
    assert_eq!(map.name(), "mission");
    assert_eq!((map.width(), map.height()), (16, 16));
    assert_eq!(map.start_point(0), Some(CellPos::new(2, 2)));

    let mut placed: Vec<(String, Option<u32>)> = app
        .world_mut()
        .query::<(&EntityInfoComponent, Option<&ResourceSourceComponent>)>()
        .iter(app.world())
        .map(|(info, source)| (info.type_name().to_string(), source.map(|s| s.amount)))
        .collect();
    placed.sort();
    assert_eq!(
        placed,
        vec![
            ("barracks".to_string(), None),
            ("mine".to_string(), Some(500)),
        ]
    );

    assert_eq!(
        app.world().resource::<PlayerResources>().amount(0, "gold"),
        75
    );
}

#[test]
fn placement_on_occupied_cell_is_skipped() {
    let mut app = utils::orders_app();
    let mut scenario = scene_scenario();
    // Two entities declared on the same cell: the second cannot be hosted, so
    // it is skipped — identically on every node, since all build the same data.
    scenario.map.add_placement(Placement {
        type_name: "barracks".to_string(),
        cell: (2, 2),
        owner: Some(0),
        amount: None,
        pools: Vec::new(),
    });

    scenario::instantiate_scenario(app.world_mut(), &scenario);

    let barracks = app
        .world_mut()
        .query::<&EntityInfoComponent>()
        .iter(app.world())
        .filter(|info| info.type_name() == "barracks")
        .count();
    assert_eq!(barracks, 1, "the blocked duplicate must not spawn");
}

#[test]
fn placements_of_unoccupied_slots_are_skipped() {
    let mut app = utils::make_app(vec![
        PlayerSlot::occupied(0, PlayerType::Human, None, None),
        PlayerSlot::free(1),
    ]);
    utils::register_orders_content(&mut app);
    let mut data = scene_map();
    // A barracks declared for a second seat the session leaves free: nobody
    // owns it, so it must not spawn — on any node, since the slots are
    // identical everywhere.
    data.add_player_slot((10, 10));
    data.add_placement(Placement {
        type_name: "barracks".to_string(),
        cell: (12, 12),
        owner: Some(1),
        amount: None,
        pools: Vec::new(),
    });

    map::instantiate_map(app.world_mut(), &data);

    let barracks = app
        .world_mut()
        .query::<&EntityInfoComponent>()
        .iter(app.world())
        .filter(|info| info.type_name() == "barracks")
        .count();
    assert_eq!(barracks, 1, "only the occupied slot's barracks spawns");
}

#[test]
fn placement_starts_named_pool_where_it_says() {
    let mut app = utils::make_app(vec![PlayerSlot::occupied(0, PlayerType::Human, None, None)]);
    utils::register_orders_content(&mut app);
    let mut data = scene_map();
    data.add_player_slot((10, 10));
    data.add_placement(Placement {
        type_name: "depot".to_string(),
        cell: (14, 14),
        owner: Some(0),
        amount: None,
        pools: vec![(
            "health".to_string(),
            PoolInitial::Share(utils::fixed("0.5")),
        )],
    });

    map::instantiate_map(app.world_mut(), &data);

    // Half of the depot's 100, where its type would start it full.
    let depot = utils::single_owned_of_type(app.world_mut(), "depot", 0);
    assert_eq!(utils::health_as_u32(&app, depot), 50);
}

#[test]
fn placement_starts_pool_under_passives_it_wakes() {
    let mut app = utils::make_app(vec![PlayerSlot::occupied(0, PlayerType::Human, None, None)]);
    utils::register_orders_content(&mut app);
    {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        // Under 60% of its health, an outpost's maximum is 100 higher.
        let rallied = registry.register_entity_buff(
            "rallied",
            EntityBuffDef {
                effects: vec![EntityEffect::Modifiers(EntityModifiers::PoolMaximums {
                    modifiers: vec![utils::flat(EntityStatId::MAX_HEALTH, "100")],
                    pool_shift: PoolShift::Clamp,
                })],
                lasting: Lasting::While(Requirement::Health(Bound::Share(Threshold::Under(
                    utils::fixed("0.6"),
                )))),
                stack_rule: StackRule::Ignore,
                interrupted_by: Vec::new(),
            },
        );
        registry.register(
            EntityTypeDef::new("outpost")
                .with_location(
                    utils::GROUND_DOMAIN,
                    CellSize::ONE,
                    Solidity::Solid,
                    Occupancy::Static,
                    utils::GROUND,
                )
                .with_pool(Pool::health(100))
                .with_passives([rallied]),
        );
    }
    let mut data = scene_map();
    data.add_placement(Placement {
        type_name: "outpost".to_string(),
        cell: (14, 14),
        owner: Some(0),
        amount: None,
        pools: vec![(
            "health".to_string(),
            PoolInitial::Share(utils::fixed("0.5")),
        )],
    });

    map::instantiate_map(app.world_mut(), &data);
    utils::run_ticks(&mut app, 1);

    // Half wakes `rallied`, and the half is taken again of what it leaves:
    // (100 + 100) × 0.5 = 100, as the same initial on the type would start.
    let outpost = utils::single_owned_of_type(app.world_mut(), "outpost", 0);
    assert_eq!(utils::health_as_u32(&app, outpost), 100);
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Counts a finished barracks and three soldiers (types the orders roster
/// defines); loses when every unit is gone. Evaluated every tick.
const ARMY: &str = r#"
    define_scenario("test_army", {
        period = 1,
        objectives = {
            { id = "barracks", label = "Build a barracks" },
            { id = "soldiers", label = "Train 3 soldiers" },
        },
        check = function(state, view)
            local barracks, soldiers = 0, 0
            for _, entity in ipairs(view.my_entities) do
                if entity.type_name == "barracks" and not entity.rising then
                    barracks = barracks + 1
                elseif entity.type_name == "soldier" then
                    soldiers = soldiers + 1
                end
            end
            local built, trained = barracks >= 1, soldiers >= 3
            local outcome = "ongoing"
            if built and trained then
                outcome = "victory"
            elseif #view.my_entities == 0 then
                outcome = "defeat"
            end
            return {
                objectives = { barracks = built, soldiers = trained },
                outcome = outcome,
            }
        end,
    })
"#;

/// Installs the [`ARMY`] scenario runtime, judging player 0.
fn install_army(app: &mut App) {
    let content = ContentView::from_registry(
        app.world().resource::<ContentRegistry>(),
        app.world().resource::<Map>().movement_model(),
    );
    let runtime = LuaEngine
        .load_scenario(ARMY, &content)
        .expect("load scenario");
    scenario::install_scenario_runtime(app.world_mut(), runtime, 0);
}

/// A map placing types the orders roster defines: an owned base and a neutral
/// resource source with an overridden amount.
fn scene_map() -> MapData {
    let mut data = MapData::new("mission", Projection::Isometric, 16, 16, "land");
    data.add_player_slot((2, 2));
    data.add_placement(Placement {
        type_name: "barracks".to_string(),
        cell: (2, 2),
        owner: Some(0),
        amount: None,
        pools: Vec::new(),
    });
    data.add_placement(Placement {
        type_name: "mine".to_string(),
        cell: (8, 8),
        owner: None,
        amount: Some(500),
        pools: Vec::new(),
    });
    data
}

/// A scenario on the [`scene_map`] with a starting stockpile.
fn scene_scenario() -> Scenario {
    Scenario {
        name: "mission".to_string(),
        players: vec![ScenarioPlayer {
            seat: 0,
            player_type: PlayerType::Human,
            race: None,
            team: None,
        }],
        judged_player: 0,
        map: scene_map(),
        stockpile: vec![StartingStock {
            player: 0,
            resource: "gold".to_string(),
            amount: 75,
        }],
        script: String::new(),
        rules: Ruleset::new(RemainsLimit::Unbounded),
    }
}
