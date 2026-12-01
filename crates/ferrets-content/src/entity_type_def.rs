//! Definition of a single entity type — the content-level blueprint for spawning.

use ferrets_geometry::{cell_pos::CellPos, cell_size::CellSize};
use std::collections::{BTreeMap, BTreeSet};

use ferrets_math::FixedU64;
use ferrets_nav_grid::layer_mask::LayerMask;

use crate::{
    annex::{AloneConduct, AnnexClaim, AnnexDef, DockDef},
    attack::{AttackDef, Delivery, Slain, Weapon},
    base_stats::BaseStats,
    berths::{BerthGroup, BerthsDef},
    brood::{BreederDef, BroodlingDef, OrphanFate},
    build::{BuilderAttendance, BuilderDef},
    concealment::Concealment,
    domain::DomainId,
    dying::{Bequest, DyingDef},
    entity_buffs::EntityBuffId,
    entity_stats::EntityStatId,
    field::{FieldEffect, FieldPlacement, FieldSourceDef},
    gateway::{Doors, GatewayDef, Joins},
    holder::Holder,
    kinds::Kinds,
    landing::Landing,
    location::{LocationDef, Occupancy, Solidity},
    morph::{MorphReason, MorphTransition},
    movement::MovementDef,
    pool::Pool,
    pool_def::PoolId,
    price::{self, Price},
    quantity::Quantity,
    relation::Relations,
    repair::{RepairCost, RepairRate, RepairerDef},
    requirement::Requirement,
    research::{ResearchId, ResearcherDef},
    resource::{
        DepletionPolicy, HarvestData, ResourceCarrierDef, ResourceSourceDef, ResourceStorageDef,
    },
    rise::{RiseDef, RisePool},
    selection::SelectionDef,
    sight_block::SightBlock,
    skills::SkillId,
    splash::SplashDef,
    stand::StandingAct,
    tags,
    train::TrainerDef,
    transport::{PassengerConduct, PassengerFate, TransporterDef},
    turret::{TurretFire, TurretMount},
    warp::WarperDef,
    work::{Attachment, WorkPresence},
};

/// Stable handle for a registered entity type, assigned in registration order by
/// [`ContentRegistry`](crate::registry::ContentRegistry). Cheap to store
/// on an entity and to resolve back to its [`EntityTypeDef`] in O(1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntityTypeId(u32);

impl EntityTypeId {
    /// Wraps a registration index. Registry-internal: handles are minted only by
    /// [`ContentRegistry`](crate::registry::ContentRegistry).
    pub(crate) fn from_index(index: usize) -> Self {
        Self(u32::try_from(index).expect("entity type count fits in u32"))
    }

    /// The registration index this handle refers to. Identical content registered
    /// in the same order mints identical indices on every peer, which is what
    /// makes it safe to fold into the state checksum.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Content-level blueprint for an entity type (unit, building, resource, …).
///
/// Holds the properties that are identical for every instance of this type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityTypeDef {
    /// Unique type name used to look up this definition in
    /// [`ContentRegistry`](crate::registry::ContentRegistry).
    pub name: String,
    /// The race this type belongs to, by registered race name. `None` means the
    /// type is race-neutral (e.g. resource sources, critters).
    pub race: Option<String>,
    /// Content-declared classification tags (e.g. `building`). Each must be a
    /// registered tag.
    pub tags: BTreeSet<String>,
    /// Requirements for producing an instance: each entry is asked of the
    /// producing player or of the producer itself (the builder, trainer or
    /// warper), and all must hold.
    pub requires: Vec<Requirement>,

