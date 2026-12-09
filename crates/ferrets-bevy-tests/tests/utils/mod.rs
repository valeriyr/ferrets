#![allow(dead_code)]

pub mod human;
pub mod orc;
pub mod terran;

use std::{iter, ops::Range};

use bevy::prelude::{App, Entity, MinimalPlugins};

use ferrets_bevy::{
    SimulationPlugin,
    content::{entity_stats::EntityStatId, registry::ContentRegistry, research::ResearchId},
    geometry::{cell_pos::CellPos, projection::Projection},
    intents::pause::PauseIntent,
    math::FixedU64,
    scenario,
    simulation::{
        command::{PlayerCommand, SelectMode},
        components::{entity_stats::StatsComponent, stance::Stance, train::TrainQueueComponent},
        entity_def,
        entity_index::EntityIndex,
        input::{self, InputFrames, PlayerFrame},
        map::Map,
        map_data::{MapData, Placement},
        order::AttackTarget,
        player_research::PlayerResearch,
        resources::{PlayerResources, StartingStock},
        scenario::Scenario,
        session::{
            GameSession, ai_hosting::AiHosting, authority::Authority, drop_policy::DropPolicy,
            finish_policy::FinishPolicy, local_role::LocalRole, player_id::PlayerId,
            player_slot::PlayerSlot, player_type::PlayerType,
        },
        simulation_id::SimulationId,
        supply,
    },
    tick::{Seek, Step},
};
use ferrets_demo_content::{maps, ruleset};

/// Ticks run from sending a command through the tick it lands on: it is
/// scheduled `SYNC_LATENCY` ticks past the current one, and that tick runs too.
const TICKS_TO_LAND: u32 = input::SYNC_LATENCY + 1;

/// The demo's two stockpile currencies, gold then wood.
pub const GOLD_AND_WOOD: [&str; 2] = ["gold", "wood"];

/// Seeks `app`'s session to `tick - 1` and asserts `read` equals `before`,
/// then to `tick` and asserts it equals `after`, each failure naming its tick
/// and the optional `message`.
macro_rules! pin {
    ($app:ident, $tick:expr, $read:expr, $before:expr => $after:expr) => {
        $crate::utils::pin!($app, $tick, $read, $before => $after, "")
    };
    ($app:ident, $tick:expr, $read:expr, $before:expr => $after:expr, $($message:tt)+) => {{
        let tick = $tick;
        $crate::utils::run_until(&mut $app, tick - 1);
        assert_eq!($read, $before, "at tick {}: {}", tick - 1, format!($($message)+));
        $crate::utils::run_until(&mut $app, tick);
        assert_eq!($read, $after, "at tick {tick}: {}", format!($($message)+));
    }};
}
#[allow(unused_imports)]
pub(crate) use pin;

/// The session tick a job of `ticks` started on the tick `landed` is done on:
/// the landing tick counts as its first.
pub fn done_at(landed: u32, ticks: u32) -> u32 {
    landed + ticks - 1
}

/// The session tick a site founded on the tick `founded` has risen on, its
/// builder standing beside it: it rises from the tick after founding.
pub fn risen_at(founded: u32, rise_ticks: u32) -> u32 {
    done_at(founded + 1, rise_ticks)
}

/// The session ticks `count` jobs of `ticks` each, queued together on the tick
/// `landed`, are done on: each starts the tick after the one before it is done.
pub fn queue_done_at(landed: u32, ticks: u32, count: usize) -> Vec<u32> {
    iter::successors(Some(done_at(landed, ticks)), |&done| {
        Some(done_at(done + 1, ticks))
    })
    .take(count)
    .collect()
}

/// A `width` × `height` map of land on the ground relief, with two player
/// seats starting at its corners and nothing placed.
pub fn field_map(width: u32, height: u32) -> MapData {
    let mut map = MapData::new("field", Projection::Isometric, width, height, "land");
    map.add_relief(maps::GROUND, 1);
    map.add_player_slot((0, 0));
    map.add_player_slot((width - 1, height - 1));
    map
}

/// Places a `type_name` for `owner` anchored at cell `(x, y)` of `map`.
pub fn add_placement(map: &mut MapData, type_name: &str, x: u32, y: u32, owner: PlayerId) {
    map.add_placement(Placement {
        type_name: type_name.to_string(),
        cell: (x, y),
        owner: Some(owner),
        amount: None,
        pools: Vec::new(),
    });
}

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

