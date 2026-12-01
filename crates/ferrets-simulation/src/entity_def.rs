//! Resolution from a spawned entity to what the simulation knows about it.

use bevy_ecs::{entity::Entity, world::World};
use ferrets_geometry::{
    cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize, location::Location, shape::Shape,
};
use ferrets_math::{FixedI64, FixedU64, fixed_uvec2::FixedUVec2, fixed_vec2::FixedVec2};
use ferrets_physics::{
    body::{self, Bearing, Body, Heading, State},
    contact::{self, Meeting},
};

use crate::{
    annex,
    beside::Beside,
    components::{
        attached::{AttachedComponent, Seating},
        brood::BredComponent,
        build::OverbuiltComponent,
        dying::{DiedComponent, DyingComponent},
        entity_buffs::BuffsComponent,
        entity_info::EntityInfoComponent,
        entity_stats::StatsComponent,
        hidden::{HiddenComponent, Inside},
        location::LocationComponent,
        morph::MorphComponent,
        movement::MoveComponent,
        order_queue::OrderQueueComponent,
        owner::OwnerComponent,
        pools::PoolsComponent,
        resource::{HarvestingComponent, UnderHarvestComponent},
        rise::{RiseOrigin, RisingComponent},
        stance::{Stance, StanceComponent},
        transport::BoardedComponent,
    },
    entity_index::EntityIndex,
    fields,
    form::Form,
    grid_mark::{GridMark, Plane},
    map::Map,
    movement_model::{self, MovementModel},
    order::{MoveGoal, Order},
    player_buffs::PlayerBuffs,
    player_stats::PlayerStats,
    regions,
    reservation::Reservation,
    session::{GameSession, player_id::PlayerId},
    simulation_id::SimulationId,
};
use ferrets_content::{
    annex::AnnexDef,
    area::{Area, ResolvedArea},
    attack::Weapon,
    build::BuilderAttendance,
    concealment::Concealment,
    entity_buffs::EntityBuffId,
    entity_effect::EntityEffect,
    entity_modifiers::EntityModifiers,
    entity_stats::EntityStatId,
    entity_type_def::{EntityTypeDef, EntityTypeId},
    morph::MorphTransition,
    movement::Precedence,
    pool_def::PoolId,
    quantity::Quantity,
    registry::ContentRegistry,
    relation::{Relation, Relations},
    resource::HarvestData,
    stats::EntityModifier,
    targeting,
    turret::TurretStats,
    warp::WarperDef,
};
use ferrets_nav_grid::{
    layer_id::LayerId, layer_mask::LayerMask, mover_shape::MoverShape, terrain_mask::TerrainMask,
};

/// Returns the [`SimulationId`] `entity` was spawned with.
///
/// Panics if `entity` is not a simulation entity.
pub fn simulation_id(world: &World, entity: Entity) -> SimulationId {
    world
        .entity(entity)
        .get::<EntityInfoComponent>()
        .expect("simulation entity must have EntityInfoComponent")
        .id()
}

/// Returns the type handle `entity` currently is.
///
/// Panics if `entity` is not a simulation entity.
pub fn type_id(world: &World, entity: Entity) -> EntityTypeId {
    world
        .entity(entity)
        .get::<EntityInfoComponent>()
        .expect("simulation entity must have EntityInfoComponent")
        .type_id()
}

/// The name of the type `entity` is an instance of.
///
/// Panics if `entity` is not a simulation entity.
pub fn type_name(world: &World, entity: Entity) -> &str {
    world
        .entity(entity)
        .get::<EntityInfoComponent>()
        .expect("simulation entity must have EntityInfoComponent")
        .type_name()
}

/// Returns the player owning `entity`, or `None` for a neutral one.
pub fn owner(world: &World, entity: Entity) -> Option<PlayerId> {
    world
        .entity(entity)
        .get::<OwnerComponent>()
        .map(OwnerComponent::player)
}

/// How the owners of `entity` and `other` stand toward each other
/// ([`GameSession::relation`]).
pub fn relation(world: &World, entity: Entity, other: Entity) -> Relation {
    world
        .resource::<GameSession>()
        .relation(owner(world, entity), owner(world, other))
}

/// Returns the [`EntityTypeDef`] for `entity`, resolved through the type handle on
/// its [`EntityInfoComponent`].
///
/// Panics if `entity` is not a simulation entity.
pub fn of(world: &World, entity: Entity) -> &EntityTypeDef {
    world
        .resource::<ContentRegistry>()
        .def(type_id(world, entity))
}

/// How `entity` relates to a site it raises, or `None` when its type cannot
/// build.
pub fn builder_attendance(world: &World, entity: Entity) -> Option<&BuilderAttendance> {
    of(world, entity)
        .builder
        .as_ref()
        .map(|builder| builder.attendance())
}

/// What `entity`'s type warps in, and onto which cells, or `None` when it
/// warps nothing in.
pub fn warper_def(world: &World, entity: Entity) -> Option<&WarperDef> {
    of(world, entity).warper.as_ref()
}

/// The annex terms `entity`'s type declares, or `None` when it is no annex.
pub fn annex_def(world: &World, entity: Entity) -> Option<AnnexDef> {
    of(world, entity).annex
}

/// How `entity` makes a trip for `kind`, or `None` when its type does not
/// carry it.
pub fn harvest_data<'w>(world: &'w World, entity: Entity, kind: &str) -> Option<&'w HarvestData> {
    of(world, entity)
        .resource_carrier
        .as_ref()
        .and_then(|carrier| carrier.harvest_data(kind))
}

/// Whether `entity` is off the map: aboard a holder, inside a job or a mine,
/// or waiting on a free cell to come back to.
pub fn hidden(world: &World, entity: Entity) -> bool {
    world.entity(entity).contains::<HiddenComponent>()
}

/// Whether `entity` is in its dying phase.
pub fn dying(world: &World, entity: Entity) -> bool {
    world.entity(entity).contains::<DyingComponent>()
}

/// Whether `entity` was bred by a breeder and is still tied to it.
pub fn bred(world: &World, entity: Entity) -> bool {
    world.entity(entity).contains::<BredComponent>()
}

/// Whether `entity`'s dying phase has ended: it is about to be despawned.
pub fn died(world: &World, entity: Entity) -> bool {
    world.entity(entity).contains::<DiedComponent>()
}

/// Whether `entity` stands on the map, alive: on the grid, with a place.
pub fn stands(world: &World, entity: Entity) -> bool {
    stands_on_grid(world, entity) && !dying(world, entity)
}

/// Whether a relocation may move `entity`: standing on the map, finished,
/// raised over no resource source, and not changing form.
pub fn relocatable(world: &World, entity: Entity) -> bool {
    stands(world, entity)
        && !rising(world, entity)
        && !overbuilt(world, entity)
        && !changing(world, entity)
}

/// The slots `passenger` takes in what holds it.
pub fn cargo_size(world: &World, passenger: Entity) -> u32 {
    world
        .entity(passenger)
        .get::<StatsComponent>()
        .expect("a transportable entity has a stat store")
        .effective_as_u32(EntityStatId::CARGO_SIZE)
        .expect("a transportable entity carries cargo_size")
}

/// Whether `entity` was raised over a resource source it covers.
pub fn overbuilt(world: &World, entity: Entity) -> bool {
    world.entity(entity).contains::<OverbuiltComponent>()
}

/// Whether `entity` sits in a berth of a job, on the map and holding no cells.
pub fn attached(world: &World, entity: Entity) -> bool {
    world.entity(entity).contains::<AttachedComponent>()
}

