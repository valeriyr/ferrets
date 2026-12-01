//! The rules of one pair of bodies in contact.

use std::cmp::Ordering;

use ferrets_math::{FixedI64, FixedU64, fixed_vec2::FixedVec2};

use crate::{
    body::{Bearing, Body, Heading, Rank},
    motion,
};

/// The gap two idle bodies keep between their circles, in cells.
const IDLE_SPACING: FixedI64 = FixedI64::lit("0.25");

/// The farthest one pass drifts two idle bodies apart, together, toward
/// [`IDLE_SPACING`].
pub(crate) const IDLE_DRIFT: FixedI64 = FixedI64::lit("0.25");

/// How far short of [`IDLE_SPACING`] two idle bodies may stand and still
/// count as spaced.
pub(crate) const IDLE_SLACK: FixedI64 = FixedI64::lit("0.015625");

/// The sine of the widest angle off a walker's heading at which a body it
/// presses is nudged aside: 30°.
const ASIDE_SINE: FixedI64 = FixedI64::lit("0.5");

/// How much harder a body pressing into a contact is to displace than the same
/// body at rest — the momentum a walker carries into whatever it meets. A body
/// needs more than this much of a weight advantage to hold its ground against
/// one walking into it; past it the walker is the one carried off.
const PRESS_STIFFENING: FixedI64 = FixedI64::const_from_int(3);

/// Which of two bodies in contact may displace the other, seen from the
/// first of the pair, as it reads between two bodies that stand alike (see
/// [`standing`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meeting {
    /// Each may displace the other: they shove each other by weight, and two
    /// idle ones keep the idle spacing.
    Both,
    /// Neither may displace the other: an idle or inert body is a wall to a
    /// walker, which takes the whole separation; two walkers, two idle or
    /// inert bodies, or two of one rank above them halve it. No spacing.
    Neither,
    /// The first may displace the second, which takes the whole separation
    /// whatever the weights; the second is a wall to the first. No spacing.
    Jostles,
    /// The second may displace the first, as [`Meeting::Jostles`] the other
    /// way around.
    JostledBy,
}

impl Meeting {
    /// The same meeting seen from the second of the pair.
    pub fn mirrored(self) -> Self {
        match self {
            Meeting::Both => Meeting::Both,
            Meeting::Neither => Meeting::Neither,
            Meeting::Jostles => Meeting::JostledBy,
            Meeting::JostledBy => Meeting::Jostles,
        }
    }
}

/// How one body in contact stands against another, seen from the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The first displaces the second whatever their weights, and is never
    /// displaced by it.
    Above,
    /// The second displaces the first, as [`Standing::Above`] the other way
    /// around.
    Below,
    /// Neither stands above the other; they meet as the meeting says.
    Alike(Meeting),
}

/// How a body of bearing `first` stands against one of bearing `second` it
/// meets as `meeting` says: a fixed body, or a planted one against one not
/// planted, by rank whatever the precedences; two bodies both planted, or
/// neither planted nor fixed, by precedence — the higher above the lower
/// where the meeting lets it displace the lower, else neither displacing the
/// other — then by rank, a working body above a free one.
pub fn standing(first: Bearing, second: Bearing, meeting: Meeting) -> Standing {
    let by_rank = |meeting: Meeting| match first.rank().cmp(&second.rank()) {
        Ordering::Greater => Standing::Above,
        Ordering::Less => Standing::Below,
        Ordering::Equal => Standing::Alike(meeting),
    };
    match (first, second) {
        (
            Bearing::Movable {
                precedence: ours, ..
            },
            Bearing::Movable {
                precedence: theirs, ..
            },
        ) => match (first.rank(), second.rank()) {
            (Rank::Free | Rank::Working, Rank::Free | Rank::Working)
            | (Rank::Planted, Rank::Planted) => match (ours.cmp(&theirs), meeting) {
                (
                    Ordering::Equal,
                    Meeting::Both | Meeting::Neither | Meeting::Jostles | Meeting::JostledBy,
                ) => by_rank(meeting),
                (Ordering::Greater, Meeting::Both | Meeting::Jostles) => Standing::Above,
                (Ordering::Less, Meeting::Both | Meeting::JostledBy) => Standing::Below,
                (Ordering::Greater, Meeting::Neither | Meeting::JostledBy)
                | (Ordering::Less, Meeting::Neither | Meeting::Jostles) => {
                    by_rank(Meeting::Neither)
                }
            },
            (Rank::Planted, Rank::Free | Rank::Working)
            | (Rank::Free | Rank::Working, Rank::Planted) => by_rank(meeting),
            (Rank::Fixed, Rank::Free | Rank::Working | Rank::Planted | Rank::Fixed)
            | (Rank::Free | Rank::Working | Rank::Planted, Rank::Fixed) => {
                unreachable!("a movable body is never fixed")
            }
        },
        (Bearing::Fixed, Bearing::Fixed | Bearing::Movable { .. })
        | (Bearing::Movable { .. }, Bearing::Fixed) => by_rank(meeting),
    }
}

