//! What the game announced, recorded tick by tick and read back by kind.

use bevy::prelude::{App, FixedLast, IntoScheduleConfigs, Res, ResMut, Resource};

use ferrets_bevy::{
    GameSet,
    content::{entity_type_def::EntityTypeId, price::Price},
    math::fixed_uvec2::FixedUVec2,
    simulation::{
        command::SkillTarget,
        events::{DeathCause, EventRecord, SimulationEvent, SpawnCause, SpendCause},
        session::player_id::PlayerId,
        simulation_id::SimulationId,
    },
};

//
// ─── Recording ────────────────────────────────────────────────────────────────
//

/// Keeps every tick's announcements from now on: a system in [`GameSet`]
/// copies the tick's record before the tick retires it.
pub fn record(app: &mut App) {
    app.insert_resource(Announced(Vec::new()));
    app.add_systems(FixedLast, note.in_set(GameSet));
}

//
// ─── Bodies arriving ──────────────────────────────────────────────────────────
//

/// Every trained unit, as itself, the owner it came out for and the trainer
/// it came out of, in order.
pub fn trained(app: &App) -> Vec<(SimulationId, Option<PlayerId>, SimulationId)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::EntitySpawned {
                entity,
                owner,
                cause: SpawnCause::Trained { trainer },
            } => Some((entity, owner, trainer)),
            _ => None,
        })
        .collect()
}

/// Every construction site founded, as the site and the builder that placed
/// it, in order.
pub fn founded(app: &App) -> Vec<(SimulationId, SimulationId)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::EntitySpawned {
                entity,
                cause: SpawnCause::Founded { builder },
                ..
            } => Some((entity, builder)),
            _ => None,
        })
        .collect()
}

/// Every unit raised from remains, as itself, the owner it rose for, the
/// caster that raised it and the remains it rose from, in order.
pub fn raised(app: &App) -> Vec<(SimulationId, Option<PlayerId>, SimulationId, SimulationId)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::EntitySpawned {
                entity,
                owner,
                cause: SpawnCause::Raised { by, from },
            } => Some((entity, owner, by, from)),
            _ => None,
        })
        .collect()
}

/// Every body summoned, as itself, the owner it came for and the caster that
/// summoned it, in order.
pub fn summoned(app: &App) -> Vec<(SimulationId, Option<PlayerId>, SimulationId)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::EntitySpawned {
                entity,
                owner,
                cause: SpawnCause::Summoned { by },
            } => Some((entity, owner, by)),
            _ => None,
        })
        .collect()
}

/// Every rise finished, as what rose, the owner it rose for and whoever
/// finished it, in order.
pub fn risen(app: &App) -> Vec<(SimulationId, Option<PlayerId>, SimulationId)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::EntityRisen {
                entity, owner, by, ..
            } => Some((entity, owner, by)),
            _ => None,
        })
        .collect()
}

//
// ─── Bodies changing ──────────────────────────────────────────────────────────
//

/// Every change of form, as the body and the types it changed from and to,
/// in order.
pub fn morphed(app: &App) -> Vec<(SimulationId, EntityTypeId, EntityTypeId)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::EntityMorphed {
                entity, from, to, ..
            } => Some((entity, from, to)),
            _ => None,
        })
        .collect()
}

/// Every change of owner, as the body, the owners it changed from and to and
/// whoever changed it, in order.
pub fn owner_changed(app: &App) -> Vec<(SimulationId, Option<PlayerId>, PlayerId, SimulationId)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::EntityOwnerChanged {
                entity,
                from,
                to,
                by,
                ..
            } => Some((entity, from, to, by)),
            _ => None,
        })
        .collect()
}

//
// ─── Bodies leaving ───────────────────────────────────────────────────────────
//

/// Every death, as the body that died, whose it was and why, in order.
pub fn died(app: &App) -> Vec<(SimulationId, Option<PlayerId>, DeathCause)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::EntityDied {
                entity,
                owner,
                cause,
                ..
            } => Some((entity, owner, cause)),
            _ => None,
        })
        .collect()
}

//
// ─── Resources ────────────────────────────────────────────────────────────────
//

/// Every load banked, as the player it was banked for, the resource, the
/// amount and the storage it was banked at, in order.
pub fn gathered(app: &App) -> Vec<(PlayerId, String, u32, SimulationId)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::ResourcesGathered {
                player,
                kind,
                amount,
                storage,
            } => Some((player, kind, amount, storage)),
            _ => None,
        })
        .collect()
}

/// Every charge, as who paid, the whole price and what it was for, in order.
pub fn charged(app: &App) -> Vec<(PlayerId, Price, SpendCause)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::ResourcesSpent {
                player,
                price,
                cause,
            } => Some((player, price, cause)),
            _ => None,
        })
        .collect()
}

/// Every give-back, as who was paid back, the whole amount and the charge it
/// reverses, in order.
pub fn refunded(app: &App) -> Vec<(PlayerId, Price, SpendCause)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::ResourcesRefunded {
                player,
                price,
                cause,
            } => Some((player, price, cause)),
            _ => None,
        })
        .collect()
}

//
// ─── Casts ────────────────────────────────────────────────────────────────────
//

/// Every cast, as the caster and what the skill landed on, in order.
pub fn cast(app: &App) -> Vec<(SimulationId, SkillTarget)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::SkillCast { caster, target, .. } => Some((caster, target)),
            _ => None,
        })
        .collect()
}

//
// ─── Remains ──────────────────────────────────────────────────────────────────
//

/// Every bequest, as what was left and the body whose death left it, in
/// order.
pub fn bequeathed(app: &App) -> Vec<(SimulationId, SimulationId)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::EntitySpawned {
                entity,
                cause: SpawnCause::Bequeathed { of },
                ..
            } => Some((entity, of)),
            _ => None,
        })
        .collect()
}

/// Every body of remains spent, as the remains, where they lay and whoever
/// spent them, in order.
pub fn spent(app: &App) -> Vec<(SimulationId, FixedUVec2, SimulationId)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::RemainsSpent {
                remains,
                position,
                by,
            } => Some((remains, position, by)),
            _ => None,
        })
        .collect()
}

//
// ─── Off the map ──────────────────────────────────────────────────────────────
//

/// Every body that went off the map, with where it stood as it went, in
/// order.
pub fn hidden(app: &App) -> Vec<(SimulationId, FixedUVec2)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::EntityHidden { entity, position } => Some((entity, position)),
            _ => None,
        })
        .collect()
}

/// Every body that came back onto the map, with where it was set down, in
/// order.
pub fn revealed(app: &App) -> Vec<(SimulationId, FixedUVec2)> {
    all(app)
        .into_iter()
        .filter_map(|event| match event {
            SimulationEvent::EntityRevealed { entity, position } => Some((entity, position)),
            _ => None,
        })
        .collect()
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// The announcements [`record`] keeps.
#[derive(Resource)]
struct Announced(Vec<SimulationEvent>);

/// Adds the tick's announcements to [`Announced`].
fn note(record: Res<EventRecord>, mut seen: ResMut<Announced>) {
    seen.0.extend(record.events().iter().cloned());
}

/// Every announcement made since [`record`], in order.
fn all(app: &App) -> Vec<SimulationEvent> {
    app.world().resource::<Announced>().0.clone()
}
