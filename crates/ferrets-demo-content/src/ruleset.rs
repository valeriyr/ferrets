//! The rules every demo game is played under.

use ferrets_bevy::simulation::ruleset::{RemainsLimit, Ruleset};

/// The rules the demo's games run under.
pub fn demo() -> Ruleset {
    Ruleset::new(RemainsLimit::AtMost(200))
}