/// Whether a body of bearing `body` gives way to one of bearing `to` they
/// meet as `meeting` says, seen from `body`: it stands below (see
/// [`standing`]); or they stand alike below fixed and `to` may displace it,
/// or neither may displace the other and it walks.
pub fn gives_way(body: Bearing, to: Bearing, meeting: Meeting) -> bool {
    match standing(body, to, meeting) {
        Standing::Below => true,
        Standing::Above => false,
        Standing::Alike(meeting) => match (body.rank(), meeting) {
            (
                Rank::Fixed,
                Meeting::Both | Meeting::Neither | Meeting::Jostles | Meeting::JostledBy,
            ) => false,
            (Rank::Free | Rank::Working | Rank::Planted, Meeting::Both | Meeting::JostledBy) => {
                true
            }
            (Rank::Free | Rank::Working | Rank::Planted, Meeting::Jostles) => false,
            (Rank::Free | Rank::Working | Rank::Planted, Meeting::Neither) => body.walks(),
        },
    }
}

/// The gap `first` and `second` keep between their circles: the idle
/// spacing between two idle bodies that may displace each other, none
/// otherwise.
pub(crate) fn spacing(meeting: Meeting, first: &Body, second: &Body) -> FixedI64 {
    match (meeting, first.bearing.idle(), second.bearing.idle()) {
        (Meeting::Both, true, true) => IDLE_SPACING,
        (Meeting::Both, _, _)
        | (Meeting::Neither | Meeting::Jostles | Meeting::JostledBy, _, _) => FixedI64::ZERO,
    }
}

/// The shares of `total` that `first` and `second` take, `(dx, dy)` the
/// offset from `first` to `second`: the body standing below takes the whole
/// (see [`standing`]); two fixed bodies take nothing; two standing alike
/// part as their meeting says, seen from `first` — the one displaced takes the
/// whole when only one may be; when both may, by weight, a body pressing into
/// the contact resisting [`PRESS_STIFFENING`] times as hard; when neither
/// may, a walker against a body not walking takes the whole, and two walkers
/// or two bodies not walking halve it.
pub(crate) fn shares(
    meeting: Meeting,
    total: FixedI64,
    first: &Body,
    second: &Body,
    dx: FixedI64,
    dy: FixedI64,
) -> (FixedI64, FixedI64) {
    let half = || {
        let half = total / FixedI64::from_num(2);
        (half, half)
    };
    match standing(first.bearing, second.bearing, meeting) {
        Standing::Above => (FixedI64::ZERO, total),
        Standing::Below => (total, FixedI64::ZERO),
        Standing::Alike(meeting) => match (first.bearing.rank(), meeting) {
            (
                Rank::Fixed,
                Meeting::Both | Meeting::Neither | Meeting::Jostles | Meeting::JostledBy,
            ) => (FixedI64::ZERO, FixedI64::ZERO),
            (Rank::Free | Rank::Working | Rank::Planted, Meeting::Jostles) => {
                (FixedI64::ZERO, total)
            }
            (Rank::Free | Rank::Working | Rank::Planted, Meeting::JostledBy) => {
                (total, FixedI64::ZERO)
            }
            (Rank::Free | Rank::Working | Rank::Planted, Meeting::Both) => contest(
                total,
                stiffness(first.bearing.weight(), first.bearing.presses_toward(dx, dy)),
                stiffness(
                    second.bearing.weight(),
                    second.bearing.presses_toward(-dx, -dy),
                ),
            ),
            (Rank::Free | Rank::Working | Rank::Planted, Meeting::Neither) => {
                match (first.bearing.walks(), second.bearing.walks()) {
                    (true, false) => (total, FixedI64::ZERO),
                    (false, true) => (FixedI64::ZERO, total),
                    (true, true) | (false, false) => half(),
                }
            }
        },
    }
}

/// Whether two walkers pressing into each other must swerve past each other:
/// each heads toward a point beyond the other body, `(dx, dy)` the offset
/// from `first` to `second`. Two bodies stepping onto one point are pressed
/// apart by any walker among them.
pub(crate) fn swerves(first: &Body, second: &Body, dx: FixedI64, dy: FixedI64) -> bool {
    let coincident = dx == FixedI64::ZERO && dy == FixedI64::ZERO;
    match (first.bearing.heading(), second.bearing.heading()) {
        (Some(Heading::Toward(first_heading)), Some(Heading::Toward(second_heading))) => {
            let squared = dx * dx + dy * dy;
            coincident
                || first_heading.x * dx + first_heading.y * dy > squared
                    && -(second_heading.x * dx + second_heading.y * dy) > squared
        }
        (Some(Heading::Unaimed), Some(Heading::Toward(_) | Heading::Unaimed))
        | (Some(Heading::Toward(_)), Some(Heading::Unaimed))
        | (Some(Heading::Toward(_) | Heading::Unaimed), None)
        | (None, Some(Heading::Toward(_) | Heading::Unaimed)) => coincident,
        (None, None) => false,
    }
}

