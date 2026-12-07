//! Derived per-player supply accounting and the production gate over it.
//!
//! Nothing here is stored. Provided and used are summed on demand from what
//! stands on the map and what sits in training queues, so every lifecycle edge —
//! death, cancellation, an entity still rising — is settled by the predicates
//! that already govern it, and effective stats are read at their current value
//! rather than cached against modifier changes.

use bevy_ecs::{entity::Entity, world::World};
use ferrets_math::FixedU64;

use crate::{
    components::{
        build::{BuildComponent, BuildStage},
        entity_stats::StatsComponent,
        morph::MorphComponent,
        rise::RisingComponent,
        train::TrainQueueComponent,
    },
    entity_def,
    entity_index::EntityIndex,
    player_stats::PlayerStats,
    session::player_id::PlayerId,
};
use ferrets_content::{
    build::BuilderAttendance, entity_stats::EntityStatId, entity_type_def::EntityTypeDef,
    player_stats::PlayerStatId, registry::ContentRegistry,
};

/// The supply available to `player`: everything its standing entities provide,
/// held under the player's `max_supply` ceiling when it has one.
///
/// An entity still rising provides nothing yet.
pub fn provided(world: &World, player: PlayerId) -> FixedU64 {
    totals(world, player).0
}

/// The supply `player` occupies: what its standing entities cost, plus what its
/// training queues have reserved.
///
/// Queued units count from the moment they are queued — reservation happens
/// where the resource cost is paid — and hand their reservation over to the
/// spawned unit, so a provider dying mid-train never strands a paid-for unit.
pub fn used(world: &World, player: PlayerId) -> FixedU64 {
    totals(world, player).1
}

/// A player's supply as whole numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayedSupply {
    /// The supply occupied, rounded up.
    pub used: u32,
    /// The supply provided, rounded down.
    pub provided: u32,
}

/// `player`'s supply as whole numbers.
pub fn displayed(world: &World, player: PlayerId) -> DisplayedSupply {
    let (provided, used) = totals(world, player);
    DisplayedSupply {
        used: used.saturating_ceil().to_num::<u32>(),
        provided: provided.to_num::<u32>(),
    }
}

/// Whether `player`'s supply admits one more instance of `def`.
pub fn allows(world: &World, player: PlayerId, def: &EntityTypeDef) -> bool {
    allows_all(world, player, def, 1)
}

/// Whether `player`'s supply admits `count` more instances of `def` at once.
///
/// A cast that calls up several units answers for all of them together: half a
/// summon is not a summon. What they will provide is not counted.
pub fn allows_all(world: &World, player: PlayerId, def: &EntityTypeDef, count: u32) -> bool {
    let cost = def.base_stat(EntityStatId::SUPPLY_COST).unwrap_or_default();
    admits(
        world,
        player,
        Demand {
            adds: cost.saturating_mul(FixedU64::from_num(count)),
            frees: FixedU64::ZERO,
            provides: FixedU64::ZERO,
        },
    )
}

/// Whether `player`'s supply admits taking `entities` over from whoever
/// holds them, all at once: what they hold and what they provide count as its
/// own entities' do. Their training queues are not counted.
pub fn allows_taking(
    world: &World,
    player: PlayerId,
    entities: impl IntoIterator<Item = Entity>,
) -> bool {
    let taken = entities
        .into_iter()
        .fold(Contribution::NOTHING, |sum, entity| {
            sum.plus(contribution(world, entity))
        });
    admits(
        world,
        player,
        Demand {
            adds: taken.holds,
            frees: FixedU64::ZERO,
            provides: taken.provided,
        },
    )
}

/// Whether `player`'s supply admits `entity` becoming an instance of `into`:
/// it frees what it holds now and holds what the new form costs; what the new
/// form provides is not counted.
pub fn allows_change(
    world: &World,
    player: PlayerId,
    entity: Entity,
    into: &EntityTypeDef,
) -> bool {
    admits(
        world,
        player,
        Demand {
            adds: into
                .base_stat(EntityStatId::SUPPLY_COST)
                .unwrap_or_default(),
            frees: holding_cost(world, entity),
            provides: FixedU64::ZERO,
        },
    )
}

/// What an action does to a player's supply.
struct Demand {
    /// The supply it starts to hold.
    adds: FixedU64,
    /// The supply it stops holding.
    frees: FixedU64,
    /// The supply it starts to provide.
    provides: FixedU64,
}

/// Whether `player`'s supply admits `demand`: one that holds no more than it
/// frees always — even over a cap, which is a soft state that only holds back
/// what would occupy more supply; otherwise what is used after it must fit
/// what is provided after it, under the player's `max_supply` ceiling.
fn admits(world: &World, player: PlayerId, demand: Demand) -> bool {
    if demand.adds <= demand.frees {
        return true;
    }
    let mut after = owned(world, player);
    after.provided = after.provided.saturating_add(demand.provides);
    after.holds = after
        .holds
        .saturating_sub(demand.frees)
        .saturating_add(demand.adds);
    let (provided, used) = sum_up(world, player, after);
    used <= provided
}

