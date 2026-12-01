//! Content-defined movement: what makes a type a mover, and how its body
//! meets other bodies.

use crate::{quantity::Quantity, relation::Relations};

/// How high a mover's body ranks among the bodies it meets: of two bodies both
/// standing their ground or neither, the higher precedence displaces the lower
/// when it jostles it, and is then never displaced by it. A body standing its
/// ground gives way to none that is not, whatever their precedences, but to a
/// body that never walks, is rising or is changing form on ground it reserved;
/// such a body gives way to nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precedence {
    /// Ranked by a number: the higher above the lower.
    Level(Quantity),
    /// Above every number.
    Absolute,
}

/// Content-defined movement properties for an entity type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MovementDef {
    /// How high the body ranks among the bodies it meets.
    precedence: Precedence,
    /// Whose bodies the body may move at all, by their owners' relation to
    /// its own.
    jostles: Relations,
}

impl MovementDef {
    /// Creates a new `MovementDef` with the given data.
    #[inline]
    pub fn new(precedence: Precedence, jostles: Relations) -> Self {
        Self {
            precedence,
            jostles,
        }
    }

    /// Returns how high the body ranks among the bodies it meets.
    #[inline]
    pub fn precedence(&self) -> Precedence {
        self.precedence
    }

    /// Returns whose bodies the body may move at all, by their owners'
    /// relation to its own.
    #[inline]
    pub fn jostles(&self) -> Relations {
        self.jostles
    }
}
