//! Loading game content from a script into a [`ContentRegistry`].

use ferrets_content::{
    annex::{AnnexClaim, AnnexWork},
    attack::Slain,
    concealment::Concealment,
    coverage::Coverage,
    dying::DeathKind,
    entity_buffs::Interruption,
    field::FieldAction,
    gateway::Doors,
    landing::Landing,
    location::Solidity,
    morph::{MorphCancel, MorphInterrupted, MorphPlacement, MorphReason, PoolCarry, RevertCarry},
    pool_shift::PoolShift,
    projectile::Aim,
    registry::ContentRegistry,
    relation::{Relation, Relations},
    resource::{Banking, DepletionPolicy},
    skills::{
        GatherSight, OwnerChangeScope, Refund, Shortfall, SummonArrival, SummonPlacement, SupplyCap,
    },
    splash::SplashShape,
    stack_rule::StackRule,
    stats::ModifierOp,
    transport::{PassengerConduct, PassengerFate},
    tunnel::OtherEndLost,
    turret::{TurretFire, WeaponConduct},
};
use ferrets_math::{FixedI64, FixedU64};
use ferrets_nav_grid::cliff_crossing::CliffCrossing;

use crate::{engine::ScriptEngine, error::ScriptError};

/// Loads content from `source` with the given engine, returning a validated
/// registry.
///
/// Script and field errors (bad syntax, wrong types, malformed numbers) are
/// returned. Content-consistency errors (an unregistered race, an invalid
/// production catalogue) panic, matching the registry's Rust API.
pub fn load(engine: &dyn ScriptEngine, source: &str) -> crate::Result<ContentRegistry> {
    let registry = engine.load_content(source)?;
    registry.validate();
    Ok(registry)
}

/// Parses a decimal string to fixed-point directly, without an intermediate
/// `f64`, so the result is identical on every platform.
pub(crate) fn fixed(value: &str) -> crate::Result<FixedU64> {
    value
        .parse::<FixedU64>()
        .map_err(|error| ScriptError::NumberError(format!("'{value}': {error}")))
}

/// Parses a signed decimal string into a fixed-point number.
pub(crate) fn signed_fixed(value: &str) -> crate::Result<FixedI64> {
    value
        .parse::<FixedI64>()
        .map_err(|error| ScriptError::NumberError(format!("'{value}': {error}")))
}

/// The error for a `what` that is none of `expected`, each entry already
/// rendered as the writer would read it (`'instant'`, `a { cycle = ... } table`),
/// and `found` rendered the same way.
pub(crate) fn unexpected(what: &str, expected: &[&str], found: &str) -> ScriptError {
    ScriptError::ContentError(format!(
        "{what} must be {}, found {found}",
        alternatives(expected)
    ))
}

/// A keyword as it appears in an error message.
pub(crate) fn quoted(value: &str) -> String {
    format!("'{value}'")
}

/// Joins alternatives the way a sentence lists them: `a`, `a or b`, `a, b, or c`.
fn alternatives(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [only] => (*only).to_string(),
        [first, second] => format!("{first} or {second}"),
        [leading @ .., last] => format!("{}, or {last}", leading.join(", ")),
    }
}

/// Resolves a keyword `value` to the option it names among `options`.
pub(crate) fn keyword<T: Clone>(
    what: &str,
    value: &str,
    options: &[(&str, T)],
) -> crate::Result<T> {
    options
        .iter()
        .find(|(name, _)| *name == value)
        .map(|(_, option)| option.clone())
        .ok_or_else(|| {
            let names: Vec<String> = options.iter().map(|(name, _)| quoted(name)).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            unexpected(what, &names, &quoted(value))
        })
}

/// Maps a solidity name to its enum.
pub(crate) fn solidity(value: &str) -> crate::Result<Solidity> {
    keyword(
        "solidity",
        value,
        &[
            ("solid", Solidity::Solid),
            ("underfoot", Solidity::Underfoot),
            ("passable", Solidity::Passable),
        ],
    )
}

/// Maps a domain's cliff crossing name to its enum.
pub(crate) fn cliff_crossing(value: &str) -> crate::Result<CliffCrossing> {
    keyword(
        "cliff_crossing",
        value,
        &[
            ("ramp", CliffCrossing::Ramp),
            ("cross", CliffCrossing::Cross),
        ],
    )
}

/// Maps an attack aim name to its enum.
pub(crate) fn attack_aim(value: &str) -> crate::Result<Aim> {
    keyword(
        "attack aim",
        value,
        &[("entity", Aim::Entity), ("position", Aim::Position)],
    )
}