/// Whether `entity` sits in a berth its breeder holds it in: only the breeder
/// lets it out.
pub fn held(world: &World, entity: Entity) -> bool {
    match seating(world, entity) {
        Some(Seating::Held) => true,
        Some(Seating::Attending) | None => false,
    }
}

/// Whether `entity` may walk of its own accord — to close on what it acts on,
/// or away from what hurts it: its type moves and no breeder holds it in a
/// berth (see [`held`]).
pub fn may_close(world: &World, entity: Entity) -> bool {
    of(world, entity).can_move() && !held(world, entity)
}

/// Why `entity` sits in a berth, or `None` for one that sits in none.
pub fn seating(world: &World, entity: Entity) -> Option<Seating> {
    world
        .entity(entity)
        .get::<AttachedComponent>()
        .map(|attached| attached.seating)
}

/// The job whose berth `entity` sits in, or `None` once it is gone from the
/// world.
///
/// Panics if `entity` sits in no berth.
pub fn berth_job(world: &World, entity: Entity) -> Option<Entity> {
    let job = world
        .get::<AttachedComponent>(entity)
        .expect("only an attached entity sits in a berth")
        .job;
    world.resource::<EntityIndex>().any(job)
}

/// Whether `entity` rides aboard a holder.
pub fn boarded(world: &World, entity: Entity) -> bool {
    world.entity(entity).contains::<BoardedComponent>()
}

/// Whether `entity` is on a harvest trip.
pub fn harvesting(world: &World, entity: Entity) -> bool {
    world.entity(entity).contains::<HarvestingComponent>()
}

/// Whether `entity` is a source with a crew on a trip to it.
pub fn under_harvest(world: &World, entity: Entity) -> bool {
    world.entity(entity).contains::<UnderHarvestComponent>()
}

/// Whether `entity` is still rising into the world.
pub fn rising(world: &World, entity: Entity) -> bool {
    world.entity(entity).contains::<RisingComponent>()
}

/// What brought `entity` into the world, or `None` once it has risen or when
/// it never rose.
pub fn rise_origin(world: &World, entity: Entity) -> Option<RiseOrigin> {
    world
        .get::<RisingComponent>(entity)
        .map(|rising| rising.origin)
}

/// Whether `entity`'s return to the grid is deferred, waiting on a free cell.
pub fn pending_reveal(world: &World, entity: Entity) -> bool {
    waiting_beside(world, entity).is_some()
}

/// Whether `entity` holds its footprint's cells on the navigation grid: it is
/// neither hidden — so it has a location — nor attached to a job.
pub fn stands_on_grid(world: &World, entity: Entity) -> bool {
    let entity_ref = world.entity(entity);
    !entity_ref.contains::<HiddenComponent>() && !entity_ref.contains::<AttachedComponent>()
}

/// The kind of outage a standing entity is under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outage {
    /// A field effect over the ground it stands on.
    Field,
    /// A buff it carries.
    Buff,
    /// It is an annex with no primary, on terms that stop it working.
    Orphaned,
}

/// Whether an entity is in a state to carry out its type's work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// Stands finished and undisturbed.
    Operating,
    /// Still rising into the world.
    Rising,
    /// Standing, but switched off.
    Disabled(Outage),
    /// Off the map, waiting on a free cell to come back to.
    Stranded,
}

/// Whether an active buff on `entity` carries an effect `wanted` picks out.
pub fn buff_effect_applies(
    world: &World,
    entity: Entity,
    wanted: impl Fn(&EntityEffect) -> bool,
) -> bool {
    let Some(buffs) = world.entity(entity).get::<BuffsComponent>() else {
        return false;
    };
    let registry = world.resource::<ContentRegistry>();
    buffs
        .active()
        .any(|(id, _)| registry.entity_buff_def(id).effects.iter().any(&wanted))
}

/// Whether `entity` takes orders and runs none now. An entity with no order
/// queue runs none, but is not idle.
pub fn idle(world: &World, entity: Entity) -> bool {
    world
        .entity(entity)
        .get::<OrderQueueComponent>()
        .is_some_and(|queue| queue.front().is_none())
}

/// How contact may displace `entity`: fixed while it never walks, is rising
/// or is changing form on ground it reserved; else movable in its state (see
/// [`bearing_in`]).
///
/// Panics if `entity` is not a simulation entity, or is off the map.
pub fn bearing(world: &World, entity: Entity) -> Bearing {
    if fixed(world, entity) {
        return Bearing::Fixed;
    }
    bearing_in(world, entity, state(world, entity))
}

/// `entity`'s bearing in `state`: movable, with its weight stat and its
/// type's precedence as its stats resolve them.
///
/// Panics if `entity` is not a simulation entity, its type does not move, or
/// it carries no stat its precedence or weight reads.
pub(crate) fn bearing_in(world: &World, entity: Entity, state: State) -> Bearing {
    let movement = of(world, entity)
        .movement
        .expect("a body contact may displace moves");
    Bearing::Movable {
        state,
        weight: weight(world, entity),
        precedence: precedence_as(movement.precedence(), |level| {
            quantity(world, entity, level)
        }),
    }
}

/// The bearing a body of `def` has in `state`, as [`bearing_in`] reads it
/// with its type's base stats; `None` for a type that does not move.
///
/// Panics if `def` carries no stat its precedence or weight reads.
pub(crate) fn base_bearing_in(def: &EntityTypeDef, state: State) -> Option<Bearing> {
    let movement = def.movement?;
    Some(Bearing::Movable {
        state,
        weight: def
            .base_stat(EntityStatId::WEIGHT)
            .expect("a mover declares its weight"),
        precedence: precedence_as(movement.precedence(), |level| base_quantity(def, level)),
    })
}

/// The bearing `entity` lands with as a body of `def` in `state`, as contact
/// will read it once it stands: fixed for a type that never walks or while
/// it rises; inert while it is disabled; else planted while it stands its
/// ground, or in `state`; with its live stats in its own type, with `def`'s
/// base stats in another.
///
/// Panics if `entity` is not a simulation entity, or `def` carries no stat
/// its precedence or weight reads.
pub(crate) fn landing_bearing(
    world: &World,
    entity: Entity,
    def: &EntityTypeDef,
    state: State,
) -> Bearing {
    if !def.can_move() {
        return Bearing::Fixed;
    }
    // A stranded body lands operating again.
    let state = match operation(world, entity) {
        Operation::Rising => return Bearing::Fixed,
        Operation::Disabled(_) => State::Inert,
        Operation::Operating | Operation::Stranded => {
            if stands_ground(world, entity) {
                State::Planted
            } else {
                state
            }
        }
    };
    if of(world, entity).name == def.name {
        bearing_in(world, entity, state)
    } else {
        base_bearing_in(def, state).expect("a type that walks moves")
    }
}

/// Whether `entity` stands its ground.
///
/// Panics if `entity` is not a simulation entity.
pub(crate) fn stands_ground(world: &World, entity: Entity) -> bool {
    world.entity(entity).get::<StanceComponent>().is_some_and(
        |StanceComponent(stance)| match stance {
            Stance::StandGround => true,
            Stance::Flee | Stance::HoldFire | Stance::Defend => false,
        },
    )
}

