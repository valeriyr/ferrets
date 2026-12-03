//! ferrets demo — a small 2D RTS built on `ferrets-bevy` so the engine's
//! mechanics can be seen and manually tested.

// Bevy system signatures use large query/filter tuples and many params by design.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

use bevy::prelude::*;

use ferrets_bevy::{
    GameSet, SimulationPlugin,
    ai::AiPlugin,
    netplay::NetworkPlugin,
    recording::{ReplayPlugin, playback::ReplayPlayback},
    simulation::session::GameSession,
    tick::NominalTimestep,
};

use crate::states::GameState;

pub mod ai;
mod camera;
pub mod content;
pub mod debug;
pub mod hud;
pub mod input;
pub mod lobby;
pub mod map;
mod menu;
pub mod minimap;
pub mod render;
mod replay;
pub mod restage;
pub mod scenario;
pub mod settings;
pub mod setup;
pub mod skirmish;
pub mod sound;
mod states;
pub mod time;
pub mod view;

/// Builds the demo app and runs it until the window closes.
pub fn run() {
    // The session starts empty and pending; the lobby configures it (slots, races,
    // local player) and starts it when the game begins.
    let session = GameSession::pending();

    // The demo's cadence, stated once: the engine's notion of the nominal
    // timestep is read off the very clock being installed — explicitly rather
    // than left to the engine's first-read latch, so it never depends on what
    // order startup ran in.
    let fixed_clock = Time::<Fixed>::from_hz(time::NOMINAL_TICK_HZ);
    let nominal = NominalTimestep(Some(fixed_clock.timestep()));

    let mut app = App::new();
    app.add_plugins(DefaultPlugins)
        .add_plugins(SimulationPlugin::new(session, map::build()))
        .add_plugins(NetworkPlugin)
        .add_plugins(ReplayPlugin)
        .add_plugins(AiPlugin)
        .add_plugins(sound::SoundPlugin)
        .init_state::<GameState>()
        .insert_resource(fixed_clock)
        .insert_resource(nominal)
        // The void outside the playable field; the field itself is drawn as
        // terrain tiles.
        .insert_resource(ClearColor(Color::srgb(0.09, 0.09, 0.11)))
        .init_resource::<settings::Settings>()
        .init_resource::<view::WorldView>()
        .init_resource::<input::DragStart>()
        .init_resource::<input::InputMode>()
        .init_resource::<input::Yielders>()
        .init_resource::<input::WarpClick>()
        .init_resource::<input::WarpsSent>()
        .init_resource::<input::AimHover>()
        .init_resource::<input::AimVerdict>()
        .init_resource::<input::Leading>()
        .init_resource::<input::Inspected>()
        .init_resource::<input::LastClick>()
        .init_resource::<input::LastRecall>()
        .init_resource::<render::Ghosts>()
        .init_resource::<render::FogReveal>()
        .init_resource::<render::ObserverPerspective>()
        .init_resource::<render::Smoothing>()
        .init_resource::<minimap::Looking>()
        .init_resource::<render::SkillPulses>()
        .init_resource::<render::Puffs>()
        .init_resource::<render::Relocated>()
        .init_resource::<debug::DebugState>()
        // Camera and content exist for every screen; the game scene is set up on
        // entering InGame once the lobby has configured the session.
        .add_systems(Startup, (camera::spawn_camera, content::register_all))
        .add_systems(Update, (view::sync_view, view::apply_view).chain())
        // Stated once here rather than on every reader: whatever joins
        // ReadsSightings runs after the stamp it reads.
        .configure_sets(
            Update,
            render::ReadsSightings.after(render::refresh_sightings),
        )
        // Main menu.
        .add_systems(OnEnter(GameState::Menu), menu::setup_menu)
        .add_systems(OnExit(GameState::Menu), menu::teardown_menu)
        .add_systems(
            Update,
            (
                menu::menu_buttons,
                scenario::start_scenario,
                replay::start_watching,
            )
                .chain()
                .run_if(in_state(GameState::Menu)),
        )
        // Lobby.
        .add_systems(
            OnEnter(GameState::Lobby),
            (lobby::enter_lobby, lobby::setup_lobby).chain(),
        )
        .add_systems(OnExit(GameState::Lobby), lobby::exit_lobby)
        .add_systems(
            Update,
            (
                lobby::auto_connect_client,
                lobby::host_rebind,
                lobby::poll_lobby_link,
                lobby::lobby_field_input,
                lobby::lobby_buttons,
                lobby::update_lobby_view,
                lobby::start_game,
            )
                .chain()
                .run_if(in_state(GameState::Lobby)),
        )
        // Game scene.
        .add_systems(
            OnEnter(GameState::InGame),
            (
                hud::setup_hud,
                debug::setup_debug,
                // Exactly one spawner runs: the scenario one when a scenario is
                // loaded, the symmetric demo scene otherwise. The camera frames
                // afterwards, off whichever map the spawner installed.
                setup::spawn_demo_scene.run_if(not(resource_exists::<scenario::CurrentScenario>)),
                scenario::spawn_scenario_scene.run_if(resource_exists::<scenario::CurrentScenario>),
                render::spawn_terrain_tiles,
                render::reset_per_game,
                minimap::spawn_minimap,
                camera::frame_local_player,
                replay::start_recording,
            )
                .chain(),
        )
        .add_systems(
            OnExit(GameState::InGame),
            (
                replay::teardown_session,
                minimap::teardown_minimap,
                sound::reset_per_game,
            ),
        )
        // Tick-synced time: bracket each fixed step to measure and scale it, and
        // snapshot positions before the simulation advances (for interpolation).
        .add_systems(
            FixedPreUpdate,
            render::record_prev.run_if(in_state(GameState::InGame)),
        )
        // Command-producing input only when a live player is at the controls; during
        // replay playback the recorded frames are the sole input, so stray clicks
        // must not enter the queue.
        //
        // Chained: the mode-consuming systems (targeting, placement) run last,
        // so when they handle a click and reset the mode to Normal, the
        // mode-gated systems have already seen the armed mode this frame — an
        // unordered mode flip would let the same click also select or order.
        .add_systems(
            Update,
            (
                input::track_leading,
                input::selection_input.in_set(render::ReadsSightings),
                input::order_input.in_set(render::ReadsSightings),
                input::stance_input,
                input::control_group_input,
                // HUD button clicks emit commands / set placement mode, so they
                // belong to the live-input phase and are silenced during replay
                // (unlike the display-only HUD systems in the viewing group).
                (
                    hud::train_card_input,
                    hud::warp_card_input,
                    hud::build_card_input,
                    hud::research_card_input,
                    hud::morph_card_input,
                    hud::cancel_build_card_input,
                    hud::cancel_morph_card_input,
                    hud::cancel_train_card_input,
                    hud::cancel_research_card_input,
                    hud::select_brood_card_input,
                    hud::skill_card_input,
                    hud::player_skill_card_input,
                    hud::load_card_input,
                    hud::unload_card_input,
                    hud::group_roster_input,
                ),
                minimap::order_input,
                input::order_mode_input,
                input::disarm_lost_caster,
                input::hover_aim.in_set(render::ReadsSightings),
                input::judge_aim,
                input::targeting_input.in_set(render::ReadsSightings),
                input::note_yielding,
                input::placement_input.in_set(render::ReadsSightings),
                input::warp_placement_input.in_set(render::ReadsSightings),
                input::summon_ghost.in_set(render::ReadsSightings),
                input::issue_warp,
                // F2 sandbox spawn issues a Spawn command, so it counts as input too.
                debug::spawn_debug,
            )
                .chain()
                .run_if(
                    in_state(GameState::InGame)
                        .and(not(resource_exists::<ReplayPlayback>))
                        .and(input::commands_live),
                ),
        )
        // A spectator's only pointer power: click an entity to read about it.
        // Display-only and local, so it runs for replay watching too — the
        // viewer is an observer, and reading a unit is half of watching.
        .add_systems(
            Update,
            input::inspect_input
                .in_set(render::ReadsSightings)
                .run_if(in_state(GameState::InGame).and(not(input::commands_live))),
        )
        // Viewing, HUD, debug, and rendering run for both live games and playback.
        .add_systems(
            Update,
            (
                camera::pan_zoom,
                // Grouped: the presentation-only view toggles, and one element
                // of a system tuple that is at its limit.
                (
                    render::toggle_fog_reveal,
                    render::toggle_smoothing,
                    render::perspective_input,
                    hud::update_spectator_note,
                    hud::update_roster,
                ),
                hud::update_resources,
                hud::update_supply,
                hud::update_help,
                hud::update_command_card,
                // Runs after the card is (re)built and after the click handlers
                // have applied their hover tints, so its verdict wins the frame.
                hud::update_card_availability
                    .after(hud::update_command_card)
                    .after(input::judge_aim),
                hud::update_player_skill_cooldown,
                hud::update_skill_cooldowns,
                hud::update_group_roster,
                hud::update_selection.in_set(render::ReadsSightings),
                hud::update_objectives,
                // Nested so the group stays inside Bevy's tuple size limit; the
                // tallies are shown with the banner, so they belong together.
                (hud::update_game_over, hud::update_final_statistics),
                hud::update_replay_note,
                hud::leave_button,
                debug::toggle_debug,
                debug::debug_readout.in_set(render::ReadsSightings),
                debug::draw_grid
                    .in_set(render::ReadsSightings)
                    .after(render::interpolate_sprites),
                // Reads the fog Visibility that interpolate_sprites writes, so it
                // must run after it — otherwise a fogged unit's orders can flash.
                debug::draw_orders.after(render::interpolate_sprites),
                (
                    render::refresh_changed_sprites,
                    render::attach_sprites,
                    // Before the interpolation they correct, so a reappearance
                    // or a relocation never draws a frame of the slide it
                    // would otherwise make.
                    (render::snap_revealed, render::snap_relocated),
                    // The sighting each sprite is drawn by is stamped first.
                    (render::refresh_sightings, render::interpolate_sprites).chain(),
                    render::update_fog_overlay,
                    render::update_field_overlay,
                    render::draw_ghosts,
                    // Before the selection ring and the bars, so a flier's
                    // shadow sits under both rather than over them.
                    render::draw_air_shadows,
                    // Nested to stay inside Bevy's tuple size limit; all
                    // three mark out an entity where it stands.
                    (
                        render::draw_selection,
                        render::draw_detected,
                        render::draw_glimpses,
                    ),
                    (
                        render::draw_casts,
                        render::draw_skill_pulses,
                        render::draw_flames,
                    ),
                    render::draw_puffs,
                    render::draw_shots,
                    render::draw_facing,
                    render::draw_rally,
                    (render::draw_work_links, render::draw_brood_ties),
                    render::draw_annex_bonds,
                    render::draw_watch_reach,
                    render::draw_work_markers,
                    render::draw_status_bars,
                    (render::shade_sprites, render::fade_remains),
                )
                    .chain(),
            )
                .run_if(in_state(GameState::InGame)),
        )
        .add_systems(
            Update,
            (
                debug::draw_hierarchy,
                debug::draw_bodies
                    .in_set(render::ReadsSightings)
                    .after(render::interpolate_sprites),
            )
                .run_if(in_state(GameState::InGame)),
        )
        // Per tick rather than per frame: what the simulation announced is
        // retired at the end of the tick that announced it, and a frame can span
        // none of those ticks or hundreds of them.
        .add_systems(
            FixedLast,
            (
                render::collect_skill_pulses,
                render::collect_puffs,
                render::collect_relocations,
                sound::play_cues,
                sound::play_fire_cues,
            )
                .in_set(GameSet)
                .run_if(in_state(GameState::InGame)),
        )
        // Its own group because the viewing tuple above is at Bevy's size limit.
        // Looking around the minimap steers the view rather than the game, so
        // both systems run for playback too.
        .add_systems(
            Update,
            (
                // In the frame the view changes, before anything draws or the
                // next tick collects against it.
                render::forget_marks_on_view_change
                    .after(render::perspective_input)
                    .after(render::toggle_fog_reveal)
                    .before(render::draw_puffs)
                    .before(render::draw_skill_pulses),
                minimap::follow_view,
                minimap::look_input,
                // The picture reads the remembered-buildings store that
                // `draw_ghosts` prunes and fills, so it composes after that
                // rather than in whichever order Bevy picks.
                minimap::refresh_minimap.after(render::draw_ghosts),
            )
                .run_if(in_state(GameState::InGame)),
        )
        // Pause, speed, single-step and seek steer how the game is watched rather
        // than what happens in it — none of them issues a command — so they stay
        // live during playback, unlike the command-producing input above.
        .add_systems(
            Update,
            (
                input::pause_input,
                input::speed_input,
                input::step_input,
                input::seek_input,
            )
                .chain()
                .run_if(in_state(GameState::InGame)),
        );

    app.run();
}
