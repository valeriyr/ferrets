#![allow(dead_code)]

pub mod announced;
mod commands;
pub mod conclave;
pub mod elves;
mod events;
mod geometry;
pub mod human;
mod lookups;
pub mod orc;
mod orders;
mod reads;
mod resources;
mod running;
mod setup;
pub mod shared;
pub mod swarm;
pub mod terran;
mod timing;
pub mod undead;

#[allow(unused_imports)]
pub use self::{
    commands::*, events::*, geometry::*, lookups::*, orders::*, reads::*, resources::*, running::*,
    setup::*, timing::*,
};

/// Seeks `app`'s session to `tick - 1` and asserts `read` equals `before`,
/// then to `tick` and asserts it equals `after`, each failure naming its tick.
macro_rules! pin {
    ($app:ident, $tick:expr, $read:expr, $before:expr => $after:expr) => {{
        let tick = $tick;
        $crate::utils::run_until(&mut $app, tick - 1);
        assert_eq!($read, $before, "at tick {}", tick - 1);
        $crate::utils::run_until(&mut $app, tick);
        assert_eq!($read, $after, "at tick {tick}");
    }};
}
#[allow(unused_imports)]
pub(crate) use pin;
