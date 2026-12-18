//! The human content numbers the suites rely on.

//
// ─── Training ─────────────────────────────────────────────────────────────────
//

/// Ticks an archer takes to train.
pub const ARCHER_TICKS: u32 = 60;

/// Ticks a mortar takes to train.
pub const MORTAR_TICKS: u32 = 90;

/// Ticks a peasant takes to train.
pub const PEASANT_TICKS: u32 = 40;

//
// ─── Research ─────────────────────────────────────────────────────────────────
//

/// Ticks the iron weapons research takes.
pub const IRON_WEAPONS_TICKS: u32 = 200;

/// Ticks the vitality drill research takes.
pub const VITALITY_DRILL_TICKS: u32 = 160;

//
// ─── Rising ───────────────────────────────────────────────────────────────────
//

/// Ticks a blacksmith takes to rise.
pub const BLACKSMITH_RISE_TICKS: u32 = 100;

/// Ticks a farm takes to rise.
pub const FARM_RISE_TICKS: u32 = 60;

/// Ticks a training camp takes to rise.
pub const TRAINING_CAMP_RISE_TICKS: u32 = 120;

//
// ─── Attacks ──────────────────────────────────────────────────────────────────
//

/// Ticks in one of an archer's attack cycles.
pub const ARCHER_ATTACK_PERIOD: u32 = 7;

/// The tick within an archer's attack cycle its arrow is loosed on.
pub const ARCHER_DAMAGE_POINT: u32 = 3;

/// Ticks in one of a mortar's attack cycles.
pub const MORTAR_ATTACK_PERIOD: u32 = 20;

/// The tick within a mortar's attack cycle its shell is fired on.
pub const MORTAR_DAMAGE_POINT: u32 = 8;
