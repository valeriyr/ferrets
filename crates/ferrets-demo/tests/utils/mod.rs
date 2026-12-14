#![allow(dead_code)]

use std::time::Duration;

use bevy::{
    app::FixedMain,
    camera::NormalizedRenderTarget,
    ecs::system::RunSystemOnce,
    picking::{
        backend::HitData,
        events::{Pointer, PointerClick, PointerPress, PointerRelease},
        pointer::{Location, PointerButton, PointerId},
    },
    prelude::*,
    ui_widgets::ButtonPlugin,
};

use ferrets_bevy::{
    SimulationPlugin,
    content::registry::ContentRegistry,
    geometry::{cell_pos::CellPos, projection::Projection},
    input::PendingInput,
    math::{FixedU64, fixed_uvec2::FixedUVec2},
    simulation::{
        command::{PlayerCommand, SelectMode},
        components::{
            field_source::FieldReach,
            location::LocationComponent,
            rise::{RiseAttendance, RiseOrigin},
        },
        entity_def,
        input::{InputFrames, PlayerFrame},
        map::Map,
        map_data::MapData,
        movement_model::MovementModel,
        session::{
            GameSession, ai_hosting::AiHosting, authority::Authority, drop_policy::DropPolicy,
            finish_policy::FinishPolicy, local_role::LocalRole, player_id::PlayerId,
            player_slot::PlayerSlot, player_type::PlayerType,
        },
        simulation_id::SimulationId,
        spawn::{self, Arrival, At},
    },
};
use ferrets_demo::{
    button::{self, Pushed},
    input, minimap, render, scenario, view,
};
use ferrets_demo_content::{
    maps::{self, skirmish},
    ruleset,
    scenarios::build_army,
};

/// Creates an entity of `type_name` anchored at `anchor` for `owner`, its
/// field sources at their growth start, announcing nothing.
pub fn create_entity(
    world: &mut World,
    type_name: &str,
    anchor: CellPos,
    owner: Option<PlayerId>,
) -> Option<(Entity, SimulationId)> {
    spawn::create_entity(
        world,
        type_name,
        At::Cell(anchor),
        owner,
        FieldReach::Initial,
        Arrival::Standing { starts: &[] },
    )
}

/// Spawns `type_name` still rising anchored at `anchor` for `owner` as a
/// founded site `owner` paid for, worked by a crew nobody has joined yet,
/// announcing nothing.
pub fn create_rising(
    world: &mut World,
    type_name: &str,
    anchor: CellPos,
    owner: Option<PlayerId>,
) -> Option<(Entity, SimulationId)> {
    spawn::create_entity(
        world,
        type_name,
        At::Cell(anchor),
        owner,
        FieldReach::Initial,
        Arrival::Rising {
            attendance: RiseAttendance::Crew {
                workers: Default::default(),
            },
            origin: RiseOrigin::Founded { payer: owner },
        },
    )
}

/// A headless single-player game on the built-in mission's map and content,
/// forced onto the given movement model.
pub fn scenario_app(model: MovementModel) -> App {
    let slots = vec![PlayerSlot::occupied(
        0,
        PlayerType::Human,
        Some("human"),
        None,
    )];
    let mission = build_army::mission(Projection::Isometric, model);
    let registry = ferrets_demo_content::load().expect("demo content");
    let game_map = Map::from_data(&mission.map, &registry);

    let mut app = App::new();
    app.add_plugins(SimulationPlugin::new(
        GameSession::configured(
            LocalRole::Player(0),
            slots,
            mission.map.name(),
            Authority::Host {
                ai_hosting: AiHosting::Replicated,
            },
            DropPolicy::Automatic,
            FinishPolicy::Endless,
            ruleset::demo(),
        ),
        game_map,
    ));
    {
        let world = app.world_mut();
        *world.resource_mut::<ContentRegistry>() = registry;
        // The demo's own scenario spawner, so a test plays the scene a player
        // would (its map, its stockpile, its player stats).
        world.insert_resource(scenario::CurrentScenario(mission));
        scenario::spawn_scenario_scene(world);
    }
    app
}

