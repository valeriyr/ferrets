//! What the simulation announces as it runs.
//!
//! Emitting systems say what happened and nothing about who cares; the consumers
//! reading the record decide that for themselves. An event carries what its
//! subject cannot answer at read time: the position of one leaving the map or
//! already off it, the owner and type of one dying; a living subject answers
//! the rest.
//!
//! Everything here is deterministic simulation state: reproduced exactly on
//! playback like anything else the tick produces, and not folded into the
//! checksum.

use bevy_ecs::prelude::*;
use ferrets_math::{FixedU64, fixed_uvec2::FixedUVec2};

use ferrets_content::{
    dying::DeathKind, entity_buffs::EntityBuffId, entity_type_def::EntityTypeId, price::Price,
    research::ResearchId, skills::SkillId,
};

use crate::{
    command::SkillTarget, components::rise::RiseOrigin, session::player_id::PlayerId,
    simulation_id::SimulationId, strike::Source,
};

/// How an entity came to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnCause {
    /// One of the map's declared placements, standing before the game begins.
    Placed,
    /// Finished in a producer's queue.
    Trained {
        /// The producer it came out of.
        trainer: SimulationId,
    },
    /// Warped in by a warper — announced when it is set down, still rising.
    /// [`SimulationEvent::EntityRisen`] announces the other end of the rise.
    Warped {
        /// The warper that warped it in.
        warper: SimulationId,
    },
    /// Founded as a construction site — announced when the site is raised,
    /// still rising. [`SimulationEvent::EntityRisen`] announces the other end
    /// of the work. A site raised over a resource source is founded like any
    /// other; the source it covers dies as [`DeathCause::Overbuilt`] in the
    /// same tick.
    Founded {
        /// Whoever placed the site.
        builder: SimulationId,
    },
    /// Conjured by the sandbox spawn command, with no production behind it.
    Sandbox,
    /// Bred by a breeder: a birth its timer brought, or one it owed.
    Bred {
        /// The breeder that bore it.
        by: SimulationId,
    },
    /// Handed on by a death: a body left lying, or whatever burst out of the
    /// dying thing.
    Bequeathed {
        /// The entity that died here.
        of: SimulationId,
    },
    /// Raised from remains a cast spent.
    Raised {
        /// The caster that raised it.
        by: SimulationId,
        /// The remains it came out of.
        from: SimulationId,
    },
    /// Called up by a cast that spent no body.
    Summoned {
        /// The caster that called it up.
        by: SimulationId,
    },
    /// A resource source put back where the entity raised over it died, with
    /// what that entity had left of it. Paired with [`DeathCause::Overbuilt`],
    /// which took the source off the map when the entity was set down.
    Uncovered {
        /// The entity that stood over it.
        by: SimulationId,
    },
}

/// What a player was charged for.
///
/// The same vocabulary carries a charge and its reversal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpendCause {
    /// Raising a construction site.
    Construction {
        /// The building being put up.
        site: SimulationId,
    },
    /// A unit queued at a producer.
    Training {
        /// The producer it was queued at.
        trainer: SimulationId,
    },
    /// A unit warped in.
    Warp {
        /// The warper that warped it in.
        warper: SimulationId,
    },
    /// A research topic.
    Research {
        /// The topic paid for.
        research: ResearchId,
    },
    /// Changing an entity's form.
    Morph {
        /// The entity changing.
        entity: SimulationId,
    },
    /// A skill going off, whether an entity's or the player's own.
    Skill {
        /// The skill paid for.
        skill: SkillId,
    },
    /// Mending something, billed as the work is done.
    Repair {
        /// What is being mended.
        target: SimulationId,
    },
    /// Keeping a buff up, billed as each payment falls due.
    Upkeep {
        /// The entity carrying the buff.
        bearer: SimulationId,
        /// The buff kept up.
        buff: EntityBuffId,
    },
}

