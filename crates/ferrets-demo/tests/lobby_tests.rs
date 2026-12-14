//! What the lobby lets a node do and shows it.

use bevy::{
    ecs::system::RunSystemOnce, prelude::*, state::app::StatesPlugin, ui::InteractionDisabled,
};

use ferrets_bevy::simulation::session::local_role::LocalRole;
use ferrets_demo::{
    button::Pushed,
    lobby::{self, LobbyButton, LobbyConfig, SlotKind},
    settings::Settings,
    states::{GameState, LobbyMode},
};

//
// ─── Addresses and ports ──────────────────────────────────────────────────────
//

#[test]
fn dial_addr_appends_default_port_when_omitted() {
    assert_eq!(lobby::dial_addr("192.168.1.7"), "192.168.1.7:4000");
    assert_eq!(
        lobby::dial_addr("gaming-laptop.local"),
        "gaming-laptop.local:4000"
    );
}

#[test]
fn dial_addr_keeps_explicit_port() {
    assert_eq!(lobby::dial_addr("192.168.1.7:5123"), "192.168.1.7:5123");
}

#[test]
fn empty_udp_port_means_ephemeral() {
    assert_eq!(lobby::parse_udp_port(""), Ok(None));
}

#[test]
fn explicit_udp_port_parses_exactly() {
    assert_eq!(lobby::parse_udp_port("4001"), Ok(Some(4001)));
}

#[test]
fn out_of_range_udp_port_is_rejected_by_value() {
    assert_eq!(
        lobby::parse_udp_port("70000"),
        Err("Invalid UDP port '70000'".to_string())
    );
}

#[test]
fn empty_tcp_port_means_default() {
    assert_eq!(lobby::parse_tcp_port(""), Ok(4000));
}

#[test]
fn explicit_tcp_port_parses_exactly() {
    assert_eq!(lobby::parse_tcp_port("5123"), Ok(5123));
}

#[test]
fn zero_tcp_port_is_rejected_by_value() {
    assert_eq!(
        lobby::parse_tcp_port("0"),
        Err("Invalid TCP port '0'".to_string())
    );
}

//
// ─── Refusals ─────────────────────────────────────────────────────────────────
//

#[test]
fn local_lobby_refuses_held_seat_and_network_settings() {
    let refused = refused_in(
        LobbyMode::Local,
        &[
            LobbyButton::Kind(0),
            LobbyButton::Claim(0),
            LobbyButton::Kind(1),
            LobbyButton::Claim(1),
            LobbyButton::Race(1),
            LobbyButton::Team(1),
            LobbyButton::Elimination,
            LobbyButton::Observe,
            LobbyButton::Start,
            LobbyButton::Mode,
            LobbyButton::AiHosting,
            LobbyButton::Conduct,
            LobbyButton::Back,
        ],
    );

    // The local human plays slot 0: its kind stays Human, and it is already
    // claimed. A local game has no network session to set.
    assert_eq!(
        refused,
        [
            true, true, false, false, false, false, false, false, false, true, true, false, false
        ]
    );
}

#[test]
fn closed_slot_refuses_race_and_team_until_reopened() {
    let mut app = lobby_app(LobbyMode::Local);
    let kind = app.world_mut().spawn(LobbyButton::Kind(1)).id();
    let race = app.world_mut().spawn(LobbyButton::Race(1)).id();
    let team = app.world_mut().spawn(LobbyButton::Team(1)).id();
    let refused = |app: &App| {
        [race, team].map(|entity| app.world().entity(entity).contains::<InteractionDisabled>())
    };

    // AI → Closed.
    app.world_mut().trigger(Pushed { entity: kind });
    app.world_mut().flush();
    refuse(&mut app);
    assert_eq!(
        app.world().resource::<LobbyConfig>().slots[1].kind,
        SlotKind::Closed
    );
    assert_eq!(refused(&app), [true, true]);

    // Closed → AI.
    app.world_mut().trigger(Pushed { entity: kind });
    app.world_mut().flush();
    refuse(&mut app);
    assert_eq!(
        app.world().resource::<LobbyConfig>().slots[1].kind,
        SlotKind::Ai
    );
    assert_eq!(refused(&app), [false, false]);
}

#[test]
fn unconnected_client_refuses_every_slot_edit_and_start() {
    let refused = refused_in(
        LobbyMode::Client,
        &[
            LobbyButton::Kind(0),
            LobbyButton::Race(0),
            LobbyButton::Team(0),
            LobbyButton::Observe,
            LobbyButton::Mode,
            LobbyButton::AiHosting,
            LobbyButton::Elimination,
            LobbyButton::Start,
            LobbyButton::Claim(1),
            LobbyButton::Back,
        ],
    );

    // No slot is its own before the host assigns one, there is no host to
    // ask for a seat, the host alone sets the session and starts the game,
    // and only a local game claims seats by hand.
    assert_eq!(
        refused,
        [true, true, true, true, true, true, true, true, true, false]
    );
}