/// A headless game on the **demo skirmish map** — the 96×96 field with its
/// sea, lake, rivers, plateaus and mesa — and no placements at all, so a test
/// sees only the terrain and whatever it spawns itself.
///
/// Two seats are occupied and on no team, so slots `0` and `1` are hostile to
/// each other and a test can stage a fight by choosing owners. The built-in
/// mission's map is 32×32 and all land, so anything about water, rivers, fords,
/// levels or two sides has to be tested here instead.
pub fn demo_map_app(model: MovementModel) -> App {
    demo_map_app_as(LocalRole::Player(0), model)
}

/// [`demo_map_app`] on a node playing `role`.
pub fn demo_map_app_as(role: LocalRole, model: MovementModel) -> App {
    two_seat_app(role, skirmish::data(Projection::Isometric, model))
}

/// A headless game like [`demo_map_app_as`] on a 96×96 field of land all at
/// one level, for tests about anything but the terrain.
pub fn land_app_as(role: LocalRole, model: MovementModel) -> App {
    let mut data = MapData::new("field", Projection::Isometric, 96, 96, "land");
    data.add_relief(maps::GROUND, 1);
    data.set_movement_model(model);
    two_seat_app(role, data)
}

/// The cell at `(x, y)`.
pub fn cell(x: u32, y: u32) -> CellPos {
    CellPos::new(x, y)
}

/// The middle of the cell at `(x, y)`.
pub fn pos(x: u32, y: u32) -> FixedUVec2 {
    cell(x, y).middle()
}

/// Advances the app by `ticks` fixed steps, feeding an idle frame for every
/// player the local node does not source itself, so the lockstep loop never
/// blocks waiting on absent peers.
pub fn run_ticks(app: &mut App, ticks: u32) {
    for _ in 0..ticks {
        let world = app.world_mut();
        let (current_tick, local_player, players) = {
            let session = world.resource::<GameSession>();
            let players: Vec<_> = session.slots().iter().map(|slot| slot.id()).collect();
            (session.tick(), session.local_player(), players)
        };
        for player in players {
            if Some(player) != local_player {
                world
                    .resource_mut::<InputFrames>()
                    .push_frame(PlayerFrame::idle(player, current_tick));
            }
        }
        // The whole fixed step, not just `FixedUpdate`: the closing phases are
        // where a completed tick is recorded, tallied and retired, and a suite
        // that skipped them would not exercise anything hung there.
        world.run_schedule(FixedMain);
    }
}

/// Ticks needed for a queued command to reach the simulation (the input sync
/// latency the plugin schedules commands at).
pub const APPLY: u32 = 3;

/// Queues a command from the local player, applied after [`APPLY`] ticks.
pub fn push_command(app: &mut App, command: PlayerCommand) {
    app.world_mut().resource_mut::<PendingInput>().push(command);
}

/// Selects `id` for the local player with the given mode.
pub fn select(app: &mut App, id: SimulationId, mode: SelectMode) {
    push_command(app, PlayerCommand::SelectById { id, mode });
}

/// The entity's continuous position — sub-cell precise.
pub fn position_of(world: &mut World, entity: Entity) -> FixedUVec2 {
    world.get::<LocationComponent>(entity).unwrap().position
}

/// The cell the entity is anchored at where it stands.
pub fn anchor_of(world: &World, entity: Entity) -> CellPos {
    entity_def::location(world, entity).anchor()
}

/// A point on the map, written as decimals.
pub fn point(x: &str, y: &str) -> FixedUVec2 {
    FixedUVec2::new(cells(x), cells(y))
}

/// A length in cells, written as decimal digits rather than a float.
pub fn cells(text: &str) -> FixedU64 {
    FixedU64::from_str(text).unwrap_or_else(|_| panic!("'{text}' is a length in cells"))
}

/// A position pinned to the bit — captured from a probe run and asserted
/// exactly ever after: any drift is a lockstep desync.
pub fn position_bits(x: u64, y: u64) -> FixedUVec2 {
    FixedUVec2::new(FixedU64::from_bits(x), FixedU64::from_bits(y))
}

/// A headless demo-map game carrying the resources the view layer reads, so the
/// drawing and minimap systems can be driven directly without a window or a
/// renderer.
pub fn view_app() -> App {
    view_app_as(LocalRole::Player(0))
}