/// Maps a slain name to its enum.
pub(crate) fn slain(value: &str) -> crate::Result<Slain> {
    keyword(
        "slain",
        value,
        &[("remains", Slain::Remains), ("nothing", Slain::Nothing)],
    )
}

/// Maps a death kind name to its enum.
pub(crate) fn death_kind(value: &str) -> crate::Result<DeathKind> {
    keyword(
        "death kind",
        value,
        &[
            ("killed", DeathKind::Killed),
            ("expired", DeathKind::Expired),
            ("decayed", DeathKind::Decayed),
            ("orphaned", DeathKind::Orphaned),
            ("unseated", DeathKind::Unseated),
            ("carried_down", DeathKind::CarriedDown),
            ("consumed", DeathKind::Consumed),
            ("canceled", DeathKind::Canceled),
            ("depleted", DeathKind::Depleted),
            ("overbuilt", DeathKind::Overbuilt),
        ],
    )
}

/// Maps a splash shape name to its enum.
pub(crate) fn splash_shape(value: &str) -> crate::Result<SplashShape> {
    keyword(
        "splash shape",
        value,
        &[
            ("circular", SplashShape::Circular),
            ("line", SplashShape::Line),
        ],
    )
}

/// Maps a turret fire name to its enum.
pub(crate) fn turret_fire(value: &str) -> crate::Result<TurretFire> {
    keyword(
        "turret fire",
        value,
        &[("focus", TurretFire::Focus), ("spread", TurretFire::Spread)],
    )
}

/// Maps a weapon conduct name to its enum.
pub(crate) fn weapon_conduct(value: &str) -> crate::Result<WeaponConduct> {
    keyword(
        "weapon conduct",
        value,
        &[
            ("halts", WeaponConduct::Halts),
            ("on_the_move", WeaponConduct::OnTheMove),
        ],
    )
}

/// Maps a banking name to its enum.
pub(crate) fn banking(value: &str) -> crate::Result<Banking> {
    keyword(
        "banking",
        value,
        &[("carried", Banking::Carried), ("direct", Banking::Direct)],
    )
}

/// Maps a relation name to its enum — one word of the "whose" every
/// capability declares.
pub(crate) fn relation(value: &str) -> crate::Result<Relation> {
    let options: Vec<(&str, Relation)> = Relations::EVERY
        .iter()
        .map(|relation| (relation_name(relation), relation))
        .collect();
    keyword("relation", value, &options)
}

/// The names of the relations `relations` names, in [`Relation`]'s order.
pub(crate) fn relation_names(relations: Relations) -> Vec<&'static str> {
    relations.iter().map(relation_name).collect()
}

/// The set of the relations `names` names.
pub(crate) fn relations(names: &[String]) -> crate::Result<Relations> {
    names
        .iter()
        .try_fold(Relations::NONE, |set, name| Ok(set | relation(name)?))
}

/// Maps a passenger fate name to its enum.
pub(crate) fn passenger_fate(value: &str) -> crate::Result<PassengerFate> {
    keyword(
        "passenger fate",
        value,
        &[
            ("destroy", PassengerFate::Destroy),
            ("eject", PassengerFate::Eject),
        ],
    )
}

/// Maps a doors name to its enum.
pub(crate) fn doors(value: &str) -> crate::Result<Doors> {
    keyword(
        "doors",
        value,
        &[
            ("both", Doors::Both),
            ("entrance", Doors::Entrance),
            ("exit", Doors::Exit),
        ],
    )
}

/// Maps an other-end-lost name to its enum.
pub(crate) fn other_end_lost(value: &str) -> crate::Result<OtherEndLost> {
    keyword(
        "other end lost",
        value,
        &[
            ("razed", OtherEndLost::Razed),
            ("stands", OtherEndLost::Stands),
        ],
    )
}

/// Maps a passenger conduct name to its enum.
pub(crate) fn passenger_conduct(value: &str) -> crate::Result<PassengerConduct> {
    keyword(
        "passenger conduct",
        value,
        &[
            ("shelter", PassengerConduct::Shelter),
            ("fight", PassengerConduct::Fight),
        ],
    )
}

/// Maps a depletion policy name to its enum.
pub(crate) fn depletion(value: &str) -> crate::Result<DepletionPolicy> {
    keyword(
        "depletion policy",
        value,
        &[
            ("persist", DepletionPolicy::Persist),
            ("destroy", DepletionPolicy::Destroy),
        ],
    )
}