/// Sends `commands` from `player` in one frame as the network delivers a seat
/// this node does not field, returning the session tick by which they have
/// landed.
///
/// Panics if this node fields `player`.
pub fn send(app: &mut App, player: PlayerId, commands: Vec<PlayerCommand>) -> u32 {
    let now = tick(app);
    let local = app.world().resource::<GameSession>().local_player();
    assert!(
        local != Some(player),
        "player {player} is the seat this node fields: its input goes through the local frame source"
    );
    let pushed = app
        .world_mut()
        .resource_mut::<InputFrames>()
        .push_frame(PlayerFrame {
            player,
            tick: now + input::SYNC_LATENCY,
            commands,
        });
    assert!(
        pushed,
        "player {player} already sent a frame for tick {}",
        now + input::SYNC_LATENCY
    );
    landing_tick(app)
}

/// Sends `commands` from `player` in one frame and runs until they have
/// landed, returning that session tick.
pub fn send_and_land(app: &mut App, player: PlayerId, commands: Vec<PlayerCommand>) -> u32 {
    let landed = send(app, player, commands);
    run_until(app, landed);
    landed
}

/// The session tick by which a command sent now has landed.
pub fn landing_tick(app: &App) -> u32 {
    tick(app) + TICKS_TO_LAND
}

/// The command selecting `id` alone.
pub fn select(id: SimulationId) -> PlayerCommand {
    PlayerCommand::SelectById {
        id,
        mode: SelectMode::Replace,
    }
}

/// The command selecting every one of `ids`, in place of the selection.
pub fn select_all(ids: Vec<SimulationId>) -> PlayerCommand {
    PlayerCommand::SelectByIds {
        ids,
        mode: SelectMode::Replace,
    }
}

/// The command sending the selection to attack `target`, after its current
/// orders or in place of them as `flush` says.
pub fn attack(target: SimulationId, flush: bool) -> PlayerCommand {
    PlayerCommand::Attack {
        target: AttackTarget::Entity(target),
        flush,
    }
}

/// The command ordering `builder` to raise a `type_name` anchored at cell
/// `(x, y)`, after its current orders or in place of them as `flush` says.
pub fn build(builder: SimulationId, type_name: &str, x: u32, y: u32, flush: bool) -> PlayerCommand {
    PlayerCommand::BuildEntity {
        builder,
        type_name: type_name.to_string(),
        anchor: CellPos::new(x, y),
        flush,
    }
}

/// The command setting the selection's stance.
pub fn set_stance(stance: Stance) -> PlayerCommand {
    PlayerCommand::SetStance { stance }
}

/// The command moving the selection to the middle of cell `(x, y)`, after its
/// current orders or in place of them as `flush` says.
pub fn move_to(x: u32, y: u32, flush: bool) -> PlayerCommand {
    PlayerCommand::Move {
        target: CellPos::new(x, y).middle(),
        flush,
    }
}

/// The command training a `type_name` at `trainer`.
pub fn train(trainer: SimulationId, type_name: &str) -> PlayerCommand {
    PlayerCommand::TrainEntity {
        trainer,
        type_name: type_name.to_string(),
    }
}

/// The command dropping the entry in `slot` of `trainer`'s queue.
pub fn cancel_train(trainer: SimulationId, slot: u8) -> PlayerCommand {
    PlayerCommand::CancelTrain { trainer, slot }
}

/// The command starting `research` on `researcher`.
pub fn research(researcher: SimulationId, research: ResearchId) -> PlayerCommand {
    PlayerCommand::StartResearch {
        researcher,
        research,
    }
}

/// The command calling off `research` on `researcher`.
pub fn cancel_research(researcher: SimulationId, research: ResearchId) -> PlayerCommand {
    PlayerCommand::CancelResearch {
        researcher,
        research,
    }
}

/// Seeks the session to `tick`, every seat this node does not field idle on
/// each tick nothing was sent for.
///
/// Panics if the session is already past `tick`, or stops short of it.
pub fn run_until(app: &mut App, tick: u32) {
    let now = self::tick(app);
    assert!(now <= tick, "the session is at tick {now}, past {tick}");
    idle_remote_seats(app, now..tick);
    app.world_mut().insert_resource(Seek(tick));
    while app.world().contains_resource::<Seek>() {
        app.update();
    }
    let reached = self::tick(app);
    assert_eq!(reached, tick, "the session stopped at tick {reached}");
}

/// Steps the paused session one tick, every seat this node does not field idle
/// on it unless something was sent for it.
pub fn step(app: &mut App) {
    let now = tick(app);
    idle_remote_seats(app, now..now + 1);
    app.world_mut().insert_resource(Step);
    app.update();
    assert_eq!(tick(app), now + 1, "the step did not advance the session");
}

