//! A hit as it leaves its weapon, and whom it is credited to.

use bevy_ecs::{entity::Entity, world::World};
use ferrets_math::FixedU64;

use crate::{
    entity_def, impacts::FiredFrom, session::player_id::PlayerId, simulation_id::SimulationId,
};
use ferrets_content::{
    area::ResolvedArea,
    attack::Weapon,
    entity_stats::EntityStatId,
    entity_type_def::{EntityTypeDef, EntityTypeId},
    registry::ContentRegistry,
};

/// Whom a hit is credited to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    /// The entity that dealt it.
    pub entity: SimulationId,
    /// The player it is dealt for; `None` for nobody's.
    pub side: Option<PlayerId>,
}

/// One hit as it was released: everything about the attacker that the hit
/// needs, read once at release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Strike {
    /// Whom the hit is credited to.
    pub source: Source,
    /// The firing type.
    pub attacker_type: EntityTypeId,
    /// Which of that type's weapons fired.
    pub fired_from: FiredFrom,
    /// The attacker's effective damage at release.
    pub damage: FixedU64,
    /// The bands of the weapon's splash, read off the attacker at release,
    /// innermost first: how far each reaches, and the fraction of full
    /// strength its hits land at. `None` for a weapon that splashes nothing.
    pub blast: Option<Vec<(ResolvedArea, FixedU64)>>,
}

/// The strike `attacker`'s `fired_from` weapon deals now, everything about
/// the attacker read as its stats and its owner stand.
///
/// Panics if `attacker` is not a simulation entity or its type has no such
/// weapon.
pub fn from_weapon(world: &World, attacker: Entity, fired_from: FiredFrom) -> Strike {
    let registry = world.resource::<ContentRegistry>();
    let weapon = fired_from
        .weapon(registry, entity_def::of(world, attacker))
        .expect("an attacker has the weapon it strikes with");
    Strike {
        source: source_of(world, attacker),
        attacker_type: entity_def::type_id(world, attacker),
        fired_from,
        damage: entity_def::effective_stat(world, attacker, damage_stat(registry, fired_from))
            .expect("an attacker carries the stat its weapon's damage reads"),
        blast: blast_bands(world, attacker, weapon),
    }
}

/// `entity` as the source of a hit: the entity, dealing for its owner now.
///
/// Panics if `entity` is not a simulation entity.
pub fn source_of(world: &World, entity: Entity) -> Source {
    Source {
        entity: entity_def::simulation_id(world, entity),
        side: entity_def::owner(world, entity),
    }
}

/// The definition of `strike`'s firing type.
pub fn attacker_def<'a>(registry: &'a ContentRegistry, strike: &Strike) -> &'a EntityTypeDef {
    registry.def(strike.attacker_type)
}

/// The weapon that fired `strike`.
///
/// Panics if the firing type has no such weapon.
pub fn weapon<'a>(registry: &'a ContentRegistry, strike: &Strike) -> &'a Weapon {
    strike
        .fired_from
        .weapon(registry, attacker_def(registry, strike))
        .expect("a strike's firing type has the weapon it fired")
}

/// The stat `fired_from`'s damage reads.
fn damage_stat(registry: &ContentRegistry, fired_from: FiredFrom) -> EntityStatId {
    match fired_from {
        FiredFrom::Body => EntityStatId::DAMAGE,
        FiredFrom::Turret(turret) => registry.turret_def(turret).stats().damage,
    }
}

/// The bands of `weapon`'s splash, as `attacker`'s stats read now, innermost
/// first: how far each reaches, and the fraction of full strength its hits
/// land at. `None` for a weapon that splashes nothing.
fn blast_bands(
    world: &World,
    attacker: Entity,
    weapon: &Weapon,
) -> Option<Vec<(ResolvedArea, FixedU64)>> {
    let splash = weapon.splash()?;
    let (core, fraction) = splash.core();
    let mut reach = entity_def::resolve_area(world, attacker, core);
    let mut bands = vec![(reach, fraction)];
    for (width, fraction) in splash.rings() {
        reach = reach.widened(entity_def::quantity(world, attacker, width));
        bands.push((reach, fraction));
    }
    Some(bands)
}