/// Maps a morph placement name to its enum.
pub(crate) fn morph_placement(value: &str) -> crate::Result<MorphPlacement> {
    keyword(
        "morph placement",
        value,
        &[
            ("reserve", MorphPlacement::Reserve),
            ("revalidate", MorphPlacement::Revalidate),
            ("nearby", MorphPlacement::Nearby),
        ],
    )
}

/// Maps a morph interruption name to its enum.
pub(crate) fn morph_interrupted(value: &str) -> crate::Result<MorphInterrupted> {
    keyword(
        "morph interrupted",
        value,
        &[
            ("reverts", MorphInterrupted::Reverts),
            ("dies", MorphInterrupted::Dies),
        ],
    )
}

/// Maps a morph reason name to its enum.
pub(crate) fn morph_reason(value: &str) -> crate::Result<MorphReason> {
    keyword(
        "morph reason",
        value,
        &[
            ("production", MorphReason::Production),
            ("change", MorphReason::Change),
        ],
    )
}

/// Maps a pool carry name to its enum.
pub(crate) fn pool_carry(value: &str) -> crate::Result<PoolCarry> {
    keyword(
        "pool carry",
        value,
        &[
            ("share", PoolCarry::Shift(PoolShift::Share)),
            ("difference", PoolCarry::Shift(PoolShift::Difference)),
            ("clamp", PoolCarry::Shift(PoolShift::Clamp)),
            ("full", PoolCarry::Full),
            ("initial", PoolCarry::Initial),
        ],
    )
}

/// Maps a revert carry name to its enum.
pub(crate) fn revert_carry(value: &str) -> crate::Result<RevertCarry> {
    keyword(
        "revert carry",
        value,
        &[
            ("restore", RevertCarry::Restore),
            (
                "share",
                RevertCarry::Carry(PoolCarry::Shift(PoolShift::Share)),
            ),
            (
                "difference",
                RevertCarry::Carry(PoolCarry::Shift(PoolShift::Difference)),
            ),
            (
                "clamp",
                RevertCarry::Carry(PoolCarry::Shift(PoolShift::Clamp)),
            ),
            ("full", RevertCarry::Carry(PoolCarry::Full)),
            ("initial", RevertCarry::Carry(PoolCarry::Initial)),
        ],
    )
}

/// Maps a pool shift name to its enum.
pub(crate) fn pool_shift(value: &str) -> crate::Result<PoolShift> {
    keyword(
        "pool shift",
        value,
        &[
            ("share", PoolShift::Share),
            ("difference", PoolShift::Difference),
            ("clamp", PoolShift::Clamp),
        ],
    )
}

/// Maps a morph cancel name to its enum.
pub(crate) fn morph_cancel(value: &str) -> crate::Result<MorphCancel> {
    keyword(
        "morph cancel",
        value,
        &[
            ("committed", MorphCancel::Committed),
            ("forfeit", MorphCancel::Forfeit),
            ("refundable", MorphCancel::Refundable),
        ],
    )
}

/// Maps a modifier op name to its enum.
pub(crate) fn modifier_op(value: &str) -> crate::Result<ModifierOp> {
    keyword(
        "modifier op",
        value,
        &[
            ("flat", ModifierOp::FlatAdd),
            ("percent", ModifierOp::PercentAdd),
        ],
    )
}

/// Maps a concealment name to its enum.
pub(crate) fn concealment(value: &str) -> crate::Result<Concealment> {
    keyword(
        "concealment",
        value,
        &[
            ("exposed", Concealment::Exposed),
            ("concealed", Concealment::Concealed),
        ],
    )
}

/// Maps an interruption name to its enum.
pub(crate) fn interruption(value: &str) -> crate::Result<Interruption> {
    keyword(
        "interruption",
        value,
        &[
            ("attack", Interruption::Attack),
            ("cast", Interruption::Cast),
            ("hit", Interruption::Hit),
        ],
    )
}

/// Maps a coverage name to its enum.
pub(crate) fn coverage(value: &str) -> crate::Result<Coverage> {
    keyword(
        "coverage",
        value,
        &[("every", Coverage::Every), ("any", Coverage::Any)],
    )
}

/// Maps a field action name to its enum.
pub(crate) fn field_action(value: &str) -> crate::Result<FieldAction> {
    keyword(
        "field action",
        value,
        &[("cover", FieldAction::Cover), ("clear", FieldAction::Clear)],
    )
}

