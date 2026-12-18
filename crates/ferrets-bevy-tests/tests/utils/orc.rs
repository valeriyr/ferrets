//! The orc content numbers the suites rely on.

//
// ─── Training ─────────────────────────────────────────────────────────────────
//

/// Ticks a shaman takes to train.
pub const SHAMAN_TICKS: u32 = 80;

//
// ─── Research ─────────────────────────────────────────────────────────────────
//

/// Ticks the frenzy ritual research takes.
pub const FRENZY_RITUAL_TICKS: u32 = 240;

//
// ─── Changes of form ──────────────────────────────────────────────────────────
//

/// Ticks a watch tower takes to upgrade into a guard tower.
pub const GUARD_TOWER_UPGRADE_TICKS: u32 = 60;

//
// ─── Attacks ──────────────────────────────────────────────────────────────────
//

/// Ticks in one of a grunt's attack cycles under the frenzy ritual's quarter:
/// 6 × (1 − 0.25) = 4.5, rounded up to 5.
pub const FRENZIED_GRUNT_ATTACK_PERIOD: u32 = 5;

/// Ticks in one of a grunt's attack cycles.
pub const GRUNT_ATTACK_PERIOD: u32 = 6;

/// The tick within a grunt's attack cycle its blow lands on.
pub const GRUNT_DAMAGE_POINT: u32 = 3;

/// The tick within a guard tower's attack cycle its arrow is loosed on.
pub const GUARD_TOWER_DAMAGE_POINT: u32 = 5;

//
// ─── Dying and lifetimes ──────────────────────────────────────────────────────
//

/// Ticks a pig farm lies dying after it falls.
pub const PIG_FARM_DYING_TICKS: u32 = 2;

//
// ─── Skills ───────────────────────────────────────────────────────────────────
//

/// Ticks blood rite cools down for after a cast.
pub const BLOOD_RITE_COOLDOWN_TICKS: u32 = 160;

/// Ticks second wind cools down for after a cast.
pub const SECOND_WIND_COOLDOWN_TICKS: u32 = 120;

/// Ticks withering cools down for after a cast.
pub const WITHERING_COOLDOWN_TICKS: u32 = 200;