/// The current tick of the session.
pub fn tick(app: &App) -> u32 {
    app.world().resource::<GameSession>().tick()
}

/// Every alive `type_name` `owner` holds, in id order.
pub fn entities(app: &App, owner: PlayerId, type_name: &str) -> Vec<SimulationId> {
    let world = app.world();
    let type_id = world
        .resource::<ContentRegistry>()
        .type_id(type_name)
        .unwrap_or_else(|| panic!("'{type_name}' is a demo type"));
    world
        .resource::<EntityIndex>()
        .alive_entries()
        .into_iter()
        .filter(|&(_, entity)| {
            entity_def::type_id(world, entity) == type_id
                && entity_def::owner(world, entity) == Some(owner)
        })
        .map(|(id, _)| id)
        .collect()
}

/// The one alive `type_name` `owner` holds.
///
/// Panics if `owner` holds none or several.
pub fn entity(app: &App, owner: PlayerId, type_name: &str) -> SimulationId {
    let found = entities(app, owner, type_name);
    let [single] = found[..] else {
        panic!("player {owner} holds {} '{type_name}'", found.len());
    };
    single
}

/// How much of `resource` `player` holds.
pub fn stock(app: &App, player: PlayerId, resource: &str) -> u32 {
    app.world()
        .resource::<PlayerResources>()
        .amount(player, resource)
}

/// How much of each of `resources` `player` holds, in the order given.
pub fn stocks<const N: usize>(app: &App, player: PlayerId, resources: [&str; N]) -> [u32; N] {
    resources.map(|resource| stock(app, player, resource))
}

/// The supply `player`'s standing providers grant.
pub fn supply_provided(app: &App, player: PlayerId) -> FixedU64 {
    supply::provided(app.world(), player)
}

/// The supply `player`'s units and queued entries take.
pub fn supply_used(app: &App, player: PlayerId) -> FixedU64 {
    supply::used(app.world(), player)
}

/// The research named `name`.
pub fn research_id(app: &App, name: &str) -> ResearchId {
    app.world()
        .resource::<ContentRegistry>()
        .research(name)
        .unwrap_or_else(|| panic!("'{name}' is a demo research"))
}

/// Whether `player` has completed `research`.
pub fn research_completed(app: &App, player: PlayerId, research: ResearchId) -> bool {
    app.world()
        .resource::<PlayerResearch>()
        .is_completed(player, research)
}

/// Whether the body `id` names is alive.
pub fn alive(app: &App, id: SimulationId) -> bool {
    app.world().resource::<EntityIndex>().alive(id).is_some()
}

/// How many entries `trainer`'s production queue holds.
pub fn train_queue_len(app: &App, trainer: SimulationId) -> usize {
    app.world()
        .get::<TrainQueueComponent>(alive_entity(app, trainer))
        .expect("a trainer carries a production queue")
        .0
        .len()
}

/// Whether the body `id` names is still rising.
pub fn rising(app: &App, id: SimulationId) -> bool {
    entity_def::rising(app.world(), alive_entity(app, id))
}

/// The effective `stat` of the body `id` names.
pub fn effective_stat(app: &App, id: SimulationId, stat: EntityStatId) -> FixedU64 {
    app.world()
        .get::<StatsComponent>(alive_entity(app, id))
        .expect("a simulation entity carries stats")
        .effective(stat)
        .unwrap_or_else(|| panic!("the entity declares {stat:?}"))
}

/// Records an idle frame on each of `ticks` for every seat this node does not
/// field that has none there.
fn idle_remote_seats(app: &mut App, ticks: Range<u32>) {
    let world = app.world_mut();
    let session = world.resource::<GameSession>();
    let local = session.local_player();
    let remote: Vec<PlayerId> = session
        .slots()
        .iter()
        .map(|slot| slot.id())
        .filter(|&player| Some(player) != local)
        .collect();
    let mut frames = world.resource_mut::<InputFrames>();
    for tick in ticks {
        for &player in &remote {
            if !frames.has_frame(player, tick) {
                frames.push_frame(PlayerFrame::idle(player, tick));
            }
        }
    }
}

/// The live entity of the body `id` names.
///
/// Panics if that body is gone.
fn alive_entity(app: &App, id: SimulationId) -> Entity {
    app.world()
        .resource::<EntityIndex>()
        .alive(id)
        .unwrap_or_else(|| panic!("{id:?} names a live body"))
}