    /// Base value of every stat this type carries, written on its own or
    /// filled by a declared pool, seeded into each instance's stat store at
    /// spawn. The built-in stats drive engine behavior and gate capabilities
    /// (an attacker carries [`EntityStatId::DAMAGE`], a mover
    /// [`EntityStatId::SPEED`], …); content may add custom stats, which are
    /// seeded and buffed but otherwise ignored by the engine.
    pub base_stats: BaseStats,
    /// Navigation and footprint properties shared by all instances of this type.
    /// Mandatory for every spawnable type; enforced by
    /// [`ContentRegistry::validate`](crate::registry::ContentRegistry::validate).
    pub location: Option<LocationDef>,
    /// Movement properties: how the body meets other bodies as it walks.
    /// `None` is a type that never walks.
    pub movement: Option<MovementDef>,
    /// Dying-phase properties: how long a destroyed instance waits before it
    /// leaves the world, and what its death hands on. `None` is a type that
    /// states neither.
    pub dying: Option<DyingDef>,
    /// Extra damage each hit deals to a target that carries the keyed tag or
    /// whose type name equals the key — the "damage class" side of combat. Added
    /// before the target's armor is subtracted.
    pub bonus_damage_vs: BTreeMap<String, u32>,
    /// The weapon the body itself points, if it has one. It turns to shoot and so
    /// stops to; never defaulted, so a layer added later is never silently in
    /// anyone's reach.
    pub attack: Option<AttackDef>,
    /// The turrets it carries, and where each sits on it.
    pub turrets: Vec<TurretMount>,
    /// How those turrets divide the targets they find for themselves.
    pub turret_fire: TurretFire,
    /// The in-place transitions instances can start, each naming what they
    /// become and on what terms. Empty means instances cannot morph.
    pub morphs: Vec<MorphTransition>,
    /// The navigation layers this type can be attacked on. `None` reads as the
    /// layer it stands on, its domain's.
    pub targetable: Option<LayerMask>,
    /// Activated skills instances of this type can use, by registered id.
    pub skills: Vec<SkillId>,
    /// The buffs instances bear of themselves, by registered id, each held
    /// `While` its requirement is met. Empty means instances bear none.
    pub passives: Vec<EntityBuffId>,
    /// How instances stand toward a side that is not their own: seen wherever
    /// its sight reaches, or only where its detection reaches as well.
    pub concealment: Concealment,
    /// What instances block of the sight across them, if anything.
    pub blocks_sight: Option<SightBlock>,
    /// The fields instances project, and how. Empty means instances project
    /// no field.
    pub field_sources: Vec<FieldSourceDef>,
    /// The field rules a placement of this type must satisfy. Empty means
    /// fields never gate placement.
    pub field_placement: Vec<FieldPlacement>,
    /// What fields do to instances standing inside or outside them. Empty
    /// means fields never affect instances.
    pub field_effects: Vec<FieldEffect>,
    /// What instances do once, the tick they come to stand. Empty means
    /// nothing.
    pub on_stand: Vec<StandingAct>,
    /// How instances behave under selection. Every type is selectable, so this is
    /// always present.
    pub selection: SelectionDef,

    /// Price to train or construct one instance. Empty means free.
    pub price: Price,
    /// Ticks to train one instance. `None` means the type cannot be trained.
    pub train_time: Option<u32>,
    /// How an instance rises into the world. `None` means the type never
    /// rises: it stands finished from the moment it appears.
    pub rise: Option<RiseDef>,
    /// The entity types instances can train. `None` means instances cannot train.
    pub trainer: Option<TrainerDef>,
    /// The entity types instances can warp in. `None` means instances cannot
    /// warp anything in.
    pub warper: Option<WarperDef>,
    /// What instances hold others as. `None` means instances hold nobody.
    pub holder: Option<Holder>,
    /// The researches instances can host. `None` means instances cannot research.
    pub researcher: Option<ResearcherDef>,
    /// The entity types instances can construct. `None` means instances cannot build.
    pub builder: Option<BuilderDef>,
    /// What instances can mend, and on what terms. `None` means instances cannot
    /// repair.
    pub repairer: Option<RepairerDef>,
    /// Multiplier on this type's own production time, giving the time one worker at
    /// `repair_speed` of `1` takes to restore a full pool. `None` reads as `1`.
    pub repair_ratio: Option<FixedU64>,
    /// Resource-source properties. `None` means the entity is not a resource source.
    /// The remaining resource amount is per-instance state, set after spawning.
    pub resource_source: Option<ResourceSourceDef>,
    /// The resource kinds instances can harvest, and how. `None` means the
    /// entity cannot harvest resources.
    pub resource_carrier: Option<ResourceCarrierDef>,
    /// Resource kinds accepted for delivery. `None` means the entity is not a storage.
    pub resource_storage: Option<ResourceStorageDef>,
    /// The berths attached workers sit in on instances. `None` means no worker
    /// attaches to instances.
    pub berths: Option<BerthsDef>,
    /// The resource source type instances are set down over when built,
    /// warped in or summoned, by registered name. `None` means instances are
    /// placed on open ground.
    pub overbuilds: Option<String>,
    /// The docks instances offer annexes, each naming where an annex stands
    /// and which annexes it takes. Empty means instances take no annex.
    pub docks: Vec<DockDef>,
    /// Annex properties, held by a type that stands in another's dock. `None`
    /// means instances dock with nothing.
    pub annex: Option<AnnexDef>,
    /// What instances breed, and on what terms. `None` means instances breed
    /// nothing.
    pub breeder: Option<BreederDef>,
    /// Broodling properties, held by a type something breeds. `None` means
    /// nothing breeds instances.
    pub broodling: Option<BroodlingDef>,
}

