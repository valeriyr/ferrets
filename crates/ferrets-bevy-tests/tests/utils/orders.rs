//! Orders as a body holds them, for comparing with its queue.

use ferrets_bevy::{
    content::{research::ResearchId, skills::SkillId},
    geometry::{cell_pos::CellPos, cell_rect::CellRect},
    math::fixed_uvec2::FixedUVec2,
    simulation::{
        command::SkillTarget,
        order::{AttackTarget, BuildTask, MoveGoal, Order},
        simulation_id::SimulationId,
    },
};

/// The order `attack_cell(x, y, _)` queues: an attack on the ground of cell
/// `(x, y)` with no leash.
pub fn attack_cell_order(x: u32, y: u32) -> Order {
    Order::Attack {
        target: AttackTarget::Cell(CellPos::new(x, y)),
        leash: None,
    }
}

/// The order `attack(target, _)` queues: an attack on `target` with no leash.
pub fn attack_order(target: SimulationId) -> Order {
    Order::Attack {
        target: AttackTarget::Entity(target),
        leash: None,
    }
}

/// The order `send_to(_, target)` queues on a transport: boarding `target`.
pub fn board_order(target: SimulationId) -> Order {
    Order::Board { target }
}

/// The order `send_to(_, site)` queues on a worker: joining the build of
/// `site`.
pub fn build_join_order(site: SimulationId) -> Order {
    Order::Build {
        task: BuildTask::join(site),
    }
}

/// The order a worked cast of `skill` aimed at `target` queues.
pub fn cast_on_order(skill: SkillId, target: SimulationId) -> Order {
    Order::Cast {
        skill,
        target: Some(SkillTarget::Entity(target)),
    }
}

/// The order a worked cast of `skill` with no target queues.
pub fn cast_order(skill: SkillId) -> Order {
    Order::Cast {
        skill,
        target: None,
    }
}

/// The order `follow(target, _)` queues: following `target`.
pub fn follow_order(target: SimulationId) -> Order {
    Order::Follow { target }
}

/// The order `guard(target, _)` queues: guarding `target`.
pub fn guard_order(target: SimulationId) -> Order {
    Order::Guard { target }
}

/// The order `harvest(target, _)` queues: harvesting `target`.
pub fn harvest_order(target: SimulationId) -> Order {
    Order::Harvest { target }
}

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

/// The walk the engine queues ahead of an order on a far target: up to
/// `range` cells of `rect`.
pub fn move_within_order(rect: CellRect, range: u32) -> Order {
    Order::Move {
        goal: MoveGoal::Within { rect, range },
    }
}

/// The order `repair(target, _)` queues: mending `target`.
pub fn repair_order(target: SimulationId) -> Order {
    Order::Repair { target }
}

/// The order `research(_, research)` queues: working on the topic `research`.
pub fn research_order(research: ResearchId) -> Order {
    Order::Research { research }
}