/// Where a walk aims now, `walk` its progress and `size` the body's
/// footprint: on a point order's final leg to its goal cell, the `ordered`
/// spot itself; otherwise the middle of the pursued waypoint, anchored as
/// `size`; `None` while the walk has no waypoint. `ordered` is the goal of
/// the Move the walk runs, `None` when it runs none.
pub(crate) fn walk_aim(
    world: &World,
    walk: &MoveComponent,
    ordered: Option<MoveGoal>,
    size: CellSize,
) -> Option<FixedUVec2> {
    let &waypoint = walk.path.last()?;
    let final_waypoint = walk.path.len() == 1 && walk.corridor.is_empty();
    let spot = match ordered {
        Some(MoveGoal::Position(point)) => {
            let spot = world.resource::<Map>().location_clamped(point, size);
            (final_waypoint
                && walk.plan.is_none_or(|plan| plan.cell == spot.anchor())
                && waypoint == spot.anchor())
            .then(|| spot.middle())
        }
        Some(MoveGoal::Within { .. }) | None => None,
    };
    Some(spot.unwrap_or_else(|| world.resource::<Map>().location_at(waypoint, size).middle()))
}

/// How the bodies of `first` and `second` treat each other in contact, seen
/// from `first`: each may displace the other when its type's `jostles` names
/// how the other's owner stands to its own. A body that never walks names
/// nobody.
pub(crate) fn meeting(world: &World, first: Entity, second: Entity) -> Meeting {
    meeting_with(
        world,
        first,
        owner(world, second),
        jostles(of(world, second)),
    )
}

/// How the body of `body` and one owned by `owner` that may displace the
/// bodies `jostles` names treat each other in contact, seen from `body`, as
/// [`meeting`] reads two bodies.
///
/// Panics if `body` is not a simulation entity.
pub(crate) fn meeting_with(
    world: &World,
    body: Entity,
    owner: Option<PlayerId>,
    jostles: Relations,
) -> Meeting {
    let relation = world
        .resource::<GameSession>()
        .relation(self::owner(world, body), owner);
    match (
        self::jostles(of(world, body)).contains(relation),
        jostles.contains(relation),
    ) {
        (true, true) => Meeting::Both,
        (true, false) => Meeting::Jostles,
        (false, true) => Meeting::JostledBy,
        (false, false) => Meeting::Neither,
    }
}

/// The bodies a body of `def` may displace at all: those its type's
/// `jostles` names, none for a type that never walks.
pub(crate) fn jostles(def: &EntityTypeDef) -> Relations {
    def.movement
        .map_or(Relations::NONE, |movement| movement.jostles())
}

/// Whether `body` gives way in contact to `walker`, read as walking whatever
/// its walk's state while the walk is being processed: it stands below
/// `walker`, or they stand alike and `walker` may displace it
/// ([`contact::gives_way`]).
///
/// Panics if either is not a simulation entity standing on the map, or
/// `walker`'s type does not move.
pub(crate) fn gives_way_to_walker(world: &World, body: Entity, walker: Entity) -> bool {
    let walking = bearing_in(world, walker, State::Walking(Heading::Unaimed));
    contact::gives_way(bearing(world, body), walking, meeting(world, body, walker))
}

/// A body near another, as contact reads it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NearBody {
    /// What it is doing.
    pub(crate) bearing: Bearing,
    /// How it and the body it is near meet.
    pub(crate) meeting: Meeting,
    /// The circle it meets contact with: its own ([`contact_circle`]), or
    /// that of the ground it reserves ([`reserved_body`]).
    pub(crate) shape: Shape,
}

/// The bodies near a move of `entity`'s `body` to `to`: those holding a claim
/// on `layers` on a cell within one of the cells the body covers before or
/// after the move, and the ground they reserve as the fixed body it holds
/// ([`reserved_body`]), each only where the layers it occupies meet
/// `layers`, in simulation-id order. A body that is not a circle is left to
/// the grid.
///
/// Panics if `entity` is not a simulation entity.
pub(crate) fn bodies_near(
    world: &World,
    entity: Entity,
    layers: LayerMask,
    body: Shape,
    to: FixedUVec2,
) -> Vec<NearBody> {
    let grid = world.resource::<Map>().nav_grid();
    let covered = body.cell_bounds().union(body.moved_to(to).cell_bounds());
    let near = CellRect::new(
        CellPos::new(
            covered.origin.x.saturating_sub(1),
            covered.origin.y.saturating_sub(1),
        ),
        CellSize::new(covered.size.width + 2, covered.size.height + 2),
    );
    let own = simulation_id(world, entity).0;
    let mut holders: Vec<u32> = layers
        .layers()
        .flat_map(|layer| {
            near.cells()
                .flat_map(move |cell| grid.claim_holders(layer, cell).iter().copied())
        })
        .filter(|&holder| holder != own)
        .collect();
    holders.sort_unstable();
    holders.dedup();
    let index = world.resource::<EntityIndex>();
    holders
        .into_iter()
        .filter_map(|holder| index.alive(SimulationId(holder)))
        .flat_map(|other| {
            let meeting = meeting(world, other, entity);
            let own = contact_circle(world, other)
                .filter(|_| form_of(world, other).occupies() & layers != LayerMask::EMPTY)
                .map(|circle| NearBody {
                    bearing: bearing(world, other),
                    meeting,
                    shape: circle,
                });
            let reserved = reserved_body(world, other)
                .filter(|reserved| reserved.mover.layers & layers != LayerMask::EMPTY)
                .map(|reserved| NearBody {
                    bearing: reserved.bearing,
                    meeting,
                    shape: reserved.shape(),
                });
            own.into_iter().chain(reserved)
        })
        .collect()
}

/// Whether `entity` bears the buff `id` now. An entity with no buffs bears
/// none.
pub fn bears(world: &World, entity: Entity, id: EntityBuffId) -> bool {
    world
        .entity(entity)
        .get::<BuffsComponent>()
        .is_some_and(|buffs| buffs.contains(id))
}

/// What `player` lays over every unit it owns: the entity modifiers of each
/// of its active buffs, once for each stack, then those applied to it.
pub fn owner_entity_modifiers(world: &World, player: PlayerId) -> Vec<EntityModifiers> {
    owner_entity_modifiers_of(
        world.resource::<ContentRegistry>(),
        world.resource::<PlayerBuffs>(),
        world.resource::<PlayerStats>(),
        player,
    )
}

/// What `player` lays over every unit it owns, read from the player buffs
/// and the player stats given: as [`owner_entity_modifiers`].
pub fn owner_entity_modifiers_of(
    registry: &ContentRegistry,
    player_buffs: &PlayerBuffs,
    player_stats: &PlayerStats,
    player: PlayerId,
) -> Vec<EntityModifiers> {
    let mut entity_modifiers: Vec<EntityModifiers> = player_buffs
        .active(player)
        .flat_map(|(id, stacks)| {
            registry
                .player_buff_def(id)
                .entity_modifiers
                .iter()
                .map(move |modifiers| modifiers.repeated(stacks))
        })
        .collect();
    entity_modifiers.extend(player_stats.entity_modifiers(player).iter().cloned());
    entity_modifiers
}

/// Whether `entity` can carry the buff `id`: it carries every stat the buff's
/// modifiers name. An effect that names no stat asks for none; an entity with
/// no stat store carries none.
pub fn can_carry(world: &World, entity: Entity, id: EntityBuffId) -> bool {
    let Some(stats) = world.entity(entity).get::<StatsComponent>() else {
        return false;
    };
    let def = world.resource::<ContentRegistry>().entity_buff_def(id);
    def.effects.iter().all(|effect| match effect {
        EntityEffect::Modifiers(modifiers) => modifiers
            .modifiers()
            .iter()
            .all(|modifier| stats.has(modifier.stat)),
        EntityEffect::Disable | EntityEffect::Conceal => true,
    })
}