/// Why an entity stopped existing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeathCause {
    /// Brought to zero health by damage.
    Killed {
        /// Who landed the killing hit.
        by: SimulationId,
        /// That attacker's owner — absent for a neutral attacker, and for one
        /// already gone by the time its shot landed.
        by_owner: Option<PlayerId>,
    },
    /// A resource source that ran out.
    Depleted,
    /// Ended before it was finished — called off, or abandoned by the work
    /// that held it.
    Canceled,
    /// Consumed by the construction site it founded.
    Consumed,
    /// A resource source taken off the map by the entity set down over it,
    /// which takes its remaining amount. Paired with [`SpawnCause::Uncovered`],
    /// which puts the source back when that entity dies with anything left.
    Overbuilt,
    /// Went down with the carrier holding it.
    PassengerLost {
        /// The carrier it was inside.
        holder: SimulationId,
    },
    /// Destroyed by the fate of a carrier that holds it no longer while the
    /// carrier stands.
    PassengerBarred {
        /// The carrier it was inside.
        holder: SimulationId,
    },
    /// Nothing sustained it any longer: a pool that ran out with no one to
    /// blame, or a bond it cannot stand without.
    Decayed,
    /// A broodling whose breeder died.
    Orphaned {
        /// The breeder.
        of: SimulationId,
    },
    /// A broodling with no seat left in its breeder's berths, or no breeder
    /// left to seat it.
    Unseated {
        /// The breeder.
        of: SimulationId,
    },
    /// A timed life that ran out.
    Expired,
}

/// The one place the simulation's causes meet the content vocabulary a type
/// declares its remains against; a cause added later is caught here.
impl From<DeathCause> for DeathKind {
    fn from(cause: DeathCause) -> Self {
        match cause {
            DeathCause::Killed { .. } => DeathKind::Killed,
            DeathCause::Depleted => DeathKind::Depleted,
            DeathCause::Canceled => DeathKind::Canceled,
            DeathCause::Consumed => DeathKind::Consumed,
            DeathCause::Overbuilt => DeathKind::Overbuilt,
            DeathCause::PassengerLost { .. } | DeathCause::PassengerBarred { .. } => {
                DeathKind::CarriedDown
            }
            DeathCause::Decayed => DeathKind::Decayed,
            DeathCause::Orphaned { .. } => DeathKind::Orphaned,
            DeathCause::Unseated { .. } => DeathKind::Unseated,
            DeathCause::Expired => DeathKind::Expired,
        }
    }
}

