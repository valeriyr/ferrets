//! One entity type's body on a map: what it declares, the cells it spans and
//! the plane it marks.

use ferrets_content::{
    entity_type_def::EntityTypeDef,
    location::{LocationDef, Occupancy, Outline, Solidity},
};
use ferrets_geometry::{
    cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize, location::Location, shape::Shape,
};
use ferrets_nav_grid::layer_mask::LayerMask;

use crate::{
    grid_mark::{GridMark, Plane},
    movement_model::MovementModel,
    simulation_id::SimulationId,
};

/// One entity type's body on a map of one movement model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Form {
    /// Where and how the type stands, as its content declares it.
    location: LocationDef,
    /// The cells the body spans on each axis: on a continuous map a body's
    /// circle's square, `max(1, ⌈2 × radius⌉)` cells a side, walking or not;
    /// a body with no radius, and every body on a cell map, its declared
    /// footprint.
    extent: CellSize,
    /// The plane the body marks its cells on.
    plane: Plane,
}

impl Form {
    /// `def`'s body on a map of `model`.
    ///
    /// Panics if `def` declares no location, or is a mover declaring a cells
    /// outline on a continuous map.
    pub fn of(def: &EntityTypeDef, model: MovementModel) -> Self {
        Self::checked(def, model).expect("a type read for its form stands somewhere")
    }

    /// `def`'s body on a map of `model`, or `None` for a type that stands
    /// nowhere.
    ///
    /// Panics if `def` is a mover declaring a cells outline on a continuous
    /// map.
    pub fn checked(def: &EntityTypeDef, model: MovementModel) -> Option<Self> {
        let location = def.location?;
        let extent = match (model, location.occupancy()) {
            (MovementModel::Continuous, Occupancy::Claim(Outline::Circle { .. })) => {
                location.span()
            }
            (MovementModel::Continuous, Occupancy::Claim(Outline::Cells) | Occupancy::Static) => {
                assert!(
                    !def.can_move(),
                    "entity type '{}' moves but declares a cells outline, which the continuous \
                     movement model refuses",
                    def.name
                );
                location.span()
            }
            (
                MovementModel::Cell,
                Occupancy::Claim(Outline::Cells | Outline::Circle { .. }) | Occupancy::Static,
            ) => location.size(),
        };
        Some(Self {
            location,
            extent,
            plane: Plane::of(def),
        })
    }

    /// Where and how the type stands, as its content declares it.
    #[inline]
    pub fn location_def(self) -> LocationDef {
        self.location
    }

    /// The layers the body occupies.
    #[inline]
    pub fn occupies(self) -> LayerMask {
        self.location.occupies()
    }

    /// How the body stands toward others over its cells.
    #[inline]
    pub fn solidity(self) -> Solidity {
        self.location.solidity()
    }

    /// The cells the body spans on each axis.
    #[inline]
    pub fn extent(self) -> CellSize {
        self.extent
    }

    /// The plane the body marks its cells on.
    #[inline]
    pub fn plane(self) -> Plane {
        self.plane
    }

    /// The cells the body covers anchored at `anchor`.
    #[inline]
    pub fn rect_at(self, anchor: CellPos) -> CellRect {
        CellRect::new(anchor, self.extent)
    }

    /// The shape the body standing at `at` on a map of `model` stands as: its
    /// circle on the continuous model when it declares a radius, the box of
    /// its bounds otherwise.
    pub fn shape_at(self, model: MovementModel, at: Location) -> Shape {
        match (model, self.location.occupancy()) {
            (MovementModel::Continuous, Occupancy::Claim(Outline::Circle { radius })) => {
                Shape::Circle {
                    middle: at.middle(),
                    radius,
                }
            }
            (MovementModel::Continuous, Occupancy::Claim(Outline::Cells) | Occupancy::Static)
            | (
                MovementModel::Cell,
                Occupancy::Claim(Outline::Cells | Outline::Circle { .. }) | Occupancy::Static,
            ) => Shape::Box(at.bounds()),
        }
    }

    /// What `holder`'s body anchored at `anchor` marks on the grid, or `None`
    /// for one whose solidity marks no cells.
    pub fn mark_at(self, holder: SimulationId, anchor: CellPos) -> Option<GridMark> {
        self.solidity().claims_cells().then(|| GridMark {
            holder,
            footprint: self.rect_at(anchor),
            layers: self.occupies(),
            plane: self.plane,
        })
    }

    /// Whether a body of this form marks the grid exactly as one of `other`
    /// does: the same cells on the same planes, held the same way.
    pub fn marks_as(self, other: Form) -> bool {
        self.occupies() == other.occupies()
            && self.extent() == other.extent()
            && self.plane() == other.plane()
            && self.solidity() == other.solidity()
    }
}