/// Whether something conceals `entity` now: its type, an active buff, or a
/// field it declares a concealing effect for.
pub fn concealed(world: &World, entity: Entity) -> bool {
    let def = of(world, entity);
    match def.concealment {
        Concealment::Concealed => true,
        // Most entities are exposed by type, carry no buff and declare no
        // concealing effect: they are done in two reads.
        Concealment::Exposed => {
            buff_effect_applies(world, entity, |effect| {
                matches!(effect, EntityEffect::Conceal)
            }) || fields::concealed_of(world, def, entity)
        }
    }
}

/// Whether a change of form is under way on `entity`: it wears its origin or
/// an interim form until the change lands. Apart from its [`Operation`] — a
/// switched-off entity changes form all the same, and one changing form
/// still operates.
pub fn changing(world: &World, entity: Entity) -> bool {
    world
        .entity(entity)
        .get::<MorphComponent>()
        .is_some_and(|morph| morph.is_under_way())
}

/// Whether a change of form under way on `entity` holds ground reserved for
/// the form it lands in.
pub fn reserving(world: &World, entity: Entity) -> bool {
    reservation(world, entity).is_some()
}

/// The ground a change of form under way on `entity` holds ahead, if any.
pub fn reservation(world: &World, entity: Entity) -> Option<Reservation> {
    world
        .entity(entity)
        .get::<MorphComponent>()
        .and_then(MorphComponent::as_under_way)
        .and_then(|under_way| under_way.reservation)
}

/// Whether a change of form is under way on `entity` while it still wears the
/// form the change started from: a change with no interim form.
pub fn changing_in_origin(world: &World, entity: Entity) -> bool {
    world
        .entity(entity)
        .get::<MorphComponent>()
        .is_some_and(|morph| morph.is_under_way() && morph.from == type_id(world, entity))
}

/// Returns the [`Operation`] `entity` is in. One off the map waiting on a cell
/// is [`Operation::Stranded`] before anything else is asked; one still rising
/// is [`Operation::Rising`] whatever the fields say about it or the dock it
/// stands in.
pub fn operation(world: &World, entity: Entity) -> Operation {
    if pending_reveal(world, entity) {
        Operation::Stranded
    } else if rising(world, entity) {
        Operation::Rising
    } else if fields::disabled(world, entity) {
        Operation::Disabled(Outage::Field)
    } else if buff_effect_applies(world, entity, |effect| {
        matches!(effect, EntityEffect::Disable)
    }) {
        Operation::Disabled(Outage::Buff)
    } else if annex::idles_alone(world, entity) {
        Operation::Disabled(Outage::Orphaned)
    } else {
        Operation::Operating
    }
}

/// Every order in `entity`'s queue, front first, sub-orders included. Empty
/// for an entity with no queue.
pub fn orders(world: &World, entity: Entity) -> Vec<Order> {
    world
        .entity(entity)
        .get::<OrderQueueComponent>()
        .map_or_else(Vec::new, |queue| {
            queue.0.iter().map(|entry| entry.order.clone()).collect()
        })
}

/// The terms of the change of form `morph` is under, read from the type that
/// declared it — which the entity may no longer be, when it wears an interim
/// form.
pub fn morph_terms(world: &World, morph: &MorphComponent) -> Option<MorphTransition> {
    world
        .resource::<ContentRegistry>()
        .def(morph.from)
        .morphs
        .iter()
        .find(|transition| transition.into_type() == morph.into)
        .cloned()
}

/// The form a change on `entity` is declared on: the one it changes from
/// when a change is under way, its own otherwise.
pub fn morph_origin(world: &World, entity: Entity) -> EntityTypeId {
    world
        .entity(entity)
        .get::<MorphComponent>()
        .filter(|morph| morph.is_under_way())
        .map_or_else(|| type_id(world, entity), |morph| morph.from)
}

/// What a declared quantity comes to for `entity`: a constant is what it
/// says, and a stat names the entity's effective value.
///
/// Panics if `entity` carries no such stat — content registration checks that
/// whoever reads a quantity carries the stat it names.
pub fn quantity(world: &World, entity: Entity, quantity: Quantity) -> FixedU64 {
    world
        .entity(entity)
        .get::<StatsComponent>()
        .expect("simulation entity must have a stat store")
        .quantity(quantity)
        .expect("the capability pairs the entity with this stat")
}

/// What a declared quantity of ticks comes to for `entity`: a constant is
/// what it says, and a stat names the entity's effective value, rounded up.
///
/// Panics if `entity` carries no such stat — content registration checks that
/// whoever reads a quantity carries the stat it names.
pub fn quantity_ticks(world: &World, entity: Entity, quantity: Quantity) -> u32 {
    world
        .entity(entity)
        .get::<StatsComponent>()
        .expect("simulation entity must have a stat store")
        .quantity_ticks(quantity)
        .expect("the capability pairs the entity with this stat")
}

/// What a declared quantity comes to for an instance of `def` as authored: a
/// constant is what it says, and a stat names the type's base value.
///
/// Panics if `def` carries no such stat — content registration checks that
/// whoever reads a quantity carries the stat it names.
pub fn base_quantity(def: &EntityTypeDef, quantity: Quantity) -> FixedU64 {
    match quantity {
        Quantity::Constant(value) => value,
        Quantity::Stat(stat) => def
            .base_stat(stat)
            .expect("the capability pairs the type with this stat"),
    }
}

/// What a declared quantity of ticks comes to for an instance of `def` as
/// authored: a constant is what it says, and a stat names the type's base
/// value, rounded up.
///
/// Panics if `def` carries no such stat — content registration checks that
/// whoever reads a quantity carries the stat it names.
pub fn base_quantity_ticks(def: &EntityTypeDef, quantity: Quantity) -> u32 {
    match quantity {
        Quantity::Constant(value) => value.saturating_ceil().to_num::<u32>(),
        Quantity::Stat(stat) => def
            .base_ticks(stat)
            .expect("the capability pairs the type with this stat"),
    }
}

/// What a declared area comes to for `entity`: a constant is what it says,
/// and a stat names the entity's effective value.
///
/// Panics if `entity` carries no such stat — content registration checks that
/// whoever reads an area carries the stat it names.
pub fn resolve_area(world: &World, entity: Entity, area: Area) -> ResolvedArea {
    world
        .entity(entity)
        .get::<StatsComponent>()
        .expect("simulation entity must have a stat store")
        .area(area)
        .expect("the capability pairs the entity with this stat")
}

/// The whole cells a declared area reaches out for `entity`, measured from a
/// footprint's own cells: `Inside` is `0`, and `Around` its cells truncated.
///
/// Panics as [`resolve_area`] does.
pub fn area_reach(world: &World, entity: Entity, area: Area) -> u32 {
    resolve_area(world, entity, area).reach()
}