#[test]
fn host_without_link_refuses_every_edit_and_start() {
    let refused = refused_in(
        LobbyMode::Host,
        &[
            LobbyButton::Kind(1),
            LobbyButton::Race(1),
            LobbyButton::Team(1),
            LobbyButton::Observe,
            LobbyButton::Mode,
            LobbyButton::AiHosting,
            LobbyButton::Elimination,
            LobbyButton::Start,
            LobbyButton::Claim(1),
            LobbyButton::Conduct,
            LobbyButton::Back,
        ],
    );

    // A host whose port failed to bind carries no edit to anyone, and only a
    // local game claims seats by hand.
    assert_eq!(
        refused,
        [
            true, true, true, true, true, true, true, true, true, false, false
        ]
    );
}

#[test]
fn pushing_refused_button_changes_nothing() {
    let mut app = lobby_app(LobbyMode::Local);
    let kind = app.world_mut().spawn(LobbyButton::Kind(0)).id();
    refuse(&mut app);
    assert!(app.world().entity(kind).contains::<InteractionDisabled>());

    app.world_mut().trigger(Pushed { entity: kind });
    app.world_mut().flush();

    assert_eq!(
        app.world().resource::<LobbyConfig>().slots[0].kind,
        SlotKind::Human
    );
}

#[test]
fn moving_local_seat_lifts_refusal_of_its_old_slot() {
    let mut app = lobby_app(LobbyMode::Local);
    let old = app.world_mut().spawn(LobbyButton::Kind(0)).id();
    let claim = app.world_mut().spawn(LobbyButton::Claim(1)).id();
    refuse(&mut app);
    assert!(app.world().entity(old).contains::<InteractionDisabled>());

    app.world_mut().trigger(Pushed { entity: claim });
    app.world_mut().flush();
    refuse(&mut app);

    assert_eq!(
        app.world().resource::<LobbyConfig>().local_seat,
        LocalRole::Player(1)
    );
    assert!(!app.world().entity(old).contains::<InteractionDisabled>());
}

//
// ─── Rows shown ───────────────────────────────────────────────────────────────
//

#[test]
fn unconnected_client_shows_no_race_or_team_row() {
    let shown = race_and_team_rows_shown(LobbyMode::Client);

    // No seat is its own before the host assigns one.
    assert_eq!(shown, [false, false, false, false]);
}

#[test]
fn local_lobby_shows_every_race_and_team_row_closed_one_included() {
    let shown = race_and_team_rows_shown(LobbyMode::Local);

    // Slot 1's Closed row is refused, not hidden.
    assert_eq!(shown, [true, true, true, true]);
}

#[test]
fn host_lobby_shows_every_race_and_team_row() {
    let shown = race_and_team_rows_shown(LobbyMode::Host);

    // A host edits every slot, so it is shown every row; with no link they
    // are refused, not hidden.
    assert_eq!(shown, [true, true, true, true]);
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Whether each of `buttons` is refused in a lobby of `mode` with no link,
/// after one refusal pass.
fn refused_in(mode: LobbyMode, buttons: &[LobbyButton]) -> Vec<bool> {
    let mut app = lobby_app(mode);
    let entities: Vec<Entity> = buttons
        .iter()
        .map(|&button| app.world_mut().spawn(button).id())
        .collect();

    refuse(&mut app);

    entities
        .into_iter()
        .map(|entity| app.world().entity(entity).contains::<InteractionDisabled>())
        .collect()
}

/// A lobby of `mode` with no link to a host or clients, its buttons pushed
/// through the lobby's handler.
fn lobby_app(mode: LobbyMode) -> App {
    let mut app = App::new();
    app.add_plugins(StatesPlugin);
    app.insert_state(GameState::Lobby);
    app.insert_resource(mode);
    app.insert_resource(LobbyConfig::for_mode(mode, &Settings::default()));
    app.add_observer(lobby::lobby_buttons);
    app
}

/// Runs the lobby's refusal pass.
fn refuse(app: &mut App) {
    app.world_mut()
        .run_system_once(lobby::update_lobby_buttons)
        .expect("the refusal pass runs");
}

/// Whether Race(0), Team(0), Race(1) and Team(1) show in a lobby of `mode`
/// with slot 1 closed.
fn race_and_team_rows_shown(mode: LobbyMode) -> Vec<bool> {
    let mut app = lobby_app(mode);
    app.world_mut().resource_mut::<LobbyConfig>().slots[1].kind = SlotKind::Closed;
    let buttons: Vec<Entity> = [
        LobbyButton::Race(0),
        LobbyButton::Team(0),
        LobbyButton::Race(1),
        LobbyButton::Team(1),
    ]
    .into_iter()
    .map(|button| app.world_mut().spawn((button, Node::default())).id())
    .collect();

    app.world_mut()
        .run_system_once(lobby::update_lobby_view)
        .expect("the lobby view pass runs");

    buttons
        .into_iter()
        .map(|entity| {
            app.world()
                .get::<Node>(entity)
                .expect("a lobby button node")
                .display
                != Display::None
        })
        .collect()
}
