//! Folding the tick's announcements into the per-player tallies.
//!
//! The one place that knows what counts as a statistic.

use std::collections::BTreeMap;

use bevy_ecs::{change_detection::Mut, world::World};
use ferrets_content::{morph::MorphReason, registry::ContentRegistry};

use crate::{
    components::rise::RiseOrigin,
    entity_def,
    entity_index::EntityIndex,
    events::{DeathCause, EventRecord, SimulationEvent, SpawnCause},
    session::{GameSession, player_id::PlayerId},
    simulation_id::SimulationId,
    statistics::Statistics,
};

/// Whose kill a loss is.
enum Loss {
    /// This player's kill.
    Credited(PlayerId),
    /// Nobody's kill: a neutral attacker, or a health pool drained to nothing.
    Uncredited,
}

/// Folds everything the tick announced into the tallies.
///
/// What an entity is and whose it is are read off the entity an announcement
/// names, which may already be dying — a tick can produce something and kill it
/// before it closes.
pub fn collect(world: &mut World) {
    world.resource_scope(|world, mut statistics: Mut<Statistics>| {
        // Every death the tick announced, by subject. A passenger's death names
        // only the carrier it was inside; the carrier's own death carries the
        // enemy behind both. Collected whole before any folding, so attribution
        // does not depend on the order the two were announced in.
        let mut deaths: BTreeMap<SimulationId, DeathCause> = BTreeMap::new();
        for event in world.resource::<EventRecord>().events() {
            if let SimulationEvent::EntityDied { entity, cause, .. } = event {
                deaths.insert(*entity, *cause);
            }
        }
        for event in world.resource::<EventRecord>().events() {
            fold(world, event, &deaths, &mut statistics);
        }
    });
}

/// Folds one announcement.
fn fold(
    world: &World,
    event: &SimulationEvent,
    deaths: &BTreeMap<SimulationId, DeathCause>,
    statistics: &mut Statistics,
) {
    match event {
        SimulationEvent::EntitySpawned {
            entity,
            owner,
            cause,
        } => {
            // Only what a player finished counts as production: a map placement
            // or a sandbox conjuring was not their doing, what a death handed
            // on nobody made, and a founded site or a unit warped in is
            // counted once it has risen instead.
            let produced = match cause {
                SpawnCause::Trained { .. } => true,
                SpawnCause::Placed
                | SpawnCause::Founded { .. }
                | SpawnCause::Warped { .. }
                | SpawnCause::Sandbox
                | SpawnCause::Bred { .. }
                | SpawnCause::Bequeathed { .. }
                | SpawnCause::Uncovered { .. }
                // What a cast calls up is the cast's doing, counted no more
                // than the energy that paid for it: a raised skeleton is a
                // spell that lasts a while, not a unit anyone produced.
                | SpawnCause::Raised { .. }
                | SpawnCause::Summoned { .. } => false,
            };
            if !produced {
                return;
            }
            let Some(spawned) = world.resource::<EntityIndex>().any(*entity) else {
                return;
            };
            // Credited to whose it was as it came out: a hand-over later in
            // the tick does not take the production with it.
            if let Some(player) = owner {
                statistics.record_produced(*player, entity_def::type_id(world, spawned));
            }
        }
        SimulationEvent::EntityRisen {
            entity,
            owner,
            origin,
            ..
        } => {
            // A summon rising is the cast's doing, as one arriving standing is.
            match origin {
                RiseOrigin::Founded { .. } | RiseOrigin::Warped { .. } => {}
                RiseOrigin::Summoned { .. } => return,
            }
            let Some(finished) = world.resource::<EntityIndex>().any(*entity) else {
                return;
            };
            // Credited to whose it was as it rose, as a trained one is.
            if let Some(player) = owner {
                statistics.record_produced(*player, entity_def::type_id(world, finished));
            }
        }
        SimulationEvent::EntityDied {
            entity_type,
            owner,
            cause,
            ..
        } => {
            // A loss is something fire took, or a decay: an owner canceling
            // its own construction, a builder spent on its site, or a resource
            // node running dry, is neither a loss nor anyone's kill. A
            // passenger's death traces to whatever brought its carrier down.
            match fire_behind(*cause, deaths) {
                Some(Loss::Credited(killer)) => {
                    if let Some(player) = owner {
                        statistics.record_lost(*player, *entity_type);
                    }
                    // Downing your own or an ally's earns no kill; the victim
                    // already counted it as a loss.
                    let session = world.resource::<GameSession>();
                    if !session.relation(Some(killer), *owner).is_friendly() {
                        statistics.record_killed(killer, *entity_type);
                    }
                }
                Some(Loss::Uncredited) => {
                    if let Some(player) = owner {
                        statistics.record_lost(*player, *entity_type);
                    }
                }
                None => {}
            }
        }
        SimulationEvent::DamageLanded {
            target_owner,
            source,
            amount,
            ..
        } => {
            if let Some(player) = target_owner {
                statistics.record_damage_taken(*player, *amount);
            }
            if let Some(player) = source.side {
                // Damage to your own or an ally's is taken but never dealt.
                let session = world.resource::<GameSession>();
                if !session.relation(Some(player), *target_owner).is_friendly() {
                    statistics.record_damage_dealt(player, *amount);
                }
            }
        }
        SimulationEvent::ResourcesGathered {
            player,
            kind,
            amount,
            ..
        } => statistics.record_gathered(*player, kind, *amount),
        // The cause is carried for a reader that wants spending broken down by
        // reason; these totals are per resource kind, so it is not folded in
        // here.
        SimulationEvent::ResourcesSpent { player, price, .. } => {
            for (kind, amount) in price {
                statistics.record_spent(*player, kind, *amount);
            }
        }
        SimulationEvent::ResourcesRefunded { player, price, .. } => {
            for (kind, amount) in price {
                statistics.record_refunded(*player, kind, *amount);
            }
        }
        SimulationEvent::ResearchCompleted { player, .. } => statistics.record_research(*player),
        SimulationEvent::SkillCast { caster, .. } => {
            let Some(entity) = world.resource::<EntityIndex>().any(*caster) else {
                return;
            };
            if let Some(player) = entity_def::owner(world, entity) {
                statistics.record_skill_cast(player);
            }
        }
        SimulationEvent::PlayerSkillCast { player, .. } => statistics.record_skill_cast(*player),
        SimulationEvent::EntityMorphed {
            entity, from, to, ..
        } => {
            // A change of form counts as production only where the transition
            // declared on the form it started from says so.
            let Some(changed) = world.resource::<EntityIndex>().any(*entity) else {
                return;
            };
            let registry = world.resource::<ContentRegistry>();
            let produced = registry
                .def(*from)
                .morphs
                .iter()
                .find(|transition| transition.into_type() == registry.def(*to).name)
                .is_some_and(|transition| match transition.reason() {
                    MorphReason::Production => true,
                    MorphReason::Change => false,
                });
            if !produced {
                return;
            }
            if let Some(player) = entity_def::owner(world, changed) {
                statistics.record_produced(player, *to);
            }
        }
        // Going off the map and back is not a thing a tally counts: the entity
        // was already counted when it was made. An owner change makes nothing
        // and unmakes nothing either — the same building stands where it
        // stood, under another flag.
        SimulationEvent::EntityHidden { .. }
        | SimulationEvent::EntityRelocated { .. }
        | SimulationEvent::EntityRevealed { .. }
        | SimulationEvent::EntityOwnerChanged { .. }
        // Remains were never anyone's to lose, so spending them is nothing to
        // tally either.
        | SimulationEvent::RemainsSpent { .. } => {}
    }
}

