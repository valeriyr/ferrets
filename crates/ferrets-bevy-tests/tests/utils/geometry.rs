//! Points on the map as the suites write them.

use ferrets_bevy::math::{FixedU64, fixed_uvec2::FixedUVec2};

/// The point at `(x, y)`, each a fixed-point literal.
pub fn point(x: &str, y: &str) -> FixedUVec2 {
    FixedUVec2::new(FixedU64::lit(x), FixedU64::lit(y))
}