/// Something the simulation announced.
///
/// Positions travel on the events that have one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimulationEvent {
    /// An entity entered the world.
    EntitySpawned {
        /// The new entity.
        entity: SimulationId,
        /// Whose it was as it entered the world.
        owner: Option<PlayerId>,
        /// How it got there.
        cause: SpawnCause,
    },
    /// An entity finished rising and stands whole.
    ///
    /// The entity itself entered the world when it began rising (a spawn);
    /// this announces the moment it became whole.
    EntityRisen {
        /// The entity that rose.
        entity: SimulationId,
        /// Whose it was as it rose.
        owner: Option<PlayerId>,
        /// Whoever put in the last of the work: a builder, or the founder of
        /// an entity that rose unattended.
        by: SimulationId,
        /// What brought the entity in.
        origin: RiseOrigin,
    },
    /// An entity stopped existing.
    EntityDied {
        /// The entity that went.
        entity: SimulationId,
        /// What it was.
        entity_type: EntityTypeId,
        /// Whose it was, absent for an unowned one.
        owner: Option<PlayerId>,
        /// Where it went down.
        position: FixedUVec2,
        /// Why.
        cause: DeathCause,
    },
    /// A hit was applied, after armor.
    DamageLanded {
        /// Who took it.
        target: SimulationId,
        /// Whose the victim is.
        target_owner: Option<PlayerId>,
        /// Who dealt it, and the player it was dealt for.
        source: Source,
        /// Health actually removed, after armor and before any overkill is
        /// discarded.
        amount: FixedU64,
        /// Where the hit resolved — the victim's own place.
        position: FixedUVec2,
    },
    /// A carried load reached a stockpile.
    ResourcesGathered {
        /// Who banked it.
        player: PlayerId,
        /// Which resource, by content name.
        kind: String,
        /// How much.
        amount: u32,
        /// The stockpile it was banked at.
        storage: SimulationId,
    },
    /// A player was charged.
    ResourcesSpent {
        /// Who paid.
        player: PlayerId,
        /// The whole price, every kind of it — one act of paying, announced once.
        price: Price,
        /// What the charge was for.
        cause: SpendCause,
    },
    /// A charge was given back — a canceled order, or one that turned out to be
    /// impossible after it had already paid.
    ResourcesRefunded {
        /// Who was paid back.
        player: PlayerId,
        /// The whole amount given back.
        price: Price,
        /// The charge being reversed.
        cause: SpendCause,
    },
    /// A research topic finished.
    ResearchCompleted {
        /// Who researched it.
        player: PlayerId,
        /// What finished.
        research: ResearchId,
        /// What worked it, absent when something granted it outright.
        researcher: Option<SimulationId>,
    },
    /// An entity became a different type in place.
    ///
    /// Neither a spawn nor a death: the subject is the same entity throughout.
    /// Every landing announces, an interim form's included, so a change that
    /// passes through one is two of these, and a change called off in it a
    /// third.
    EntityMorphed {
        /// The entity that changed.
        entity: SimulationId,
        /// The form that declared the transition, which the entity wore
        /// before it began.
        from: EntityTypeId,
        /// The form the entity wears from this landing on: the interim form,
        /// the destination, or `from` again when the change ended early.
        to: EntityTypeId,
        /// The interim form the transition passes through, if it has one.
        interim: Option<EntityTypeId>,
    },
    /// An entity went off the map without dying — inside a carrier, a mine, or
    /// whatever else swallows it — and is still there to come back.
    ///
    /// Paired with [`EntityRevealed`](Self::EntityRevealed).
    EntityHidden {
        /// The entity that went away.
        entity: SimulationId,
        /// Where it stood as it went.
        position: FixedUVec2,
    },
    /// An entity standing on the map was moved to stand somewhere else at once.
    EntityRelocated {
        /// The entity moved.
        entity: SimulationId,
        /// Where it stood.
        from: FixedUVec2,
        /// Where it stands now.
        to: FixedUVec2,
    },
    /// An entity that was off the map came back to it.
    EntityRevealed {
        /// The entity that returned.
        entity: SimulationId,
        /// Where it was set down.
        position: FixedUVec2,
    },
    /// An entity's skill went off, having passed its costs and its cooldown.
    SkillCast {
        /// Who cast it.
        caster: SimulationId,
        /// What it landed on — what stands there, or the ground itself; a
        /// cast that spends a body names the ground it lay on.
        target: SkillTarget,
        /// What was cast.
        skill: SkillId,
    },
    /// Remains spent by a cast, and gone from the map because of it.
    RemainsSpent {
        /// The remains that were spent.
        remains: SimulationId,
        /// Where they lay.
        position: FixedUVec2,
        /// The caster that spent them.
        by: SimulationId,
    },
    /// An entity passed from one player to another, the entity itself
    /// unchanged.
    EntityOwnerChanged {
        /// The entity that changed hands.
        entity: SimulationId,
        /// What it is.
        entity_type: EntityTypeId,
        /// Whose it was, absent for an unowned one.
        from: Option<PlayerId>,
        /// Whose it now is.
        to: PlayerId,
        /// What took it.
        by: SimulationId,
        /// Where it stands.
        position: FixedUVec2,
    },
    /// A player's own skill went off — one with no caster and no target, which
    /// applies to the player itself.
    PlayerSkillCast {
        /// Who cast it.
        player: PlayerId,
        /// What was cast.
        skill: SkillId,
    },
}

/// Everything the current tick has announced, in the order it happened.
///
/// Emission order is deterministic: every peer records the same sequence.
///
/// The record holds one tick's worth: filled while the tick runs, read by every
/// consumer once the tick has finished, then retired in a phase of its own —
/// empty outside the tick that filled it.
#[derive(Resource, Debug, Default)]
pub struct EventRecord {
    announced: Vec<SimulationEvent>,
}

impl EventRecord {
    /// Announces `event`.
    pub fn emit(&mut self, event: SimulationEvent) {
        self.announced.push(event);
    }

    /// Everything announced this tick, in order.
    pub fn events(&self) -> &[SimulationEvent] {
        &self.announced
    }

    /// Drops the tick's announcements.
    pub fn clear(&mut self) {
        self.announced.clear();
    }
}
