//! Orders as a body holds them, for comparing with its queue.

use ferrets_bevy::{
    geometry::cell_pos::CellPos,
    simulation::order::{MoveGoal, Order},
};

/// The order `move_to(x, y, _)` queues: a walk to the middle of cell
/// `(x, y)`.
pub fn move_order(x: u32, y: u32) -> Order {
    Order::Move {
        goal: MoveGoal::Position(CellPos::new(x, y).middle()),
    }
}
