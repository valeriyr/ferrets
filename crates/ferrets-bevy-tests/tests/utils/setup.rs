//! The setup a game starts from: map data and the game itself.

use bevy::prelude::{App, MinimalPlugins};

use ferrets_bevy::{
    SimulationPlugin,
    content::{pool::PoolInitial, registry::ContentRegistry},
    geometry::projection::Projection,
    intents::pause::PauseIntent,
    math::FixedU64,
    scenario,
    simulation::{
        map::Map,
        map_data::{MapData, Placement},
        resources::StartingStock,
        scenario::Scenario,
        session::{
            GameSession, ai_hosting::AiHosting, authority::Authority, drop_policy::DropPolicy,
            finish_policy::FinishPolicy, local_role::LocalRole, player_id::PlayerId,
            player_slot::PlayerSlot, player_type::PlayerType,
        },
    },
};
use ferrets_demo_content::{maps, ruleset};

//
// ─── Maps ─────────────────────────────────────────────────────────────────────
//

/// The open field of [`field_map_projected`], drawn isometric.
pub fn field_map(width: u32, height: u32) -> MapData {
    field_map_projected(width, height, Projection::Isometric)
}

/// A `width` × `height` map of land on the ground relief drawn under
/// `projection`, with two player seats starting at its corners and nothing
/// placed.
pub fn field_map_projected(width: u32, height: u32, projection: Projection) -> MapData {
    let mut map = MapData::new("field", projection, width, height, "land");
    map.add_relief(maps::GROUND, 1);
    map.add_player_slot((0, 0));
    map.add_player_slot((width - 1, height - 1));
    map
}

//
// ─── Placements ───────────────────────────────────────────────────────────────
//

/// Places a `type_name` for `owner` anchored at cell `(x, y)` of `map`.
pub fn add_placement(map: &mut MapData, type_name: &str, x: u32, y: u32, owner: PlayerId) {
    add_placement_with_pools(map, type_name, x, y, owner, &[]);
}

/// Places a `type_name` for `owner` anchored at cell `(x, y)` of `map`, each
/// named pool of `pools` starting where it says instead of where the type's
/// does.
pub fn add_placement_with_pools(
    map: &mut MapData,
    type_name: &str,
    x: u32,
    y: u32,
    owner: PlayerId,
    pools: &[(&str, PoolInitial)],
) {
    map.add_placement(Placement {
        type_name: type_name.to_string(),
        cell: (x, y),
        owner: Some(owner),
        amount: None,
        pools: pools
            .iter()
            .map(|&(pool, initial)| (pool.to_string(), initial))
            .collect(),
    });
}

/// Places a `type_name` for `owner` anchored at cell `(x, y)` of `map`,
/// holding `health` instead of its type's full pool.
pub fn add_placement_with_health(
    map: &mut MapData,
    type_name: &str,
    x: u32,
    y: u32,
    owner: PlayerId,
    health: u32,
) {
    add_placement_with_pools(
        map,
        type_name,
        x,
        y,
        owner,
        &[("health", PoolInitial::Amount(FixedU64::from_num(health)))],
    );
}

/// Places a resource source `type_name` nobody owns anchored at cell `(x, y)`
/// of `map`, holding `amount` instead of its type's own.
pub fn add_neutral(map: &mut MapData, type_name: &str, x: u32, y: u32, amount: u32) {
    map.add_placement(Placement {
        type_name: type_name.to_string(),
        cell: (x, y),
        owner: None,
        amount: Some(amount),
        pools: Vec::new(),
    });
}

/// Places a `type_name` nobody owns anchored at cell `(x, y)` of `map`,
/// holding `health` instead of its type's full pool.
pub fn add_neutral_with_health(map: &mut MapData, type_name: &str, x: u32, y: u32, health: u32) {
    map.add_placement(Placement {
        type_name: type_name.to_string(),
        cell: (x, y),
        owner: None,
        amount: None,
        pools: vec![(
            "health".to_string(),
            PoolInitial::Amount(FixedU64::from_num(health)),
        )],
    });
}

//
// ─── Games ────────────────────────────────────────────────────────────────────
//

/// A headless game on the demo content watched by an observer node, paused:
/// two human seats on no team, `map` with its placements, and each
/// `(player, resource, amount)` of `stockpile` to start with.
pub fn game(map: MapData, stockpile: &[(PlayerId, &str, u32)]) -> App {
    game_with_role(map, stockpile, LocalRole::Observer)
}

/// The headless game of [`game`] on a node holding `role`.
pub fn game_with_role(map: MapData, stockpile: &[(PlayerId, &str, u32)], role: LocalRole) -> App {
    let slots = vec![
        PlayerSlot::occupied(0, PlayerType::Human, None, None),
        PlayerSlot::occupied(1, PlayerType::Human, None, None),
    ];
    let registry = ferrets_demo_content::load().expect("the demo content loads");
    let game_map = Map::from_data(&map, &registry);

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(SimulationPlugin::new(
        GameSession::configured(
            role,
            slots,
            map.name(),
            Authority::Host {
                ai_hosting: AiHosting::Replicated,
            },
            DropPolicy::Automatic,
            FinishPolicy::Endless,
            ruleset::demo(),
        ),
        game_map,
    ));
    let world = app.world_mut();
    *world.resource_mut::<ContentRegistry>() = registry;
    let mission = Scenario {
        name: "test".to_string(),
        players: Vec::new(),
        judged_player: 0,
        map,
        stockpile: stockpile
            .iter()
            .map(|&(player, resource, amount)| StartingStock {
                player,
                resource: resource.to_string(),
                amount,
            })
            .collect(),
        script: String::new(),
        rules: ruleset::demo(),
    };
    scenario::instantiate_scenario(world, &mission);
    ferrets_bevy::start_game(world);
    // Paused as a player pauses it, so only a seek advances the session.
    app.world_mut().resource_mut::<PauseIntent>().0 = Some(true);
    app.update();
    app
}
