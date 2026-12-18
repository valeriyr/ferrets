//! The undead content numbers the suites rely on.

//
// ─── Research ─────────────────────────────────────────────────────────────────
//

/// Ticks the skeletal longevity research takes.
pub const SKELETAL_LONGEVITY_TICKS: u32 = 200;

//
// ─── Attacks ──────────────────────────────────────────────────────────────────
//

/// The tick within a skeleton's attack cycle its blow lands on.
pub const SKELETON_DAMAGE_POINT: u32 = 6;

//
// ─── Dying and lifetimes ──────────────────────────────────────────────────────
//

/// Ticks skeletal longevity adds to every timed life of its player.
pub const SKELETAL_LONGEVITY_LIFETIME_TICKS: u32 = 300;

/// Ticks a skeleton stands for before its time runs out.
pub const SKELETON_LIFETIME_TICKS: u32 = 900;

//
// ─── Skills ───────────────────────────────────────────────────────────────────
//

/// Ticks grave gate cools down for after a cast.
pub const GRAVE_GATE_COOLDOWN_TICKS: u32 = 600;

/// The tick within grave gate's cast it lands on.
pub const GRAVE_GATE_POINT_TICKS: u32 = 100;

/// Ticks homeward cools down for after a cast.
pub const HOMEWARD_COOLDOWN_TICKS: u32 = 900;

/// Ticks homeward holds its caster.
pub const HOMEWARD_PERIOD_TICKS: u32 = 60;

/// Ticks raise dead cools down for after a cast.
pub const RAISE_DEAD_COOLDOWN_TICKS: u32 = 160;

/// Ticks raise dead holds its caster.
pub const RAISE_DEAD_PERIOD_TICKS: u32 = 45;

/// The tick within raise dead's cast it lands on.
pub const RAISE_DEAD_POINT_TICKS: u32 = 30;
