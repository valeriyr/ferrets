//! The debug overlay's colors for the bodies contact meets.

use ferrets_bevy::{
    math::FixedU64,
    physics::body::{Bearing, Precedence, State},
};
use ferrets_demo::debug;

//
// ─── Rank colors ──────────────────────────────────────────────────────────────
//

#[test]
fn body_is_drawn_by_its_rank_free_one_above_default_precedence_apart() {
    // At the demo's default precedence an idle body draws free; a working one
    // five above it, as the boss, draws above; the same boss standing its
    // ground draws planted, whatever its precedence; a fixed body draws fixed.
    let at = |state, level: u32| Bearing::Movable {
        state,
        weight: FixedU64::ONE,
        precedence: Precedence::Level(FixedU64::from_num(level)),
    };
    let default = ferrets_demo_content::DEFAULT_PRECEDENCE;

    assert_eq!(
        debug::rank_color(at(State::Idle, default)),
        debug::FREE_BODY
    );
    assert_eq!(
        debug::rank_color(at(State::Working, default + 5)),
        debug::ABOVE_BODY
    );
    assert_eq!(
        debug::rank_color(at(State::Planted, default + 5)),
        debug::PLANTED_BODY
    );
    assert_eq!(debug::rank_color(Bearing::Fixed), debug::FIXED_BODY);
}