impl EntityTypeDef {
    /// Creates a new definition with the given name.
    ///
    /// Panics if `name` is empty.
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        assert!(!name.is_empty(), "name must not be empty");

        Self {
            name,
            race: None,
            tags: BTreeSet::new(),
            requires: Vec::new(),
            base_stats: BaseStats::new(),
            location: None,
            movement: None,
            dying: None,
            bonus_damage_vs: BTreeMap::new(),
            attack: None,
            turrets: Vec::new(),
            turret_fire: TurretFire::default(),
            morphs: Vec::new(),
            targetable: None,
            skills: Vec::new(),
            passives: Vec::new(),
            concealment: Concealment::Exposed,
            blocks_sight: None,
            field_sources: Vec::new(),
            field_placement: Vec::new(),
            field_effects: Vec::new(),
            on_stand: Vec::new(),
            selection: SelectionDef::default(),
            price: Price::new(),
            train_time: None,
            rise: None,
            trainer: None,
            warper: None,
            holder: None,
            researcher: None,
            builder: None,
            repairer: None,
            repair_ratio: None,
            resource_source: None,
            resource_carrier: None,
            resource_storage: None,
            berths: None,
            overbuilds: None,
            docks: Vec::new(),
            annex: None,
            breeder: None,
            broodling: None,
        }
    }

    /// The class instances group under for select-all-of-type, defaulting to the
    /// type name when no explicit class was declared.
    pub fn selection_class(&self) -> &str {
        self.selection.class().unwrap_or(&self.name)
    }

    /// The authored base value of `stat`, if this type carries it.
    pub fn base_stat(&self, stat: EntityStatId) -> Option<FixedU64> {
        self.base_stats.get(stat)
    }

    /// The authored base value of `stat` truncated to a whole number, or `None`
    /// if this type does not carry it — for integer-consuming callers.
    #[inline]
    pub fn base_stat_as_u32(&self, stat: EntityStatId) -> Option<u32> {
        self.base_stat(stat).map(|value| value.to_num::<u32>())
    }

    /// The authored base value of `stat` counted in ticks, rounded up, or
    /// `None` if this type does not carry it.
    #[inline]
    pub fn base_ticks(&self, stat: EntityStatId) -> Option<u32> {
        self.base_stat(stat)
            .map(|value| value.saturating_ceil().to_num::<u32>())
    }

    /// The total bonus damage one hit deals to a target with the given type name
    /// and tags, summed over every matching
    /// [`bonus_damage_vs`](Self::bonus_damage_vs) key.
    pub fn bonus_against(&self, target_type: &str, target_has_tag: impl Fn(&str) -> bool) -> u32 {
        self.bonus_damage_vs
            .iter()
            .filter(|(key, _)| {
                let key = key.as_str();
                key == target_type || target_has_tag(key)
            })
            .map(|(_, &amount)| amount)
            .sum()
    }

    /// Whether instances can attack: the body points a weapon, or they carry a
    /// turret that does.
    pub fn can_attack(&self) -> bool {
        self.attack.is_some() || !self.turrets.is_empty()
    }

    /// Whether instances can move: the type declares movement.
    pub fn can_move(&self) -> bool {
        self.movement.is_some()
    }

    /// Whether instances have `pool`.
    pub fn has_pool(&self, pool: PoolId) -> bool {
        self.base_stats.pool(pool).is_some()
    }

    /// Whether instances can mend other entities.
    pub fn can_repair(&self) -> bool {
        self.repairer.is_some()
    }

    /// Whether instances can carry passengers.
    pub fn can_transport(&self) -> bool {
        self.transporter().is_some()
    }

    /// The passengers instances admit aboard, and on what terms, or `None`
    /// for a type that is no transporter.
    pub fn transporter(&self) -> Option<&TransporterDef> {
        self.holder.as_ref().and_then(Holder::transporter)
    }

    /// What instances join as gateways, and which ways their doors open, or
    /// `None` for a type that is no gateway.
    pub fn gateway(&self) -> Option<&GatewayDef> {
        self.holder.as_ref().and_then(Holder::gateway)
    }

    /// Whether one of the changes of form instances take makes a unit.
    pub fn produces_by_morph(&self) -> bool {
        self.morphs
            .iter()
            .any(|transition| match transition.reason() {
                MorphReason::Production => true,
                MorphReason::Change => false,
            })
    }

    /// Ticks to produce one instance: its train time when it trains, else its
    /// rise time. `None` means nothing produces the type.
    pub fn production_time(&self) -> Option<u32> {
        self.train_time.or(self.rise_time())
    }

    /// Ticks of work one instance takes to rise. `None` means the type never
    /// rises.
    pub fn rise_time(&self) -> Option<u32> {
        self.rise.as_ref().map(RiseDef::time)
    }

    /// Whether instances can be mended at a rate paced against production. A type
    /// nothing produces gives that pacing nothing to work from; a mender working at
    /// a flat rate does not care.
    pub fn is_production_repairable(&self) -> bool {
        self.has_pool(PoolId::HEALTH) && self.production_time().is_some()
    }

    /// Assigns this type to a race, by registered race name. Race-neutral types
    /// (resource sources, critters) omit this.
    ///
    /// The race must be registered before this type — see
    /// [`ContentRegistry::register`](crate::registry::ContentRegistry::register).
    pub fn with_race(mut self, race: impl Into<String>) -> Self {
        self.race = Some(race.into());
        self
    }

    /// Adds classification tags to this type (see [`tags`](Self::tags)).
    ///
    /// Panics if any tag name is empty.
    pub fn with_tags(mut self, tags: impl IntoIterator<Item = impl Into<String>>) -> Self {
        for tag in tags {
            let tag = tag.into();
            assert!(!tag.is_empty(), "tag names must not be empty");
            self.tags.insert(tag);
        }
        self
    }

    /// Adds production requirements to this type (see [`requires`](Self::requires)).
    pub fn with_requires(mut self, requires: impl IntoIterator<Item = Requirement>) -> Self {
        self.requires.extend(requires);
        self
    }

    /// Sets one base stat directly — for a custom (engine-unsupported) stat or a
    /// built-in one. Every base stat is seeded and buffed; the engine reads only
    /// the built-ins.
    pub fn with_stat(mut self, stat: EntityStatId, value: FixedU64) -> Self {
        self.base_stats.insert_own(stat, value);
        self
    }

    /// Makes instances movers that meet other bodies as `movement` says, at
    /// the given speed (grid units per tick), with a body that resists
    /// displacement as `weight` against what it meets, whose look comes around
    /// at `turn_rate` while walking and at `pivot_rate` while standing (both
    /// degrees a tick).
    pub fn with_movement(
        mut self,
        movement: MovementDef,
        speed: FixedU64,
        weight: FixedU64,
        turn_rate: FixedU64,
        pivot_rate: FixedU64,
    ) -> Self {
        self.movement = Some(movement);
        self.base_stats.insert_own(EntityStatId::SPEED, speed);
        self.base_stats.insert_own(EntityStatId::WEIGHT, weight);
        self.base_stats
            .insert_own(EntityStatId::TURN_RATE, turn_rate);
        self.base_stats
            .insert_own(EntityStatId::PIVOT_RATE, pivot_rate);
        self
    }

    /// Gives instances `pool`, replacing any earlier declaration of the same
    /// pool.
    pub fn with_pool(mut self, pool: Pool) -> Self {
        self.base_stats.insert_pool(pool);
        self
    }

    /// Arms this type with the weapon `attack`, which removes `damage` health
    /// points from a target within `range` cells on a cycle of `attack_period`
    /// ticks whose hit lands `damage_point` ticks in, engaging on its own
    /// initiative within `acquire_range`.
    ///
    /// The weapon and its numbers are no use apart, and registration refuses a
    /// type carrying one without the other, so one call carries both. A caller
    /// that sets the numbers itself — scripted content folds every scalar through
    /// [`with_stat`](Self::with_stat) — states the weapon with
    /// [`with_attack_def`](Self::with_attack_def) instead.
    pub fn with_attack(
        self,
        attack: AttackDef,
        damage: u32,
        range: u32,
        acquire_range: u32,
        attack_period: u32,
        damage_point: u32,
    ) -> Self {
        let mut def = self
            .with_stat(EntityStatId::DAMAGE, FixedU64::from_num(damage))
            .with_stat(EntityStatId::ATTACK_RANGE, FixedU64::from_num(range))
            .with_stat(
                EntityStatId::ACQUIRE_RANGE,
                FixedU64::from_num(acquire_range),
            )
            .with_stat(
                EntityStatId::ATTACK_PERIOD,
                FixedU64::from_num(attack_period),
            )
            .with_stat(EntityStatId::DAMAGE_POINT, FixedU64::from_num(damage_point));
        def.attack = Some(attack);
        def
    }

    /// States the weapon the body itself points and nothing else: it reaches
    /// `targets`, its hit travels as `delivery` says and spreads over `splash`,
    /// and leaves `slain` of what it brings down. The numbers it fights by are
    /// stats, set separately.
    ///
    /// Panics if `targets` is empty, which would leave the weapon unable to hit
    /// anything at all.
    pub fn with_attack_def(
        mut self,
        targets: impl Into<LayerMask>,
        delivery: Delivery,
        splash: Option<SplashDef>,
        slain: Slain,
    ) -> Self {
        self.attack = Some(AttackDef::new(Weapon::new(
            targets, delivery, splash, slain,
        )));
        self
    }

    /// Adds turret mounts to this type, each naming a gun and the patch of the
    /// footprint it sits on (see [`turrets`](Self::turrets)).
    pub fn with_turrets(mut self, turrets: impl IntoIterator<Item = TurretMount>) -> Self {
        self.turrets.extend(turrets);
        self
    }

    /// Sets how this type's turrets divide the targets they find for themselves
    /// (see [`TurretFire`]).
    pub fn with_turret_fire(mut self, turret_fire: TurretFire) -> Self {
        self.turret_fire = turret_fire;
        self
    }

    /// Sets the flat armor subtracted from each incoming hit (see [`armor`](Self::armor)).
    pub fn with_armor(mut self, armor: u32) -> Self {
        self.base_stats
            .insert_own(EntityStatId::ARMOR, FixedU64::from_num(armor));
        self
    }

    /// Sets how far instances reveal the map (see [`sight_range`](Self::sight_range)).
    pub fn with_sight_range(mut self, sight_range: u32) -> Self {
        self.base_stats
            .insert_own(EntityStatId::SIGHT_RANGE, FixedU64::from_num(sight_range));
        self
    }

    /// Sets the navigation and footprint properties: the domain, the footprint
    /// size in grid cells, whether instances claim the cells they stand on,
    /// which plane they occupy, and the layers the footprint occupies.
    ///
    /// Panics if `occupies` is empty, `size` has a zero dimension, or a body's
    /// declared radius is zero or above [`crate::location::MAX_RADIUS`].
    pub fn with_location(
        mut self,
        domain: DomainId,
        size: CellSize,
        solidity: Solidity,
        occupancy: Occupancy,
        occupies: impl Into<LayerMask>,
    ) -> Self {
        self.location = Some(LocationDef::new(
            domain, size, solidity, occupancy, occupies,
        ));
        self
    }

    /// Gives destroyed instances of this type a dying phase of `dying_time`
    /// ticks before they are removed from the world, handing `leaves` on when
    /// the death that took them is one those bequests name.
    ///
    /// Panics if `dying_time` is `0`.
    pub fn with_dying(
        mut self,
        dying_time: u32,
        leaves: impl IntoIterator<Item = Bequest>,
    ) -> Self {
        self.dying = Some(DyingDef::new(Some(dying_time), leaves));
        self
    }

    /// Hands `leaves` on when the death that took an instance is one those
    /// bequests name, with no wait before it leaves the world — what a body
    /// does, having spent its whole existence lying there.
    pub fn with_leaves(mut self, leaves: impl IntoIterator<Item = Bequest>) -> Self {
        self.dying = Some(DyingDef::new(None, leaves));
        self
    }

    /// Whether instances of this type are remains: they lie where they are
    /// left, belong to nobody, take no orders, and are gone when their
    /// `lifetime` runs out.
    #[inline]
    pub fn is_remains(&self) -> bool {
        self.tags.contains(tags::REMAINS)
    }

    /// Adds per-target damage bonuses, keyed by the target's tag or type name
    /// (see [`bonus_damage_vs`](Self::bonus_damage_vs)).
    ///
    /// Panics if any key is empty.
    pub fn with_bonus_damage_vs(
        mut self,
        bonuses: impl IntoIterator<Item = (impl Into<String>, u32)>,
    ) -> Self {
        for (key, amount) in bonuses {
            let key = key.into();
            assert!(!key.is_empty(), "bonus_damage_vs keys must not be empty");
            self.bonus_damage_vs.insert(key, amount);
        }
        self
    }

    /// Sets the navigation layers this type can be attacked on, overriding the
    /// layer it stands on (see [`targetable`](Self::targetable)).
    ///
    /// Panics if `targetable` is empty, which would make instances invulnerable.
    pub fn with_targetable(mut self, targetable: impl Into<LayerMask>) -> Self {
        let targetable = targetable.into();
        assert!(
            targetable != LayerMask::EMPTY,
            "entity type '{}' is targetable on no layers, so nothing could ever hit it",
            self.name
        );
        self.targetable = Some(targetable);
        self
    }

    /// Adds in-place transitions instances of this type can start (see
    /// [`morphs`](Self::morphs)).
    pub fn with_morphs(mut self, transitions: impl IntoIterator<Item = MorphTransition>) -> Self {
        self.morphs.extend(transitions);
        self
    }

    /// Adds activated skills instances of this type can use (see [`skills`](Self::skills)).
    pub fn with_skills(mut self, skills: impl IntoIterator<Item = SkillId>) -> Self {
        self.skills.extend(skills);
        self
    }

    /// Adds buffs instances of this type bear of themselves (see
    /// [`passives`](Self::passives)).
    pub fn with_passives(mut self, passives: impl IntoIterator<Item = EntityBuffId>) -> Self {
        self.passives.extend(passives);
        self
    }

    /// Sets how instances stand toward a side that is not their own (see
    /// [`concealment`](Self::concealment)).
    pub fn with_concealment(mut self, concealment: Concealment) -> Self {
        self.concealment = concealment;
        self
    }

    /// Sets what instances of this type block of the sight across them (see
    /// [`blocks_sight`](Self::blocks_sight)).
    pub fn with_blocks_sight(mut self, blocks_sight: SightBlock) -> Self {
        self.blocks_sight = Some(blocks_sight);
        self
    }

    /// Adds fields instances of this type project (see
    /// [`field_sources`](Self::field_sources)).
    pub fn with_field_sources(mut self, sources: impl IntoIterator<Item = FieldSourceDef>) -> Self {
        self.field_sources.extend(sources);
        self
    }

    /// Adds field rules a placement of this type must satisfy (see
    /// [`field_placement`](Self::field_placement)).
    pub fn with_field_placement(mut self, rules: impl IntoIterator<Item = FieldPlacement>) -> Self {
        self.field_placement.extend(rules);
        self
    }

    /// Adds what fields do to instances of this type (see
    /// [`field_effects`](Self::field_effects)).
    pub fn with_field_effects(mut self, effects: impl IntoIterator<Item = FieldEffect>) -> Self {
        self.field_effects.extend(effects);
        self
    }

    /// Adds acts instances of this type perform when they come to stand (see
    /// [`on_stand`](Self::on_stand)).
    pub fn with_standing_acts(mut self, acts: impl IntoIterator<Item = StandingAct>) -> Self {
        self.on_stand.extend(acts);
        self
    }

    /// Sets the primary-selection ordering weight and the select-all-of-type
    /// class, which falls back to the type name when `class` is `None`.
    ///
    /// Panics if `class` is empty.
    pub fn with_selection(mut self, priority: u32, class: Option<&str>) -> Self {
        self.selection = SelectionDef::new(priority, class);
        self
    }

    /// Sets the price to produce one instance of this type, from `(kind, amount)`
    /// entries.
    ///
    /// Panics if an entry has an empty resource kind or a zero amount.
    pub fn with_price(mut self, price: impl IntoIterator<Item = (impl Into<String>, u32)>) -> Self {
        let price = price::from(price);

        for (kind, amount) in &price {
            assert!(!kind.is_empty(), "price resource kinds must not be empty");
            assert!(*amount > 0, "price amounts must be greater than 0");
        }

        self.price = price;
        self
    }

    /// Makes this type trainable, taking `train_time` ticks per instance.
    ///
    /// Panics if `train_time` is `0`.
    pub fn with_train_time(mut self, train_time: u32) -> Self {
        assert!(train_time > 0, "train_time must be greater than 0");
        self.train_time = Some(train_time);
        self
    }

    /// Makes instances of this type rise, taking `time` ticks of work and
    /// holding each of `pools` as it says.
    ///
    /// Panics if `time` is `0` or `pools` names a pool twice.
    pub fn with_rise(
        mut self,
        time: u32,
        pools: impl IntoIterator<Item = (PoolId, RisePool)>,
    ) -> Self {
        self.rise = Some(RiseDef::new(time, pools));
        self
    }

    /// Allows instances of this type to train units of the `trains` types,
    /// released beside the trainer.
    ///
    /// Panics if `trains` is empty or any entry is empty.
    pub fn with_trainer(mut self, trains: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.trainer = Some(TrainerDef::new(trains));
        self
    }

    /// Allows instances of this type to warp units of the `warps` types in,
    /// onto cells meeting the `within` field rules that its side knows of as
    /// `landing` says.
    ///
    /// Panics if `warps` is empty or any entry is empty.
    pub fn with_warper(
        mut self,
        warps: impl IntoIterator<Item = impl Into<String>>,
        within: Vec<FieldPlacement>,
        landing: Landing,
    ) -> Self {
        self.warper = Some(WarperDef::new(warps, within, landing));
        self
    }

    /// Allows instances of this type to carry passengers `carries` names, on
    /// the given terms. How much fits aboard is the `cargo_capacity` stat.
    pub fn with_transporter(
        mut self,
        carries: Kinds,
        boarding: Relations,
        passenger_fate: PassengerFate,
        conduct: PassengerConduct,
    ) -> Self {
        self.holder = Some(Holder::Transporter(TransporterDef::new(
            carries,
            boarding,
            passenger_fate,
            conduct,
        )));
        self
    }

    /// Makes instances of this type gateways of what `joins` names, their doors
    /// opening as `doors` says.
    pub fn with_gateway(mut self, joins: Joins, doors: Doors) -> Self {
        self.holder = Some(Holder::Gateway(GatewayDef::new(joins, doors)));
        self
    }

    /// Allows instances of this type to host the given researches.
    ///
    /// Panics if `researches` is empty.
    pub fn with_researcher(mut self, researches: impl IntoIterator<Item = ResearchId>) -> Self {
        self.researcher = Some(ResearcherDef::new(researches));
        self
    }

    /// Allows instances of this type to construct buildings of the `builds` types,
    /// relating to each site as `attendance` describes.
    ///
    /// Panics if `builds` is empty or any entry is empty.
    pub fn with_builder(
        mut self,
        builds: impl IntoIterator<Item = impl Into<String>>,
        attendance: BuilderAttendance,
    ) -> Self {
        self.builder = Some(BuilderDef::new(builds, attendance));
        self
    }

    /// Allows instances of this type to mend what `repairs` names, on the
    /// given terms.
    pub fn with_repairer(
        mut self,
        repairs: Kinds,
        rate: RepairRate,
        presence: WorkPresence,
        self_repair: bool,
        cost: RepairCost,
        patience: Option<u32>,
    ) -> Self {
        self.repairer = Some(RepairerDef::new(
            repairs,
            rate,
            presence,
            self_repair,
            cost,
            patience,
        ));
        self
    }

    /// Sets how long mending this type takes, relative to producing one.
    ///
    /// Panics if `ratio` is not positive.
    pub fn with_repair_ratio(mut self, ratio: FixedU64) -> Self {
        assert!(ratio > FixedU64::ZERO, "repair_ratio must be positive");
        self.repair_ratio = Some(ratio);
        self
    }

    /// Makes instances of this type a resource source yielding `kind`.
    /// `depletion` controls what happens to an instance when it is emptied.
    ///
    /// Panics if `kind` is empty.
    pub fn with_resource_source(
        mut self,
        kind: impl Into<String>,
        depletion: DepletionPolicy,
    ) -> Self {
        self.resource_source = Some(ResourceSourceDef::new(kind, depletion));
        self
    }

    /// Allows instances of this type to harvest the given resource kinds, each
    /// with its own [`HarvestData`].
    ///
    /// Panics if `carries` is empty or any resource kind is empty.
    pub fn with_resource_carrier(
        mut self,
        carries: impl IntoIterator<Item = (impl Into<String>, HarvestData)>,
    ) -> Self {
        self.resource_carrier = Some(ResourceCarrierDef::new(carries));
        self
    }

    /// Makes instances of this type a storage accepting deliveries of the
    /// `accepts` resource kinds.
    ///
    /// Panics if `accepts` is empty or any resource kind is empty.
    pub fn with_resource_storage(
        mut self,
        accepts: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.resource_storage = Some(ResourceStorageDef::new(accepts));
        self
    }

    /// Gives instances of this type the berth `groups` attached workers sit
    /// in.
    ///
    /// Panics if `groups` is empty or a group name is empty.
    pub fn with_berths(
        mut self,
        groups: impl IntoIterator<Item = (impl Into<String>, BerthGroup)>,
    ) -> Self {
        self.berths = Some(BerthsDef::new(groups));
        self
    }

    /// Makes instances of this type built, warped in or summoned over a
    /// resource source of `type_name`, taking its remaining amount.
    ///
    /// Panics if `type_name` is empty.
    pub fn with_overbuilds(mut self, type_name: impl Into<String>) -> Self {
        let type_name = type_name.into();
        assert!(
            !type_name.is_empty(),
            "overbuilt type name must not be empty"
        );
        self.overbuilds = Some(type_name);
        self
    }

    /// Adds docks instances offer annexes: where each annex's anchor sits, in
    /// cells from this footprint's own origin, and what that dock takes.
    pub fn with_docks(mut self, docks: impl IntoIterator<Item = (CellPos, Kinds)>) -> Self {
        self.docks.extend(
            docks
                .into_iter()
                .map(|(at, accepts)| DockDef::new(at, accepts)),
        );
        self
    }

    /// Makes this type an annex: what it does with no primary docked, and who
    /// may dock with it.
    ///
    /// Panics if a fading life loses no health per tick.
    pub fn with_annex(mut self, alone: AloneConduct, claim: AnnexClaim) -> Self {
        self.annex = Some(AnnexDef::new(alone, claim));
        self
    }

    /// Makes instances of this type breed `breeds` on the given terms.
    ///
    /// Panics if `breeds` is empty, `limit` is `0`, or `initial` exceeds
    /// `limit`.
    pub fn with_breeder(
        mut self,
        breeds: impl Into<String>,
        period: Quantity,
        limit: usize,
        initial: usize,
        orphans: OrphanFate,
    ) -> Self {
        self.breeder = Some(BreederDef::new(breeds, period, limit, initial, orphans));
        self
    }

    /// Makes this type a broodling: something breeds instances and seats them
    /// in its berths as `attachment` says.
    pub fn with_broodling(mut self, attachment: Attachment) -> Self {
        self.broodling = Some(BroodlingDef::new(attachment));
        self
    }
}
