//! Local player commands buffered between `Update` and `FixedUpdate`.
//!
//! Push commands from any `Update` system (keyboard, mouse). The
//! [`flush_input`] system drains them into `InputFrames` in the tick's Commit
//! phase.

use bevy::prelude::*;

use ferrets_simulation::{
    command::PlayerCommand,
    input::{self, InputFrames, PlayerFrame},
    session::GameSession,
};

/// The local player's commands waiting for the next frame.
#[derive(Resource, Default)]
pub struct PendingInput {
    /// The commands pushed since the last flush, in push order.
    commands: Vec<PlayerCommand>,
}

impl PendingInput {
    pub fn push(&mut self, command: PlayerCommand) {
        self.commands.push(command);
    }

    /// The commands queued for the next frame, in the order they were pushed.
    pub fn queued(&self) -> &[PlayerCommand] {
        &self.commands
    }
}

/// The local player's frame source: drains the pending commands into the
/// local player's frame for the tick `SYNC_LATENCY` ahead and records it in
/// the input queue. An empty command list is still a frame: the local player
/// did nothing that tick.
///
/// Commits at most one frame per target tick: while that frame is already in
/// the queue (the session blocked, its tick frozen), new commands stay in
/// [`PendingInput`] until the tick advances.
///
/// Without a live local player (an observer's node, or a player eliminated or
/// dropped) it commits no frame and clears the pending commands.
///
/// Writes only the input queue; it never touches the network.
pub fn flush_input(
    mut pending: ResMut<PendingInput>,
    mut frames: ResMut<InputFrames>,
    session: Res<GameSession>,
) {
    let player = match session.local_player() {
        Some(player) if session.is_player_live(player) => player,
        Some(_) | None => {
            pending.commands.clear();
            return;
        }
    };
    let target = session.tick() + input::SYNC_LATENCY;
    if frames.has_frame(player, target) {
        return;
    }
    let commands: Vec<PlayerCommand> = pending.commands.drain(..).collect();
    frames.push_frame(PlayerFrame {
        player,
        tick: target,
        commands,
    });
}
