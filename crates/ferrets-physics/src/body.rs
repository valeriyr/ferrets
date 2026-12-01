//! A body's physical presence: a circle over the cell grid.

use ferrets_geometry::{cell_pos::CellPos, cell_rect::CellRect, location::Location, shape::Shape};
use ferrets_math::{FixedI64, FixedU64, fixed_vec2::FixedVec2};
use ferrets_nav_grid::mover_shape::MoverShape;

/// How contact may displace a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bearing {
    /// Displaced by nothing.
    Fixed,
    /// Displaced as its state, precedence and weight say.
    Movable {
        /// What it is doing.
        state: State,
        /// How strongly it resists a body of its rank and precedence it
        /// meets: only the ratio between two weights matters, never the
        /// scale.
        weight: FixedU64,
        /// How high it ranks among the movable bodies it meets.
        precedence: Precedence,
    },
}

/// What a movable body is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Walking, the way its walk heads.
    Walking(Heading),
    /// At rest, keeping the idle spacing.
    Idle,
    /// Displaced as an idle body is, keeping no spacing.
    Inert,
    /// At work in place.
    Working,
    /// Holding its place.
    Planted,
}

/// How high a movable body ranks among the movable bodies it meets, lowest
/// first: of two bodies both planted or neither, the higher precedence
/// displaces the lower when it may displace it, and is never displaced by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Precedence {
    /// Ranked by a number: the higher above the lower.
    Level(FixedU64),
    /// Above every number.
    Absolute,
}

/// The way a walking body's walk heads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heading {
    /// The offset toward where the walk aims.
    Toward(FixedVec2),
    /// The walk aims nowhere: no plan yet, or its aim is where it stands.
    Unaimed,
}

impl Heading {
    /// The heading toward a point at `offset` from the walker: nowhere for a
    /// zero offset.
    pub fn toward(offset: FixedVec2) -> Self {
        if offset == FixedVec2::ZERO {
            Heading::Unaimed
        } else {
            Heading::Toward(offset)
        }
    }
}

/// How far contact may displace a body by its state alone, lowest rank
/// first: a planted or fixed body above every other whatever their
/// precedence, and below them a working body above a free one of its
/// precedence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// Displaced as its precedence, meeting and weight say.
    Free,
    /// Displaced by nothing but a body of higher precedence that may
    /// displace it, another working one of its precedence, a planted or a
    /// fixed body.
    Working,
    /// Displaced by nothing but a planted body of higher precedence that may
    /// displace it, another planted one of its precedence, or a fixed body.
    Planted,
    /// Displaced by nothing.
    Fixed,
}

impl Bearing {
    /// The rank its state gives a body of this bearing.
    pub fn rank(self) -> Rank {
        match self {
            Bearing::Fixed => Rank::Fixed,
            Bearing::Movable { state, .. } => match state {
                State::Walking(_) | State::Idle | State::Inert => Rank::Free,
                State::Working => Rank::Working,
                State::Planted => Rank::Planted,
            },
        }
    }

    /// The way a walking body's walk heads; `None` for a body not walking.
    pub fn heading(self) -> Option<Heading> {
        match self {
            Bearing::Movable {
                state: State::Walking(heading),
                ..
            } => Some(heading),
            Bearing::Movable {
                state: State::Idle | State::Inert | State::Working | State::Planted,
                ..
            }
            | Bearing::Fixed => None,
        }
    }

    /// What a movable body of this bearing weighs.
    ///
    /// Panics for a fixed body, which nothing weighs against.
    pub fn weight(self) -> FixedU64 {
        match self {
            Bearing::Movable { weight, .. } => weight,
            Bearing::Fixed => panic!("a fixed body has no weight"),
        }
    }

    /// Whether a body of this bearing walks.
    pub fn walks(self) -> bool {
        match self {
            Bearing::Movable {
                state: State::Walking(_),
                ..
            } => true,
            Bearing::Movable {
                state: State::Idle | State::Inert | State::Working | State::Planted,
                ..
            }
            | Bearing::Fixed => false,
        }
    }

    /// Whether a body of this bearing is at rest, keeping the idle spacing.
    pub fn idle(self) -> bool {
        match self {
            Bearing::Movable {
                state: State::Idle, ..
            } => true,
            Bearing::Movable {
                state: State::Walking(_) | State::Inert | State::Working | State::Planted,
                ..
            }
            | Bearing::Fixed => false,
        }
    }

    /// Whether a body of this bearing is displaced as one at rest: idle, or
    /// inert.
    pub(crate) fn rests(self) -> bool {
        match self {
            Bearing::Movable {
                state: State::Idle | State::Inert,
                ..
            } => true,
            Bearing::Movable {
                state: State::Walking(_) | State::Working | State::Planted,
                ..
            }
            | Bearing::Fixed => false,
        }
    }

    /// Whether a body of this bearing walks toward the offset `(dx, dy)`: its
    /// heading has a component along it, pressing toward whatever stands
    /// there.
    pub(crate) fn presses_toward(self, dx: FixedI64, dy: FixedI64) -> bool {
        match self.heading() {
            Some(Heading::Toward(heading)) => heading.x * dx + heading.y * dy > FixedI64::ZERO,
            Some(Heading::Unaimed) | None => false,
        }
    }
}

/// One body in contact: a circle around its position — where it is rendered —
/// with a radius in cells.
#[derive(Debug, Clone, Copy)]
pub struct Body {
    /// The body's place: its middle, in cells with sub-cell precision, is
    /// the circle's center, and its size the footprint it moves as.
    pub location: Location,
    /// The circle's radius, in cells.
    pub radius: FixedU64,
    /// The shape it moves as on the grid: the terrain it may cover, the
    /// layers it occupies — bodies on disjoint layers pass through each
    /// other — and how it crosses cliffs.
    pub mover: MoverShape,
    /// How contact may displace it.
    pub bearing: Bearing,
}

impl Body {
    /// The body's circle: its radius around its middle.
    pub fn shape(&self) -> Shape {
        Shape::Circle {
            middle: self.location.middle(),
            radius: self.radius,
        }
    }
}

/// The whole cells a body at `location` stands on for a reach measure: the
/// hull of its footprint ([`Location::footprint`]) and the footprint its
/// bounds' low corner floors into.
///
/// Both, because a body lying across a cell boundary is standing on the cells
/// either side of it and neither quantization alone says so. A body a little
/// past a footprint's corner floors one cell short on one axis while rounding
/// one cell long on the other, so each single cell reads it as out of reach of
/// what it is plainly standing beside — and the hull, whose gap on an axis is
/// the nearer of the two, does not. A body lined up on its cells floors and
/// rounds to the same cell, so this is exactly its footprint; one part way
/// across a boundary — a continuous mover anywhere, a cell mover mid-crossing —
/// stands on both.
pub fn standing_rect(location: Location) -> CellRect {
    let floored = CellPos::from(location.bounds().min());
    location
        .footprint()
        .union(CellRect::new(floored, location.size()))
}