/// The whole cells a declared area reaches out for a fresh instance of `def`
/// under `owned`, what its owner lays over every unit it owns, measured from
/// a footprint's own cells: `Inside` is `0`, and `Around` its cells
/// truncated, a stat naming the type's base value with those modifiers folded
/// in. Left out: what the instance would stand on, and the type's own
/// passives.
///
/// Panics if `def` carries no such stat — content registration checks that
/// whoever reads an area carries the stat it names.
pub fn owned_area_reach(
    registry: &ContentRegistry,
    def: &EntityTypeDef,
    owned: &[EntityModifiers],
    area: Area,
) -> u32 {
    let mut stats = StatsComponent::default();
    for (stat, value) in def.base_stats.iter() {
        stats.set_base(stat, value);
    }
    let modifiers: Vec<EntityModifier> = owned
        .iter()
        .flat_map(|modifiers| modifiers.modifiers().iter().copied())
        .collect();
    stats.recompute(&modifiers, registry.entity_stat_defs());
    stats
        .area(area)
        .expect("the capability pairs the type with this stat")
        .reach()
}

/// What a declared quantity of whole units comes to for `entity`: a constant
/// is what it says, and a stat names the entity's effective value, truncated.
///
/// Panics if `entity` carries no such stat — content registration checks that
/// whoever reads a quantity carries the stat it names.
pub fn quantity_count(world: &World, entity: Entity, quantity: Quantity) -> u32 {
    world
        .entity(entity)
        .get::<StatsComponent>()
        .expect("simulation entity must have a stat store")
        .quantity_count(quantity)
        .expect("the capability pairs the entity with this stat")
}

/// What `entity`, standing on the grid, marks there (see [`Form::mark_at`]):
/// on the cell model, a body mid-crossing marks the anchor its crossing
/// claimed.
///
/// Panics for a body off the grid — hidden, or seated in a berth — and for a
/// cell-model body off its cells with no walk stepping it on.
pub fn grid_mark(world: &World, entity: Entity) -> Option<GridMark> {
    assert!(
        stands_on_grid(world, entity),
        "a body read for its grid mark stands on the grid"
    );
    form_of(world, entity).mark_at(simulation_id(world, entity), grid_anchor(world, entity))
}

/// The cells `entity` marks on the grid on any of `layers` — its claim, or a
/// static body's stamp (see [`grid_mark`]): `None` for a body off the grid,
/// for one that marks no cells, and for one on none of `layers`.
///
/// Panics as [`grid_mark`] does for a cell-model body off its cells.
pub fn claim_on(world: &World, entity: Entity, layers: LayerMask) -> Option<CellRect> {
    if !stands_on_grid(world, entity) {
        return None;
    }
    grid_mark(world, entity)
        .filter(|mark| mark.layers & layers != LayerMask::EMPTY)
        .map(|mark| mark.footprint)
}

/// The shape a body of `form` stands and routes with.
pub fn mover_shape(registry: &ContentRegistry, form: Form) -> MoverShape {
    let location = form.location_def();
    let domain = registry.domain_def(location.domain());
    MoverShape::new(
        domain.terrains().mask(registry),
        domain.layer(),
        location.occupies(),
        form.extent(),
        domain.cliff_crossing(),
    )
}

/// The shape `entity` stands and routes with in the form it has now.
///
/// Panics if `entity` is not a simulation entity, and as [`Form::of`] does.
pub fn mover_shape_of(world: &World, entity: Entity) -> MoverShape {
    mover_shape(world.resource::<ContentRegistry>(), form_of(world, entity))
}

/// `def`'s body on this game's map ([`Form::of`]).
///
/// Panics as [`Form::of`] does.
pub fn form(world: &World, def: &EntityTypeDef) -> Form {
    Form::of(def, world.resource::<Map>().movement_model())
}

/// `entity`'s body in the form it has now (see [`form`]).
///
/// Panics if `entity` is not a simulation entity, and as [`Form::of`] does.
pub fn form_of(world: &World, entity: Entity) -> Form {
    form(world, of(world, entity))
}

/// `def`'s body on this game's map, or `None` for a type that stands nowhere
/// ([`Form::checked`]).
///
/// Panics as [`Form::checked`] does.
pub fn checked_form(world: &World, def: &EntityTypeDef) -> Option<Form> {
    Form::checked(def, world.resource::<Map>().movement_model())
}

/// `entity`'s body in the form it has now, or `None` for a type that stands
/// nowhere (see [`checked_form`]).
///
/// Panics if `entity` is not a simulation entity, and as [`Form::checked`]
/// does.
pub fn checked_form_of(world: &World, entity: Entity) -> Option<Form> {
    checked_form(world, of(world, entity))
}

/// Where `entity` stands: its body's middle.
///
/// Panics if `entity` is not a simulation entity, or is off the map: a hidden
/// entity stands nowhere, and [`whereabouts`] is the read for one that may be.
pub fn position(world: &World, entity: Entity) -> FixedUVec2 {
    world
        .entity(entity)
        .get::<LocationComponent>()
        .expect("an entity on the map has a location; a hidden one is read by whereabouts")
        .position
}

/// Whether `entity` is walking: a walk of its own is under way.
pub fn walking(world: &World, entity: Entity) -> bool {
    world.entity(entity).contains::<MoveComponent>()
}

/// Where `entity` is: its position while it stands on the map; off it, the
/// whereabouts of what it is [`inside`]; waiting beside a container gone from
/// the world, the middle of its place anchored at the footprint its return last
/// searched, held on the map; otherwise where it went in.
///
/// An entity carries a location or the hidden marker, never both and never
/// neither; what it is inside may itself be inside a job.
///
/// Panics if `entity` is not a simulation entity, or its boarding names no
/// living transporter.
pub fn whereabouts(world: &World, entity: Entity) -> FixedUVec2 {
    if let Some(location) = world.entity(entity).get::<LocationComponent>() {
        return location.position;
    }
    match inside(world, entity) {
        Some(container) => whereabouts(world, container),
        None => match waiting_beside(world, entity) {
            Some((Beside::Container(_), last)) => world
                .resource::<Map>()
                .location_at_clamped(last.origin, extent(world, entity))
                .middle(),
            Some((Beside::WentIn | Beside::Footprint(_) | Beside::Berth { .. }, _)) | None => {
                went_in(world, entity).position
            }
        },
    }
}

/// The footprint of `entity`'s body at its [`whereabouts`], held on the map
/// where the whereabouts are a container's middle a body of `entity`'s size
/// would reach past an edge from.
///
/// Panics if `entity` is not a simulation entity, or its type declares no
/// location.
pub fn whereabouts_rect(world: &World, entity: Entity) -> CellRect {
    world
        .resource::<Map>()
        .location_clamped(whereabouts(world, entity), extent(world, entity))
        .footprint()
}

/// What `entity` is off the map inside: the transporter it rides, the job it
/// works hidden inside, or, waiting off the map for a cell, the container its
/// return is set down beside — each while it is in the world. `None` for an
/// entity on the map, one inside a link, or one inside nothing that remains.
///
/// Read from the marker's [`Inside`].
///
/// Panics if `entity` is not a simulation entity, or its boarding names no
/// living transporter.
pub fn inside(world: &World, entity: Entity) -> Option<Entity> {
    let entity_ref = world.entity(entity);
    let hidden = entity_ref.get::<HiddenComponent>()?;
    let index = world.resource::<EntityIndex>();
    match hidden.inside {
        Inside::Transporter(holder) => Some(
            index
                .alive(holder)
                .expect("a boarding names a living holder"),
        ),
        Inside::Job(job) => {
            let job = index.any(job)?;
            assert_ne!(job, entity, "nothing works hidden inside itself");
            Some(job)
        }
        Inside::Waiting { beside, .. } => match beside {
            Beside::Container(id) => index.any(id),
            Beside::WentIn | Beside::Footprint(_) | Beside::Berth { .. } => None,
        },
        // A link is no entity.
        Inside::Link(_) | Inside::Nothing => None,
    }
}

