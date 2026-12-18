//! ferrets demo — a small 2D RTS built on `ferrets-bevy` so the engine's
//! mechanics can be seen and manually tested.

// Bevy system signatures use large query/filter tuples and many params by design.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

use bevy::{ecs::component::Mutable, prelude::*};

use ferrets_bevy::{
    GameSet, SimulationPlugin, ai::AiPlugin, netplay::NetworkPlugin, recording::ReplayPlugin,
    simulation::session::GameSession, tick::NominalTimestep,
};

use crate::states::GameState;

pub mod ai;
pub mod button;
mod camera;
pub mod content;
pub mod debug;
pub mod hud;
pub mod input;
pub mod lobby;
pub mod map;
pub mod menu;
pub mod minimap;
pub mod render;
mod replay;
pub mod restage;
pub mod scenario;
pub mod settings;
pub mod setup;
pub mod skirmish;
pub mod sound;
pub mod states;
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
        .init_resource::<render::Smoothing>()
        .init_resource::<debug::DebugState>()
        // Camera and content exist for every screen; the game scene is set up on
        // entering InGame once the lobby has configured the session.
        .add_systems(Startup, (camera::spawn_camera, content::register_all))
        .add_systems(Update, (view::sync_view, view::apply_view).chain())
        .add_plugins((button::plugin, screen_buttons, per_game_resets, view_choice))
        // Stated once here rather than on every reader: whatever joins
        // ReadsSightings runs after the stamp it reads.
        .configure_sets(
            Update,
            render::ReadsSightings.after(render::refresh_sightings),
        )
        // Main menu.
        .add_systems(OnEnter(GameState::Menu), menu::set_up_menu)
        .add_systems(OnExit(GameState::Menu), menu::tear_down_menu)
        .add_systems(
            Update,
            (scenario::start_scenario, replay::start_watching)
                .chain()
                .run_if(in_state(GameState::Menu)),
        )
        // Lobby.
        .add_systems(
            OnEnter(GameState::Lobby),
            (lobby::enter_lobby, lobby::set_up_lobby).chain(),
        )
        .add_systems(OnExit(GameState::Lobby), lobby::exit_lobby)
        .add_systems(
            Update,
            (
                lobby::auto_connect_client,
                lobby::host_rebind,
                lobby::poll_lobby_link,
                lobby::lobby_field_input,
                lobby::update_lobby_view,
                lobby::update_lobby_buttons,
                lobby::start_game,
            )
                .chain()
                .run_if(in_state(GameState::Lobby)),
        )
        // Game scene.
        .add_systems(
            OnEnter(GameState::InGame),
            (
                hud::set_up_hud,
                debug::set_up_debug,
                // Exactly one spawner runs: the scenario one when a scenario is
                // loaded, the symmetric demo scene otherwise. The camera frames
                // afterwards, off whichever map the spawner installed.
                setup::spawn_demo_scene.run_if(not(resource_exists::<scenario::CurrentScenario>)),
                scenario::spawn_scenario_scene.run_if(resource_exists::<scenario::CurrentScenario>),
                render::spawn_terrain_tiles,
                minimap::spawn_minimap,
                camera::frame_local_player,
                replay::start_recording,
            )
                .chain(),
        )
        .add_systems(OnExit(GameState::InGame), replay::tear_down_session)
        // Tick-synced time: bracket each fixed step to measure and scale it, and
        // snapshot positions before the simulation advances (for interpolation).
        .add_systems(
            FixedPreUpdate,
            render::record_prev.run_if(in_state(GameState::InGame)),
        )
        // Command-producing input only while the local seat commands; during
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
                input::selection_input.in_set(render::ReadsSightings),
                input::order_input.in_set(render::ReadsSightings),
                input::stop_input,
                input::stance_input,
                input::control_group_input,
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
                .run_if(input::input_live),
        )
        // The leading entity follows the selection in every game, live or
        // played back, ahead of the input it shapes and the card it fills.
        .add_systems(
            Update,
            input::track_leading
                .before(input::selection_input)
                .before(hud::update_command_card)
                .before(hud::update_help)
                .run_if(in_state(GameState::InGame)),
        )
        // The pointer power of a seat that does not command: click an entity
        // to read about it. Display-only and local, so it runs for replay
        // watching too.
        .add_systems(
            Update,
            input::inspect_input
                .in_set(render::ReadsSightings)
                .run_if(in_state(GameState::InGame).and_then(not(input::commands_live))),
        )
        // Viewing, HUD, debug, and rendering run for both live games and playback.
        .add_systems(
            Update,
            (
                camera::pan_zoom,
                // Nested to stay inside Bevy's tuple size limit.
                (
                    render::toggle_smoothing,
                    hud::update_spectator_note.after(render::ChoosesView),
                    hud::update_roster,
                ),
                hud::update_resources,
                hud::update_supply,
                hud::update_help,
                hud::update_command_card,
                // Runs after the card is (re)built, so it judges the buttons
                // the card shows this frame.
                hud::update_card_availability
                    .after(hud::update_command_card)
                    .after(input::judge_aim),
                hud::update_player_skill_cooldown,
                // Labels the card this frame shows, so a rebuilt one shows
                // its leader's cooldowns on its first frame.
                hud::update_skill_cooldowns.after(hud::update_command_card),
                hud::update_group_roster,
                (hud::show_player_controls, hud::stand_down_controls),
                hud::update_selection.in_set(render::ReadsSightings),
                hud::update_objectives,
                // Nested so the group stays inside Bevy's tuple size limit; the
                // tallies are shown with the banner, so they belong together.
                (hud::update_game_over, hud::update_final_statistics),
                hud::update_replay_note,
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
        // the minimap's systems run for playback too.
        .add_systems(
            Update,
            (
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

/// Inits the per-game resources of the demo's input, view, minimap and sound,
/// and on leaving a game resets them, drops the minimap and silences the cues.
pub fn per_game_resets(app: &mut App) {
    per_game::<input::DragStart>(app);
    per_game::<input::InputMode>(app);
    per_game::<input::Yielders>(app);
    per_game::<input::WarpClick>(app);
    per_game::<input::WarpsSent>(app);
    per_game::<input::AimHover>(app);
    per_game::<input::AimVerdict>(app);
    per_game::<input::Leading>(app);
    per_game::<input::Inspected>(app);
    per_game::<input::LastClick>(app);
    per_game::<input::LastRecall>(app);
    per_game::<render::Ghosts>(app);
    per_game::<render::FogReveal>(app);
    per_game::<render::ObserverPerspective>(app);
    per_game::<render::SkillPulses>(app);
    per_game::<render::Puffs>(app);
    per_game::<render::Relocated>(app);
    per_game::<minimap::Looking>(app);
    per_game::<sound::FiresHeard>(app);
    app.add_systems(
        OnExit(GameState::InGame),
        (minimap::reset_per_game, sound::reset_per_game),
    );
}

/// The keys that choose what the world view shows, each ahead of the pass that
/// stamps sightings by that choice, and the reset of the marks a change of
/// view forgets.
pub fn view_choice(app: &mut App) {
    app.configure_sets(
        Update,
        render::ChoosesView.before(render::refresh_sightings),
    )
    .add_systems(
        Update,
        (
            (render::toggle_fog_reveal, render::perspective_input).in_set(render::ChoosesView),
            // In the frame the view changes, before anything draws or the next
            // tick collects against it.
            render::forget_marks_on_view_change
                .after(render::ChoosesView)
                .before(render::refresh_sightings)
                .before(render::draw_puffs)
                .before(render::draw_skill_pulses),
        )
            .run_if(in_state(GameState::InGame)),
    );
}

/// The handlers of every screen's buttons, each live only on its screen.
pub fn screen_buttons(app: &mut App) {
    app.add_observer(menu::menu_buttons.run_if(in_state(GameState::Menu)))
        .add_observer(lobby::lobby_buttons.run_if(in_state(GameState::Lobby)))
        .add_observer(hud::card_input.run_if(input::input_live))
        .add_observer(hud::group_roster_input.run_if(input::input_live))
        .add_observer(hud::leave_button.run_if(in_state(GameState::InGame)));
}

/// Inits `R` and puts it back to its default on leaving a game.
fn per_game<R: Resource<Mutability = Mutable> + Default>(app: &mut App) {
    app.init_resource::<R>()
        .add_systems(OnExit(GameState::InGame), reset_to_default::<R>);
}

/// Puts `R` back to its default.
fn reset_to_default<R: Resource<Mutability = Mutable> + Default>(mut resource: ResMut<R>) {
    *resource = R::default();
}