/// Maps an owner change scope name to its enum: what changes hands with the
/// entity taken.
pub(crate) fn owner_change_scope(value: &str) -> crate::Result<OwnerChangeScope> {
    keyword(
        "owner change scope",
        value,
        &[
            ("target", OwnerChangeScope::Target),
            (
                "target_with_passengers",
                OwnerChangeScope::TargetWithPassengers,
            ),
        ],
    )
}

/// Maps a supply cap name to its enum: whether the casting player's cap holds
/// a cast back.
pub(crate) fn supply_cap(value: &str) -> crate::Result<SupplyCap> {
    keyword(
        "supply cap",
        value,
        &[
            ("uncapped", SupplyCap::Uncapped),
            ("capped", SupplyCap::Capped),
        ],
    )
}

/// Maps a summon arrival name to its enum: whether summoned bodies stand at
/// once or rise.
pub(crate) fn summon_arrival(value: &str) -> crate::Result<SummonArrival> {
    keyword(
        "summon arrival",
        value,
        &[
            ("standing", SummonArrival::Standing),
            ("rising", SummonArrival::Rising),
        ],
    )
}

/// Maps a summon placement name to its enum: whether a summoned body is set
/// down on the aimed cell or the nearest that takes it.
pub(crate) fn summon_placement(value: &str) -> crate::Result<SummonPlacement> {
    keyword(
        "summon placement",
        value,
        &[
            ("exact", SummonPlacement::Exact),
            ("nearby", SummonPlacement::Nearby),
        ],
    )
}

/// Maps a landing name to its enum: which cells a body may be set down on, by
/// what the acting team sees.
pub(crate) fn landing(value: &str) -> crate::Result<Landing> {
    keyword(
        "landing",
        value,
        &[
            ("anywhere", Landing::Anywhere),
            ("explored", Landing::Explored),
            ("sighted", Landing::Sighted),
        ],
    )
}

/// Maps a refund name to its enum: what a cast paid at its start gives back
/// when it is cut short.
pub(crate) fn refund(value: &str) -> crate::Result<Refund> {
    keyword(
        "cast refund",
        value,
        &[("none", Refund::None), ("full", Refund::Full)],
    )
}

/// Maps a shortfall name to its enum: what a relocation does when some of its
/// bodies fit nowhere.
pub(crate) fn shortfall(value: &str) -> crate::Result<Shortfall> {
    keyword(
        "shortfall",
        value,
        &[("refuse", Shortfall::Refuse), ("leave", Shortfall::Leave)],
    )
}

/// Maps a gather-sight name to its enum: whether a relocation gathers only
/// the bodies the caster's side makes out.
pub(crate) fn gather_sight(value: &str) -> crate::Result<GatherSight> {
    keyword(
        "gather sight",
        value,
        &[("blind", GatherSight::Blind), ("seen", GatherSight::Seen)],
    )
}

/// Maps an annex-work name to its enum: whether an annex with no primary
/// carries out its work.
pub(crate) fn annex_work(value: &str) -> crate::Result<AnnexWork> {
    keyword(
        "annex work",
        value,
        &[("idles", AnnexWork::Idles), ("works", AnnexWork::Works)],
    )
}

/// Maps an annex-claim name to its enum: who may dock with an annex, and what
/// docking does to whose it is.
pub(crate) fn annex_claim(value: &str) -> crate::Result<AnnexClaim> {
    keyword(
        "annex claim",
        value,
        &[
            ("bound", AnnexClaim::Bound),
            ("allied", AnnexClaim::Allied),
            ("seized", AnnexClaim::Seized),
        ],
    )
}

/// Maps a stack-rule name to its enum: a fixed keyword, or `stack:N` for a cap
/// of `N` instances.
pub(crate) fn stack_rule(value: &str) -> crate::Result<StackRule> {
    match value {
        "refresh" => Ok(StackRule::Refresh),
        "ignore" => Ok(StackRule::Ignore),
        other => other
            .strip_prefix("stack:")
            .and_then(|cap| cap.parse::<u32>().ok())
            .map(StackRule::StackToCap)
            .ok_or_else(|| {
                unexpected(
                    "stack rule",
                    &["'refresh'", "'ignore'", "'stack:N'"],
                    &quoted(other),
                )
            }),
    }
}

/// The name content gives `relation`.
fn relation_name(relation: Relation) -> &'static str {
    match relation {
        Relation::Own => "own",
        Relation::Ally => "ally",
        Relation::Enemy => "enemy",
        Relation::Neutral => "neutral",
    }
}