/// The cells `entity` stands on ([`standing_rect`]), or, off the map, those of
/// what it is [`inside`] out to the first that stands; once nothing it is inside
/// remains, the footprint a deferred return beside a container last searched,
/// else where it went in.
///
/// Panics if `entity` is not a simulation entity, or its type declares no
/// location.
pub fn outer_rect(world: &World, entity: Entity) -> CellRect {
    if world.entity(entity).contains::<LocationComponent>() {
        return standing_rect(world, entity);
    }
    match inside(world, entity) {
        Some(container) => outer_rect(world, container),
        None => match waiting_beside(world, entity) {
            Some((Beside::Container(_), last)) => last,
            Some((Beside::WentIn | Beside::Footprint(_) | Beside::Berth { .. }, _)) | None => {
                went_in_rect(world, entity)
            }
        },
    }
}

/// The footprint `entity` is set down beside: the one `beside` names; once
/// that is gone, the one a deferred return beside it last searched, else where
/// the entity went in — or stands, for one still on the map.
///
/// Panics if `entity` is not a simulation entity, or its type declares no
/// location.
pub fn beside_rect(world: &World, entity: Entity, beside: Beside) -> CellRect {
    match beside {
        Beside::Container(id) => match world.resource::<EntityIndex>().any(id) {
            Some(container) => outer_rect(world, container),
            None => match waiting_beside(world, entity) {
                Some((Beside::Container(waiting_id), last)) if waiting_id == id => last,
                Some((
                    Beside::Container(_)
                    | Beside::WentIn
                    | Beside::Footprint(_)
                    | Beside::Berth { .. },
                    _,
                ))
                | None => own_rect(world, entity),
            },
        },
        Beside::WentIn => own_rect(world, entity),
        Beside::Footprint(rect) => rect,
        Beside::Berth { rect, .. } => rect,
    }
}

/// The footprint a hidden `entity` had where it went in.
///
/// Panics if `entity` is not a simulation entity, is not hidden, or its type
/// declares no location.
pub fn went_in_rect(world: &World, entity: Entity) -> CellRect {
    CellRect::new(went_in_anchor(world, entity), extent(world, entity))
}

/// The anchor a hidden `entity` went in at, held on the map for its size.
///
/// Panics if `entity` is not a simulation entity, is not hidden, or its type
/// declares no location.
pub fn went_in_anchor(world: &World, entity: Entity) -> CellPos {
    world
        .resource::<Map>()
        .location_clamped(went_in(world, entity).position, extent(world, entity))
        .anchor()
}

/// `entity` as contact meets it: where it stands, the circle it meets
/// contact with (see [`contact_circle`]), the shape it moves as, and how
/// contact may displace it ([`bearing`]).
///
/// Panics if `entity` is not a body standing on the grid as a circle.
pub(crate) fn body(world: &World, entity: Entity) -> Body {
    let def = of(world, entity);
    Body {
        location: location(world, entity),
        radius: contact_circle(world, entity)
            .and_then(|circle| circle.radius())
            .expect("a body contact meets is a circle"),
        mover: mover_shape(world.resource::<ContentRegistry>(), form(world, def)),
        bearing: bearing(world, entity),
    }
}

/// The ground `entity` reserves as contact meets it: a fixed body standing
/// where the reservation says, as the circle it holds; `None` while it
/// reserves no ground, or ground held for a body that is no circle.
///
/// Panics if `entity` is not a simulation entity.
pub(crate) fn reserved_body(world: &World, entity: Entity) -> Option<Body> {
    let reservation = reservation(world, entity)?;
    let radius = match reservation.shape(world.resource::<Map>().movement_model()) {
        Shape::Circle { radius, .. } => radius,
        Shape::Box(_) => return None,
    };
    Some(Body {
        location: reservation.location(),
        radius,
        mover: mover_shape(world.resource::<ContentRegistry>(), reservation.form()),
        bearing: Bearing::Fixed,
    })
}

/// The circle contact meets `entity`'s own body as: its circle around its
/// middle; `None` for a body that is no circle where it stands.
///
/// Panics as [`shape`] does.
pub(crate) fn contact_circle(world: &World, entity: Entity) -> Option<Shape> {
    match shape(world, entity) {
        circle @ Shape::Circle { .. } => Some(circle),
        Shape::Box(_) => None,
    }
}

/// How strongly a mover resists a body of its rank and precedence it meets,
/// from its weight stat.
///
/// Panics if `entity` is not a simulation entity, or carries no weight stat
/// — the registry requires one on every mover.
pub fn weight(world: &World, entity: Entity) -> FixedU64 {
    world
        .entity(entity)
        .get::<StatsComponent>()
        .and_then(|stats| stats.effective(EntityStatId::WEIGHT))
        .expect("movers define a weight stat")
}

/// The current effective value of one of `entity`'s stats, or `None` when it
/// carries no such stat.
pub fn effective_stat(world: &World, entity: Entity, stat: EntityStatId) -> Option<FixedU64> {
    world
        .entity(entity)
        .get::<StatsComponent>()
        .and_then(|stats| stats.effective(stat))
}

/// The current value of `entity`'s `pool`, if it has that pool.
///
/// Panics if `entity` is not a simulation entity.
pub fn pool_value(world: &World, entity: Entity, pool: PoolId) -> Option<FixedU64> {
    world
        .entity(entity)
        .get::<PoolsComponent>()
        .expect("a simulation entity carries a pool store")
        .current(pool)
}

/// Whether `entity` has `pool`.
pub fn has_pool(world: &World, entity: Entity, pool: PoolId) -> bool {
    pool_value(world, entity, pool).is_some()
}

/// Whether some pool of `entity` follows the work of its rise.
pub fn follows_work(world: &World, entity: Entity) -> bool {
    world
        .get::<PoolsComponent>(entity)
        .expect("a simulation entity carries a pool store")
        .follows_work()
}

/// The whole-number value of one of `entity`'s stats.
///
/// Panics if `entity` is not a simulation entity, or carries no such stat —
/// for stats whose presence the caller's capability check already vouches for.
pub fn effective_stat_u32(world: &World, entity: Entity, stat: EntityStatId) -> u32 {
    world
        .entity(entity)
        .get::<StatsComponent>()
        .expect("simulation entity must have a stat store")
        .effective_as_u32(stat)
        .expect("the capability pairs the entity with this stat")
}

/// One of `entity`'s stats counted in ticks: its value rounded up.
///
/// Panics if `entity` is not a simulation entity, or carries no such stat —
/// for stats whose presence the caller's capability check already vouches for.
pub fn effective_ticks(world: &World, entity: Entity, stat: EntityStatId) -> u32 {
    world
        .entity(entity)
        .get::<StatsComponent>()
        .expect("simulation entity must have a stat store")
        .effective_ticks(stat)
        .expect("the capability pairs the entity with this stat")
}

/// The cells `entity`'s body spans on each axis, wherever it is
/// ([`Form::extent`]).
///
/// Panics if `entity` is not a simulation entity, and as [`Form::of`] does.
pub fn extent(world: &World, entity: Entity) -> CellSize {
    form_of(world, entity).extent()
}

/// Where `entity`'s body stands: its position, judged with its size to lie
/// wholly on the map.
///
/// Panics if `entity` is not a simulation entity, is off the map, its type
/// declares no location, or its body reaches past the map's edge.
pub fn location(world: &World, entity: Entity) -> Location {
    world
        .resource::<Map>()
        .location(position(world, entity), extent(world, entity))
}

