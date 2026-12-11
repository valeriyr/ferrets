//! Sending commands and running the session.

use std::ops::Range;

use bevy::prelude::App;

use ferrets_bevy::{
    simulation::{
        command::PlayerCommand,
        input::{self, InputFrames, PlayerFrame},
        session::{GameSession, player_id::PlayerId},
    },
    tick::{Seek, Step},
};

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

/// Runs until a command sent next is executed on `tick`.
pub fn run_until_can_send_for(app: &mut App, tick: u32) {
    run_until(app, tick - TICKS_TO_LAND);
}

/// The session tick by which a command sent now has landed.
pub fn landing_tick(app: &App) -> u32 {
    tick(app) + TICKS_TO_LAND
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

/// Ticks run from sending a command through the tick it lands on: it is
/// scheduled `SYNC_LATENCY` ticks past the current one, and that tick runs too.
const TICKS_TO_LAND: u32 = input::SYNC_LATENCY + 1;

//
// ─── Helpers ─────────────────────────────────────────────────────────────────
//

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
