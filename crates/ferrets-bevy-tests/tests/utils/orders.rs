//! Orders as a body holds them, for comparing with its queue.

use ferrets_bevy::{
    geometry::cell_pos::CellPos,
    math::fixed_uvec2::FixedUVec2,
    simulation::order::{MoveGoal, Order},
};

/// The order `move_to(x, y, _)` queues: a walk to the middle of cell
/// `(x, y)`.
pub fn move_order(x: u32, y: u32) -> Order {
    Order::Move {
        goal: MoveGoal::Position(CellPos::new(x, y).middle()),
    }
}

/// A walk to the exact point `to`, the kind the engine queues for a body
/// itself (a flight from a threat, a step off a footprint).
pub fn move_order_to(to: FixedUVec2) -> Order {
    Order::Move {
        goal: MoveGoal::Position(to),
    }
}
