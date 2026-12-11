//! Ticks counted from content durations.

use std::iter;

/// The session tick a job of `ticks` started on the tick `landed` is done on:
/// the landing tick counts as its first.
pub fn done_at(landed: u32, ticks: u32) -> u32 {
    landed + ticks - 1
}

/// The session tick a site founded on the tick `founded` has risen on, its
/// builder standing beside it: it rises from the tick after founding.
pub fn risen_at(founded: u32, rise_ticks: u32) -> u32 {
    done_at(founded + 1, rise_ticks)
}

/// The session ticks `count` jobs of `ticks` each, queued together on the tick
/// `landed`, are done on: each starts the tick after the one before it is done.
pub fn queue_done_at(landed: u32, ticks: u32, count: usize) -> Vec<u32> {
    iter::successors(Some(done_at(landed, ticks)), |&done| {
        Some(done_at(done + 1, ticks))
    })
    .take(count)
    .collect()
}