/// The sideways share `body` takes with `share`, taken back from a body at
/// offset `(dx, dy)` from it, `distance` away, positive clockwise of its way
/// out: the part of its heading across the line between them, never less
/// than a quarter of `share`, the side its heading points — clockwise when it
/// points along the line exactly; none when it does not walk or aims
/// nowhere.
pub(crate) fn lean(
    body: &Body,
    share: FixedI64,
    dx: FixedI64,
    dy: FixedI64,
    distance: FixedI64,
) -> FixedI64 {
    match body.bearing.heading() {
        Some(Heading::Toward(heading)) => {
            // The way out from the other body is (−dx, −dy); its clockwise
            // perpendicular is (−dy, dx).
            let across = heading.y * dx - heading.x * dy;
            let least = share / FixedI64::from_num(4);
            let sideways = share * sine(heading, across, distance);
            let sideways = sideways.max(least);
            match across.cmp(&FixedI64::ZERO) {
                Ordering::Less => -sideways,
                Ordering::Equal | Ordering::Greater => sideways,
            }
        }
        Some(Heading::Unaimed) | None => FixedI64::ZERO,
    }
}

/// The sideways share an idle or inert `body` pressed by `walker` takes
/// with `share`, the walker at offset `(dx, dy)` from it, `distance` away,
/// positive clockwise of its way out: toward the side it lies off the
/// walker's heading, clockwise when it lies on it exactly, a quarter of
/// `share` dead-on, tapering to none as the heading's angle off it reaches
/// the one whose sine is [`ASIDE_SINE`]; none beyond.
pub(crate) fn aside(
    body: &Body,
    walker: &Body,
    share: FixedI64,
    dx: FixedI64,
    dy: FixedI64,
    distance: FixedI64,
) -> FixedI64 {
    let heading = match (body.bearing.rests(), walker.bearing.heading()) {
        (true, Some(Heading::Toward(heading))) => heading,
        (true, Some(Heading::Unaimed) | None)
        | (false, Some(Heading::Toward(_) | Heading::Unaimed) | None) => return FixedI64::ZERO,
    };
    // From the walker to this body is (−dx, −dy), this body's way out; the
    // heading pressing toward it has a positive part along that way.
    let along = -(heading.x * dx + heading.y * dy);
    if along <= FixedI64::ZERO {
        return FixedI64::ZERO;
    }
    // The way out's clockwise perpendicular is (−dy, dx); the heading's part
    // across it says which side of the walker's line this body lies.
    let across = heading.y * dx - heading.x * dy;
    let sine = sine(heading, across, distance);
    if sine >= ASIDE_SINE {
        return FixedI64::ZERO;
    }
    let nudge = share / FixedI64::from_num(4) * (FixedI64::ONE - sine / ASIDE_SINE);
    match across.cmp(&FixedI64::ZERO) {
        Ordering::Greater => -nudge,
        Ordering::Equal | Ordering::Less => nudge,
    }
}

/// How strongly a body weighing `weight` resists this contact, stiffened
/// while it presses into the contact, saturating at the type's bound.
fn stiffness(weight: FixedU64, presses: bool) -> FixedI64 {
    let weight = weight.saturating_to_num::<FixedI64>();
    if presses {
        weight.saturating_mul(PRESS_STIFFENING)
    } else {
        weight
    }
}

/// The shares of `total` two contesting bodies take, each the share the
/// other's resistance earns it, the rounding left to the less stiff.
fn contest(
    total: FixedI64,
    first_stiffness: FixedI64,
    second_stiffness: FixedI64,
) -> (FixedI64, FixedI64) {
    // The stiffer body's share is measured and the other takes what is left;
    // equals halve. The ratio is never above one and is taken first.
    match first_stiffness.cmp(&second_stiffness) {
        Ordering::Equal => {
            let half = total / FixedI64::from_num(2);
            (half, half)
        }
        Ordering::Greater => {
            let contested = first_stiffness.saturating_add(second_stiffness);
            let first_share = total * (second_stiffness / contested);
            (first_share, total - first_share)
        }
        Ordering::Less => {
            let contested = first_stiffness.saturating_add(second_stiffness);
            let second_share = total * (first_stiffness / contested);
            (total - second_share, second_share)
        }
    }
}

/// The sine of the angle between `heading` and a line `distance` long whose
/// cross product with it is `across`, held to one: zero for a heading or a
/// line of no length.
fn sine(heading: FixedVec2, across: FixedI64, distance: FixedI64) -> FixedI64 {
    let heading_length = motion::length((heading.x, heading.y));
    if heading_length == FixedI64::ZERO || distance == FixedI64::ZERO {
        return FixedI64::ZERO;
    }
    (across.abs() / heading_length).min(distance) / distance
}
