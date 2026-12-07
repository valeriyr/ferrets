//! Handing entities over to another player.

use bevy_ecs::{entity::Entity, world::World};
use ferrets_content::{
    brood::{BreederDef, OrphanFate},
    build::BuilderAttendance,
};

use crate::{
    berths,
    beside::Lean,
    brood,
    components::{
        brood::BredComponent,
        hidden::{HiddenComponent, Inside},
        morph::MorphComponent,
        order_queue::CancelPolicy,
        owner::OwnerComponent,
        rally::RallyPointComponent,
        rise::{RiseAttendance, RisingComponent},
        transport::TransporterComponent,
    },
    control_groups::ControlGroups,
    entity_def,
    entity_index::EntityIndex,
    events::{DeathCause, EventRecord, SimulationEvent},
    field_cover,
    game_loop::orders,
    selection::Selection,
    session::{GameSession, player_id::PlayerId},
    simulation_id::SimulationId,
    spawn::{self, GatewayLoss},
};

/// Hands `entity` to `to` in an owner change by `by`, announced; a passenger
/// set down leans as `lean` says.
///
/// The entity keeps its health and its pools. Its orders are dropped and what
/// they took stays spent, but for a change of form under way, which goes on
/// for `to`; it leaves every player's selection and control groups, the two
/// stores that hold ids. Its brood and the builders consumed into it
/// go with it. Nothing for an entity already dying: it is not handed over.
///
/// Panics if `to` already owns it, or it rides aboard a transporter or travels
/// inside a link.
pub fn hand_over(world: &mut World, entity: Entity, to: PlayerId, by: SimulationId, lean: Lean) {
    let handover = judge(world, entity, &[], to);
    begin(world, handover, by, lean);
}

/// Who changes hands when `target` and `passengers`, entities aboard it, are
/// handed to `to`: each with the broodlings on its brood and the builders
/// consumed into it, alive, and what those take along in turn.
///
/// Panics if `target` rides aboard a transporter or travels inside a link.
pub(crate) fn judge(
    world: &World,
    target: Entity,
    passengers: &[Entity],
    to: PlayerId,
) -> Handover {
    match world
        .entity(target)
        .get::<HiddenComponent>()
        .map(|hidden| &hidden.inside)
    {
        Some(Inside::Transporter(_)) => {
            panic!("a passenger changes hands only with the transporter it rides aboard")
        }
        Some(Inside::Link(_)) => panic!("an entity inside a link never changes hands"),
        Some(Inside::Job(_) | Inside::Waiting { .. } | Inside::Nothing) | None => {}
    }
    let mut bound = Vec::new();
    for &chosen in passengers.iter().chain([&target]) {
        gather(world, chosen, Part::Chosen, &mut bound);
    }
    let handed: Vec<SimulationId> = bound
        .iter()
        .map(|&(body, _)| entity_def::simulation_id(world, body))
        .collect();
    let bodies = bound
        .into_iter()
        .map(|(entity, part)| Handed {
            entity,
            part,
            tie: tie(world, entity, to, &handed),
        })
        .collect();
    Handover { to, bodies }
}

/// Hands over who `handover` names, in its order, each as [`hand_over`]
/// says; then cuts each one's tie to a breeder left with its old owner. A
/// body no longer alive is skipped in both.
///
/// Panics if `handover`'s player already owns any of them.
pub(crate) fn begin(world: &mut World, handover: Handover, by: SimulationId, lean: Lean) {
    let Handover { to, bodies } = handover;
    for handed in &bodies {
        take(world, handed.entity, handed.part, to, by, lean);
    }
    for handed in bodies {
        // What `take` skipped as dying was not handed over: its ties stay.
        let id = entity_def::simulation_id(world, handed.entity);
        let Some(_) = world.resource::<EntityIndex>().alive(id) else {
            continue;
        };
        if brood::of(world, handed.entity).is_some() {
            untie_left_behind(world, handed.entity, to);
        }
        release_from_breeder(world, handed.entity, handed.tie, lean);
    }
}

/// What becomes of a body's tie to a breeder that stays with its old owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tie {
    /// No breeder left behind ties it.
    Free,
    /// Bred by `breeder` but off its count or not seated: only the tie is cut.
    Cut {
        /// The breeder.
        breeder: SimulationId,
    },
    /// Seated on `breeder`'s count: it leaves as the breeder's orphan terms
    /// say.
    Orphaned {
        /// The breeder.
        breeder: SimulationId,
        /// The breeder's orphan terms.
        fate: OrphanFate,
    },
}

/// What a body is to an owner change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The target or a passenger aboard it: its orders go, but a change of
    /// form under way.
    Chosen,
    /// On the brood of a body handed over: every order goes; it stays tied
    /// and seated.
    Broodling,
    /// Consumed into a rising body handed over: it keeps its build order and
    /// goes on raising the site for its new side.
    ConsumedBuilder,
}

