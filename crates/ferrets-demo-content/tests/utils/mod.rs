#![allow(dead_code)]

use ferrets_bevy::{geometry::projection::Projection, simulation::movement_model::MovementModel};

/// Both projections, each with a different movement model.
pub const RULES: [(Projection, MovementModel); 2] = [
    (Projection::Isometric, MovementModel::Cell),
    (Projection::Orthogonal, MovementModel::Continuous),
];