/// The cells `entity` would be counted on standing where it stands now in the
/// form `def`: the footprint of the place `def` settles at from `entity`'s
/// middle, toward its own anchor ([`settled`]).
///
/// Panics if `entity` is not a simulation entity, is off the map, or `def`
/// declares no location.
pub fn footprint_as(world: &World, entity: Entity, def: &EntityTypeDef) -> CellRect {
    let standing = location(world, entity);
    settled(world, def, standing.middle(), standing.anchor()).footprint()
}

/// Where a body of `def` settles from `middle`, held on the map for its size:
/// on the lattice — its place snapped onto the cells it is counted on there, a
/// half between two cells taking the one nearer `toward` — when it stands
/// still or the cell model keeps every body on it; the place itself
/// otherwise.
///
/// Panics if `def` declares no location.
pub fn settled(
    world: &World,
    def: &EntityTypeDef,
    middle: FixedUVec2,
    toward: CellPos,
) -> Location {
    let form = form(world, def);
    let map = world.resource::<Map>();
    let held = map.location_clamped(middle, form.extent());
    // A standing footprint holds the cells it is anchored at, so a body left
    // between them would be drawn — and would reach — off its own cells; a
    // cell-model mover left there would read as mid-crossing.
    if movement_model::on_lattice(map.movement_model(), form.plane()) {
        held.snapped_toward(toward)
    } else {
        held
    }
}

/// The layer `entity`'s domain puts its body in.
///
/// Panics if `entity` is not a simulation entity, or its type declares no
/// location.
pub fn layer(world: &World, entity: Entity) -> LayerId {
    let location = of(world, entity)
        .location
        .expect("validated content stands somewhere");
    world
        .resource::<ContentRegistry>()
        .domain_def(location.domain())
        .layer()
}

/// The level `entity` stands at: the highest of its layer under its
/// footprint where it stands.
///
/// Panics if `entity` is not a simulation entity, its type declares no
/// location, or a cell it occupies lies off the map — an anchor keeps a
/// footprint on the map.
pub fn level(world: &World, entity: Entity) -> u32 {
    regions::highest_level(
        world.resource::<Map>().nav_grid(),
        layer(world, entity),
        location(world, entity).footprint(),
    )
    .expect("an anchor keeps a footprint on the map")
}

/// The terrains under `entity`'s footprint where it stands.
///
/// Panics if `entity` is not a simulation entity, its type declares no
/// location, it is hidden (off the map), or a cell it occupies lies off the
/// map — an anchor keeps a footprint on the map.
pub fn terrains_under(world: &World, entity: Entity) -> TerrainMask {
    let grid = world.resource::<Map>().nav_grid();
    location(world, entity)
        .footprint()
        .cells()
        .map(|cell| {
            grid.terrain(cell)
                .expect("an anchor keeps a footprint on the map")
        })
        .fold(TerrainMask::EMPTY, |under, terrain| under | terrain)
}

/// The cells `entity` stands on, per [`body::standing_rect`] — what a reach
/// measure takes for either side, the one reaching and the one reached.
///
/// Panics if `entity` is not a simulation entity, or its type declares no
/// location.
pub fn standing_rect(world: &World, entity: Entity) -> CellRect {
    body::standing_rect(location(world, entity))
}

/// `entity`'s exact shape where it stands: under the continuous model a
/// body's circle of its radius around its position; on the cell model, for
/// a static entity, or for a body measured by its cells, the box of its
/// bounds.
///
/// Panics if `entity` is not a simulation entity, is off the map (a hidden
/// one stands nowhere), or its type declares no location.
pub fn shape(world: &World, entity: Entity) -> Shape {
    shape_of(world, entity, location(world, entity))
}

/// The shape `entity` would have standing anchored at `anchor`, as
/// [`shape`] gives it where it stands.
///
/// Panics as [`shape`] does, and if a body of `entity`'s size anchored at
/// `anchor` does not lie wholly on the map.
pub fn shape_at(world: &World, entity: Entity, anchor: CellPos) -> Shape {
    let at = world
        .resource::<Map>()
        .location_at(anchor, extent(world, entity));
    shape_of(world, entity, at)
}

/// The cells `entity`'s body stands on for questions about the grid, in
/// row-major order: for a mover on the continuous model the cells its
/// [`shape`] overlaps where it stands; for any other body the cells its
/// shape overlaps at the anchor it holds the grid at — the cells it marks
/// there (its claim, or a static body's stamp), or for one that marks none
/// those at the anchor it steps to. `None` for a body off the grid:
/// seated in a berth or hidden.
///
/// Panics as [`shape`] does, and as [`grid_mark`] does for a cell-model body
/// off its cells.
pub fn body_cells(world: &World, entity: Entity) -> Option<Vec<CellPos>> {
    if !stands_on_grid(world, entity) {
        return None;
    }
    let model = world.resource::<Map>().movement_model();
    let shape = if movement_model::on_lattice(model, Plane::of(of(world, entity))) {
        shape_at(world, entity, grid_anchor(world, entity))
    } else {
        shape(world, entity)
    };
    Some(shape.cells())
}

/// The cells a placement on `plane` measures `entity` by: for a footprint
/// on the static plane the whole cells its [`shape`]'s bounds lie over
/// ([`Shape::cell_bounds`]); for one on the claim plane its claim, or the
/// cells it stands across when it claims none.
///
/// Panics as [`shape`] and [`grid_mark`] do.
pub fn measured_rect(world: &World, entity: Entity, plane: Plane) -> CellRect {
    match plane {
        Plane::Static => shape(world, entity).cell_bounds(),
        Plane::Claim => match grid_mark(world, entity) {
            Some(mark) => mark.footprint,
            None => standing_rect(world, entity),
        },
    }
}

/// Moves `entity`'s body to `location`.
///
/// Panics if `entity` is not a simulation entity, is off the map, or
/// `location` is the place of a body of another size than `entity`'s.
pub(crate) fn set_location(world: &mut World, entity: Entity, location: Location) {
    assert_eq!(
        location.size(),
        extent(world, entity),
        "a body moves to a place of its own size"
    );
    world
        .get_mut::<LocationComponent>(entity)
        .expect("a body moved on the map stands on it")
        .position = location.middle();
}

/// Moves `entity`'s body onto the cells anchored at `anchor`.
///
/// Panics if `entity` is not a simulation entity, is off the map, its type
/// declares no location, or its footprint there would reach past the map's
/// edge.
pub(crate) fn set_anchor(world: &mut World, entity: Entity, anchor: CellPos) {
    let location = world
        .resource::<Map>()
        .location_at(anchor, extent(world, entity));
    set_location(world, entity, location);
}

/// Every layer the weapons `entity` carries reach between them — the weapon its
/// body points and every turret's.
pub fn weapon_targets(world: &World, entity: Entity) -> LayerMask {
    world
        .resource::<ContentRegistry>()
        .targets_of(of(world, entity))
}

/// What the weapon `entity` points itself reaches, and nothing its turrets do.
pub fn body_weapon_targets(world: &World, entity: Entity) -> LayerMask {
    of(world, entity)
        .attack
        .as_ref()
        .map_or(LayerMask::EMPTY, |attack| attack.weapon().targets())
}

/// How far the furthest-reaching weapon `entity` carries can hit.
pub fn weapon_range(world: &World, entity: Entity) -> u32 {
    longest(
        world,
        entity,
        EntityStatId::ATTACK_RANGE,
        |reads| reads.range,
        |_, _| true,
    )
}