/// One body of a [`Handover`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Handed {
    /// The body.
    entity: Entity,
    /// What it is to the owner change.
    part: Part,
    /// What becomes of its tie to a breeder left with its old owner.
    tie: Tie,
}

/// Who changes hands in one owner change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Handover {
    /// The player they go to.
    to: PlayerId,
    /// Each body in the order it is handed over: the passengers, then the
    /// target, every holder before what it holds.
    bodies: Vec<Handed>,
}

impl Handover {
    /// The bodies its player holds once it is made.
    pub(crate) fn kept(&self) -> impl Iterator<Item = Entity> + '_ {
        self.bodies.iter().filter_map(|handed| match handed.tie {
            Tie::Orphaned {
                fate: OrphanFate::Perish,
                ..
            } => None,
            Tie::Free | Tie::Cut { .. } | Tie::Orphaned { .. } => Some(handed.entity),
        })
    }
}

/// Pushes `entity` as `part`, then what is bound to it, onto `bound`.
fn gather(world: &World, entity: Entity, part: Part, bound: &mut Vec<(Entity, Part)>) {
    bound.push((entity, part));
    let index = world.resource::<EntityIndex>();
    let crew: Vec<Entity> = crew_along(world, entity)
        .into_iter()
        .filter_map(|id| index.alive(id))
        .collect();
    let brood: Vec<Entity> = brood_along(world, entity)
        .into_iter()
        .filter_map(|id| index.alive(id))
        .collect();
    for worker in crew {
        gather(world, worker, Part::ConsumedBuilder, bound);
    }
    for broodling in brood {
        gather(world, broodling, Part::Broodling, bound);
    }
}

/// What becomes of `entity`'s tie to its breeder when it goes to `to` with
/// `handed`.
fn tie(world: &World, entity: Entity, to: PlayerId, handed: &[SimulationId]) -> Tie {
    let Some(bred) = world.entity(entity).get::<BredComponent>() else {
        return Tie::Free;
    };
    let Some(breeder) = world.resource::<EntityIndex>().alive(bred.by) else {
        return Tie::Free;
    };
    if entity_def::owner(world, breeder) == Some(to) || handed.contains(&bred.by) {
        return Tie::Free;
    }
    let id = entity_def::simulation_id(world, entity);
    let counted = brood::broodlings(world, breeder).contains(&id);
    if !counted || !entity_def::attached(world, entity) {
        return Tie::Cut { breeder: bred.by };
    }
    let fate = brood::terms(world, breeder)
        .map(BreederDef::orphans)
        .expect("a breeder with a broodling on its count breeds");
    Tie::Orphaned {
        breeder: bred.by,
        fate,
    }
}

/// Hands `entity` to `to` as `part` of an owner change, its orders dropped as
/// `part` says.
fn take(world: &mut World, entity: Entity, part: Part, to: PlayerId, by: SimulationId, lean: Lean) {
    let from = entity_def::owner(world, entity);
    assert!(
        from != Some(to),
        "an entity is handed only to a player that does not already own it"
    );

    // What is dying under the old owner is not handed over; its death runs on.
    let id = entity_def::simulation_id(world, entity);
    let Some(_) = world.resource::<EntityIndex>().alive(id) else {
        return;
    };
    // The orders go and what they took stays spent; a change of form under way
    // goes on, and only what is queued behind it goes.
    match part {
        Part::Chosen => {
            if entity_def::changing(world, entity) {
                orders::drop_all_but_current(world, entity, CancelPolicy::Force);
            } else {
                orders::drop_all(world, entity, CancelPolicy::Force);
            }
        }
        Part::Broodling => orders::drop_all(world, entity, CancelPolicy::Force),
        Part::ConsumedBuilder => {
            orders::drop_all_but_current(world, entity, CancelPolicy::Force);
        }
    }
    hand_over_one(world, entity, to, by, lean);
}

/// Hands `entity` to `to` as [`hand_over`] does, its orders kept.
fn hand_over_one(world: &mut World, entity: Entity, to: PlayerId, by: SimulationId, lean: Lean) {
    let id = entity_def::simulation_id(world, entity);
    world.resource_mut::<Selection>().remove(id);
    world.resource_mut::<ControlGroups>().remove(id);

    // Announced before the passengers it loses.
    let announced = SimulationEvent::EntityOwnerChanged {
        entity: id,
        entity_type: entity_def::type_id(world, entity),
        from: entity_def::owner(world, entity),
        to,
        by,
        position: entity_def::whereabouts(world, entity),
    };
    world.resource_mut::<EventRecord>().emit(announced);

    // What changing hands costs what it holds: the link it leaves, judged
    // against the old owner's gateways, and the passengers `to` does not
    // admit.
    spawn::settle_gateway(world, entity, GatewayLoss::OwnerChanged { to }, lean);
    settle_unadmitted_passengers(world, entity, to, lean);

    // It drops its rally.
    if let Some(mut rally) = world.get_mut::<RallyPointComponent>(entity) {
        rally.0 = None;
    }
    // What the old owner paid for a change of form under way is not the new
    // owner's to call back.
    if let Some(mut morph) = world.get_mut::<MorphComponent>(entity) {
        morph.make_non_refundable();
    }
    // The field it holds around it is its new owner's.
    field_cover::reassign_cover(world, entity, to);
    world.entity_mut(entity).insert(OwnerComponent::new(to));
}

