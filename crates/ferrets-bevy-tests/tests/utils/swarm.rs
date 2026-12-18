//! The swarm content numbers the suites rely on.

//
// ─── Rising ───────────────────────────────────────────────────────────────────
//

/// Ticks a burrow takes to rise.
pub const BURROW_RISE_TICKS: u32 = 60;

//
// ─── Dying and lifetimes ──────────────────────────────────────────────────────
//

/// Ticks a hatchling stands for before its time runs out.
pub const HATCHLING_LIFETIME_TICKS: u32 = 400;

//
// ─── Skills ───────────────────────────────────────────────────────────────────
//

/// Ticks raise burrow cools down for after a cast.
pub const RAISE_BURROW_COOLDOWN_TICKS: u32 = 280;

/// The tick within raise burrow's cast it lands on.
pub const RAISE_BURROW_POINT_TICKS: u32 = 40;