/// [`view_app`] on a node playing `role`.
pub fn view_app_as(role: LocalRole) -> App {
    let mut app = demo_map_app_as(role, MovementModel::Continuous);
    let world = app.world_mut();
    world.insert_resource(Assets::<Image>::default());
    // The stores the sprite attachment draws from and the clocks the drawing
    // reads — the frame's own for turning, the fixed step's for interpolating —
    // which the headless app has no renderer to install.
    world.insert_resource(Assets::<Mesh>::default());
    world.insert_resource(Assets::<ColorMaterial>::default());
    world.init_resource::<Time>();
    world.init_resource::<Time<Fixed>>();
    world.init_resource::<render::FogReveal>();
    world.init_resource::<render::ObserverPerspective>();
    world.init_resource::<render::Smoothing>();
    world.init_resource::<render::Ghosts>();
    world.init_resource::<input::Inspected>();
    app
}

/// Builds the minimap and composes it once, as entering a game and drawing a
/// frame would.
pub fn compose_minimap(app: &mut App) {
    let world = app.world_mut();
    world
        .run_system_once(minimap::spawn_minimap)
        .expect("minimap spawns");
    world
        .run_system_once(minimap::refresh_minimap)
        .expect("minimap composes");
}

/// Points the minimap widget at a look, as switching the view setting would.
pub fn point_minimap(app: &mut App, diamond: bool) {
    app.world_mut().insert_resource(view::WorldView { diamond });
    app.world_mut()
        .run_system_once(minimap::follow_view)
        .expect("minimap follows the view");
}

/// A fixed-point value parsed from decimal digits.
pub fn fixed(text: &str) -> FixedU64 {
    text.parse()
        .unwrap_or_else(|_| panic!("'{text}' is a value"))
}

/// Presses `pointer_button` over `entity`.
pub fn press(app: &mut App, entity: Entity, pointer_button: PointerButton) {
    app.world_mut().trigger(PointerPress {
        entity,
        pointer: pointer(),
        button: pointer_button,
        hit: hit(),
        count: 1,
    });
    app.world_mut().flush();
}

/// Lets `pointer_button` up over `entity`: the click, then the release.
pub fn release(app: &mut App, entity: Entity, pointer_button: PointerButton) {
    app.world_mut().trigger(PointerClick {
        entity,
        pointer: pointer(),
        button: pointer_button,
        hit: hit(),
        duration: Duration::from_millis(100),
        count: 1,
    });
    app.world_mut().flush();
    app.world_mut().trigger(PointerRelease {
        entity,
        pointer: pointer(),
        button: pointer_button,
        hit: hit(),
    });
    app.world_mut().flush();
}

/// The pointer's place: the origin of a one-pixel target.
pub fn location() -> Location {
    Location {
        target: NormalizedRenderTarget::None {
            width: 1,
            height: 1,
        },
        position: Vec2::ZERO,
    }
}

/// Adds the widget's pointer observers and the demo's buttons to `app`,
/// counting every push.
pub fn count_pushes(app: &mut App) {
    app.add_plugins((ButtonPlugin, button::plugin));
    app.init_resource::<PushCount>();
    app.add_observer(|_: On<Pushed>, mut count: ResMut<PushCount>| count.0 += 1);
}

/// The pushes counted so far.
pub fn pushes(app: &App) -> usize {
    app.world().resource::<PushCount>().0
}

/// A started game on `data` with two hostile human seats, the local node
/// playing `role`.
fn two_seat_app(role: LocalRole, data: MapData) -> App {
    let slots = vec![
        PlayerSlot::occupied(0, PlayerType::Human, Some("human"), None),
        PlayerSlot::occupied(1, PlayerType::Human, Some("orc"), None),
    ];
    let registry = ferrets_demo_content::load().expect("demo content");
    let game_map = Map::from_data(&data, &registry);

    let mut app = App::new();
    app.add_plugins(SimulationPlugin::new(
        GameSession::configured(
            role,
            slots,
            data.name(),
            Authority::Host {
                ai_hosting: AiHosting::Replicated,
            },
            DropPolicy::Automatic,
            FinishPolicy::Endless,
            ruleset::demo(),
        ),
        game_map,
    ));
    {
        let world = app.world_mut();
        *world.resource_mut::<ContentRegistry>() = registry;
        ferrets_bevy::start_game(world);
    }
    app
}

/// The mouse, at the corner of no render target.
fn pointer() -> Pointer {
    Pointer::new(PointerId::Mouse, location())
}

/// A hit at no depth from no camera.
fn hit() -> HitData {
    HitData::new(Entity::PLACEHOLDER, 0.0, None, None)
}

/// The [`Pushed`] events relayed so far.
#[derive(Resource, Default)]
struct PushCount(usize);