/// How far the furthest-noticing weapon `entity` carries engages on its own
/// initiative.
pub fn notice_range(world: &World, entity: Entity) -> u32 {
    longest(
        world,
        entity,
        EntityStatId::ACQUIRE_RANGE,
        |reads| reads.acquire_range,
        |_, _| true,
    )
}

/// How far the furthest-reaching weapon that can serve `target` shoots — every
/// weapon that reaches its layers, or, for a bare cell (`None`), every one whose
/// shots are sent to a place.
///
/// This is the distance an ordered attack closes to, so a body never stops at
/// the reach of a weapon that could not join this fight — an escort with a long
/// gun for the air still walks its short one onto what crawls.
pub fn weapon_range_serving(world: &World, entity: Entity, target: Option<Entity>) -> u32 {
    longest(
        world,
        entity,
        EntityStatId::ATTACK_RANGE,
        |reads| reads.range,
        serves(world, target),
    )
}

/// How far the furthest-noticing weapon that can serve `target` engages on its
/// own initiative — the reach [`weapon_range_serving`] filters, applied to the
/// notice instead.
pub fn notice_range_serving(world: &World, entity: Entity, target: Option<Entity>) -> u32 {
    longest(
        world,
        entity,
        EntityStatId::ACQUIRE_RANGE,
        |reads| reads.acquire_range,
        serves(world, target),
    )
}

/// Whether contact moves `entity` by nothing: it never walks, is rising or is
/// changing form on ground it reserved.
///
/// Panics if `entity` is not a simulation entity.
fn fixed(world: &World, entity: Entity) -> bool {
    rising(world, entity) || reserving(world, entity) || !of(world, entity).can_move()
}

/// Whether a weapon can serve a fight against `target`: it reaches the target's
/// layers, or, for a bare cell (`None`), its shots are sent to a place.
fn serves(world: &World, target: Option<Entity>) -> impl Fn(&ContentRegistry, &Weapon) -> bool {
    move |registry, weapon| match target {
        Some(target) => targeting::reaches(registry, weapon.targets(), of(world, target)),
        None => registry.weapon_aims_at_cells(weapon),
    }
}

/// The longest of one number across the weapons `entity` carries that `serves`
/// keeps: what the body as a whole reaches, or notices. The body's own weapon
/// reads `body_reads` — the standard stat, its by definition — and each turret
/// the stat its own definition names, picked by `turret_reads`.
///
/// Zero where none is kept — reachable only when a morph takes the serving
/// weapon away mid-fight. An order on a named target then ends on its every-tick
/// reachability check; one on a bare cell holds at a zero reach, which walks the
/// body no further than adjacency, until it is canceled.
fn longest(
    world: &World,
    entity: Entity,
    body_reads: EntityStatId,
    turret_reads: impl Fn(TurretStats) -> EntityStatId,
    serves: impl Fn(&ContentRegistry, &Weapon) -> bool,
) -> u32 {
    let registry = world.resource::<ContentRegistry>();
    let def = of(world, entity);
    let body = def
        .attack
        .as_ref()
        .map(|attack| (attack.weapon(), body_reads));
    let turrets = def.turrets.iter().map(|mount| {
        let turret = registry.turret_def(mount.turret());
        (turret.weapon(), turret_reads(turret.stats()))
    });
    body.into_iter()
        .chain(turrets)
        .filter(|(weapon, _)| serves(registry, weapon))
        .map(|(_, stat)| effective_stat_u32(world, entity, stat))
        .max()
        .unwrap_or(0)
}

/// Where a hidden `entity` went off the map. Panics for one on the map.
fn went_in(world: &World, entity: Entity) -> &LocationComponent {
    &world
        .entity(entity)
        .get::<HiddenComponent>()
        .expect("an entity with no location is hidden")
        .went_in
}

/// What a waiting `entity`'s return searches beside and the footprint it last
/// searched, or `None` for one on the map or not waiting.
fn waiting_beside(world: &World, entity: Entity) -> Option<(Beside, CellRect)> {
    match world.entity(entity).get::<HiddenComponent>()?.inside {
        Inside::Waiting { beside, last, .. } => Some((beside, last)),
        Inside::Transporter(_) | Inside::Job(_) | Inside::Link(_) | Inside::Nothing => None,
    }
}

/// The footprint `entity` stands on, or, off the map, the one it went in by.
fn own_rect(world: &World, entity: Entity) -> CellRect {
    if hidden(world, entity) {
        went_in_rect(world, entity)
    } else {
        location(world, entity).footprint()
    }
}

/// What a movable `entity` is doing as contact reads it: inert while it is
/// not operating, whatever its stance or order; walking while it has a walk,
/// toward where the walk aims ([`walk_aim`]), with no heading while it has no
/// waypoint or stands on its aim; planted while it stands its ground;
/// working while it runs an order; idle otherwise.
///
/// Panics if `entity` is not a simulation entity, is off the map, or is
/// rising.
fn state(world: &World, entity: Entity) -> State {
    match operation(world, entity) {
        Operation::Operating => {}
        Operation::Disabled(_) | Operation::Stranded => return State::Inert,
        Operation::Rising => unreachable!("a rising body is fixed"),
    }
    if let Some(walk) = world.entity(entity).get::<MoveComponent>() {
        let ordered = world
            .entity(entity)
            .get::<OrderQueueComponent>()
            .and_then(|queue| queue.front())
            .and_then(|entry| entry.order.move_goal());
        let location = location(world, entity);
        let heading = match walk_aim(world, walk, ordered, location.size()) {
            Some(aim) => {
                let position = location.middle();
                Heading::toward(FixedVec2::new(
                    aim.x.to_num::<FixedI64>() - position.x.to_num::<FixedI64>(),
                    aim.y.to_num::<FixedI64>() - position.y.to_num::<FixedI64>(),
                ))
            }
            None => Heading::Unaimed,
        };
        return State::Walking(heading);
    }
    if stands_ground(world, entity) {
        return State::Planted;
    }
    if idle(world, entity) {
        State::Idle
    } else {
        State::Working
    }
}

/// The shape `entity` has standing at `at` (see [`shape`]): under the
/// continuous model the circle its type declares, else its box.
fn shape_of(world: &World, entity: Entity, at: Location) -> Shape {
    form_of(world, entity).shape_at(world.resource::<Map>().movement_model(), at)
}

/// The anchor `entity` holds the grid at: on the cell model a body
/// mid-crossing holds the anchor its crossing steps to, else the anchor it
/// stands at.
///
/// Panics for a cell-model body off its cells with no walk stepping it on:
/// a body standing on the grid keeps to the cell lattice but for a crossing.
fn grid_anchor(world: &World, entity: Entity) -> CellPos {
    let standing = location(world, entity);
    match world.resource::<Map>().movement_model() {
        MovementModel::Cell if standing.is_mid_crossing() => world
            .entity(entity)
            .get::<MoveComponent>()
            .and_then(|movement| movement.path.last().copied())
            .expect("a cell-model body off its cells is crossing toward the anchor it steps to"),
        MovementModel::Cell | MovementModel::Continuous => standing.anchor(),
    }
}

/// `precedence` as contact ranks it, its level resolved by `level`.
fn precedence_as(
    precedence: Precedence,
    level: impl FnOnce(Quantity) -> FixedU64,
) -> body::Precedence {
    match precedence {
        Precedence::Level(quantity) => body::Precedence::Level(level(quantity)),
        Precedence::Absolute => body::Precedence::Absolute,
    }
}