/// The supply `entity` holds: the destination's cost while it changes form,
/// since a change reserves the supply of what it becomes from the tick it
/// starts; the effective cost of the form it stands as otherwise.
fn holding_cost(world: &World, entity: Entity) -> FixedU64 {
    let entity_ref = world.entity(entity);
    if let Some(morph) = entity_ref
        .get::<MorphComponent>()
        .filter(|morph| morph.is_under_way())
    {
        return world
            .resource::<ContentRegistry>()
            .entity(&morph.into)
            .and_then(|def| def.base_stat(EntityStatId::SUPPLY_COST))
            .unwrap_or_default();
    }
    entity_ref
        .get::<StatsComponent>()
        .and_then(|stats| stats.effective(EntityStatId::SUPPLY_COST))
        .unwrap_or_default()
}

/// One pass over the player's entities: `(provided, used)`.
fn totals(world: &World, player: PlayerId) -> (FixedU64, FixedU64) {
    sum_up(world, player, owned(world, player))
}

/// What one entity adds to its owner's supply.
#[derive(Clone, Copy)]
struct Contribution {
    /// The supply it provides.
    provided: FixedU64,
    /// The supply it occupies itself.
    holds: FixedU64,
    /// The supply its training queue has reserved.
    reserved: FixedU64,
}

impl Contribution {
    /// Nothing at all.
    const NOTHING: Contribution = Contribution {
        provided: FixedU64::ZERO,
        holds: FixedU64::ZERO,
        reserved: FixedU64::ZERO,
    };

    /// The two contributions together.
    fn plus(self, other: Contribution) -> Contribution {
        Contribution {
            provided: self.provided.saturating_add(other.provided),
            holds: self.holds.saturating_add(other.holds),
            reserved: self.reserved.saturating_add(other.reserved),
        }
    }
}

/// What `player`'s entities add to its supply together.
fn owned(world: &World, player: PlayerId) -> Contribution {
    world
        .resource::<EntityIndex>()
        .alive_entries()
        .into_iter()
        .filter(|&(_, entity)| entity_def::owner(world, entity) == Some(player))
        .fold(Contribution::NOTHING, |sum, (_, entity)| {
            sum.plus(contribution(world, entity))
        })
}

/// `player`'s `(provided, used)` from what its entities add: what they
/// provide, held under the player's `max_supply` ceiling when it has one, and
/// what they occupy and reserve.
fn sum_up(world: &World, player: PlayerId, sum: Contribution) -> (FixedU64, FixedU64) {
    let provided = match world
        .resource::<PlayerStats>()
        .effective(player, PlayerStatId::MAX_SUPPLY)
    {
        Some(cap) => sum.provided.min(cap),
        None => sum.provided,
    };
    (provided, sum.holds.saturating_add(sum.reserved))
}

/// What `entity` adds to its owner's supply.
fn contribution(world: &World, entity: Entity) -> Contribution {
    let entity_ref = world.entity(entity);
    // An entity still rising provides nothing until it has risen, and costs
    // what it will cost from the start: a unit warping in holds its supply as
    // a queued one does.
    if entity_ref.contains::<RisingComponent>() {
        return Contribution {
            holds: holding_cost(world, entity),
            ..Contribution::NOTHING
        };
    }
    // A builder inside the site that will consume it has given its supply up
    // already: it comes back only if the work ends early.
    if entity_ref
        .get::<BuildComponent>()
        .is_some_and(|build| match build.stage {
            BuildStage::Raising(_) => true,
            BuildStage::Founding(_) | BuildStage::Joining => false,
        })
        && let Some(BuilderAttendance::Consumed) = entity_def::builder_attendance(world, entity)
    {
        return Contribution::NOTHING;
    }

    let provided = entity_ref
        .get::<StatsComponent>()
        .and_then(|stats| stats.effective(EntityStatId::SUPPLY_PROVIDED))
        .unwrap_or_default();
    // Reservations: every queued unit holds its supply already. The queue
    // stores type names, so the cost read is the def's base value — the
    // instance that will carry modifiers does not exist yet.
    let registry = world.resource::<ContentRegistry>();
    let reserved = entity_ref
        .get::<TrainQueueComponent>()
        .map_or(FixedU64::ZERO, |queue| {
            queue.0.iter().fold(FixedU64::ZERO, |reserved, type_name| {
                let cost = registry
                    .entity(type_name)
                    .and_then(|def| def.base_stat(EntityStatId::SUPPLY_COST))
                    .unwrap_or_default();
                reserved.saturating_add(cost)
            })
        });
    Contribution {
        provided,
        holds: holding_cost(world, entity),
        reserved,
    }
}