/// Whose kill a death was, or `None` for a death that was no loss.
///
/// A passenger lost with its carrier died to whatever took the carrier down, so
/// the chain of holders is followed to the death that started it. A holder with
/// no announced death of its own ends the chase: nothing traces the loss to a
/// shot.
fn fire_behind(mut cause: DeathCause, deaths: &BTreeMap<SimulationId, DeathCause>) -> Option<Loss> {
    loop {
        match cause {
            DeathCause::Killed { by_owner, .. } => {
                return Some(match by_owner {
                    Some(killer) => Loss::Credited(killer),
                    None => Loss::Uncredited,
                });
            }
            // A passenger lost with its holder is lost to whoever took the
            // holder down, and no loss with a holder removed unannounced; one
            // barred at its holder's owner change and destroyed by its fate is
            // a loss nobody is credited with.
            DeathCause::PassengerLost { holder } => match deaths.get(&holder) {
                Some(holder_cause) => cause = *holder_cause,
                None => return None,
            },
            DeathCause::PassengerBarred { .. } => return Some(Loss::Uncredited),
            // A broodling orphaned by its breeder's death is lost with it; one
            // its breeder's change of form left behind is nobody's loss.
            DeathCause::Orphaned { of: breeder } => match deaths.get(&breeder) {
                Some(breeder_cause) => cause = *breeder_cause,
                None => return None,
            },
            // A health pool drained to nothing — a fading annex, a building
            // burned down — is a loss nobody is credited with.
            DeathCause::Decayed => return Some(Loss::Uncredited),
            DeathCause::Depleted
            // A site called off, or brought down with the builder that was
            // becoming it: that builder's death, if any, is the loss.
            | DeathCause::Canceled
            | DeathCause::Consumed
            | DeathCause::Overbuilt
            | DeathCause::Unseated { .. }
            // A timed life running out is nobody's kill and nobody's loss: a
            // summon was never a standing army.
            | DeathCause::Expired => return None,
        }
    }
}
