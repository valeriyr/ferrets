#![allow(dead_code)]

mod commands;
pub mod human;
mod lookups;
pub mod orc;
mod orders;
mod reads;
mod running;
mod setup;
pub mod shared;
pub mod swarm;
pub mod terran;
mod timing;
pub mod undead;

#[allow(unused_imports)]
pub use self::{commands::*, lookups::*, orders::*, reads::*, running::*, setup::*, timing::*};

/// The demo's two stockpile currencies, gold then wood.
pub const GOLD_AND_WOOD: [&str; 2] = ["gold", "wood"];

/// Seeks `app`'s session to `tick - 1` and asserts `read` equals `before`,
/// then to `tick` and asserts it equals `after`, each failure naming its tick
/// and the optional `message`.
macro_rules! pin {
    ($app:ident, $tick:expr, $read:expr, $before:expr => $after:expr) => {
        $crate::utils::pin!($app, $tick, $read, $before => $after, "")
    };
    ($app:ident, $tick:expr, $read:expr, $before:expr => $after:expr, $($message:tt)+) => {{
        let tick = $tick;
        $crate::utils::run_until(&mut $app, tick - 1);
        assert_eq!($read, $before, "at tick {}: {}", tick - 1, format!($($message)+));
        $crate::utils::run_until(&mut $app, tick);
        assert_eq!($read, $after, "at tick {tick}: {}", format!($($message)+));
    }};
}
#[allow(unused_imports)]
pub(crate) use pin;
