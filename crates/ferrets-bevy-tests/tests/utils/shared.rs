//! The content numbers every race shares that the suites rely on.

//
// ─── Dying and lifetimes ──────────────────────────────────────────────────────
//

/// Ticks a body that falls (every ground living unit) lies dying.
pub const FALLS_DYING_TICKS: u32 = 2;

//
// ─── Buffs ────────────────────────────────────────────────────────────────────
//

/// Ticks the frenzy buff lasts.
pub const FRENZY_TICKS: u32 = 100;

/// Ticks the war drums player buff lasts.
pub const WAR_DRUMS_TICKS: u32 = 100;

//
// ─── Skills ───────────────────────────────────────────────────────────────────
//

/// Ticks the war drums skill cools down for after a cast.
pub const WAR_DRUMS_COOLDOWN_TICKS: u32 = 300;

//
// ─── Work ─────────────────────────────────────────────────────────────────────
//

/// Ticks every worker (the prelude's `worker`) takes to gather one load of
/// gold or of wood.
pub const WORKER_GATHER_TICKS: u32 = 20;

/// Stalled ticks every worker (the prelude's `worker`) holds a repair it
/// cannot pay for before giving it up.
pub const WORKER_REPAIR_PATIENCE_TICKS: u32 = 200;