/// Keeps aboard a transporter handed to `to` only what `to`'s boarding admits;
/// every other passenger follows the transporter's passenger fate, in id
/// order, one set down leaning as `lean` says. Nothing for an entity that
/// carries nobody.
fn settle_unadmitted_passengers(world: &mut World, entity: Entity, to: PlayerId, lean: Lean) {
    let Some((boarding, fate)) = entity_def::of(world, entity)
        .transporter()
        .map(|transporter| (transporter.boarding(), transporter.passenger_fate()))
    else {
        return;
    };
    let passengers = world
        .entity(entity)
        .get::<TransporterComponent>()
        .expect("a transporter type carries a passenger list")
        .passengers
        .clone();
    if passengers.is_empty() {
        return;
    }
    let holder = entity_def::simulation_id(world, entity);

    for id in passengers {
        let Some(passenger) = world.resource::<EntityIndex>().alive(id) else {
            continue;
        };
        let admitted = boarding.contains(
            world
                .resource::<GameSession>()
                .relation(Some(to), entity_def::owner(world, passenger)),
        );
        if admitted {
            continue;
        }
        world
            .entity_mut(entity)
            .get_mut::<TransporterComponent>()
            .expect("a transporter type carries a passenger list")
            .passengers
            .remove(&id);
        spawn::settle_passenger(
            world,
            passenger,
            holder,
            fate,
            DeathCause::PassengerBarred { holder },
            lean,
        );
    }
}

/// Cuts the tie of every entity `breeder` bred that `to`, the breeder's owner
/// now, does not own: one changing form, off the count, stays its owner's.
fn untie_left_behind(world: &mut World, breeder: Entity, to: PlayerId) {
    let breeder = entity_def::simulation_id(world, breeder);
    let tied: Vec<Entity> = world
        .resource::<EntityIndex>()
        .alive_entries()
        .into_iter()
        .map(|(_, other)| other)
        .filter(|&other| {
            world
                .entity(other)
                .get::<BredComponent>()
                .is_some_and(|bred| bred.by == breeder)
                && entity_def::owner(world, other) != Some(to)
        })
        .collect();
    for other in tied {
        world.entity_mut(other).remove::<BredComponent>();
    }
}

/// Carries out what `tie` says of `entity`'s tie to a breeder left behind: the
/// tie is cut; a perishing orphan dies **orphaned**; a lingering one is set
/// down by the berth it sat at, leaning as `lean` says. Nothing for a breeder
/// that died since the judging: its death settled what it bred.
fn release_from_breeder(world: &mut World, entity: Entity, tie: Tie, lean: Lean) {
    let breeder = match tie {
        Tie::Free => return,
        Tie::Cut { breeder } | Tie::Orphaned { breeder, .. } => breeder,
    };
    let Some(held_by) = world.resource::<EntityIndex>().alive(breeder) else {
        return;
    };
    brood::untie(world, held_by, entity);
    match tie {
        Tie::Free => unreachable!("a free body has no tie to cut"),
        Tie::Cut { .. } => {}
        Tie::Orphaned {
            fate: OrphanFate::Perish,
            ..
        } => {
            spawn::despawn_entity(world, entity, DeathCause::Orphaned { of: breeder });
        }
        Tie::Orphaned {
            fate: OrphanFate::Linger(_),
            ..
        } => {
            let berth = berths::seated_berth(world, entity);
            spawn::unseat(world, entity);
            spawn::stand_or_retry(world, entity, berth, lean);
        }
    }
}

/// The broodlings on `entity`'s brood, which change hands with it; none for an
/// entity that breeds nothing.
fn brood_along(world: &World, entity: Entity) -> Vec<SimulationId> {
    brood::of(world, entity).map_or_else(Vec::new, |brood| brood.broodlings.clone())
}

/// The builders consumed into `entity`, a rising site, which change hands
/// with it; none for an entity no consumed builder raises.
fn crew_along(world: &World, entity: Entity) -> Vec<SimulationId> {
    let Some(RiseAttendance::Crew { workers }) = world
        .entity(entity)
        .get::<RisingComponent>()
        .map(|rising| &rising.attendance)
    else {
        return Vec::new();
    };
    workers
        .iter()
        .copied()
        .filter(|&id| {
            world
                .resource::<EntityIndex>()
                .alive(id)
                .is_some_and(
                    |worker| match entity_def::builder_attendance(world, worker) {
                        Some(BuilderAttendance::Consumed) => true,
                        Some(BuilderAttendance::Crew(_) | BuilderAttendance::Unattended) | None => {
                            false
                        }
                    },
                )
        })
        .collect()
}
