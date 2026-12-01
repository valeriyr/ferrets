//! How bodies mark the navigation grid.

use ferrets_content::{
    entity_type_def::EntityTypeDef,
    location::{Occupancy, Outline},
};
use ferrets_geometry::cell_rect::CellRect;
use ferrets_nav_grid::layer_mask::LayerMask;

use crate::simulation_id::SimulationId;

/// What a body marks on the navigation grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridMark {
    /// The body whose mark it is: the holder of its claims.
    pub holder: SimulationId,
    /// The cells it covers.
    pub footprint: CellRect,
    /// The layers it marks on them.
    pub layers: LayerMask,
    /// The plane it marks them on.
    pub plane: Plane,
}

/// A plane of the navigation grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    /// A standing footprint on the static plane — what long-range planning
    /// sees. Placing or clearing one dirties the hierarchy.
    Static,
    /// A body's claim — honored by movement, invisible to the hierarchy.
    Claim,
}

impl Plane {
    /// The plane an entity of this definition occupies, as its location
    /// says.
    ///
    /// Panics if `def` declares no location.
    pub fn of(def: &EntityTypeDef) -> Self {
        match def
            .location
            .expect("validated content stands somewhere")
            .occupancy()
        {
            Occupancy::Claim(Outline::Cells | Outline::Circle { .. }) => Plane::Claim,
            Occupancy::Static => Plane::Static,
        }
    }
}
